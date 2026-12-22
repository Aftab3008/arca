//! Durable state shared by the Arca per-container monitor.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "tests/lib_tests.rs"]
mod lib_tests;

pub const EXIT_RECORD_FILE: &str = "exit.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitRecord {
    pub container_id: String,
    pub init_pid: i32,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub core_dumped: bool,
    pub exited_at_unix_seconds: u64,
}

fn monitor_directory(runtime_root: &Path, container_id: &str) -> PathBuf {
    runtime_root.join("monitors").join(container_id)
}

#[must_use]
pub fn exit_record_path(runtime_root: &Path, container_id: &str) -> PathBuf {
    monitor_directory(runtime_root, container_id).join(EXIT_RECORD_FILE)
}

/// Atomically writes a container exit record and synchronizes it to disk.
///
/// # Errors
///
/// Returns an error when the monitor directory or record cannot be written,
/// serialized, synchronized, or atomically renamed.
pub fn write_exit_record(
    runtime_root: &Path,
    record: &ExitRecord,
) -> Result<PathBuf, ExitRecordError> {
    let directory = monitor_directory(runtime_root, &record.container_id);
    let destination = directory.join(EXIT_RECORD_FILE);
    std::fs::create_dir_all(&directory)?;

    let temporary = directory.join(format!(".exit-{}.tmp", std::process::id()));
    let mut file = File::create(&temporary)?;
    serde_json::to_writer_pretty(&mut file, record)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);

    std::fs::rename(&temporary, &destination)?;
    File::open(&directory)?.sync_all()?;

    Ok(destination)
}

#[derive(Debug, thiserror::Error)]
pub enum ExitRecordError {
    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Serialize(#[from] serde_json::Error),
}
