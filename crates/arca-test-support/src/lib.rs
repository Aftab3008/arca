//! Shared test utilities for OCI bundles, temporary storage, and rootless tests.

use std::path::PathBuf;

pub mod registry;

/// Returns the external directory reserved for destructive integration tests.
#[must_use]
pub fn integration_test_root() -> PathBuf {
    std::env::var_os("ARCA_TEST_ROOT")
        .map_or_else(|| PathBuf::from("/home/arca/arca-test-data"), PathBuf::from)
}
