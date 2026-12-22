use std::{io, path::PathBuf, process::ExitStatus};

#[derive(Debug, thiserror::Error)]
pub enum RuntimeConfigError {
    #[error("cannot determine the per-user runtime directory")]
    RuntimeDirectoryUnavailable,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid or reserved container ID {0:?}")]
pub struct InvalidContainerId(pub(super) String);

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
