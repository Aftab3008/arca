use crate::{CreateContainerRequest, RuntimeConfig, RuntimeOperationError};
use std::{path::Path, process::Command};

pub(super) enum OciCommand<'a> {
    Create { pid_file: &'a Path },
    Start,
    Delete { force: bool },
}

impl OciCommand<'_> {
    fn action(&self) -> &'static str {
        match self {
            Self::Create { .. } => "create",
            Self::Start => "start",
            Self::Delete { .. } => "delete",
        }
    }

    fn build(&self, config: &RuntimeConfig, request: &CreateContainerRequest) -> Command {
        let mut command = Command::new(&config.executable);
        command.arg("--root").arg(&config.root);
        if request.systemd_cgroup {
            command.arg("--systemd-cgroup");
        }
        command.arg(self.action());
        match self {
            Self::Create { pid_file } => {
                command
                    .arg("--bundle")
                    .arg(&request.bundle)
                    .arg("--pid-file")
                    .arg(pid_file);
            }
            Self::Delete { force: true } => {
                command.arg("--force");
            }
            Self::Start | Self::Delete { force: false } => {}
        }
        command.arg(&request.container_id);
        command
    }

    pub(super) fn execute(
        &self,
        config: &RuntimeConfig,
        request: &CreateContainerRequest,
    ) -> Result<(), RuntimeOperationError> {
        let status = self.build(config, request).status().map_err(|source| {
            RuntimeOperationError::Launch {
                executable: config.executable.clone(),
                action: self.action(),
                source,
            }
        })?;
        if !status.success() {
            return Err(RuntimeOperationError::Failed {
                executable: config.executable.clone(),
                action: self.action(),
                status,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/command_tests.rs"]
mod command_tests;
