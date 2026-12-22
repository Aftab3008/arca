use super::oci_layout_tests::{LAYER, blob_path, config, create_layout};
use super::{
    ContentStore, ContentStoreError, ImageReference, OciImageLayout, OciImageLayoutError,
    StoredImage,
};
use oci_client::manifest::{
    IMAGE_DOCKER_CONFIG_MEDIA_TYPE, IMAGE_DOCKER_LAYER_TAR_MEDIA_TYPE, IMAGE_MANIFEST_MEDIA_TYPE,
};
use oci_spec::image::ImageIndex;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
    sync::Barrier,
    thread,
};

fn image() -> ImageReference {
    ImageReference::parse("docker.io/library/alpine:latest").unwrap()
}

fn import_image(store: &ContentStore) -> StoredImage {
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();
    store.import_layout(&image(), &layout).unwrap()
}

#[test]
fn resolve_returns_none_for_missing_or_empty_index() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let path = destination.path().join("index.json");
    assert!(store.resolve(&image()).unwrap().is_none());
    assert!(!path.exists());

    fs::write(path, r#"{"schemaVersion":2,"manifests":[]}"#).unwrap();
    assert!(store.resolve(&image()).unwrap().is_none());
}

#[test]
fn resolve_requires_an_exact_reference_and_is_repeatable() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let imported = import_image(&store);
    let alias = ImageReference::parse("alpine").unwrap();
    assert!(store.resolve(&alias).unwrap().is_none());

    for _ in 0..2 {
        let resolved = store.resolve(&image()).unwrap().unwrap();
        assert_eq!(resolved.reference().as_str(), image().as_str());
        assert_eq!(resolved.manifest_digest(), imported.manifest_digest());
    }
}

#[test]
fn resolve_rejects_duplicate_references() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    import_image(&store);
    let path = destination.path().join("index.json");
    let mut index: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let duplicate = index["manifests"][0].clone();
    index["manifests"].as_array_mut().unwrap().push(duplicate);
    fs::write(path, index.to_string()).unwrap();

    assert!(matches!(
        store.resolve(&image()),
        Err(ContentStoreError::DuplicateEntries { reference }) if reference == image().as_str()
    ));
}

#[test]
fn resolve_reports_a_malformed_index() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let path = destination.path().join("index.json");
    fs::write(&path, b"{").unwrap();
    assert!(matches!(
        store.resolve(&image()),
        Err(ContentStoreError::ReadIndex { path: failed, .. }) if failed == path
    ));
}

#[test]
fn resolve_and_import_reject_unsupported_index_schema_without_replacing_it() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let path = destination.path().join("index.json");
    let unsupported = r#"{"schemaVersion":99,"manifests":[]}"#;
    fs::write(&path, unsupported).unwrap();
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();

    for error in [
        store.resolve(&image()).unwrap_err(),
        store.import_layout(&image(), &layout).unwrap_err(),
    ] {
        assert!(matches!(
            error,
            ContentStoreError::InvalidLayout(OciImageLayoutError::UnsupportedIndexSchemaVersion {
                found: 99
            })
        ));
    }
    assert_eq!(fs::read_to_string(path).unwrap(), unsupported);
}

#[test]
fn resolve_rejects_missing_wrong_size_and_tampered_manifests() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let imported = import_image(&store);
    let path = destination
        .path()
        .join("blobs/sha256")
        .join(imported.manifest_digest().encoded());
    let mut bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        store.resolve(&image()),
        Err(ContentStoreError::ReadBlob { .. })
    ));

    fs::write(&path, &bytes[1..]).unwrap();
    assert!(matches!(
        store.resolve(&image()),
        Err(ContentStoreError::SizeMismatch { .. })
    ));

    bytes[0] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(matches!(
        store.resolve(&image()),
        Err(ContentStoreError::DigestMismatch { .. })
    ));
}

#[test]
fn resolve_follows_a_replaced_reference_without_changing_other_tags() {
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();
    let original = store.import_layout(&image(), &layout).unwrap();
    let other = ImageReference::parse("docker.io/library/alpine:other").unwrap();
    store.import_layout(&other, &layout).unwrap();
    let root = create_layout(&config(), |manifest| {
        manifest["annotations"] = json!({"org.opencontainers.image.version": "2"});
    });
    let layout = OciImageLayout::open(root.path()).unwrap();
    let replacement = store.import_layout(&image(), &layout).unwrap();
    assert_ne!(original.manifest_digest(), replacement.manifest_digest());

    assert_eq!(
        store.resolve(&image()).unwrap().unwrap().manifest_digest(),
        replacement.manifest_digest()
    );
    assert_eq!(
        store.resolve(&other).unwrap().unwrap().manifest_digest(),
        original.manifest_digest()
    );
}

fn rejected(root: &Path) -> ContentStoreError {
    let destination = tempfile::tempdir().unwrap();
    let layout = OciImageLayout::open(root).unwrap();
    let error = ContentStore::new(destination.path())
        .import_layout(&image(), &layout)
        .unwrap_err();
    assert!(!destination.path().join("index.json").exists());
    let blobs = destination.path().join("blobs/sha256");
    assert!(!blobs.exists() || fs::read_dir(blobs).unwrap().next().is_none());
    error
}

#[test]
fn imports_only_reachable_blobs_from_the_validated_index_idempotently() {
    let root = create_layout(&config(), |_| {});
    let destination = tempfile::tempdir().unwrap();
    let layout = OciImageLayout::open(root.path()).unwrap();
    fs::write(layout.index_path(), b"{}").unwrap();
    fs::write(blob_path(root.path(), b"unrelated"), b"unrelated").unwrap();
    let store = ContentStore::new(destination.path());
    let first = store.import_layout(&image(), &layout).unwrap();
    let second = store.import_layout(&image(), &layout).unwrap();
    assert_eq!(first.manifest_digest(), second.manifest_digest());
    assert_eq!(first.manifest_digest(), &layout.manifest_digests()[0]);
    assert!(destination.path().join("oci-layout").is_file());
    let blobs = destination.path().join("blobs/sha256");
    assert_eq!(fs::read_dir(&blobs).unwrap().count(), 3);
    assert!(!blob_path(destination.path(), b"unrelated").exists());
    let index = ImageIndex::from_file(destination.path().join("index.json")).unwrap();
    assert_eq!(index.manifests().len(), 1);
    let descriptor = &index.manifests()[0];
    assert_eq!(
        descriptor.digest().as_ref(),
        first.manifest_digest().as_str()
    );
    assert_eq!(
        descriptor.annotations().as_ref().unwrap()["org.opencontainers.image.ref.name"],
        image().as_str()
    );
}

#[test]
fn ambiguous_layout_is_not_published() {
    let root = create_layout(&config(), |_| {});
    let path = root.path().join("index.json");
    let mut index: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let other = index["manifests"][0].clone();
    index["manifests"].as_array_mut().unwrap().push(other);
    fs::write(path, index.to_string()).unwrap();
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::InvalidLayout(OciImageLayoutError::AmbiguousImageIndex)
    ));
}

#[test]
fn missing_wrong_size_or_tampered_reachable_blobs_are_rejected() {
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();
    let manifest = layout
        .blobs_dir()
        .join("sha256")
        .join(layout.manifest_digests()[0].encoded());
    let mut bytes = fs::read(&manifest).unwrap();
    bytes[0] ^= 1;
    fs::write(manifest, bytes).unwrap();
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::DigestMismatch { .. }
    ));

    let root = create_layout(&config(), |_| {});
    for path in [
        blob_path(root.path(), &serde_json::to_vec(&config()).unwrap()),
        blob_path(root.path(), LAYER),
    ] {
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(matches!(
            rejected(root.path()),
            ContentStoreError::ReadBlob { .. }
        ));
        fs::write(&path, &bytes[1..]).unwrap();
        assert!(matches!(
            rejected(root.path()),
            ContentStoreError::SizeMismatch { .. }
        ));
        fs::write(&path, vec![1; bytes.len()]).unwrap();
        assert!(matches!(
            rejected(root.path()),
            ContentStoreError::DigestMismatch { .. }
        ));
        fs::write(&path, bytes).unwrap();
    }
}

#[test]
fn rejects_invalid_manifest_and_non_image_media_types() {
    let root = create_layout(&config(), |manifest| *manifest = json!({}));
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::InvalidManifest(_)
    ));
    for pointer in ["/mediaType", "/config/mediaType", "/layers/0/mediaType"] {
        let root = create_layout(&config(), |manifest| {
            *manifest.pointer_mut(pointer).unwrap() = json!("application/octet-stream");
        });
        assert!(matches!(
            rejected(root.path()),
            ContentStoreError::InvalidLayout(_)
        ));
    }
}

#[test]
fn validates_config_structure_and_diff_ids() {
    let root = create_layout(&json!({}), |_| {});
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::InvalidConfig(_)
    ));
    for ids in [
        json!([]),
        json!(["not-a-digest"]),
        json!([format!("sha256:{}", "a".repeat(64))]),
    ] {
        let mut invalid = config();
        invalid["rootfs"]["diff_ids"] = ids;
        let root = create_layout(&invalid, |_| {});
        assert!(matches!(
            rejected(root.path()),
            ContentStoreError::InvalidLayout(_)
        ));
    }
    let mut invalid = config();
    invalid["rootfs"]["type"] = json!("unknown");
    let root = create_layout(&invalid, |_| {});
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::InvalidLayout(_)
    ));
}

#[test]
fn repeated_layers_must_agree_on_size() {
    let mut cfg = config();
    let id = cfg["rootfs"]["diff_ids"][0].clone();
    cfg["rootfs"]["diff_ids"].as_array_mut().unwrap().push(id);
    let root = create_layout(&cfg, |manifest| {
        let mut duplicate = manifest["layers"][0].clone();
        duplicate["size"] = json!(LAYER.len() + 1);
        manifest["layers"].as_array_mut().unwrap().push(duplicate);
    });
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::SizeMismatch { .. }
    ));
}

#[test]
fn public_import_owns_its_files_and_ingest_links_verified_blobs() {
    let root = create_layout(&config(), |manifest| {
        manifest["mediaType"] = json!(IMAGE_MANIFEST_MEDIA_TYPE);
        manifest["config"]["mediaType"] = json!(IMAGE_DOCKER_CONFIG_MEDIA_TYPE);
        manifest["layers"][0]["mediaType"] = json!(IMAGE_DOCKER_LAYER_TAR_MEDIA_TYPE);
    });
    let layout = OciImageLayout::open(root.path()).unwrap();
    let source = blob_path(root.path(), LAYER);
    let destination = tempfile::tempdir().unwrap();
    ContentStore::new(destination.path())
        .import_layout(&image(), &layout)
        .unwrap();
    fs::write(&source, b"changed").unwrap();
    assert_eq!(
        fs::read(blob_path(destination.path(), LAYER)).unwrap(),
        LAYER
    );

    fs::write(&source, LAYER).unwrap();
    let ingest_store = tempfile::tempdir().unwrap();
    ContentStore::new(ingest_store.path())
        .import_ingest(&image(), &layout)
        .unwrap();
    let stored = blob_path(ingest_store.path(), LAYER);
    assert_eq!(
        fs::metadata(&source).unwrap().ino(),
        fs::metadata(&stored).unwrap().ino()
    );
    drop(root);
    assert_eq!(fs::read(stored).unwrap(), LAYER);
}

#[test]
fn symlinks_and_corrupt_existing_blobs_do_not_publish_a_reference() {
    let root = create_layout(&config(), |_| {});
    let layer = blob_path(root.path(), LAYER);
    let target = root.path().join("target");
    fs::rename(&layer, &target).unwrap();
    symlink(&target, &layer).unwrap();
    assert!(matches!(
        rejected(root.path()),
        ContentStoreError::ReadBlob { .. }
    ));
    fs::rename(target, layer).unwrap();
    let destination = tempfile::tempdir().unwrap();
    let store = ContentStore::new(destination.path());
    let layout = OciImageLayout::open(root.path()).unwrap();
    store.import_layout(&image(), &layout).unwrap();
    let index = destination.path().join("index.json");
    let before = fs::read(&index).unwrap();
    fs::write(blob_path(destination.path(), LAYER), vec![1; LAYER.len()]).unwrap();
    let other = ImageReference::parse("other:latest").unwrap();
    assert!(matches!(
        store.import_layout(&other, &layout),
        Err(ContentStoreError::DigestMismatch { .. })
    ));
    assert_eq!(fs::read(index).unwrap(), before);
}

#[test]
fn concurrent_store_instances_preserve_distinct_references() {
    const COUNT: usize = 8;
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();
    let destination = tempfile::tempdir().unwrap();
    let barrier = Barrier::new(COUNT);
    thread::scope(|scope| {
        for tag in 0..COUNT {
            let store = ContentStore::new(destination.path());
            let reference = ImageReference::parse(format!("example:{tag}")).unwrap();
            let (barrier, layout) = (&barrier, &layout);
            scope.spawn(move || {
                barrier.wait();
                store.import_layout(&reference, layout).unwrap();
            });
        }
    });
    let index = ImageIndex::from_file(destination.path().join("index.json")).unwrap();
    assert_eq!(index.manifests().len(), COUNT);
}
