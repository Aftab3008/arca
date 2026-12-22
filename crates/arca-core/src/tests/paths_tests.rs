use super::EnginePaths;
use std::path::{Path, PathBuf};

#[test]
fn explicit_roots_and_derived_paths_are_resolved() {
    let paths = EnginePaths::new(
        "/tmp/arca-test/runtime",
        "/tmp/arca-test/data",
        "/tmp/arca-test/state",
    );

    assert_eq!(paths.runtime_root(), Path::new("/tmp/arca-test/runtime"));
    assert_eq!(paths.data_root(), Path::new("/tmp/arca-test/data"));
    assert_eq!(paths.state_root(), Path::new("/tmp/arca-test/state"));
    assert_eq!(
        paths.images_dir(),
        PathBuf::from("/tmp/arca-test/data/images")
    );
    assert_eq!(
        paths.image_blobs_dir(),
        PathBuf::from("/tmp/arca-test/data/images/blobs")
    );
    assert_eq!(
        paths.image_sha256_blobs_dir(),
        PathBuf::from("/tmp/arca-test/data/images/blobs/sha256")
    );
    assert_eq!(
        paths.image_ingest_dir(),
        PathBuf::from("/tmp/arca-test/data/images/ingest")
    );
    assert_eq!(
        paths.snapshots_dir(),
        PathBuf::from("/tmp/arca-test/data/snapshots")
    );
    assert_eq!(
        paths.bundles_dir(),
        PathBuf::from("/tmp/arca-test/data/bundles")
    );
    assert_eq!(
        paths.generations_dir(),
        PathBuf::from("/tmp/arca-test/data/generations")
    );
    assert_eq!(
        paths.journal_dir(),
        PathBuf::from("/tmp/arca-test/state/journal")
    );
    assert_eq!(
        paths.database_path(),
        PathBuf::from("/tmp/arca-test/state/arca.db")
    );
}

#[test]
fn required_directories_are_created_idempotently() {
    let temporary_root = tempfile::tempdir().expect("temporary directory should be created");
    let paths = EnginePaths::new(
        temporary_root.path().join("runtime"),
        temporary_root.path().join("data"),
        temporary_root.path().join("state"),
    );

    paths
        .create_required_directories()
        .expect("required directories should be created");
    paths
        .create_required_directories()
        .expect("creating existing directories should succeed");

    let expected_directories = [
        paths.runtime_root().to_path_buf(),
        paths.runtime_root().join("monitors"),
        paths.data_root().to_path_buf(),
        paths.images_dir(),
        paths.image_blobs_dir(),
        paths.image_sha256_blobs_dir(),
        paths.image_ingest_dir(),
        paths.snapshots_dir(),
        paths.bundles_dir(),
        paths.generations_dir(),
        paths.state_root().to_path_buf(),
        paths.journal_dir(),
    ];

    for directory in expected_directories {
        assert!(
            directory.is_dir(),
            "{} should be a directory",
            directory.display()
        );
    }

    assert!(
        !paths.database_path().exists(),
        "directory initialization should not create the SQLite database"
    );
}
