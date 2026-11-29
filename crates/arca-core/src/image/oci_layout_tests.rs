use super::{OciImageLayout, OciImageLayoutError};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

const MANIFEST_DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MANIFEST: &[u8] = b"{}";

fn create_valid_layout() -> (TempDir, PathBuf) {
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
            MANIFEST.len()
        ),
    )
    .expect("image index should be written");
    fs::write(sha256_dir.join(MANIFEST_DIGEST), MANIFEST).expect("manifest blob should be written");

    (temporary_root, layout_path)
}

#[test]
fn valid_layout_is_opened() {
    let (_temporary_root, layout_path) = create_valid_layout();
    let layout = OciImageLayout::open(&layout_path).expect("valid layout should be opened");

    assert_eq!(layout.path(), layout_path);
    assert_eq!(layout.index_path(), layout_path.join("index.json"));
    assert_eq!(layout.blobs_dir(), layout_path.join("blobs"));
    assert_eq!(layout.manifest_digests().len(), 1);
    assert_eq!(
        layout.manifest_digests()[0].as_str(),
        format!("sha256:{MANIFEST_DIGEST}")
    );
}

#[test]
fn unsupported_layout_version_is_rejected() {
    let (_temporary_root, layout_path) = create_valid_layout();
    fs::write(
        layout_path.join("oci-layout"),
        r#"{"imageLayoutVersion":"2.0.0"}"#,
    )
    .expect("layout marker should be replaced");

    let error = OciImageLayout::open(layout_path).unwrap_err();
    assert!(matches!(
        error,
        OciImageLayoutError::UnsupportedLayoutVersion { .. }
    ));
}

#[test]
fn missing_manifest_blob_is_rejected() {
    let (_temporary_root, layout_path) = create_valid_layout();
    fs::remove_file(layout_path.join("blobs/sha256").join(MANIFEST_DIGEST))
        .expect("manifest blob should be removed");

    let error = OciImageLayout::open(layout_path).unwrap_err();
    assert!(matches!(
        error,
        OciImageLayoutError::MissingManifestBlob { .. }
    ));
}
