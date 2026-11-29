use super::{ContentStore, ContentStoreError, ImageReference, OciImageLayout};
use oci_spec::image::ImageIndex;
use std::{fs, path::PathBuf};
use tempfile::TempDir;

const MANIFEST_DIGEST: &str = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
const MANIFEST: &[u8] = b"{}";

fn create_layout(manifest: &[u8]) -> (TempDir, PathBuf) {
    let temporary_root = tempfile::tempdir().expect("temporary directory should be created");
    let layout_path = temporary_root.path().join("layout");
    let sha256_dir = layout_path.join("blobs/sha256");
    fs::create_dir_all(&sha256_dir).expect("blob directory should be created");
    fs::write(
        layout_path.join("oci-layout"),
        r#"{"imageLayoutVersion":"1.0.0"}"#,
    )
    .expect("layout marker should be written");
    fs::write(
        layout_path.join("index.json"),
        format!(
            r#"{{"schemaVersion":2,"manifests":[{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"sha256:{MANIFEST_DIGEST}","size":{}}}]}}"#,
            manifest.len()
        ),
    )
    .expect("image index should be written");
    fs::write(sha256_dir.join(MANIFEST_DIGEST), manifest).expect("manifest blob should be written");

    (temporary_root, layout_path)
}

#[test]
fn verified_blobs_and_reference_are_imported_idempotently() {
    let store_root = tempfile::tempdir().expect("store directory should be created");
    let (_layout_root, layout_path) = create_layout(MANIFEST);
    let layout = OciImageLayout::open(layout_path).expect("layout should be valid");
    let image = ImageReference::parse("docker.io/library/alpine:latest")
        .expect("image reference should be valid");
    let store = ContentStore::new(store_root.path());

    let first = store
        .import_layout(&image, &layout)
        .expect("first import should succeed");
    let second = store
        .import_layout(&image, &layout)
        .expect("repeated import should succeed");

    assert_eq!(first.manifest_digest(), second.manifest_digest());
    assert_eq!(first.manifest_digest().encoded(), MANIFEST_DIGEST);
    assert_eq!(
        fs::read(store_root.path().join("blobs/sha256").join(MANIFEST_DIGEST))
            .expect("stored blob should be readable"),
        MANIFEST
    );
    assert!(store_root.path().join("oci-layout").is_file());

    let index = ImageIndex::from_file(store_root.path().join("index.json"))
        .expect("content-store index should be valid");
    assert_eq!(index.manifests().len(), 1);
    assert_eq!(
        index.manifests()[0]
            .annotations()
            .as_ref()
            .and_then(|annotations| annotations.get("org.opencontainers.image.ref.name"))
            .map(String::as_str),
        Some(image.as_str())
    );
}

#[test]
fn tampered_blob_is_rejected_even_when_declared_size_matches() {
    let store_root = tempfile::tempdir().expect("store directory should be created");
    let (_layout_root, layout_path) = create_layout(b"[]");
    let layout = OciImageLayout::open(layout_path).expect("layout size should be valid");
    let image = ImageReference::parse("docker.io/library/alpine:latest")
        .expect("image reference should be valid");
    let store = ContentStore::new(store_root.path());

    let error = store.import_layout(&image, &layout).unwrap_err();

    assert!(matches!(error, ContentStoreError::DigestMismatch { .. }));
}
