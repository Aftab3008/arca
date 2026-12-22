//! Synchronous adapter for youki and other runc-compatible OCI runtime CLIs.

mod command;
mod config;
mod error;

pub use config::RuntimeConfig;
pub use error::{InvalidContainerId, RuntimeConfigError, RuntimeOperationError};

use command::OciCommand;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
#[path = "tests/lib_tests.rs"]
mod lib_tests;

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

    #[must_use]
    pub fn executable(&self) -> &Path {
        &self.config.executable
    }

    /// # Errors
    /// Reject path components, command options and Arca's monitor state directory.
    pub fn validate_container_id(id: &str) -> Result<(), InvalidContainerId> {
        if matches!(id, "" | "." | ".." | "monitors")
            || id.starts_with('-')
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_+-.".contains(&b))
        {
            return Err(InvalidContainerId(id.to_owned()));
        }
        Ok(())
    }

    /// Creates a container, leaving its init process waiting for `start`.
    /// A caller that will reap init must become a child subreaper before this call.
    ///
    /// # Errors
    /// Returns an error for invalid input, failed runtime commands or an invalid PID file.
    pub fn create_container(
        &self,
        request: CreateContainerRequest,
    ) -> Result<ManagedContainer, RuntimeOperationError> {
        Self::validate_container_id(&request.container_id)?;
        let config_path = request.bundle.join("config.json");
        if !config_path.is_file() {
            return Err(RuntimeOperationError::MissingBundleConfig(config_path));
        }
        fs::create_dir_all(self.root())?;
        let scratch = tempfile::Builder::new()
            .prefix(".create-")
            .tempdir_in(self.root())?;
        let pid_file = scratch.path().join("init.pid");
        // A failed create may mean that another monitor already owns this ID.
        OciCommand::Create {
            pid_file: &pid_file,
        }
        .execute(&self.config, &request)?;
        let pid = fs::read_to_string(&pid_file)
            .map_err(RuntimeOperationError::Io)
            .and_then(|text| {
                text.trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|pid| *pid > 0)
                    .ok_or(RuntimeOperationError::InvalidPid)
            });
        let init_pid = match pid {
            Ok(pid) => pid,
            Err(error) => {
                OciCommand::Delete { force: true }.execute(&self.config, &request)?;
                return Err(error);
            }
        };
        Ok(ManagedContainer {
            config: self.config.clone(),
            request,
            init_pid,
        })
    }
}

#[derive(Debug)]
pub struct CreateContainerRequest {
    container_id: String,
    bundle: PathBuf,
    systemd_cgroup: bool,
}

impl CreateContainerRequest {
    #[must_use]
    pub fn new(container_id: impl Into<String>, bundle: impl Into<PathBuf>) -> Self {
        Self {
            container_id: container_id.into(),
            bundle: bundle.into(),
            systemd_cgroup: false,
        }
    }

    #[must_use]
    pub const fn with_systemd_cgroup(mut self, enabled: bool) -> Self {
        self.systemd_cgroup = enabled;
        self
    }
}

#[derive(Debug)]
pub struct ManagedContainer {
    config: RuntimeConfig,
    request: CreateContainerRequest,
    init_pid: i32,
}

impl ManagedContainer {
    #[must_use]
    pub fn id(&self) -> &str {
        &self.request.container_id
    }

    #[must_use]
    pub const fn pid(&self) -> i32 {
        self.init_pid
    }

    /// # Errors
    /// Returns an error when the selected runtime cannot start the container.
    pub fn start(&self) -> Result<(), RuntimeOperationError> {
        OciCommand::Start.execute(&self.config, &self.request)
    }

    /// # Errors
    /// Returns an error when the selected runtime cannot remove the container.
    pub fn delete(&self, force: bool) -> Result<(), RuntimeOperationError> {
        OciCommand::Delete { force }.execute(&self.config, &self.request)
    }
}
