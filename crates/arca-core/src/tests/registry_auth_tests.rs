use super::{CredentialError, auth_from_file, resolve_with_env};
use base64::{Engine as _, engine::general_purpose};
use oci_client::{Reference, secrets::RegistryAuth};
use serde_json::{Value, json};
use std::{ffi::OsString, fs, io, path::Path};
use tempfile::tempdir;

const IMAGE: &str = "registry.example:8443/team/project/image:latest";

fn basic(user: &str, password: &str) -> RegistryAuth {
    RegistryAuth::Basic(user.into(), password.into())
}

fn entry(user: &str, password: &str) -> Value {
    json!({"auth": general_purpose::STANDARD.encode(format!("{user}:{password}"))})
}

fn parse(image: &str, config: &Value) -> Result<Option<RegistryAuth>, CredentialError> {
    auth_from_file(
        config.to_string().as_bytes(),
        &image.parse().unwrap(),
        "test config",
    )
}

fn write_config(path: &Path, config: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, config.to_string()).unwrap();
}

#[test]
fn matches_longest_repository_prefix_on_component_boundaries() {
    let config = json!({"auths": {
        "registry.example:8443": entry("host", "wide"),
        "registry.example:8443/team": entry("team", "wide"),
        "registry.example:8443/team/project": entry("project", "secret"),
        "registry.example:8443/team/project/image": entry("image", "secret:with:colons"),
        "registry.example/team/project/image": {"auth": "malformed but on the wrong port"}
    }});
    assert_eq!(
        parse(IMAGE, &config).unwrap(),
        Some(basic("image", "secret:with:colons"))
    );
    assert_eq!(
        parse("registry.example:8443/team/project/image@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &config).unwrap(),
        Some(basic("image", "secret:with:colons"))
    );
    assert_eq!(
        parse("registry.example:8443/team/project/imagery", &config).unwrap(),
        Some(basic("project", "secret"))
    );
    assert_eq!(
        parse("registry.example:8443/teammate/image", &config).unwrap(),
        Some(basic("host", "wide"))
    );
    assert_eq!(
        parse("other.example/team/project/image", &config).unwrap(),
        None
    );
}

#[test]
fn docker_hub_legacy_alias_matches_hub_and_does_not_override_scoped_credentials() {
    let mut config = json!({"auths": {"https://index.docker.io/v1/": entry("legacy", "secret")}});
    assert_eq!(
        parse("alpine", &config).unwrap(),
        Some(basic("legacy", "secret"))
    );
    assert_eq!(parse("registry.example/alpine", &config).unwrap(), None);
    config["auths"]["docker.io"] = entry("canonical", "secret");
    config["auths"]["index.docker.io/library/alpine"] = entry("scoped", "secret");
    assert_eq!(
        parse("docker.io/library/alpine", &config).unwrap(),
        Some(basic("scoped", "secret"))
    );
    assert_eq!(
        parse("ubuntu", &config).unwrap(),
        Some(basic("canonical", "secret"))
    );
}

#[test]
fn uses_mirror_credentials_instead_of_origin_credentials() {
    let mut reference: Reference = IMAGE.parse().unwrap();
    reference.set_mirror_registry("mirror.example".into());
    let config = json!({"auths": {"registry.example:8443": entry("origin", "secret")}});
    assert_eq!(
        auth_from_file(config.to_string().as_bytes(), &reference, "test config").unwrap(),
        None
    );
    let config = json!({"auths": {"mirror.example/team": entry("mirror", "secret")}});
    assert_eq!(
        auth_from_file(config.to_string().as_bytes(), &reference, "test config").unwrap(),
        Some(basic("mirror", "secret"))
    );
}

#[test]
fn accepts_unpadded_base64_and_empty_passwords() {
    let config = json!({"auths": {"registry.example:8443": {"auth": "dTo"}}});
    assert_eq!(parse(IMAGE, &config).unwrap(), Some(basic("u", "")));
}

#[test]
fn distinguishes_bearer_tokens_from_docker_identity_tokens() {
    let config =
        json!({"auths": {"registry.example:8443": {"registrytoken": "fake.bearer-token"}}});
    assert_eq!(
        parse(IMAGE, &config).unwrap(),
        Some(RegistryAuth::Bearer("fake.bearer-token".into()))
    );
    let config =
        json!({"auths": {"registry.example:8443": {"identitytoken": "sensitive-refresh-token"}}});
    let error = parse(IMAGE, &config).unwrap_err();
    assert!(matches!(
        error,
        CredentialError::IdentityTokenUnsupported { .. }
    ));
    assert_redacted(&error, "sensitive-refresh-token");
}

#[test]
fn reports_invalid_matching_entries_without_falling_back_or_exposing_secrets() {
    let config = |value| {
        json!({"auths": {
            "registry.example:8443/team": value,
            "registry.example:8443": entry("host", "secret")
        }})
    };
    let entries = [
        json!("sensitive-value"),
        json!({"auth": ["sensitive-value"]}),
        json!({"auth": "!sensitive-value"}),
        json!({"auth": general_purpose::STANDARD.encode("sensitive-value")}),
        json!({"auth": general_purpose::STANDARD.encode(b"sensitive-value:\xff")}),
        json!({"auth": general_purpose::STANDARD.encode(":sensitive-value")}),
        json!({"registrytoken": "sensitive-value\r\n"}),
    ];
    for value in entries {
        let error = parse(IMAGE, &config(value)).unwrap_err();
        assert!(matches!(error, CredentialError::InvalidCredentials { .. }));
        assert_redacted(&error, "sensitive-value");
    }
    let error = auth_from_file(
        br#"{"auths": "sensitive-value"}"#,
        &IMAGE.parse().unwrap(),
        "test config",
    )
    .unwrap_err();
    assert!(matches!(error, CredentialError::InvalidConfig { .. }));
    assert_redacted(&error, "sensitive-value");
}

#[test]
fn never_uses_external_helpers() {
    let mut config = json!({
        "credHelpers": {"registry.example:8443": "sensitive-helper", "other.example": [42]},
        "credsStore": "sensitive-store",
        "auths": {"registry.example:8443": entry("inline", "secret")}
    });
    let error = parse(IMAGE, &config).unwrap_err();
    assert!(matches!(
        error,
        CredentialError::CredentialHelperUnsupported { .. }
    ));
    assert_redacted(&error, "sensitive-helper");

    config["credHelpers"]
        .as_object_mut()
        .unwrap()
        .remove("registry.example:8443");
    assert_eq!(
        parse(IMAGE, &config).unwrap(),
        Some(basic("inline", "secret"))
    );

    config["auths"]["registry.example:8443"] = json!({});
    let error = parse(IMAGE, &config).unwrap_err();
    assert!(matches!(
        error,
        CredentialError::CredentialHelperUnsupported { .. }
    ));
    assert_redacted(&error, "sensitive-store");
    config.as_object_mut().unwrap().remove("credsStore");
    assert_eq!(parse(IMAGE, &config).unwrap(), None);
}

#[test]
fn explicit_and_environment_files_are_authoritative() {
    let dir = tempdir().unwrap();
    let explicit = dir.path().join("sensitive-filename");
    let env_file = dir.path().join("env-auth.json");
    let docker = dir.path().join(".docker/config.json");
    let config = |user| json!({"auths": {"registry.example:8443": entry(user, "secret")}});
    write_config(&env_file, &config("environment"));
    write_config(&docker, &config("docker"));
    let env = |name: &str| match name {
        "REGISTRY_AUTH_FILE" => Some(env_file.as_os_str().to_owned()),
        "HOME" => Some(dir.path().as_os_str().to_owned()),
        _ => None,
    };
    let reference = IMAGE.parse().unwrap();
    let error = resolve_with_env(&reference, Some(&explicit), env).unwrap_err();
    assert!(matches!(
        error,
        CredentialError::Read {
            location: "--authfile",
            kind: io::ErrorKind::NotFound
        }
    ));
    assert_redacted(&error, "sensitive-filename");

    write_config(&explicit, &config("explicit"));
    assert_eq!(
        resolve_with_env(&reference, Some(&explicit), env).unwrap(),
        basic("explicit", "secret")
    );
    write_config(&explicit, &json!({}));
    assert_eq!(
        resolve_with_env(&reference, Some(&explicit), env).unwrap(),
        RegistryAuth::Anonymous
    );
    assert_eq!(
        resolve_with_env(&reference, None, env).unwrap(),
        basic("environment", "secret")
    );
    fs::remove_file(&env_file).unwrap();
    assert!(matches!(
        resolve_with_env(&reference, None, env),
        Err(CredentialError::Read {
            location: "REGISTRY_AUTH_FILE",
            kind: io::ErrorKind::NotFound
        })
    ));
}

#[test]
fn default_search_uses_runtime_then_config_then_docker_and_skips_missing_files() {
    let dir = tempdir().unwrap();
    let runtime = dir.path().join("runtime");
    let xdg_config = dir.path().join("config");
    let docker = dir.path().join("docker");
    let env = |name: &str| match name {
        "REGISTRY_AUTH_FILE" => Some(OsString::new()),
        "XDG_RUNTIME_DIR" => Some(runtime.as_os_str().to_owned()),
        "XDG_CONFIG_HOME" => Some(xdg_config.as_os_str().to_owned()),
        "DOCKER_CONFIG" => Some(docker.as_os_str().to_owned()),
        "HOME" => Some(dir.path().as_os_str().to_owned()),
        _ => None,
    };
    let config = |user| json!({"auths": {"registry.example:8443": entry(user, "secret")}});
    let reference = IMAGE.parse().unwrap();
    let resolve = || resolve_with_env(&reference, None, env);
    assert_eq!(resolve().unwrap(), RegistryAuth::Anonymous);

    let runtime = runtime.join("containers/auth.json");
    let xdg_config = xdg_config.join("containers/auth.json");
    let docker = docker.join("config.json");
    write_config(
        &dir.path().join(".docker/config.json"),
        &config("other-docker"),
    );
    write_config(&docker, &config("docker"));
    write_config(&xdg_config, &config("config"));
    write_config(&runtime, &config("runtime"));
    assert_eq!(resolve().unwrap(), basic("runtime", "secret"));
    write_config(&runtime, &json!({"credsStore": "secretservice"}));
    assert_eq!(resolve().unwrap(), basic("config", "secret"));
    write_config(&runtime, &json!({"auths": {"other.example": true}}));
    assert_eq!(resolve().unwrap(), basic("config", "secret"));
    fs::remove_file(xdg_config).unwrap();
    assert_eq!(resolve().unwrap(), basic("docker", "secret"));
    fs::remove_file(docker).unwrap();
    assert_eq!(resolve().unwrap(), RegistryAuth::Anonymous);

    fs::write(&runtime, br#"{"auths": "sensitive-value""#).unwrap();
    let error = resolve().unwrap_err();
    assert!(matches!(error, CredentialError::InvalidConfig { .. }));
    assert_redacted(&error, "sensitive-value");
    fs::remove_file(&runtime).unwrap();
    fs::create_dir(&runtime).unwrap();
    assert!(matches!(
        resolve(),
        Err(CredentialError::Read {
            kind: io::ErrorKind::IsADirectory,
            ..
        })
    ));
}

#[test]
fn auto_discovered_helpers_and_identity_tokens_do_not_block_public_pulls() {
    let dir = tempdir().unwrap();
    let docker = dir.path().join(".docker/config.json");
    let reference = "bash".parse().unwrap();
    let env = |name: &str| (name == "HOME").then(|| dir.path().as_os_str().to_owned());

    for (config, expected_error) in [
        (
            json!({"auths": {"https://index.docker.io/v1/": {}}, "credsStore": "desktop"}),
            CredentialError::CredentialHelperUnsupported {
                location: "--authfile",
            },
        ),
        (
            json!({"credHelpers": {"docker.io": "secretservice"}}),
            CredentialError::CredentialHelperUnsupported {
                location: "--authfile",
            },
        ),
        (
            json!({"auths": {"docker.io": {"identitytoken": "test-refresh-token"}}}),
            CredentialError::IdentityTokenUnsupported {
                location: "--authfile",
            },
        ),
    ] {
        write_config(&docker, &config);
        assert_eq!(
            resolve_with_env(&reference, None, env).unwrap(),
            RegistryAuth::Anonymous
        );
        let error = resolve_with_env(&reference, Some(&docker), env).unwrap_err();
        assert_eq!(error.to_string(), expected_error.to_string());
    }
}

#[test]
fn home_provides_config_and_docker_defaults() {
    let dir = tempdir().unwrap();
    let env = |name: &str| (name == "HOME").then(|| dir.path().as_os_str().to_owned());
    let config = |user| json!({"auths": {"registry.example:8443": entry(user, "secret")}});
    let reference = IMAGE.parse().unwrap();
    let xdg_config = dir.path().join(".config/containers/auth.json");
    write_config(&dir.path().join(".docker/config.json"), &config("docker"));
    write_config(&xdg_config, &config("config"));
    assert_eq!(
        resolve_with_env(&reference, None, env).unwrap(),
        basic("config", "secret")
    );
    fs::remove_file(xdg_config).unwrap();
    assert_eq!(
        resolve_with_env(&reference, None, env).unwrap(),
        basic("docker", "secret")
    );
}

fn assert_redacted(error: &CredentialError, value: &str) {
    assert!(!format!("{error}").contains(value));
    assert!(!format!("{error:?}").contains(value));
    assert!(std::error::Error::source(error).is_none());
}
