use crate::{ContentDigest, ContentDigestError};
use oci_spec::image::{ImageIndex, OciLayout};
use std::path::{Path, PathBuf};

const SUPPORTED_LAYOUT_VERSION: &str = "1.0.0";
const SUPPORTED_INDEX_SCHEMA_VERSION: u32 = 2;

/// A validated OCI Image Layout, typically produced in temporary ingest storage.
#[derive(Debug, Clone)]
pub struct OciImageLayout {
    path: PathBuf,
    manifest_digests: Vec<ContentDigest>,
}

impl OciImageLayout {
    /// Opens and validates an OCI Image Layout.
    ///
    /// Validation covers the layout marker, image index, top-level manifest
    /// descriptors, and the presence and declared size of each referenced blob.
    /// Content hashes are verified when blobs are imported into the content store.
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
        if index.schema_version() != SUPPORTED_INDEX_SCHEMA_VERSION {
            return Err(OciImageLayoutError::UnsupportedIndexSchemaVersion {
                found: index.schema_version(),
            });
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
            if !blob_path.is_file() {
                return Err(OciImageLayoutError::MissingManifestBlob { path: blob_path });
            }

            let actual_size = std::fs::metadata(&blob_path)
                .map_err(|source| OciImageLayoutError::InspectManifestBlob {
                    path: blob_path.clone(),
                    source,
                })?
                .len();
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

    pub(crate) fn index(&self) -> Result<ImageIndex, OciImageLayoutError> {
        let path = self.index_path();
        ImageIndex::from_file(&path)
            .map_err(|source| OciImageLayoutError::InvalidImageIndex { path, source })
    }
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
