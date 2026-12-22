mod process;
mod supervisor;

use arca_runtime::{CreateContainerRequest, Runtime, RuntimeConfig};
use clap::Parser;
use process::ProcessExit;
use std::path::PathBuf;
use std::process::ExitCode;
use supervisor::MonitorError;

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

fn run(cli: Cli) -> Result<ProcessExit, MonitorError> {
    Runtime::validate_container_id(&cli.container_id)?;
    let mut config = match cli.runtime_root {
        Some(root) => RuntimeConfig::new(root),
        None => RuntimeConfig::for_current_user()?,
    };
    if let Some(executable) = cli.runtime {
        config = config.with_executable(executable);
    }
    let request = CreateContainerRequest::new(cli.container_id, cli.bundle)
        .with_systemd_cgroup(cli.systemd_cgroup);
    supervisor::supervise(&Runtime::new(config), request)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(process_exit) => ExitCode::from(process_exit.shell_status()),
        Err(error) => {
            eprintln!("arca-monitor: {error}");
            ExitCode::from(MONITOR_ERROR_EXIT_CODE)
        }
    }
}
