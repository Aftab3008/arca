mod info;
mod pull;
mod pull_progress;
mod registry;
mod run;

use arca_core::{Engine, EngineError, ImageReferenceError};
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Show the engine version, runtime root, and selected OCI runtime.
    Info,
    /// Download an image into the local content store.
    Pull(pull::PullArgs),
    /// Acquire an image only (container execution is not implemented yet).
    Run(run::RunArgs),
}

impl Command {
    pub(crate) fn execute(self, engine: &Engine) -> Result<(), CliError> {
        match self {
            Self::Info => info::execute(engine),
            Self::Pull(args) => args.execute(engine)?,
            Self::Run(args) => args.execute(engine)?,
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum CliError {
    #[error("could not initialize registry I/O: {0}")]
    RegistryIo(#[from] std::io::Error),
    #[error(transparent)]
    ImageReference(#[from] ImageReferenceError),
    #[error(transparent)]
    Engine(#[from] EngineError),
}
