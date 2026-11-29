use super::{ImageReference, ImageReferenceError};

#[test]
fn tagged_registry_reference_is_preserved() {
    let image = ImageReference::parse("docker.io/library/alpine:latest")
        .expect("tagged registry reference should be accepted");

    assert_eq!(image.as_str(), "docker.io/library/alpine:latest");
}

#[test]
fn registry_with_port_is_accepted() {
    let image = ImageReference::parse("localhost:5000/example/application:development")
        .expect("registry reference with a port should be accepted");

    assert_eq!(
        image.as_str(),
        "localhost:5000/example/application:development"
    );
}

#[test]
fn surrounding_whitespace_is_removed() {
    let image = ImageReference::parse("  quay.io/example/application:v1  ")
        .expect("surrounding whitespace should be removed");

    assert_eq!(image.as_str(), "quay.io/example/application:v1");
}

#[test]
fn empty_and_whitespace_only_references_are_rejected() {
    assert_eq!(
        ImageReference::parse("").unwrap_err(),
        ImageReferenceError::Empty
    );
    assert_eq!(
        ImageReference::parse("   ").unwrap_err(),
        ImageReferenceError::Empty
    );
}

#[test]
fn skopeo_transport_prefixes_are_rejected() {
    for reference in [
        "docker://docker.io/library/alpine:latest",
        "oci:/tmp/alpine:latest",
        "dir:/tmp/alpine",
        "docker-archive:/tmp/alpine.tar",
    ] {
        assert_eq!(
            ImageReference::parse(reference).unwrap_err(),
            ImageReferenceError::TransportNotAllowed,
            "{reference:?} should be rejected"
        );
    }
}
