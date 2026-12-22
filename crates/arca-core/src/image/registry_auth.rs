use base64::{Engine as _, engine::general_purpose};
use oci_client::{Reference, secrets::RegistryAuth};
use serde_json::{Map, Value};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

/// A registry credential lookup failure. Diagnostics identify the configuration
/// source without including paths, registry keys, helper names, or credentials.
#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("could not read registry auth from {location}: {kind}")]
    Read {
        location: &'static str,
        kind: io::ErrorKind,
    },

    #[error("invalid registry auth configuration in {location}")]
    InvalidConfig { location: &'static str },

    #[error("invalid matching registry credentials in {location}")]
    InvalidCredentials { location: &'static str },

    #[error("registry credentials in {location} require an unsupported external credential helper")]
    CredentialHelperUnsupported { location: &'static str },

    #[error("registry credentials in {location} require an unsupported identity-token exchange")]
    IdentityTokenUnsupported { location: &'static str },
}

/// Resolves auth for the endpoint the OCI client will contact, not the origin
/// registry if the reference uses a mirror.
///
/// An explicit path (`--authfile`, then nonempty `REGISTRY_AUTH_FILE`) is the
/// only file consulted and must be readable. Otherwise, try
/// `$XDG_RUNTIME_DIR/containers/auth.json`, `$XDG_CONFIG_HOME/containers/auth.json`
/// (defaulting to `$HOME/.config` for the config directory), then
/// `$DOCKER_CONFIG/config.json` (defaulting to `$HOME/.docker` for the Docker
/// directory). Ignore non-absolute XDG directories. Skip unset directories,
/// missing default files, files with no matching credentials, and sources that
/// require a helper or identity-token exchange. Other I/O or parsing failures
/// stop the search. No usable credentials yields anonymous auth.
///
/// Within a file, the longest repository-prefix key wins at a slash boundary.
/// An empty winning entry is a placeholder, not a reason to try a less specific
/// key in the same file.
///
/// A matching registry-specific `credHelpers` entry takes precedence over
/// inline credentials. A global `credsStore` applies only if there are no
/// matching inline credentials. Neither is executed. An explicit auth file
/// returns an error when it requires a helper or an unsupported identity-token
/// exchange. A Docker `registrytoken` takes precedence over basic auth.
pub(super) fn resolve(
    reference: &Reference,
    auth_file: Option<&Path>,
) -> Result<RegistryAuth, CredentialError> {
    resolve_with_env(reference, auth_file, |name| env::var_os(name))
}

fn resolve_with_env(
    reference: &Reference,
    auth_file: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<RegistryAuth, CredentialError> {
    const ENV_AUTH_FILE: &str = "REGISTRY_AUTH_FILE";
    let env_path = |name| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = auth_file {
        return Ok(read_auth(path, reference, "--authfile")?.unwrap_or(RegistryAuth::Anonymous));
    }
    if let Some(path) = env_path(ENV_AUTH_FILE) {
        return Ok(read_auth(&path, reference, ENV_AUTH_FILE)?.unwrap_or(RegistryAuth::Anonymous));
    }

    let home = env_path("HOME").filter(|path| path.is_absolute());
    let runtime = env_path("XDG_RUNTIME_DIR").filter(|path| path.is_absolute());
    let config = env_path("XDG_CONFIG_HOME")
        .filter(|path| path.is_absolute())
        .or_else(|| home.as_ref().map(|path| path.join(".config")));
    let docker = env_path("DOCKER_CONFIG").or_else(|| home.map(|path| path.join(".docker")));

    for (directory, filename, location) in [
        (runtime, "containers/auth.json", "the XDG runtime auth file"),
        (config, "containers/auth.json", "the XDG config auth file"),
        (docker, "config.json", "the Docker config file"),
    ] {
        let Some(directory) = directory else {
            continue;
        };
        match read_auth(&directory.join(filename), reference, location) {
            Ok(Some(auth)) => return Ok(auth),
            Ok(None)
            | Err(
                CredentialError::Read {
                    kind: io::ErrorKind::NotFound,
                    ..
                }
                | CredentialError::CredentialHelperUnsupported { .. }
                | CredentialError::IdentityTokenUnsupported { .. },
            ) => (),
            Err(error) => return Err(error),
        }
    }
    Ok(RegistryAuth::Anonymous)
}

fn read_auth(
    path: &Path,
    reference: &Reference,
    location: &'static str,
) -> Result<Option<RegistryAuth>, CredentialError> {
    let bytes = fs::read(path).map_err(|error| CredentialError::Read {
        location,
        kind: error.kind(),
    })?;
    auth_from_file(&bytes, reference, location)
}

fn auth_from_file(
    bytes: &[u8],
    reference: &Reference,
    location: &'static str,
) -> Result<Option<RegistryAuth>, CredentialError> {
    let invalid_config = || CredentialError::InvalidConfig { location };
    let config: Value = serde_json::from_slice(bytes).map_err(|_| invalid_config())?;
    let config = config.as_object().ok_or_else(invalid_config)?;
    let map = |field| match config.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_object().map(Some).ok_or_else(invalid_config),
    };
    let auths = map("auths")?;
    let registry = reference.resolve_registry();
    let helpers = map("credHelpers")?;
    let unsupported = || CredentialError::CredentialHelperUnsupported { location };
    if let Some(helper) = helpers.and_then(|entries| matching_entry(entries, registry, "")) {
        match helper.as_str() {
            Some("") => (),
            Some(_) => return Err(unsupported()),
            None => return Err(CredentialError::InvalidCredentials { location }),
        }
    }

    let inline = auths
        .and_then(|entries| matching_entry(entries, registry, reference.repository()))
        .map(|entry| inline_auth(entry, location))
        .transpose()?
        .flatten();
    if inline.is_some() {
        return Ok(inline);
    }

    match config.get("credsStore") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(store)) if store.is_empty() => Ok(None),
        Some(Value::String(_)) => Err(unsupported()),
        Some(_) => Err(invalid_config()),
    }
}

fn matching_entry<'a>(
    entries: &'a Map<String, Value>,
    registry: &str,
    repository: &str,
) -> Option<&'a Value> {
    let registry = canonical_registry(registry);
    entries
        .iter()
        .filter_map(|(raw_key, value)| {
            let url_key = raw_key
                .strip_prefix("https://")
                .or_else(|| raw_key.strip_prefix("http://"));
            let key = url_key.unwrap_or(raw_key).trim_end_matches('/');
            let (host, scope) = key.split_once('/').unwrap_or((key, ""));
            if !canonical_registry(host).eq_ignore_ascii_case(registry) {
                return None;
            }
            let scope = if url_key.is_some() && registry == "docker.io" && scope == "v1" {
                ""
            } else {
                scope
            };
            let matches = scope.is_empty()
                || repository == scope
                || repository
                    .strip_prefix(scope)
                    .is_some_and(|suffix| suffix.starts_with('/'));
            // Prefer the longest scope, then a bare key, then the canonical
            // host. Compare the original keys to break any remaining ties.
            let rank = (
                scope.len(),
                url_key.is_none(),
                host.eq_ignore_ascii_case(registry),
                raw_key,
            );
            matches.then_some((rank, value))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, value)| value)
}

fn canonical_registry(host: &str) -> &str {
    if ["docker.io", "index.docker.io", "registry-1.docker.io"]
        .iter()
        .any(|alias| host.eq_ignore_ascii_case(alias))
    {
        "docker.io"
    } else {
        host
    }
}

fn inline_auth(
    entry: &Value,
    location: &'static str,
) -> Result<Option<RegistryAuth>, CredentialError> {
    let invalid = || CredentialError::InvalidCredentials { location };
    let entry = entry.as_object().ok_or_else(invalid)?;
    let string = |field| match entry.get(field) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(|value| (!value.is_empty()).then_some(value))
            .ok_or_else(invalid),
    };
    let token = string("registrytoken")?;
    let basic = string("auth")?;
    let identity = string("identitytoken")?;
    if let Some(token) = token {
        // RFC 6750's bearer-token syntax, including optional trailing padding.
        let body = token.trim_end_matches('=');
        if body.is_empty()
            || !body
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/".contains(&byte))
        {
            return Err(invalid());
        }
        return Ok(Some(RegistryAuth::Bearer(token.to_owned())));
    }
    if let Some(encoded) = basic {
        let decoded = general_purpose::STANDARD
            .decode(encoded)
            .or_else(|_| general_purpose::STANDARD_NO_PAD.decode(encoded))
            .map_err(|_| invalid())?;
        let decoded = std::str::from_utf8(&decoded).map_err(|_| invalid())?;
        let (username, password) = decoded.split_once(':').ok_or_else(invalid)?;
        if username.is_empty() || decoded.chars().any(char::is_control) {
            return Err(invalid());
        }
        return Ok(Some(RegistryAuth::Basic(
            username.to_owned(),
            password.to_owned(),
        )));
    }
    if identity.is_some() {
        return Err(CredentialError::IdentityTokenUnsupported { location });
    }
    Ok(None)
}

#[cfg(test)]
#[path = "../tests/registry_auth_tests.rs"]
mod registry_auth_tests;
