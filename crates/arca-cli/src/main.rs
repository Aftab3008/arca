mod commands;

use arca_core::Engine;
use clap::Parser;
use commands::{CliError, Command};
use std::process::ExitCode;

#[cfg(test)]
#[path = "tests/main_tests.rs"]
mod main_tests;

#[derive(Debug, Parser)]
#[command(
    name = "arca",
    version,
    about = "A container engine with filesystem time travel"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("arca: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), CliError> {
    let cli = Cli::parse();
    let engine = Engine::new()?;
    cli.command.execute(&engine)
}
