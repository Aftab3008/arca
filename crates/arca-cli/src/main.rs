use anyhow::Result;
use arca_core::Engine;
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
    /// Display information about this development build.
    Info,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let engine = Engine::new()?;

    match cli.command {
        Command::Info => {
            println!("Arca {}", env!("CARGO_PKG_VERSION"));
            println!("runtime root: {}", engine.runtime_root().display());
            println!("youki revision: {}", engine.youki_revision());
        }
    }

    Ok(())
}
