use arca_monitor::{ExitRecord, ExitRecordError, write_exit_record};
use arca_runtime::{CreateContainerRequest, Runtime, RuntimeConfig};
use clap::Parser;
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::Pid;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, SystemTimeError, UNIX_EPOCH};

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

    #[arg(long, default_value_t = false)]
    systemd_cgroup: bool,
}

fn run() -> Result<ProcessExit, MonitorError> {
    let cli = Cli::parse();
    Runtime::validate_container_id(&cli.container_id)?;

    let config = match cli.runtime_root {
        Some(root) => RuntimeConfig::new(root),
        None => RuntimeConfig::for_current_user()?,
    };
    let runtime = Runtime::new(config);
    let request = CreateContainerRequest::new(&cli.container_id, cli.bundle)
        .with_systemd_cgroup(cli.systemd_cgroup)
        .with_detach(true);
    let mut container = runtime.create_container(request)?;
    let init_pid = container.pid().ok_or(MonitorError::MissingInitPid)?;

    println!(
        "created container {} with init PID {init_pid}",
        container.id()
    );
    if let Err(error) = container.start() {
        let _ = container.delete(true);
        return Err(error.into());
    }
    println!("started container {}", container.id());

    let process_exit = match wait_for_exit(init_pid) {
        Ok(process_exit) => process_exit,
        Err(error) => {
            let _ = container.delete(true);
            return Err(error);
        }
    };
    let record = ExitRecord {
        container_id: cli.container_id,
        init_pid,
        exit_code: process_exit.exit_code,
        signal: process_exit.signal,
        core_dumped: process_exit.core_dumped,
        exited_at_unix_seconds: unix_timestamp()?,
    };

    let persist_result = write_exit_record(runtime.root(), &record);
    let cleanup_result = container.delete(true);
    let record_path = persist_result?;
    cleanup_result?;

    println!("container exit recorded at {}", record_path.display());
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
        match waitpid(Pid::from_raw(pid), None)? {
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

    #[error("libcontainer did not report a container init PID")]
    MissingInitPid,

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
