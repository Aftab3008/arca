use crate::{ContentDigest, ContentDigestError};
use oci_client::manifest::{
    IMAGE_CONFIG_MEDIA_TYPE, IMAGE_DOCKER_CONFIG_MEDIA_TYPE, IMAGE_DOCKER_LAYER_GZIP_MEDIA_TYPE,
    IMAGE_DOCKER_LAYER_TAR_MEDIA_TYPE, IMAGE_MANIFEST_MEDIA_TYPE, OCI_IMAGE_MEDIA_TYPE,
};
use oci_spec::image::{
    Descriptor, ImageConfiguration, ImageIndex, ImageManifest, MediaType, OciLayout,
};
use std::path::{Path, PathBuf};

const SUPPORTED_LAYOUT_VERSION: &str = "1.0.0";
pub(super) const SUPPORTED_INDEX_SCHEMA_VERSION: u32 = 2;

/// A validated OCI Image Layout, typically produced in temporary ingest storage.
#[derive(Debug, Clone)]
pub struct OciImageLayout {
    path: PathBuf,
    index: ImageIndex,
    manifest_digests: Vec<ContentDigest>,
}

impl OciImageLayout {
    /// Opens and validates an OCI Image Layout.
    ///
    /// Snapshots the index after checking the layout marker and the presence and
    /// declared size of top-level manifests. Import verifies the selected image's
    /// contents and the hashes of all reachable blobs.
    ///
    /// # Errors
    ///
    /// Returns an error when required files are missing, OCI metadata is invalid,
    /// no manifests are present, or a referenced manifest blob is unavailable.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, OciImageLayoutError> {
        let path = path.into();
        if !path.is_dir() {
            return Err(OciImageLayoutError::LayoutRootUnavailable { path });
        }

        let layout_path = path.join("oci-layout");
        if !layout_path.is_file() {
            return Err(OciImageLayoutError::MissingRequiredFile { path: layout_path });
        }

        let index_path = path.join("index.json");
        if !index_path.is_file() {
            return Err(OciImageLayoutError::MissingRequiredFile { path: index_path });
        }

        let blobs_dir = path.join("blobs");
        if !blobs_dir.is_dir() {
            return Err(OciImageLayoutError::MissingRequiredDirectory { path: blobs_dir });
        }

        let layout = OciLayout::from_file(&layout_path).map_err(|source| {
            OciImageLayoutError::InvalidLayoutMarker {
                path: layout_path,
                source,
            }
        })?;
        if layout.image_layout_version() != SUPPORTED_LAYOUT_VERSION {
            return Err(OciImageLayoutError::UnsupportedLayoutVersion {
                found: layout.image_layout_version().clone(),
            });
        }

        let index = ImageIndex::from_file(&index_path).map_err(|source| {
            OciImageLayoutError::InvalidImageIndex {
                path: index_path,
                source,
            }
        })?;
        validate_index_schema(&index)?;
        if index
            .media_type()
            .as_ref()
            .is_some_and(|ty| *ty != MediaType::ImageIndex)
        {
            return Err(OciImageLayoutError::InvalidImage(
                "expected an OCI image index",
            ));
        }
        if index.manifests().is_empty() {
            return Err(OciImageLayoutError::EmptyImageIndex);
        }

        let mut manifest_digests = Vec::with_capacity(index.manifests().len());
        for descriptor in index.manifests() {
            let digest_value = descriptor.digest().to_string();
            let digest = ContentDigest::parse(&digest_value).map_err(|source| {
                OciImageLayoutError::InvalidManifestDigest {
                    digest: digest_value,
                    source,
                }
            })?;
            let blob_path = blobs_dir.join(digest.algorithm()).join(digest.encoded());
            let metadata = std::fs::symlink_metadata(&blob_path).map_err(|source| {
                if source.kind() == std::io::ErrorKind::NotFound {
                    OciImageLayoutError::MissingManifestBlob {
                        path: blob_path.clone(),
                    }
                } else {
                    OciImageLayoutError::InspectManifestBlob {
                        path: blob_path.clone(),
                        source,
                    }
                }
            })?;
            if !metadata.is_file() {
                return Err(OciImageLayoutError::MissingManifestBlob { path: blob_path });
            }
            let actual_size = metadata.len();
            if actual_size != descriptor.size() {
                return Err(OciImageLayoutError::ManifestBlobSizeMismatch {
                    path: blob_path,
                    expected: descriptor.size(),
                    actual: actual_size,
                });
            }

            manifest_digests.push(digest);
        }

        Ok(Self {
            path,
            index,
            manifest_digests,
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn index_path(&self) -> PathBuf {
        self.path.join("index.json")
    }

    #[must_use]
    pub fn blobs_dir(&self) -> PathBuf {
        self.path.join("blobs")
    }

    #[must_use]
    pub fn manifest_digests(&self) -> &[ContentDigest] {
        &self.manifest_digests
    }

    pub(super) fn single_manifest(&self) -> Result<&Descriptor, OciImageLayoutError> {
        let [descriptor] = self.index.manifests().as_slice() else {
            return Err(OciImageLayoutError::AmbiguousImageIndex);
        };
        if !matches!(
            descriptor.media_type().as_ref(),
            OCI_IMAGE_MEDIA_TYPE | IMAGE_MANIFEST_MEDIA_TYPE
        ) {
            return Err(OciImageLayoutError::InvalidImage(
                "expected an image manifest descriptor",
            ));
        }
        Ok(descriptor)
    }
}

pub(super) fn validate_index_schema(index: &ImageIndex) -> Result<(), OciImageLayoutError> {
    if index.schema_version() != SUPPORTED_INDEX_SCHEMA_VERSION {
        return Err(OciImageLayoutError::UnsupportedIndexSchemaVersion {
            found: index.schema_version(),
        });
    }
    Ok(())
}

pub(super) fn validate_manifest(
    descriptor: &Descriptor,
    manifest: &ImageManifest,
) -> Result<(), OciImageLayoutError> {
    use OciImageLayoutError::InvalidImage;

    if manifest.schema_version() != 2
        || manifest.artifact_type().is_some()
        || manifest
            .media_type()
            .as_ref()
            .is_some_and(|ty| ty != descriptor.media_type())
    {
        return Err(InvalidImage("expected a matching schema 2 image manifest"));
    }
    if !matches!(
        manifest.config().media_type().as_ref(),
        IMAGE_CONFIG_MEDIA_TYPE | IMAGE_DOCKER_CONFIG_MEDIA_TYPE
    ) {
        return Err(InvalidImage("unsupported image configuration media type"));
    }
    Ok(())
}

pub(super) fn validate_config(
    descriptor: &Descriptor,
    manifest: &ImageManifest,
    config: &ImageConfiguration,
) -> Result<(), OciImageLayoutError> {
    use OciImageLayoutError::InvalidImage;

    if descriptor.platform().as_ref().is_some_and(|platform| {
        platform.os() != config.os() || platform.architecture() != config.architecture()
    }) {
        return Err(InvalidImage(
            "image configuration does not match the descriptor platform",
        ));
    }
    let rootfs = config.rootfs();
    if rootfs.typ() != "layers" || rootfs.diff_ids().len() != manifest.layers().len() {
        return Err(InvalidImage(
            "expected rootfs type layers and one diff ID per layer",
        ));
    }
    for (layer, id) in manifest.layers().iter().zip(rootfs.diff_ids()) {
        let digest = ContentDigest::parse(id).map_err(OciImageLayoutError::InvalidDiffId)?;
        // Compressed layer digests identify different bytes; verify their diff IDs at unpack.
        let compressed = match layer.media_type() {
            MediaType::ImageLayer | MediaType::ImageLayerNonDistributable => false,
            MediaType::ImageLayerGzip
            | MediaType::ImageLayerZstd
            | MediaType::ImageLayerNonDistributableGzip
            | MediaType::ImageLayerNonDistributableZstd => true,
            MediaType::Other(ty) => match ty.as_str() {
                IMAGE_DOCKER_LAYER_TAR_MEDIA_TYPE => false,
                IMAGE_DOCKER_LAYER_GZIP_MEDIA_TYPE
                | "application/vnd.docker.image.rootfs.foreign.diff.tar.gzip" => true,
                _ => return Err(InvalidImage("unsupported image layer media type")),
            },
            _ => return Err(InvalidImage("unsupported image layer media type")),
        };
        if !compressed && digest.as_str() != layer.digest().as_ref() {
            return Err(InvalidImage(
                "uncompressed layer digest does not match its diff ID",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum OciImageLayoutError {
    #[error("OCI image layout root is not a directory: {path}")]
    LayoutRootUnavailable { path: PathBuf },

    #[error("OCI image layout is missing required file {path}")]
    MissingRequiredFile { path: PathBuf },

    #[error("OCI image layout is missing required directory {path}")]
    MissingRequiredDirectory { path: PathBuf },

    #[error("failed to parse OCI layout marker {path}: {source}")]
    InvalidLayoutMarker {
        path: PathBuf,
        #[source]
        source: oci_spec::OciSpecError,
    },

    #[error("unsupported OCI image layout version {found:?}; expected 1.0.0")]
    UnsupportedLayoutVersion { found: String },

    #[error("failed to parse OCI image index {path}: {source}")]
    InvalidImageIndex {
        path: PathBuf,
        #[source]
        source: oci_spec::OciSpecError,
    },

    #[error("unsupported OCI image index schema version {found}; expected 2")]
    UnsupportedIndexSchemaVersion { found: u32 },

    #[error("OCI image index does not contain any manifests")]
    EmptyImageIndex,

    #[error("image import requires exactly one manifest descriptor")]
    AmbiguousImageIndex,

    #[error("invalid image: {0}")]
    InvalidImage(&'static str),

    #[error("invalid image layer diff ID: {0}")]
    InvalidDiffId(#[source] ContentDigestError),

    #[error("invalid manifest digest {digest:?}: {source}")]
    InvalidManifestDigest {
        digest: String,
        #[source]
        source: ContentDigestError,
    },

    #[error("OCI image layout is missing manifest blob {path}")]
    MissingManifestBlob { path: PathBuf },

    #[error("failed to inspect manifest blob {path}: {source}")]
    InspectManifestBlob {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(
        "manifest blob {path} has size {actual} bytes, but its descriptor declares {expected} bytes"
    )]
    ManifestBlobSizeMismatch {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },
}
