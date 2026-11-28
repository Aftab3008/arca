//! The private integration boundary between Arca and youki's `libcontainer`.
//!
//! Public types in this crate are Arca-owned so upstream runtime API changes do
//! not propagate throughout the workspace.

use std::path::{Path, PathBuf};

pub const LIBCONTAINER_VERSION: &str = "0.8.0";

#[derive(Debug)]
pub struct Runtime {
    config: RuntimeConfig,
}

impl Runtime {
    #[must_use]
    pub const fn new(config: RuntimeConfig) -> Self {
        Self { config }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.config.root
    }

    /// Validates a container ID using the same rules as `libcontainer`.
    ///
    /// Valid IDs are non-empty and contain only ASCII letters, digits, `_`,
    /// `+`, `-`, or `.`. The special path components `.` and `..` are rejected.
    /// This is syntactic validation only; it does not reserve the ID or check
    /// whether a container with that ID already exists.
    ///
    /// # Errors
    ///
    /// Returns an error when the ID cannot safely identify runtime state.
    pub fn validate_container_id(container_id: &str) -> Result<(), InvalidContainerId> {
        libcontainer::container::validate_id(container_id).map_err(|error| InvalidContainerId {
            container_id: container_id.to_owned(),
            reason: error.to_string(),
        })
    }
}

#[derive(Debug)]
pub struct RuntimeConfig {
    root: PathBuf,
}

impl RuntimeConfig {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Resolves Arca's runtime root according to the XDG base-directory rules.
    ///
    /// # Errors
    ///
    /// Returns an error if neither `XDG_RUNTIME_DIR` nor the login user ID can
    /// be used to construct the path.
    pub fn for_current_user() -> Result<Self, RuntimeConfigError> {
        if let Some(root) = std::env::var_os("XDG_RUNTIME_DIR") {
            return Ok(Self::new(PathBuf::from(root).join("arca")));
        }

        let uid = std::fs::read_to_string("/proc/self/loginuid")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
            .filter(|uid| *uid != u32::MAX)
            .ok_or(RuntimeConfigError::RuntimeDirectoryUnavailable)?;

        Ok(Self::new(format!("/run/user/{uid}/arca")))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeConfigError {
    #[error("cannot determine the per-user runtime directory")]
    RuntimeDirectoryUnavailable,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid container ID {container_id:?}: {reason}")]
pub struct InvalidContainerId {
    container_id: String,
    reason: String,
}
