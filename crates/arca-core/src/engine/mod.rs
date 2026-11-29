use crate::{
    ContentStore, ContentStoreError, EnginePaths, EnginePathsError, ImageReference, SkopeoClient,
    SkopeoError, StoredImage,
};
use arca_runtime::{Runtime, RuntimeConfig};
use std::path::{Path, PathBuf};

/// Coordinates Arca's storage, image, and container-runtime services.
#[derive(Debug)]
pub struct Engine {
    runtime: Runtime,
    paths: EnginePaths,
    content_store: ContentStore,
    skopeo: SkopeoClient,
}

impl Engine {
    /// Creates an engine with initialized per-user runtime and storage paths.
    ///
    /// # Errors
    ///
    /// Returns an error when the current user's paths cannot be resolved or a
    /// required directory cannot be created.
    pub fn new() -> Result<Self, EngineError> {
        let paths = EnginePaths::initialize_for_current_user()?;
        let config = RuntimeConfig::new(paths.runtime_root());
        let content_store = ContentStore::new(paths.images_dir());

        Ok(Self {
            runtime: Runtime::new(config),
            paths,
            content_store,
            skopeo: SkopeoClient::default(),
        })
    }

    /// Pulls a registry image and imports it into Arca's shared content store.
    ///
    /// # Errors
    ///
    /// Returns an error when temporary ingest storage cannot be created,
    /// Skopeo fails, OCI validation fails, or content import fails.
    pub fn pull_image(&self, image: &ImageReference) -> Result<StoredImage, EngineError> {
        let ingest = tempfile::Builder::new()
            .prefix("pull-")
            .tempdir_in(self.paths.image_ingest_dir())
            .map_err(|source| EngineError::CreateImageIngest {
                path: self.paths.image_ingest_dir(),
                source,
            })?;
        let layout = self.skopeo.copy_to_oci(image, ingest.path())?;
        self.content_store
            .import_layout(image, &layout)
            .map_err(EngineError::from)
    }

    #[must_use]
    pub fn runtime_root(&self) -> &Path {
        self.runtime.root()
    }

    #[must_use]
    pub const fn paths(&self) -> &EnginePaths {
        &self.paths
    }

    #[must_use]
    pub const fn libcontainer_version(&self) -> &'static str {
        arca_runtime::LIBCONTAINER_VERSION
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("engine path configuration failed: {0}")]
    Paths(#[from] EnginePathsError),

    #[error("failed to create image ingest directory below {path}: {source}")]
    CreateImageIngest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Skopeo(#[from] SkopeoError),

    #[error(transparent)]
    ContentStore(#[from] ContentStoreError),
}
