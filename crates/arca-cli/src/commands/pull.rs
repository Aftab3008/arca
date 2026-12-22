use super::{CliError, registry::RegistryArgs};
use arca_core::{Engine, ImageReference, PullPolicy};
use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct PullArgs {
    /// Registry image reference, for example docker.io/library/alpine:latest.
    image: String,
    #[command(flatten)]
    registry: RegistryArgs,
}

impl PullArgs {
    pub(super) fn execute(self, engine: &Engine) -> Result<(), CliError> {
        let image = ImageReference::parse(self.image)?;
        let stored = self.registry.acquire(engine, &image, PullPolicy::Always)?;
        println!("pulled {}", stored.reference().as_str());
        println!("digest: {}", stored.manifest_digest());
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/pull_tests.rs"]
mod pull_tests;
