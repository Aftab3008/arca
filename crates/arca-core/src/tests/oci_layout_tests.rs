use super::{OciImageLayout, OciImageLayoutError};
use oci_client::manifest::{IMAGE_CONFIG_MEDIA_TYPE, IMAGE_LAYER_MEDIA_TYPE, OCI_IMAGE_MEDIA_TYPE};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub(super) const LAYER: &[u8] = &[0; 1024];

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(bytes)))
}

pub(super) fn blob_path(root: &Path, bytes: &[u8]) -> PathBuf {
    root.join("blobs/sha256")
        .join(hex::encode(Sha256::digest(bytes)))
}

pub(super) fn config() -> Value {
    json!({"architecture":"amd64", "os":"linux", "rootfs":{"type":"layers", "diff_ids":[digest(LAYER)]}})
}

pub(super) fn create_layout(config: &Value, edit_manifest: impl FnOnce(&mut Value)) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("blobs/sha256")).unwrap();
    fs::write(
        root.path().join("oci-layout"),
        r#"{"imageLayoutVersion":"1.0.0"}"#,
    )
    .unwrap();
    let blob = |ty: &str, bytes: &[u8]| {
        fs::write(blob_path(root.path(), bytes), bytes).unwrap();
        json!({"mediaType":ty, "digest":digest(bytes), "size":bytes.len()})
    };
    let mut manifest = json!({
        "schemaVersion":2, "mediaType":OCI_IMAGE_MEDIA_TYPE,
        "config":blob(IMAGE_CONFIG_MEDIA_TYPE, &serde_json::to_vec(config).unwrap()),
        "layers":[blob(IMAGE_LAYER_MEDIA_TYPE, LAYER)]
    });
    edit_manifest(&mut manifest);
    let descriptor = blob(
        manifest["mediaType"]
            .as_str()
            .unwrap_or(OCI_IMAGE_MEDIA_TYPE),
        &serde_json::to_vec(&manifest).unwrap(),
    );
    let index = json!({"schemaVersion":2, "manifests":[descriptor]});
    fs::write(root.path().join("index.json"), index.to_string()).unwrap();
    root
}

#[test]
fn opened_layout_retains_the_validated_index() {
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();
    assert_eq!(layout.path(), root.path());
    assert_eq!(layout.index_path(), root.path().join("index.json"));
    assert_eq!(layout.blobs_dir(), root.path().join("blobs"));
    assert_eq!(layout.manifest_digests().len(), 1);
    fs::remove_file(layout.index_path()).unwrap();
    let descriptor = layout.single_manifest().unwrap();
    assert_eq!(
        descriptor.digest().as_ref(),
        layout.manifest_digests()[0].as_str()
    );
}

#[test]
fn unsupported_layout_version_is_rejected() {
    let root = create_layout(&config(), |_| {});
    fs::write(
        root.path().join("oci-layout"),
        r#"{"imageLayoutVersion":"2.0.0"}"#,
    )
    .unwrap();
    assert!(matches!(
        OciImageLayout::open(root.path()),
        Err(OciImageLayoutError::UnsupportedLayoutVersion { .. })
    ));
}

#[test]
fn missing_or_wrong_size_manifest_blob_is_rejected() {
    let root = create_layout(&config(), |_| {});
    let layout = OciImageLayout::open(root.path()).unwrap();
    let path = layout
        .blobs_dir()
        .join("sha256")
        .join(layout.manifest_digests()[0].encoded());
    fs::write(&path, b"{}").unwrap();
    assert!(matches!(
        OciImageLayout::open(root.path()),
        Err(OciImageLayoutError::ManifestBlobSizeMismatch { .. })
    ));
    fs::remove_file(path).unwrap();
    assert!(matches!(
        OciImageLayout::open(root.path()),
        Err(OciImageLayoutError::MissingManifestBlob { .. })
    ));
}
