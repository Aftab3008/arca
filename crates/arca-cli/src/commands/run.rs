use super::{CliError, registry::RegistryArgs};
use arca_core::{Engine, ImageReference, PullPolicy};
use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct RunArgs {
    /// Image reference to look up in the local store.
    image: String,
    /// When to pull from the registry: always, missing (default), or never.
    #[arg(long, value_parser = parse_pull_policy)]
    pull: Option<PullPolicy>,
    #[command(flatten)]
    registry: RegistryArgs,
}

fn parse_pull_policy(value: &str) -> Result<PullPolicy, &'static str> {
    match value {
        "always" => Ok(PullPolicy::Always),
        "missing" => Ok(PullPolicy::Missing),
        "never" => Ok(PullPolicy::Never),
        _ => Err("expected always, missing, or never"),
    }
}

impl RunArgs {
    pub(super) fn execute(self, engine: &Engine) -> Result<(), CliError> {
        let image = ImageReference::parse(self.image)?;
        let stored = self
            .registry
            .acquire(engine, &image, self.pull.unwrap_or_default())?;
        eprintln!(
            "Image ready: {} ({}). No container started; execution is not implemented yet.",
            stored.reference().as_str(),
            stored.manifest_digest()
        );
        Ok(())
    }
}
