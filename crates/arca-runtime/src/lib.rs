//! Synchronous adapter for youki and other runc-compatible OCI runtime CLIs.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

#[cfg(test)]
#[path = "tests/lib_tests.rs"]
mod lib_tests;

#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    root: PathBuf,
    executable: PathBuf,
}

impl RuntimeConfig {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let executable = env::var_os("ARCA_RUNTIME")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "youki".into());
        Self {
            root: root.into(),
            executable: executable.into(),
        }
    }

    #[must_use]
    pub fn with_executable(mut self, executable: impl Into<PathBuf>) -> Self {
        self.executable = executable.into();
        self
    }

    /// Resolves Arca's per-user runtime directory.
    ///
    /// # Errors
    /// Returns an error if neither XDG nor the login UID supplies a runtime root.
    pub fn for_current_user() -> Result<Self, RuntimeConfigError> {
        if let Some(root) = env::var_os("XDG_RUNTIME_DIR").filter(|root| !root.is_empty()) {
            return Ok(Self::new(PathBuf::from(root).join("arca")));
        }
        let uid = fs::read_to_string("/proc/self/loginuid")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
            .filter(|uid| *uid != u32::MAX)
            .ok_or(RuntimeConfigError::RuntimeDirectoryUnavailable)?;
        Ok(Self::new(format!("/run/user/{uid}/arca")))
    }

    fn command(&self, systemd: bool, action: &str) -> Command {
        let mut command = Command::new(&self.executable);
        command.arg("--root").arg(&self.root);
        if systemd {
            command.arg("--systemd-cgroup");
        }
        command.arg(action);
        command
    }
}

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
        let mut create = self.config.command(request.systemd_cgroup, "create");
        create
            .arg("--bundle")
            .arg(&request.bundle)
            .arg("--pid-file")
            .arg(&pid_file)
            .arg(&request.container_id);
        // A failed create may mean that another monitor already owns this ID.
        execute(&mut create, "create")?;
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
                delete(&self.config, &request, true)?;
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

fn execute(command: &mut Command, action: &'static str) -> Result<(), RuntimeOperationError> {
    let executable = PathBuf::from(command.get_program());
    let status = command
        .status()
        .map_err(|source| RuntimeOperationError::Launch {
            executable: executable.clone(),
            action,
            source,
        })?;
    if !status.success() {
        return Err(RuntimeOperationError::Failed {
            executable,
            action,
            status,
        });
    }
    Ok(())
}

fn delete(
    config: &RuntimeConfig,
    request: &CreateContainerRequest,
    force: bool,
) -> Result<(), RuntimeOperationError> {
    let mut command = config.command(request.systemd_cgroup, "delete");
    if force {
        command.arg("--force");
    }
    execute(command.arg(&request.container_id), "delete")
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
        let mut command = self.config.command(self.request.systemd_cgroup, "start");
        execute(command.arg(self.id()), "start")
    }

    /// # Errors
    /// Returns an error when the selected runtime cannot remove the container.
    pub fn delete(&self, force: bool) -> Result<(), RuntimeOperationError> {
        delete(&self.config, &self.request, force)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeConfigError {
    #[error("cannot determine the per-user runtime directory")]
    RuntimeDirectoryUnavailable,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid or reserved container ID {0:?}")]
pub struct InvalidContainerId(String);

#[derive(Debug, thiserror::Error)]
pub enum RuntimeOperationError {
    #[error(transparent)]
    InvalidContainerId(#[from] InvalidContainerId),
    #[error("OCI bundle does not contain {0}")]
    MissingBundleConfig(PathBuf),
    #[error("failed to prepare runtime storage or read init PID: {0}")]
    Io(#[from] io::Error),
    #[error("OCI runtime did not write a positive init PID")]
    InvalidPid,
    #[error(
        "cannot execute {executable} {action}: {source}; install the runtime or set ARCA_RUNTIME"
    )]
    Launch {
        executable: PathBuf,
        action: &'static str,
        source: io::Error,
    },
    #[error("{executable} {action} failed: {status}")]
    Failed {
        executable: PathBuf,
        action: &'static str,
        status: ExitStatus,
    },
}
