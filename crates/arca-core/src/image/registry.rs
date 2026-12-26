use super::registry_auth::CredentialError;
use super::{
    ContentDigest, ContentDigestError, ImageReference, OciImageLayout, OciImageLayoutError,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use oci_client::{
    Client, Reference,
    client::{ClientConfig, ClientProtocol, current_platform_resolver},
    errors::{OciDistributionError, OciErrorCode},
    manifest::{
        IMAGE_DOCKER_CONFIG_MEDIA_TYPE, IMAGE_MANIFEST_LIST_MEDIA_TYPE, IMAGE_MANIFEST_MEDIA_TYPE,
        ImageIndexEntry, OCI_IMAGE_INDEX_MEDIA_TYPE, OCI_IMAGE_MEDIA_TYPE, OciManifest,
    },
    secrets::RegistryAuth,
};
use oci_spec::image::{Descriptor, ImageIndexBuilder, MediaType, Platform};
use std::{
    collections::{HashMap, hash_map::Entry},
    io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{fs, io::AsyncWriteExt as _};

const MANIFEST_TYPES: &[&str] = &[
    OCI_IMAGE_MEDIA_TYPE,
    OCI_IMAGE_INDEX_MEDIA_TYPE,
    IMAGE_MANIFEST_MEDIA_TYPE,
    IMAGE_MANIFEST_LIST_MEDIA_TYPE,
];
const MAX_PARALLEL_BLOBS: usize = 4;
// Bound total requests, including siblings of nested platform-less indexes.
const MAX_INDEX_FOLLOWS: usize = 8;

/// Controls credential lookup and registry transport for a pull.
#[derive(Debug, Default, Clone)]
pub struct PullOptions {
    /// Use this auth file instead of discovering credentials in default locations.
    pub auth_file: Option<PathBuf>,
    /// Use cleartext HTTP for the requested registry. Only for trusted registries.
    pub plain_http: bool,
}

/// The role of a blob in the selected image manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobKind {
    Config,
    Layer,
}

/// A stage of the pull or an update for one content-addressed blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullProgress<'a> {
    Resolving,
    ManifestResolved {
        digest: &'a str,
    },
    BlobStarted {
        digest: &'a ContentDigest,
        kind: BlobKind,
        size: u64,
    },
    BlobAdvanced {
        digest: &'a ContentDigest,
        downloaded: u64,
    },
    BlobVerified {
        digest: &'a ContentDigest,
    },
    Importing,
}

pub(crate) async fn pull_to_oci(
    image: &ImageReference,
    destination: &Path,
    options: &PullOptions,
    progress: &(impl Fn(PullProgress<'_>) + Sync),
) -> Result<OciImageLayout, RegistryError> {
    progress(PullProgress::Resolving);
    let reference = image.registry_reference();
    let auth = super::registry_auth::resolve(reference, options.auth_file.as_deref())?;
    let protocol = if options.plain_http {
        ClientProtocol::HttpsExcept(vec![reference.resolve_registry().to_owned()])
    } else {
        ClientProtocol::Https
    };
    // The client caches credentials by registry. Keep it scoped to this pull so
    // credentials for one repository cannot be reused for another pull.
    let client = Client::try_from(ClientConfig {
        protocol,
        connect_timeout: Some(Duration::from_secs(15)),
        read_timeout: Some(Duration::from_secs(60)),
        ..ClientConfig::default()
    })
    .map_err(|error| request_error("configure registry client", reference, &auth, &error))?;
    let ResolvedManifest {
        bytes,
        descriptor,
        blobs,
    } = resolve_manifest(&client, reference, &auth).await?;
    progress(PullProgress::ManifestResolved {
        digest: descriptor.digest().as_ref(),
    });

    let blobs_dir = destination.join("blobs/sha256");
    fs::create_dir_all(&blobs_dir)
        .await
        .map_err(|error| filesystem_error(&blobs_dir, error))?;
    stream::iter(blobs)
        .map(|(digest, blob)| {
            download_blob(
                &client, reference, &auth, &blobs_dir, digest, blob, progress,
            )
        })
        .buffer_unordered(MAX_PARALLEL_BLOBS)
        .try_collect::<()>()
        .await?;

    let manifest_path = blobs_dir.join(descriptor.digest().digest());
    write_file(&manifest_path, &bytes).await?;
    let index = ImageIndexBuilder::default()
        .schema_version(2_u32)
        .media_type(MediaType::ImageIndex)
        .manifests(vec![descriptor])
        .build()
        .map_err(RegistryError::BuildIndex)?;
    write_file(
        &destination.join("oci-layout"),
        br#"{"imageLayoutVersion":"1.0.0"}"#,
    )
    .await?;
    write_file(
        &destination.join("index.json"),
        &serde_json::to_vec(&index)?,
    )
    .await?;
    OciImageLayout::open(destination).map_err(RegistryError::from)
}

struct ResolvedManifest {
    bytes: Vec<u8>,
    descriptor: Descriptor,
    blobs: HashMap<ContentDigest, BlobInfo>,
}

struct BlobInfo {
    size: u64,
    kind: BlobKind,
}

async fn resolve_manifest(
    client: &Client,
    reference: &Reference,
    auth: &RegistryAuth,
) -> Result<ResolvedManifest, RegistryError> {
    if let Some(digest) = reference.digest() {
        ContentDigest::parse(digest)?;
    }
    let mut current = reference.clone();
    let mut expected: Option<(ContentDigest, u64, String)> = None;

    let mut pending = Vec::new();
    // Resolve a tag once. Every subsequent manifest is fetched by a verified digest.
    for _ in 0..=MAX_INDEX_FOLLOWS {
        let (bytes, digest) = client
            .pull_manifest_raw(&current, auth, MANIFEST_TYPES)
            .await
            .map_err(|error| request_error("fetch manifest", &current, auth, &error))?;
        let digest = ContentDigest::parse(digest)?;
        let size = bytes.len() as u64;
        if let Some((expected_digest, expected_size, _)) = &expected {
            check_size(expected_digest, *expected_size, size)?;
        }
        let expected_type = expected
            .as_ref()
            .map(|(_, _, media_type)| media_type.as_str());

        match serde_json::from_slice::<OciManifest>(&bytes)? {
            OciManifest::Image(manifest) => {
                let fallback = if manifest.config.media_type == IMAGE_DOCKER_CONFIG_MEDIA_TYPE {
                    IMAGE_MANIFEST_MEDIA_TYPE
                } else {
                    OCI_IMAGE_MEDIA_TYPE
                };
                let media_type = validate_manifest(
                    manifest.schema_version,
                    manifest.media_type.as_deref(),
                    expected_type,
                    &[OCI_IMAGE_MEDIA_TYPE, IMAGE_MANIFEST_MEDIA_TYPE],
                    fallback,
                )?;
                let mut blobs: HashMap<_, BlobInfo> = HashMap::new();
                let layers = manifest
                    .layers
                    .into_iter()
                    .map(|blob| (blob, BlobKind::Layer));
                for (blob, kind) in
                    std::iter::once((manifest.config, BlobKind::Config)).chain(layers)
                {
                    let digest = ContentDigest::parse(blob.digest)?;
                    let size = descriptor_size(&digest, blob.size)?;
                    match blobs.entry(digest) {
                        Entry::Occupied(entry) => check_size(entry.key(), entry.get().size, size)?,
                        Entry::Vacant(entry) => {
                            entry.insert(BlobInfo { size, kind });
                        }
                    }
                }
                let mut descriptor =
                    Descriptor::new(MediaType::from(media_type), size, digest.into_oci());
                // The resolver selects the host OS/arch. Carry that constraint into
                // import so the downloaded config must agree with the selection.
                if expected.is_some() {
                    descriptor.set_platform(Some(Platform::default()));
                }
                return Ok(ResolvedManifest {
                    bytes: bytes.to_vec(),
                    descriptor,
                    blobs,
                });
            }
            OciManifest::ImageIndex(index) => {
                validate_manifest(
                    index.schema_version,
                    index.media_type.as_deref(),
                    expected_type,
                    &[OCI_IMAGE_INDEX_MEDIA_TYPE, IMAGE_MANIFEST_LIST_MEDIA_TYPE],
                    OCI_IMAGE_INDEX_MEDIA_TYPE,
                )?;
                let selected = select_manifest(index.manifests, &mut pending)?;
                let digest = ContentDigest::parse(selected.digest)?;
                let size = descriptor_size(&digest, selected.size)?;
                current = reference.clone_with_digest(digest.to_string());
                expected = Some((digest, size, selected.media_type));
            }
        }
    }
    Err(RegistryError::IndexDepth)
}

fn select_manifest(
    entries: Vec<ImageIndexEntry>,
    pending: &mut Vec<ImageIndexEntry>,
) -> Result<ImageIndexEntry, RegistryError> {
    if let Some(digest) = current_platform_resolver(&entries) {
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.digest == digest && entry.platform.is_some())
        {
            return Ok(entry.clone());
        }
    }
    // A child index can contain many platforms and have no platform of its own.
    // Keep siblings to try if an earlier index has no matching host entry.
    let start = pending.len();
    pending.extend(
        entries
            .into_iter()
            .filter(|entry| {
                entry.platform.is_none()
                    && matches!(
                        entry.media_type.as_str(),
                        OCI_IMAGE_INDEX_MEDIA_TYPE | IMAGE_MANIFEST_LIST_MEDIA_TYPE
                    )
            })
            .take(MAX_INDEX_FOLLOWS - start),
    );
    pending[start..].reverse();
    pending.pop().ok_or(RegistryError::PlatformNotFound {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    })
}

fn validate_manifest<'a>(
    schema_version: u8,
    declared: Option<&'a str>,
    expected: Option<&'a str>,
    supported: &[&str],
    fallback: &'a str,
) -> Result<&'a str, RegistryError> {
    if schema_version != 2 {
        return Err(RegistryError::UnsupportedSchema(schema_version));
    }
    let media_type = declared.or(expected).unwrap_or(fallback);
    if !supported.contains(&media_type) || expected.is_some_and(|value| value != media_type) {
        return Err(RegistryError::ManifestMediaType);
    }
    Ok(media_type)
}

async fn download_blob(
    client: &Client,
    reference: &Reference,
    auth: &RegistryAuth,
    directory: &Path,
    digest: ContentDigest,
    BlobInfo { size, kind }: BlobInfo,
    progress: &(impl Fn(PullProgress<'_>) + Sync),
) -> Result<(), RegistryError> {
    progress(PullProgress::BlobStarted {
        digest: &digest,
        kind,
        size,
    });
    // A digest-only request leaves descriptor-supplied external URLs disabled.
    // The client verifies the stream digest when polled through EOF.
    let mut stream = client
        .pull_blob_stream(reference, digest.as_str())
        .await
        .map_err(|error| request_error("fetch blob", reference, auth, &error))?;
    let path = directory.join(digest.encoded());
    let mut file = fs::File::create_new(&path)
        .await
        .map_err(|error| filesystem_error(&path, error))?;
    let mut received = 0;
    while let Some(chunk) = stream
        .try_next()
        .await
        .map_err(|error| RegistryError::BlobStream {
            digest: digest.clone(),
            kind: error.kind(),
        })?
    {
        received += chunk.len() as u64;
        if received > size {
            return check_size(&digest, size, received);
        }
        file.write_all(&chunk)
            .await
            .map_err(|error| filesystem_error(&path, error))?;
        progress(PullProgress::BlobAdvanced {
            digest: &digest,
            downloaded: received,
        });
    }
    check_size(&digest, size, received)?;
    file.flush()
        .await
        .map_err(|error| filesystem_error(&path, error))?;
    progress(PullProgress::BlobVerified { digest: &digest });
    Ok(())
}

fn descriptor_size(digest: &ContentDigest, size: i64) -> Result<u64, RegistryError> {
    u64::try_from(size).map_err(|_| RegistryError::InvalidSize {
        digest: digest.clone(),
        size,
    })
}

fn check_size(digest: &ContentDigest, expected: u64, actual: u64) -> Result<(), RegistryError> {
    if expected == actual {
        Ok(())
    } else {
        Err(RegistryError::SizeMismatch {
            digest: digest.clone(),
            expected,
            actual,
        })
    }
}

async fn write_file(path: &Path, contents: &[u8]) -> Result<(), RegistryError> {
    fs::write(path, contents)
        .await
        .map_err(|error| filesystem_error(path, error))
}

fn filesystem_error(path: &Path, source: io::Error) -> RegistryError {
    RegistryError::IngestIo {
        path: path.to_path_buf(),
        source,
    }
}

fn request_error(
    operation: &'static str,
    reference: &Reference,
    auth: &RegistryAuth,
    error: &OciDistributionError,
) -> RegistryError {
    use OciDistributionError as Error;

    // Registries can hide nonexistent repositories behind the same denial as private ones.
    let denied = match auth {
        RegistryAuth::Anonymous => {
            "anonymous access denied; check the image name and tag. The repository may not exist or may require login"
        }
        _ => {
            "access denied with configured credentials; check the image name, credentials and pull permissions"
        }
    };
    // Upstream errors may contain signed redirect URLs or remote response bodies.
    let reason = match error {
        Error::UnauthorizedError { .. }
        | Error::ServerError {
            code: 401 | 403, ..
        } => denied.to_owned(),
        Error::AuthenticationFailure(_) => {
            "registry token request failed; check registry availability and credentials".to_owned()
        }
        Error::RegistryTokenDecodeError(_) => {
            "registry returned an invalid token response".to_owned()
        }
        Error::RegistryError { envelope, .. } => {
            let reason = envelope.errors.iter().find_map(|entry| match entry.code {
                OciErrorCode::Denied | OciErrorCode::Unauthorized => Some(denied),
                OciErrorCode::ManifestUnknown
                | OciErrorCode::NameUnknown
                | OciErrorCode::NotFound => Some("image or repository not found"),
                OciErrorCode::BlobUnknown => Some("blob not found"),
                OciErrorCode::Toomanyrequests => Some("rate limited"),
                _ => None,
            });
            reason.unwrap_or("registry rejected the request").to_owned()
        }
        Error::ServerError { code: 404, .. } => "requested content not found (HTTP 404)".to_owned(),
        Error::ServerError { code, .. } => format!("registry returned HTTP {code}"),
        Error::DigestError(_) => "registry content digest verification failed".to_owned(),
        Error::RequestError(error) if error.is_timeout() => "request timed out".to_owned(),
        Error::RequestError(error) if error.is_connect() => "connection failed".to_owned(),
        _ => "registry request failed".to_owned(),
    };
    RegistryError::Request {
        operation,
        reason: format!("{reference}: {reason}"),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error(transparent)]
    Credentials(#[from] CredentialError),
    #[error("failed to {operation}: {reason}")]
    Request {
        operation: &'static str,
        reason: String,
    },
    #[error("invalid image manifest or index: {0}")]
    Manifest(#[from] serde_json::Error),
    #[error("unsupported manifest schema {0}; expected schema 2")]
    UnsupportedSchema(u8),
    #[error("unsupported or inconsistent manifest media type")]
    ManifestMediaType,
    #[error("image has no manifest for host platform {os}/{arch}")]
    PlatformNotFound {
        os: &'static str,
        arch: &'static str,
    },
    #[error("image index traversal exceeds the supported request limit")]
    IndexDepth,
    #[error(transparent)]
    Digest(#[from] ContentDigestError),
    #[error("descriptor {digest} has invalid size {size}")]
    InvalidSize { digest: ContentDigest, size: i64 },
    #[error("content {digest} has size {actual} bytes, expected {expected}")]
    SizeMismatch {
        digest: ContentDigest,
        expected: u64,
        actual: u64,
    },
    #[error("download or digest verification failed for blob {digest}: {kind}")]
    BlobStream {
        digest: ContentDigest,
        kind: io::ErrorKind,
    },
    #[error("failed to write OCI ingest data at {path}: {source}")]
    IngestIo {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to build the ingest index: {0}")]
    BuildIndex(#[source] oci_spec::OciSpecError),
    #[error("invalid OCI ingest layout: {0}")]
    InvalidLayout(#[from] OciImageLayoutError),
}
