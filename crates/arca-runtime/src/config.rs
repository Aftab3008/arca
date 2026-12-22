use crate::RuntimeConfigError;
use std::{env, fs, path::PathBuf};

#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    pub(super) root: PathBuf,
    pub(super) executable: PathBuf,
}

impl RuntimeConfig {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let executable = env::var_os("ARCA_RUNTIME")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "youki".into());
        Self {
            root: root.into(),
            executable: executable.into(),
        }
    }

    #[must_use]
    pub fn with_executable(mut self, executable: impl Into<PathBuf>) -> Self {
        self.executable = executable.into();
        self
    }

    /// Resolves Arca's per-user runtime directory.
    ///
    /// # Errors
    /// Returns an error if neither XDG nor the login UID supplies a runtime root.
    pub fn for_current_user() -> Result<Self, RuntimeConfigError> {
        Self::root_for_current_user().map(Self::new)
    }

    /// Resolves the shared engine and monitor runtime root without selecting an executable.
    ///
    /// # Errors
    /// Returns an error if neither XDG nor the login UID supplies a runtime root.
    pub fn root_for_current_user() -> Result<PathBuf, RuntimeConfigError> {
        if let Some(root) = env::var_os("XDG_RUNTIME_DIR").filter(|root| !root.is_empty()) {
            return Ok(PathBuf::from(root).join("arca"));
        }
        let uid = fs::read_to_string("/proc/self/loginuid")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
            .filter(|uid| *uid != u32::MAX)
            .ok_or(RuntimeConfigError::RuntimeDirectoryUnavailable)?;
        Ok(PathBuf::from(format!("/run/user/{uid}/arca")))
    }
}
