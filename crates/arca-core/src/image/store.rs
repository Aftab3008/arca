use super::oci_layout::{
    SUPPORTED_INDEX_SCHEMA_VERSION, validate_config, validate_index_schema, validate_manifest,
};
use crate::{
    ContentDigest, ContentDigestError, ImageReference, OciImageLayout, OciImageLayoutError,
};
use nix::fcntl::{Flock, FlockArg, OFlag};
use oci_spec::image::{
    Descriptor, ImageConfiguration, ImageIndex, ImageIndexBuilder, ImageManifest,
};
use sha2::{Digest as _, Sha256};
use std::{
    collections::{HashMap, hash_map::Entry},
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt as _,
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

    /// Imports one image, copying its reachable blobs into store-owned files.
    ///
    /// # Errors
    ///
    /// Returns an error if the layout is ambiguous, the image or its blobs fail
    /// validation, or content or reference metadata cannot be published.
    pub fn import_layout(
        &self,
        image: &ImageReference,
        layout: &OciImageLayout,
    ) -> Result<StoredImage, ContentStoreError> {
        self.import(image, layout, ImportMode::Copy)
    }

    /// Resolves an image reference from the local content store.
    ///
    /// Returns `None` when the index or requested reference does not exist.
    ///
    /// # Errors
    ///
    /// Returns an error if the index is unreadable or unsupported, the reference
    /// is ambiguous, or the manifest blob fails integrity verification.
    pub fn resolve(
        &self,
        image: &ImageReference,
    ) -> Result<Option<StoredImage>, ContentStoreError> {
        let Some(index) = self.read_index()? else {
            return Ok(None);
        };

        let mut matches = index
            .manifests()
            .iter()
            .filter(|descriptor| matches_reference(descriptor, image));

        let Some(descriptor) = matches.next() else {
            return Ok(None);
        };

        if matches.next().is_some() {
            return Err(ContentStoreError::DuplicateEntries {
                reference: image.as_str().to_owned(),
            });
        }

        let manifest_digest = ContentDigest::parse(descriptor.digest())?;

        let blob_path = self
            .root
            .join("blobs")
            .join(manifest_digest.algorithm())
            .join(manifest_digest.encoded());

        verify_blob(
            &blob_path,
            &manifest_digest,
            descriptor.size(),
            &mut io::sink(),
        )?;

        Ok(Some(StoredImage {
            reference: image.clone(),
            manifest_digest,
        }))
    }

    fn read_index(&self) -> Result<Option<ImageIndex>, ContentStoreError> {
        let index_path = self.root.join("index.json");

        match ImageIndex::from_file(&index_path) {
            Ok(index) => {
                validate_index_schema(&index)?;
                Ok(Some(index))
            }
            Err(oci_spec::OciSpecError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                Ok(None)
            }

            Err(source) => Err(ContentStoreError::ReadIndex {
                path: index_path,
                source,
            }),
        }
    }

    /// Only for exclusively engine-owned ingest files that will be unlinked, never modified.
    pub(crate) fn import_ingest(
        &self,
        image: &ImageReference,
        layout: &OciImageLayout,
    ) -> Result<StoredImage, ContentStoreError> {
        self.import(image, layout, ImportMode::LinkIngest)
    }

    fn import(
        &self,
        image: &ImageReference,
        layout: &OciImageLayout,
        mode: ImportMode,
    ) -> Result<StoredImage, ContentStoreError> {
        let descriptor = layout.single_manifest()?;
        let manifest_digest = ContentDigest::parse(descriptor.digest())?;
        let mut blobs = BlobImport {
            source: layout.blobs_dir().join("sha256"),
            destination: self.root.join("blobs/sha256"),
            mode,
            staged: HashMap::new(),
        };
        fs::create_dir_all(&blobs.destination).map_err(|source| {
            ContentStoreError::CreateDirectory {
                path: blobs.destination.clone(),
                source,
            }
        })?;
        let manifest = ImageManifest::from_file(blobs.stage(descriptor)?)
            .map_err(ContentStoreError::InvalidManifest)?;
        validate_manifest(descriptor, &manifest)?;
        let config = ImageConfiguration::from_file(blobs.stage(manifest.config())?)
            .map_err(ContentStoreError::InvalidConfig)?;
        validate_config(descriptor, &manifest, &config)?;
        for layer in manifest.layers() {
            blobs.stage(layer)?;
        }
        blobs.promote()?;
        self.update_reference_index(image, descriptor.clone())?;
        Ok(StoredImage {
            reference: image.clone(),
            manifest_digest,
        })
    }

    fn update_reference_index(
        &self,
        image: &ImageReference,
        mut descriptor: Descriptor,
    ) -> Result<(), ContentStoreError> {
        // index.json is replaced on every update. Lock a separate, stable inode.
        let lock_path = self.root.join("index.lock");
        let _lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .and_then(|file| {
                Flock::lock(file, FlockArg::LockExclusive).map_err(|(_, errno)| errno.into())
            })
            .map_err(|source| ContentStoreError::LockIndex {
                path: lock_path,
                source,
            })?;
        self.ensure_layout_marker()?;

        let index_path = self.root.join("index.json");
        let mut manifests = self
            .read_index()?
            .map(|index| index.manifests().clone())
            .unwrap_or_default();
        manifests.retain(|descriptor| !matches_reference(descriptor, image));

        let mut annotations = descriptor.annotations().clone().unwrap_or_default();
        annotations.insert(REFERENCE_ANNOTATION.to_owned(), image.as_str().to_owned());
        descriptor.set_annotations(Some(annotations));
        manifests.push(descriptor);

        let index = ImageIndexBuilder::default()
            .schema_version(SUPPORTED_INDEX_SCHEMA_VERSION)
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

fn matches_reference(descriptor: &Descriptor, image: &ImageReference) -> bool {
    descriptor
        .annotations()
        .as_ref()
        .and_then(|annotations| annotations.get(REFERENCE_ANNOTATION))
        .is_some_and(|reference| reference == image.as_str())
}

enum ImportMode {
    Copy,
    LinkIngest,
}

struct BlobImport {
    source: PathBuf,
    destination: PathBuf,
    mode: ImportMode,
    staged: HashMap<ContentDigest, StagedBlob>,
}

struct StagedBlob {
    size: u64,
    source: PathBuf,
    // Close each temporary file after staging, even for images with many layers.
    copy: Option<tempfile::TempPath>,
}

impl BlobImport {
    fn stage(&mut self, descriptor: &Descriptor) -> Result<&Path, ContentStoreError> {
        let digest = ContentDigest::parse(descriptor.digest())?;
        let size = descriptor.size();
        let blob = match self.staged.entry(digest) {
            Entry::Occupied(entry) => {
                let blob = entry.into_mut();
                if size != blob.size {
                    return Err(ContentStoreError::SizeMismatch {
                        path: blob.source.clone(),
                        expected: size,
                        actual: blob.size,
                    });
                }
                blob
            }
            Entry::Vacant(entry) => {
                let source = self.source.join(entry.key().encoded());
                let copy = match self.mode {
                    ImportMode::Copy => {
                        let mut file = tempfile::NamedTempFile::new_in(&self.destination).map_err(
                            |source| ContentStoreError::CreateTemporaryFile {
                                path: self.destination.clone(),
                                source,
                            },
                        )?;
                        verify_blob(&source, entry.key(), size, &mut file)?;
                        Some(file.into_temp_path())
                    }
                    ImportMode::LinkIngest => {
                        verify_blob(&source, entry.key(), size, &mut io::sink())?;
                        None
                    }
                };
                entry.insert(StagedBlob { size, source, copy })
            }
        };
        Ok(blob.copy.as_deref().unwrap_or(&blob.source))
    }

    fn promote(self) -> Result<(), ContentStoreError> {
        for (digest, blob) in self.staged {
            let destination_path = self.destination.join(digest.encoded());
            let result = match blob.copy {
                Some(copy) => copy
                    .persist_noclobber(&destination_path)
                    .map_err(|error| error.error),
                None => fs::hard_link(&blob.source, &destination_path),
            };
            match result {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    verify_blob(&destination_path, &digest, blob.size, &mut io::sink())?;
                }
                Err(source) => {
                    return Err(ContentStoreError::PromoteBlob {
                        source_path: blob.source,
                        destination_path,
                        source,
                    });
                }
            }
            sync_path(&destination_path)?;
        }
        // Publish the index only after file contents and their directory entries.
        sync_path(&self.destination)?;
        if let Some(parent) = self.destination.parent() {
            sync_path(parent)?;
        }
        Ok(())
    }
}

fn sync_path(path: &Path) -> Result<(), ContentStoreError> {
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(|source| ContentStoreError::Sync {
            path: path.to_owned(),
            source,
        })
}

fn verify_blob(
    path: &Path,
    expected: &ContentDigest,
    size: u64,
    output: &mut dyn Write,
) -> Result<(), ContentStoreError> {
    let read_error = |source| ContentStoreError::ReadBlob {
        path: path.to_path_buf(),
        source,
    };
    let file = File::options()
        .read(true)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK).bits())
        .open(path)
        .map_err(read_error)?;
    let metadata = file.metadata().map_err(read_error)?;
    if !metadata.is_file() {
        return Err(ContentStoreError::NotRegularFile {
            path: path.to_path_buf(),
        });
    }
    let size_error = |actual| ContentStoreError::SizeMismatch {
        path: path.to_path_buf(),
        expected: size,
        actual,
    };
    if metadata.len() != size {
        return Err(size_error(metadata.len()));
    }
    let mut reader = file.take(size.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut received = 0;
    loop {
        let count = reader.read(&mut buffer).map_err(read_error)?;
        if count == 0 {
            break;
        }
        received += count as u64;
        hasher.update(&buffer[..count]);
        output
            .write_all(&buffer[..count])
            .map_err(|source| ContentStoreError::CopyBlob {
                path: path.to_path_buf(),
                source,
            })?;
    }
    if received != size {
        return Err(size_error(received));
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
    sync_path(parent)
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

    #[error(transparent)]
    InvalidLayout(#[from] OciImageLayoutError),

    #[error("multiple manifest entries found for image reference: {reference}")]
    DuplicateEntries { reference: String },

    #[error("failed to parse image manifest: {0}")]
    InvalidManifest(#[source] oci_spec::OciSpecError),

    #[error("failed to parse image configuration: {0}")]
    InvalidConfig(#[source] oci_spec::OciSpecError),

    #[error("invalid blob digest: {0}")]
    InvalidDigest(#[from] ContentDigestError),

    #[error("blob is not a regular file: {path}")]
    NotRegularFile { path: PathBuf },

    #[error("blob {path} has size {actual} bytes, expected {expected}")]
    SizeMismatch {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },

    #[error("failed to stage a private copy of blob {path}: {source}")]
    CopyBlob {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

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

    #[error("failed to sync content-store path {path}: {source}")]
    Sync { path: PathBuf, source: io::Error },

    #[error("failed to lock content-store index at {path}: {source}")]
    LockIndex {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("failed to read content-store index {path}: {source}")]
    ReadIndex {
        path: PathBuf,
        #[source]
        source: oci_spec::OciSpecError,
    },

    #[error("failed to build OCI image index: {0}")]
    BuildIndex(#[source] oci_spec::OciSpecError),

    #[error("path has no parent directory: {path}")]
    MissingParent { path: PathBuf },

    #[error("failed to create temporary file in {path}: {source}")]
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
