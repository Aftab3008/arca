use crate::{
    ContentStore, ContentStoreError, EnginePaths, EnginePathsError, ImageReference, PullOptions,
    PullProgress, RegistryError, StoredImage, image::pull_to_oci,
};
use arca_runtime::{Runtime, RuntimeConfig};
use std::path::{Path, PathBuf};

/// Coordinates Arca's storage, image, and container-runtime services.
#[derive(Debug)]
pub struct Engine {
    runtime: Runtime,
    paths: EnginePaths,
    content_store: ContentStore,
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
        })
    }

    /// Pulls a registry image and imports it into Arca's shared content store.
    ///
    /// # Errors
    ///
    /// Returns an error when registry transfer, layout validation, or local import fails.
    pub async fn pull_image(&self, image: &ImageReference) -> Result<StoredImage, EngineError> {
        self.pull_image_with_options(image, &PullOptions::default())
            .await
    }

    /// Pulls a registry image with explicit credential or transport options.
    ///
    /// # Errors
    ///
    /// Returns an error when registry transfer, layout validation, or local import fails.
    pub async fn pull_image_with_options(
        &self,
        image: &ImageReference,
        options: &PullOptions,
    ) -> Result<StoredImage, EngineError> {
        self.pull_image_with_progress(image, options, &|_| {}).await
    }

    /// Pulls an image and reports transfer progress as it happens.
    ///
    /// Blob events can interleave because downloads run concurrently. The callback
    /// runs inline with transfer and should return promptly.
    ///
    /// # Errors
    ///
    /// Returns an error when registry transfer, layout validation, or local import fails.
    pub async fn pull_image_with_progress(
        &self,
        image: &ImageReference,
        options: &PullOptions,
        progress: &(impl Fn(PullProgress<'_>) + Sync),
    ) -> Result<StoredImage, EngineError> {
        let ingest = tempfile::Builder::new()
            .prefix("pull-")
            .tempdir_in(self.paths.image_ingest_dir())
            .map_err(|source| EngineError::CreateImageIngest {
                path: self.paths.image_ingest_dir(),
                source,
            })?;
        let layout = pull_to_oci(image, ingest.path(), options, progress).await?;
        progress(PullProgress::Importing);
        let content_store = self.content_store.clone();
        let image = image.clone();
        tokio::task::spawn_blocking(move || {
            let stored = content_store.import_layout(&image, &layout);
            drop(ingest);
            stored
        })
        .await?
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
    Registry(#[from] RegistryError),

    #[error("image import task failed: {0}")]
    ImageImportTask(#[from] tokio::task::JoinError),

    #[error(transparent)]
    ContentStore(#[from] ContentStoreError),
}
