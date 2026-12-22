use arca_monitor::{ExitRecord, ExitRecordError, write_exit_record};
use arca_runtime::{CreateContainerRequest, Runtime, RuntimeConfig};
use clap::Parser;
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::Pid;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, SystemTimeError, UNIX_EPOCH};

#[cfg(test)]
#[path = "tests/main_tests.rs"]
mod main_tests;

const MONITOR_ERROR_EXIT_CODE: u8 = 125;

#[derive(Debug, Parser)]
#[command(
    name = "arca-monitor",
    version,
    about = "Internal per-container supervisor for Arca"
)]
struct Cli {
    #[arg(long)]
    container_id: String,

    #[arg(long)]
    bundle: PathBuf,

    #[arg(long)]
    runtime_root: Option<PathBuf>,

    /// OCI executable (overrides `ARCA_RUNTIME`; default: youki).
    #[arg(long)]
    runtime: Option<PathBuf>,

    #[arg(long, default_value_t = false)]
    systemd_cgroup: bool,
}

fn run() -> Result<ProcessExit, MonitorError> {
    let cli = Cli::parse();
    Runtime::validate_container_id(&cli.container_id)?;

    let mut config = match cli.runtime_root {
        Some(root) => RuntimeConfig::new(root),
        None => RuntimeConfig::for_current_user()?,
    };
    if let Some(executable) = cli.runtime {
        config = config.with_executable(executable);
    }
    // The short-lived `create` process exits before `start`. Adopt its init
    // process so waitpid returns the workload's status, not the CLI's status.
    nix::sys::prctl::set_child_subreaper(true).map_err(MonitorError::Subreaper)?;
    let runtime = Runtime::new(config);
    let request = CreateContainerRequest::new(&cli.container_id, cli.bundle)
        .with_systemd_cgroup(cli.systemd_cgroup);
    let container = runtime.create_container(request)?;
    let init_pid = container.pid();

    let result = (|| -> Result<_, MonitorError> {
        container.start()?;
        let process_exit = wait_for_exit(init_pid)?;
        let record = ExitRecord {
            container_id: cli.container_id,
            init_pid,
            exit_code: process_exit.exit_code,
            signal: process_exit.signal,
            core_dumped: process_exit.core_dumped,
            exited_at_unix_seconds: unix_timestamp()?,
        };

        write_exit_record(runtime.root(), &record)?;
        Ok(process_exit)
    })();
    let cleanup = container.delete(true);
    let process_exit = result?;
    cleanup?;
    Ok(process_exit)
}

fn main() -> ExitCode {
    match run() {
        Ok(process_exit) => ExitCode::from(process_exit.shell_status()),

        Err(error) => {
            eprintln!("arca-monitor: {error}");
            ExitCode::from(MONITOR_ERROR_EXIT_CODE)
        }
    }
}

#[derive(Debug)]
struct ProcessExit {
    exit_code: Option<i32>,
    signal: Option<i32>,
    core_dumped: bool,
}

fn wait_for_exit(pid: i32) -> Result<ProcessExit, MonitorError> {
    loop {
        let status = match waitpid(Pid::from_raw(pid), None) {
            Err(nix::errno::Errno::EINTR) => continue,
            result => result?,
        };
        match status {
            WaitStatus::Exited(_, exit_code) => {
                return Ok(ProcessExit {
                    exit_code: Some(exit_code),
                    signal: None,
                    core_dumped: false,
                });
            }
            WaitStatus::Signaled(_, signal, core_dumped) => {
                return Ok(ProcessExit {
                    exit_code: None,
                    signal: Some(signal as i32),
                    core_dumped,
                });
            }
            WaitStatus::StillAlive
            | WaitStatus::Stopped(_, _)
            | WaitStatus::Continued(_)
            | WaitStatus::PtraceEvent(_, _, _)
            | WaitStatus::PtraceSyscall(_) => {}
        }
    }
}

fn unix_timestamp() -> Result<u64, SystemTimeError> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[derive(Debug, thiserror::Error)]
enum MonitorError {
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

impl ProcessExit {
    fn shell_status(&self) -> u8 {
        match (self.exit_code, self.signal) {
            (Some(exit_code), None) => u8::try_from(exit_code).unwrap_or(MONITOR_ERROR_EXIT_CODE),

            (None, Some(signal)) => signal
                .checked_add(128)
                .and_then(|status| u8::try_from(status).ok())
                .unwrap_or(MONITOR_ERROR_EXIT_CODE),

            _ => MONITOR_ERROR_EXIT_CODE,
        }
    }
}
