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

    /// Creates a container in the OCI `created` state.
    ///
    /// # Errors
    ///
    /// Returns an error when the request is invalid, runtime storage cannot be
    /// prepared, or `libcontainer` cannot create the container.
    pub fn create_container(
        &self,
        request: CreateContainerRequest,
    ) -> Result<ManagedContainer, RuntimeOperationError> {
        Self::validate_container_id(&request.container_id)?;

        let config_path = request.bundle.join("config.json");
        if !config_path.is_file() {
            return Err(RuntimeOperationError::MissingBundleConfig(config_path));
        }

        std::fs::create_dir_all(self.root()).map_err(|source| {
            RuntimeOperationError::CreateRuntimeRoot {
                path: self.root().to_path_buf(),
                source,
            }
        })?;

        let builder = libcontainer::container::builder::ContainerBuilder::new(
            request.container_id,
            libcontainer::syscall::syscall::SyscallType::default(),
        )
        .with_root_path(self.root())
        .map_err(|error| RuntimeOperationError::libcontainer("configure runtime root", error))?
        .validate_id()
        .map_err(|error| RuntimeOperationError::libcontainer("validate container ID", error))?;

        let (container, _foreground_pty) = builder
            .as_init(request.bundle)
            .with_systemd(request.systemd_cgroup)
            .with_detach(request.detach)
            .build()
            .map_err(|error| RuntimeOperationError::libcontainer("create container", error))?;

        Ok(ManagedContainer { inner: container })
    }
}

#[derive(Debug)]
pub struct CreateContainerRequest {
    container_id: String,
    bundle: PathBuf,
    systemd_cgroup: bool,
    detach: bool,
}

impl CreateContainerRequest {
    #[must_use]
    pub fn new(container_id: impl Into<String>, bundle: impl Into<PathBuf>) -> Self {
        Self {
            container_id: container_id.into(),
            bundle: bundle.into(),
            systemd_cgroup: false,
            detach: true,
        }
    }

    #[must_use]
    pub const fn with_systemd_cgroup(mut self, enabled: bool) -> Self {
        self.systemd_cgroup = enabled;
        self
    }

    #[must_use]
    pub const fn with_detach(mut self, detach: bool) -> Self {
        self.detach = detach;
        self
    }
}

#[derive(Debug)]
pub struct ManagedContainer {
    inner: libcontainer::container::Container,
}

impl ManagedContainer {
    #[must_use]
    pub fn id(&self) -> &str {
        self.inner.id()
    }

    #[must_use]
    pub fn pid(&self) -> Option<i32> {
        self.inner.pid().map(nix::unistd::Pid::as_raw)
    }

    /// Starts the container's configured workload.
    ///
    /// # Errors
    ///
    /// Returns an error when `libcontainer` cannot start the container.
    pub fn start(&mut self) -> Result<(), RuntimeOperationError> {
        self.inner
            .start()
            .map_err(|error| RuntimeOperationError::libcontainer("start container", error))
    }

    /// Deletes runtime state and optionally forces cleanup of a live container.
    ///
    /// # Errors
    ///
    /// Returns an error when `libcontainer` cannot delete the container.
    pub fn delete(&mut self, force: bool) -> Result<(), RuntimeOperationError> {
        self.inner
            .delete(force)
            .map_err(|error| RuntimeOperationError::libcontainer("delete container", error))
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

#[derive(Debug, thiserror::Error)]
pub enum RuntimeOperationError {
    #[error(transparent)]
    InvalidContainerId(#[from] InvalidContainerId),

    #[error("OCI bundle does not contain {0}")]
    MissingBundleConfig(PathBuf),

    #[error("failed to create runtime root {path}: {source}")]
    CreateRuntimeRoot {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("libcontainer failed to {operation}: {reason}")]
    Libcontainer {
        operation: &'static str,
        reason: String,
    },
}

impl RuntimeOperationError {
    fn libcontainer(operation: &'static str, error: impl std::fmt::Display) -> Self {
        Self::Libcontainer {
            operation,
            reason: error.to_string(),
        }
    }
}
