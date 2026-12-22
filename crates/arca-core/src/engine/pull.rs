use super::{Engine, EngineError};
use crate::{ImageReference, PullOptions, PullProgress, StoredImage, image::pull_to_oci};

impl Engine {
    /// Pulls a registry image and imports it into Arca's shared content store.
    ///
    /// # Errors
    ///
    /// Returns an error when registry transfer, layout validation, or local import fails.
    pub async fn pull_image(&self, image: &ImageReference) -> Result<StoredImage, EngineError> {
        self.pull_image_with_options(image, &PullOptions::default())
            .await
    }

    /// Pulls a registry image with explicit credential or transport options.
    ///
    /// # Errors
    ///
    /// Returns an error when registry transfer, layout validation, or local import fails.
    pub async fn pull_image_with_options(
        &self,
        image: &ImageReference,
        options: &PullOptions,
    ) -> Result<StoredImage, EngineError> {
        self.pull_image_with_progress(image, options, &|_| {}).await
    }

    /// Pulls an image and reports transfer progress as it happens.
    ///
    /// Blob events can interleave because downloads run concurrently. The callback
    /// runs inline with transfer and should return promptly.
    ///
    /// # Errors
    ///
    /// Returns an error when registry transfer, layout validation, or local import fails.
    pub async fn pull_image_with_progress(
        &self,
        image: &ImageReference,
        options: &PullOptions,
        progress: &(impl Fn(PullProgress<'_>) + Sync),
    ) -> Result<StoredImage, EngineError> {
        let ingest = tempfile::Builder::new()
            .prefix("pull-")
            .tempdir_in(self.paths.image_ingest_dir())
            .map_err(|source| EngineError::CreateImageIngest {
                path: self.paths.image_ingest_dir(),
                source,
            })?;
        let layout = pull_to_oci(image, ingest.path(), options, progress).await?;
        progress(PullProgress::Importing);
        let content_store = self.content_store.clone();
        let image = image.clone();
        tokio::task::spawn_blocking(move || {
            let stored = content_store.import_ingest(&image, &layout);
            drop(ingest);
            stored
        })
        .await?
        .map_err(EngineError::from)
    }
}
