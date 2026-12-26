use super::{CliError, pull_progress};
use arca_core::{Engine, ImageReference, PullOptions, PullPolicy, StoredImage};
use clap::Args;
use std::path::PathBuf;

#[derive(Debug, Args)]
pub(super) struct RegistryArgs {
    /// Override automatic Podman and Docker credential lookup with this auth file.
    #[arg(long)]
    pub(super) authfile: Option<PathBuf>,
    /// Use unencrypted HTTP for the requested registry (trusted registries only).
    #[arg(long)]
    pub(super) plain_http: bool,
    /// Suppress image download progress.
    #[arg(short, long)]
    pub(super) quiet: bool,
}

impl RegistryArgs {
    /// Report progress on stderr but leave stdout to the calling command.
    pub(super) fn acquire(
        self,
        engine: &Engine,
        image: &ImageReference,
        policy: PullPolicy,
    ) -> Result<StoredImage, CliError> {
        let options = PullOptions {
            auth_file: self.authfile,
            plain_http: self.plain_http,
        };
        let progress = pull_progress::callback(self.quiet);
        let executor = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        Ok(executor
            .block_on(engine.ensure_image_with_progress(image, policy, &options, &progress))?)
    }
}
