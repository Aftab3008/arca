use crate::process::{ProcessExit, wait_for_exit};
use arca_monitor::{ExitRecord, ExitRecordError, write_exit_record};
use arca_runtime::{CreateContainerRequest, ManagedContainer, Runtime};
use std::path::Path;
use std::time::{SystemTime, SystemTimeError, UNIX_EPOCH};

pub(super) fn supervise(
    runtime: &Runtime,
    request: CreateContainerRequest,
) -> Result<ProcessExit, MonitorError> {
    // Adopt init before the short-lived `create` process exits so we can reap the workload.
    nix::sys::prctl::set_child_subreaper(true).map_err(MonitorError::Subreaper)?;
    let container = runtime.create_container(request)?;
    let result = start_and_record(&container, runtime.root());
    // Always attempt cleanup after a successful create, even if start or recording failed.
    let cleanup = container.delete(true);
    let process_exit = result?;
    cleanup?;
    Ok(process_exit)
}

fn start_and_record(
    container: &ManagedContainer,
    runtime_root: &Path,
) -> Result<ProcessExit, MonitorError> {
    container.start()?;
    let init_pid = container.pid();
    let process_exit = wait_for_exit(init_pid)?;
    let record = ExitRecord {
        container_id: container.id().to_owned(),
        init_pid,
        exit_code: process_exit.exit_code,
        signal: process_exit.signal,
        core_dumped: process_exit.core_dumped,
        exited_at_unix_seconds: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
    };
    write_exit_record(runtime_root, &record)?;
    Ok(process_exit)
}

#[derive(Debug, thiserror::Error)]
pub(super) enum MonitorError {
    #[error(transparent)]
    RuntimeConfiguration(#[from] arca_runtime::RuntimeConfigError),

    #[error(transparent)]
    InvalidContainerId(#[from] arca_runtime::InvalidContainerId),

    #[error(transparent)]
    Runtime(#[from] arca_runtime::RuntimeOperationError),

    #[error("failed to enable child subreaping: {0}")]
    Subreaper(nix::errno::Errno),

    #[error("failed to wait for the container init process: {0}")]
    Wait(#[from] nix::errno::Errno),

    #[error("system clock is earlier than the Unix epoch: {0}")]
    Clock(#[from] SystemTimeError),

    #[error(transparent)]
    ExitRecord(#[from] ExitRecordError),
}
