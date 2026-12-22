use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct EnginePaths {
    runtime: PathBuf,
    data: PathBuf,
    state: PathBuf,
}

impl EnginePaths {
    #[must_use]
    pub fn new(
        runtime_root: impl Into<PathBuf>,
        data_root: impl Into<PathBuf>,
        state_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            runtime: runtime_root.into(),
            data: data_root.into(),
            state: state_root.into(),
        }
    }

    /// Resolves Arca's runtime, data, and state roots for the current user.
    ///
    /// # Errors
    ///
    /// Returns an error when neither `XDG_RUNTIME_DIR` nor the login user ID
    /// can provide a runtime directory, or when `$HOME` is required as an XDG
    /// data/state fallback but is unavailable.
    pub fn for_current_user() -> Result<Self, EnginePathsError> {
        let runtime_root = if let Some(root) = non_empty_env("XDG_RUNTIME_DIR") {
            PathBuf::from(root).join("arca")
        } else {
            let uid = std::fs::read_to_string("/proc/self/loginuid")
                .ok()
                .and_then(|value| value.trim().parse::<u32>().ok())
                .filter(|uid| *uid != u32::MAX)
                .ok_or(EnginePathsError::RuntimeDirectoryUnavailable)?;

            PathBuf::from(format!("/run/user/{uid}/arca"))
        };

        let home = non_empty_env("HOME").map(PathBuf::from);
        let data_root = if let Some(root) = non_empty_env("XDG_DATA_HOME") {
            PathBuf::from(root).join("arca")
        } else {
            home.as_ref()
                .ok_or(EnginePathsError::HomeDirectoryUnavailable)?
                .join(".local/share/arca")
        };
        let state_root = if let Some(root) = non_empty_env("XDG_STATE_HOME") {
            PathBuf::from(root).join("arca")
        } else {
            home.as_ref()
                .ok_or(EnginePathsError::HomeDirectoryUnavailable)?
                .join(".local/state/arca")
        };

        Ok(Self::new(runtime_root, data_root, state_root))
    }

    /// Resolves the current user's paths and creates Arca's required
    /// directories.
    ///
    /// # Errors
    ///
    /// Returns an error when the paths cannot be resolved or when any required
    /// directory cannot be created.
    pub fn initialize_for_current_user() -> Result<Self, EnginePathsError> {
        let paths = Self::for_current_user()?;
        paths.create_required_directories()?;
        Ok(paths)
    }

    #[must_use]
    pub fn runtime_root(&self) -> &Path {
        &self.runtime
    }

    #[must_use]
    pub fn data_root(&self) -> &Path {
        &self.data
    }

    #[must_use]
    pub fn state_root(&self) -> &Path {
        &self.state
    }

    #[must_use]
    pub fn images_dir(&self) -> PathBuf {
        self.data.join("images")
    }

    #[must_use]
    pub fn image_blobs_dir(&self) -> PathBuf {
        self.images_dir().join("blobs")
    }

    #[must_use]
    pub fn image_sha256_blobs_dir(&self) -> PathBuf {
        self.image_blobs_dir().join("sha256")
    }

    #[must_use]
    pub fn image_ingest_dir(&self) -> PathBuf {
        self.images_dir().join("ingest")
    }

    #[must_use]
    pub fn snapshots_dir(&self) -> PathBuf {
        self.data.join("snapshots")
    }

    #[must_use]
    pub fn bundles_dir(&self) -> PathBuf {
        self.data.join("bundles")
    }

    #[must_use]
    pub fn generations_dir(&self) -> PathBuf {
        self.data.join("generations")
    }

    #[must_use]
    pub fn journal_dir(&self) -> PathBuf {
        self.state.join("journal")
    }

    #[must_use]
    pub fn database_path(&self) -> PathBuf {
        self.state.join("arca.db")
    }

    /// Creates the directories required for Arca's runtime and durable data.
    ///
    /// This operation is idempotent and does not create the SQLite database
    /// file. SQLite will create that file when persistent metadata is added.
    ///
    /// # Errors
    ///
    /// Returns an error containing the affected path when a directory cannot
    /// be created.
    pub fn create_required_directories(&self) -> Result<(), EnginePathsError> {
        let directories = [
            self.runtime.clone(),
            self.runtime.join("monitors"),
            self.data.clone(),
            self.images_dir(),
            self.image_blobs_dir(),
            self.image_sha256_blobs_dir(),
            self.image_ingest_dir(),
            self.snapshots_dir(),
            self.bundles_dir(),
            self.generations_dir(),
            self.state.clone(),
            self.journal_dir(),
        ];

        for path in directories {
            std::fs::create_dir_all(&path)
                .map_err(|source| EnginePathsError::CreateDirectory { path, source })?;
        }

        Ok(())
    }
}

fn non_empty_env(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

#[derive(Debug, thiserror::Error)]
pub enum EnginePathsError {
    #[error("cannot determine the per-user runtime directory")]
    RuntimeDirectoryUnavailable,

    #[error("cannot determine the home directory for XDG data and state paths")]
    HomeDirectoryUnavailable,

    #[error("failed to create directory {path}: {source}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[cfg(test)]
#[path = "../tests/paths_tests.rs"]
mod paths_tests;
