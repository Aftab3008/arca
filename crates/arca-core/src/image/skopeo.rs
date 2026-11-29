use crate::{ImageReference, OciImageLayout, OciImageLayoutError};
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

#[derive(Debug, Clone)]
pub struct SkopeoClient {
    executable: PathBuf,
}

impl SkopeoClient {
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Copies a registry image into an OCI Image Layout and validates it.
    ///
    /// # Errors
    ///
    /// Returns an error when Skopeo cannot start, reports failure, or produces
    /// an invalid OCI Image Layout.
    pub fn copy_to_oci(
        &self,
        image: &ImageReference,
        destination: &Path,
    ) -> Result<OciImageLayout, SkopeoError> {
        let source = format!("docker://{}", image.as_str());
        let destination_argument = oci_destination(destination);
        let status = Command::new(&self.executable)
            .arg("copy")
            .arg(OsStr::new(&source))
            .arg(&destination_argument)
            .status()
            .map_err(|source| SkopeoError::Launch {
                executable: self.executable.clone(),
                source,
            })?;

        if !status.success() {
            return Err(SkopeoError::Failed { status });
        }

        OciImageLayout::open(destination).map_err(SkopeoError::InvalidLayout)
    }
}

impl Default for SkopeoClient {
    fn default() -> Self {
        Self::new("skopeo")
    }
}

fn oci_destination(path: &Path) -> OsString {
    let mut destination = OsString::from("oci:");
    destination.push(path);
    destination.push(":arca");
    destination
}

#[derive(Debug, thiserror::Error)]
pub enum SkopeoError {
    #[error("failed to launch Skopeo executable {executable}: {source}")]
    Launch {
        executable: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Skopeo failed with status {status}")]
    Failed { status: ExitStatus },

    #[error("Skopeo produced an invalid OCI image layout: {0}")]
    InvalidLayout(#[source] OciImageLayoutError),
}
