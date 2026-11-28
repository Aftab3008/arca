use arca_core::{Engine, EngineError};
use clap::{Parser, Subcommand};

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

#[derive(Debug, Subcommand)]
enum Command {
    Info,
}

fn main() -> Result<(), EngineError> {
    let cli = Cli::parse();
    let engine = Engine::new()?;

    match cli.command {
        Command::Info => {
            println!("Arca {}", env!("CARGO_PKG_VERSION"));
            println!("runtime root: {}", engine.runtime_root().display());
            println!("libcontainer version: {}", engine.libcontainer_version());
        }
    }

    Ok(())
}
