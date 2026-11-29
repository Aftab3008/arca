use crate::{
    ContentDigest, ContentDigestError, ImageReference, OciImageLayout, OciImageLayoutError,
};
use oci_spec::image::{ImageIndex, ImageIndexBuilder};
use sha2::{Digest as _, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const REFERENCE_ANNOTATION: &str = "org.opencontainers.image.ref.name";

#[derive(Debug, Clone)]
pub struct ContentStore {
    root: PathBuf,
}

impl ContentStore {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Imports a validated OCI layout into Arca's shared content store.
    ///
    /// # Errors
    ///
    /// Returns an error when a blob cannot be read, does not match its SHA-256
    /// filename, cannot be promoted, or reference metadata cannot be updated.
    pub fn import_layout(
        &self,
        image: &ImageReference,
        layout: &OciImageLayout,
    ) -> Result<StoredImage, ContentStoreError> {
        self.import_sha256_blobs(layout)?;
        let manifest_digest = layout
            .manifest_digests()
            .first()
            .cloned()
            .ok_or(ContentStoreError::MissingManifest)?;
        self.update_reference_index(image, layout)?;

        Ok(StoredImage {
            reference: image.clone(),
            manifest_digest,
        })
    }

    fn import_sha256_blobs(&self, layout: &OciImageLayout) -> Result<(), ContentStoreError> {
        let source_directory = layout.blobs_dir().join("sha256");
        let destination_directory = self.root.join("blobs/sha256");
        fs::create_dir_all(&destination_directory).map_err(|source| {
            ContentStoreError::CreateDirectory {
                path: destination_directory.clone(),
                source,
            }
        })?;

        let entries =
            fs::read_dir(&source_directory).map_err(|source| ContentStoreError::ReadDirectory {
                path: source_directory,
                source,
            })?;
        for entry in entries {
            let entry = entry.map_err(ContentStoreError::ReadDirectoryEntry)?;
            let source_path = entry.path();
            if !source_path.is_file() {
                continue;
            }

            let encoded = entry.file_name().into_string().map_err(|value| {
                ContentStoreError::InvalidBlobName {
                    value: value.to_string_lossy().into_owned(),
                }
            })?;
            let expected = ContentDigest::parse(format!("sha256:{encoded}"))
                .map_err(ContentStoreError::InvalidDigest)?;
            verify_blob(&source_path, &expected)?;

            let destination_path = destination_directory.join(expected.encoded());
            if destination_path.exists() {
                verify_blob(&destination_path, &expected)?;
                continue;
            }

            match fs::hard_link(&source_path, &destination_path) {
                Ok(()) => {}
                Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {
                    verify_blob(&destination_path, &expected)?;
                }
                Err(source) => {
                    return Err(ContentStoreError::PromoteBlob {
                        source_path,
                        destination_path,
                        source,
                    });
                }
            }
        }

        Ok(())
    }

    fn update_reference_index(
        &self,
        image: &ImageReference,
        layout: &OciImageLayout,
    ) -> Result<(), ContentStoreError> {
        fs::create_dir_all(&self.root).map_err(|source| ContentStoreError::CreateDirectory {
            path: self.root.clone(),
            source,
        })?;
        self.ensure_layout_marker()?;

        let index_path = self.root.join("index.json");
        let mut manifests = if index_path.exists() {
            ImageIndex::from_file(&index_path)
                .map_err(|source| ContentStoreError::ReadIndex {
                    path: index_path.clone(),
                    source,
                })?
                .manifests()
                .clone()
        } else {
            Vec::new()
        };
        manifests.retain(|descriptor| {
            descriptor
                .annotations()
                .as_ref()
                .and_then(|annotations| annotations.get(REFERENCE_ANNOTATION))
                .is_none_or(|reference| reference != image.as_str())
        });

        let layout_index = layout.index().map_err(ContentStoreError::ReadLayoutIndex)?;
        for mut descriptor in layout_index.manifests().clone() {
            let mut annotations = descriptor.annotations().clone().unwrap_or_default();
            annotations.insert(REFERENCE_ANNOTATION.to_owned(), image.as_str().to_owned());
            descriptor.set_annotations(Some(annotations));
            manifests.push(descriptor);
        }

        let index = ImageIndexBuilder::default()
            .schema_version(2_u32)
            .manifests(manifests)
            .build()
            .map_err(ContentStoreError::BuildIndex)?;
        let contents = index
            .to_string_pretty()
            .map_err(ContentStoreError::BuildIndex)?;
        atomic_write(&index_path, contents.as_bytes())
    }

    fn ensure_layout_marker(&self) -> Result<(), ContentStoreError> {
        let path = self.root.join("oci-layout");
        if path.exists() {
            return Ok(());
        }

        atomic_write(&path, br#"{"imageLayoutVersion":"1.0.0"}"#)
    }
}

fn verify_blob(path: &Path, expected: &ContentDigest) -> Result<(), ContentStoreError> {
    let file = File::open(path).map_err(|source| ContentStoreError::ReadBlob {
        path: path.to_path_buf(),
        source,
    })?;
    let mut reader = std::io::BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|source| ContentStoreError::ReadBlob {
                path: path.to_path_buf(),
                source,
            })?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }

    let actual = hex::encode(hasher.finalize());
    if actual != expected.encoded() {
        return Err(ContentStoreError::DigestMismatch {
            path: path.to_path_buf(),
            expected: expected.clone(),
            actual,
        });
    }

    Ok(())
}

fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), ContentStoreError> {
    let parent = path
        .parent()
        .ok_or_else(|| ContentStoreError::MissingParent {
            path: path.to_path_buf(),
        })?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|source| {
        ContentStoreError::CreateTemporaryFile {
            path: parent.to_path_buf(),
            source,
        }
    })?;
    temporary
        .write_all(contents)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|source| ContentStoreError::WriteMetadata {
            path: path.to_path_buf(),
            source,
        })?;
    temporary
        .persist(path)
        .map_err(|error| ContentStoreError::WriteMetadata {
            path: path.to_path_buf(),
            source: error.error,
        })?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct StoredImage {
    reference: ImageReference,
    manifest_digest: ContentDigest,
}

impl StoredImage {
    #[must_use]
    pub const fn reference(&self) -> &ImageReference {
        &self.reference
    }

    #[must_use]
    pub const fn manifest_digest(&self) -> &ContentDigest {
        &self.manifest_digest
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ContentStoreError {
    #[error("failed to create content-store directory {path}: {source}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to read blob directory {path}: {source}")]
    ReadDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to read an entry from the blob directory: {0}")]
    ReadDirectoryEntry(#[source] std::io::Error),

    #[error("blob filename is not valid UTF-8: {value:?}")]
    InvalidBlobName { value: String },

    #[error("invalid blob digest: {0}")]
    InvalidDigest(#[source] ContentDigestError),

    #[error("failed to read blob {path}: {source}")]
    ReadBlob {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("blob {path} has SHA-256 {actual}, expected {expected}")]
    DigestMismatch {
        path: PathBuf,
        expected: ContentDigest,
        actual: String,
    },

    #[error("failed to promote blob {source_path} to {destination_path}: {source}")]
    PromoteBlob {
        source_path: PathBuf,
        destination_path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("validated OCI layout did not contain a manifest")]
    MissingManifest,

    #[error("failed to read content-store index {path}: {source}")]
    ReadIndex {
        path: PathBuf,
        #[source]
        source: oci_spec::OciSpecError,
    },

    #[error("failed to read ingested OCI layout index: {0}")]
    ReadLayoutIndex(#[source] OciImageLayoutError),

    #[error("failed to build OCI image index: {0}")]
    BuildIndex(#[source] oci_spec::OciSpecError),

    #[error("path has no parent directory: {path}")]
    MissingParent { path: PathBuf },

    #[error("failed to create temporary metadata file in {path}: {source}")]
    CreateTemporaryFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to atomically write metadata {path}: {source}")]
    WriteMetadata {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
