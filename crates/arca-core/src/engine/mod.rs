mod acquire;
mod pull;

use crate::{ContentStore, ContentStoreError, EnginePaths, EnginePathsError, RegistryError};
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
        let runtime = Runtime::new(config);

        Ok(Self {
            runtime,
            paths,
            content_store,
        })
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
    pub fn runtime_executable(&self) -> &Path {
        self.runtime.executable()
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

    #[error("local image resolution task failed: {0}")]
    ImageResolutionTask(#[source] tokio::task::JoinError),

    #[error("image import task failed: {0}")]
    ImageImportTask(#[from] tokio::task::JoinError),

    #[error(transparent)]
    ContentStore(#[from] ContentStoreError),

    #[error("image '{reference}' not found locally and pulling is disabled")]
    ImageNotFound { reference: String },
}
