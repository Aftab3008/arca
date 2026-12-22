use super::{Engine, EngineError};
use crate::{ImageReference, PullOptions, PullPolicy, PullProgress, StoredImage};

#[cfg(test)]
#[path = "../tests/acquire_tests.rs"]
mod acquire_tests;

impl Engine {
    /// Ensures an image is available locally according to the pull policy.
    ///
    /// # Errors
    /// Returns an error if local resolution fails, pulling fails, or the image
    /// is missing and pulling is disabled.
    pub async fn ensure_image(
        &self,
        image: &ImageReference,
        policy: PullPolicy,
    ) -> Result<StoredImage, EngineError> {
        self.ensure_image_with_options(image, policy, &PullOptions::default())
            .await
    }

    /// Acquires an image with explicit registry options and no progress output.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::ensure_image`].
    pub async fn ensure_image_with_options(
        &self,
        image: &ImageReference,
        policy: PullPolicy,
        options: &PullOptions,
    ) -> Result<StoredImage, EngineError> {
        self.ensure_image_with_progress(image, policy, options, &|_| {})
            .await
    }

    /// Reports registry progress only when the policy requires a download.
    ///
    /// # Errors
    /// A local lookup error is not a cache miss. It propagates without pulling.
    /// Registry errors and missing images under `Never` also return errors.
    pub async fn ensure_image_with_progress(
        &self,
        image: &ImageReference,
        policy: PullPolicy,
        options: &PullOptions,
        progress: &(impl Fn(PullProgress<'_>) + Sync),
    ) -> Result<StoredImage, EngineError> {
        match policy {
            PullPolicy::Always => {
                self.pull_image_with_progress(image, options, progress)
                    .await
            }
            PullPolicy::Missing | PullPolicy::Never => {
                // Reading the index and hashing the manifest are synchronous file operations.
                let store = self.content_store.clone();
                let reference = image.clone();
                let local_image = tokio::task::spawn_blocking(move || store.resolve(&reference))
                    .await
                    .map_err(EngineError::ImageResolutionTask)??;

                match local_image {
                    Some(stored_image) => Ok(stored_image),
                    None if policy == PullPolicy::Missing => {
                        self.pull_image_with_progress(image, options, progress)
                            .await
                    }
                    None => Err(EngineError::ImageNotFound {
                        reference: image.as_str().to_owned(),
                    }),
                }
            }
        }
    }
}
