//! Engine orchestration and Arca-owned domain types.
//!
//! Higher-level clients depend on this crate rather than on youki directly.

use std::path::Path;
use arca_runtime::{Runtime, RuntimeConfig};

#[derive(Debug)]
pub struct Engine {
    runtime: Runtime,
}

impl Engine {
    /// Creates an engine using the per-user runtime directory.
    ///
    /// # Errors
    ///
    /// Returns an error when a suitable runtime directory cannot be determined.
    pub fn new() -> Result<Self, EngineError> {
        let config = RuntimeConfig::for_current_user()?;
        Ok(Self {
            runtime: Runtime::new(config),
        })
    }

    #[must_use]
    pub fn runtime_root(&self) -> &Path {
        self.runtime.root()
    }

    #[must_use]
    pub const fn libcontainer_version(&self) -> &'static str {
        arca_runtime::LIBCONTAINER_VERSION
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("runtime configuration failed: {0}")]
    RuntimeConfiguration(#[from] arca_runtime::RuntimeConfigError),
}
