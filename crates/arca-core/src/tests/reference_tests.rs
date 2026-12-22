use super::{ImageReference, ImageReferenceError};

#[test]
fn tagged_registry_reference_is_preserved() {
    let image = ImageReference::parse("docker.io/library/alpine:latest")
        .expect("tagged registry reference should be accepted");

    assert_eq!(image.as_str(), "docker.io/library/alpine:latest");
}

#[test]
fn short_reference_resolves_to_docker_hub_without_changing_its_local_name() {
    let image = ImageReference::parse("alpine").unwrap();
    let reference = image.registry_reference();

    assert_eq!(image.as_str(), "alpine");
    assert_eq!(reference.registry(), "docker.io");
    assert_eq!(reference.repository(), "library/alpine");
    assert_eq!(reference.tag(), Some("latest"));
}

#[test]
fn malformed_registry_reference_is_rejected() {
    assert!(matches!(
        ImageReference::parse("example.com/not a repository"),
        Err(ImageReferenceError::Invalid(_))
    ));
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
fn non_registry_transport_syntax_is_rejected() {
    for reference in [
        "docker://docker.io/library/alpine:latest",
        "oci:/tmp/alpine:latest",
        "dir:/tmp/alpine",
        "docker-archive:/tmp/alpine.tar",
    ] {
        assert!(
            matches!(
                ImageReference::parse(reference),
                Err(ImageReferenceError::Invalid(_))
            ),
            "{reference:?} should be rejected"
        );
    }
}

#[test]
fn short_tagged_names_are_parsed_as_registry_references() {
    for name in ["oci", "dir", "docker-archive", "containers-storage"] {
        let image = ImageReference::parse(format!("{name}:latest")).unwrap();
        assert_eq!(
            image.registry_reference().repository(),
            format!("library/{name}")
        );
        assert_eq!(image.registry_reference().tag(), Some("latest"));
    }
}
