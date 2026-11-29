use super::{ImageReference, SkopeoClient, SkopeoError};

#[test]
fn missing_skopeo_executable_is_reported() {
    let client = SkopeoClient::new("/definitely/missing/arca-skopeo");
    let image = ImageReference::parse("docker.io/library/alpine:latest")
        .expect("image reference should be valid");
    let destination = tempfile::tempdir().expect("temporary directory should be created");

    let error = client.copy_to_oci(&image, destination.path()).unwrap_err();

    assert!(matches!(error, SkopeoError::Launch { .. }));
}

#[test]
fn skopeo_failure_status_is_reported() {
    let client = SkopeoClient::new("/bin/false");
    let image = ImageReference::parse("docker.io/library/alpine:latest")
        .expect("image reference should be valid");
    let destination = tempfile::tempdir().expect("temporary directory should be created");

    let error = client.copy_to_oci(&image, destination.path()).unwrap_err();

    assert!(matches!(error, SkopeoError::Failed { .. }));
}
