use arca_core::{Engine, EngineError, ImageReference, ImageReferenceError, PullOptions};
use clap::{Parser, Subcommand};
use std::{path::PathBuf, sync::Mutex};

mod pull_progress;
use pull_progress::PullReporter;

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
    /// Pulls an image from a container registry.
    Pull {
        /// Registry image reference, for example docker.io/library/alpine:latest.
        image: String,
        /// Read inline registry credentials from this auth file.
        #[arg(long)]
        authfile: Option<PathBuf>,
        /// Use unencrypted HTTP for the requested registry (trusted registries only).
        #[arg(long)]
        plain_http: bool,
        /// Suppress progress output and print only the final result.
        #[arg(short, long)]
        quiet: bool,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), CliError> {
    let cli = Cli::parse();
    let engine = Engine::new()?;

    match cli.command {
        Command::Info => {
            println!("Arca {}", env!("CARGO_PKG_VERSION"));
            println!("runtime root: {}", engine.runtime_root().display());
            println!("libcontainer version: {}", engine.libcontainer_version());
        }
        Command::Pull {
            image,
            authfile,
            plain_http,
            quiet,
        } => {
            let image = ImageReference::parse(image)?;
            let options = PullOptions {
                auth_file: authfile,
                plain_http,
            };
            let stored = if quiet {
                engine.pull_image_with_options(&image, &options).await?
            } else {
                let reporter = Mutex::new(PullReporter::new());
                engine
                    .pull_image_with_progress(&image, &options, &|event| {
                        reporter
                            .lock()
                            .expect("pull reporter poisoned")
                            .report(event);
                    })
                    .await?
            };
            println!("pulled {}", stored.reference().as_str());
            println!("digest: {}", stored.manifest_digest());
        }
    }

    Ok(())
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error(transparent)]
    ImageReference(#[from] ImageReferenceError),

    #[error(transparent)]
    Engine(#[from] EngineError),
}
