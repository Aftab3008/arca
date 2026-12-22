use super::{
    BlobKind, ContentDigest, ContentStore, ImageReference, OciImageLayout,
    registry::{PullOptions, PullProgress, pull_to_oci},
};
use arca_test_support::registry::{
    BASIC_CREDENTIALS, Blob, Image, LAYER, OCI, REPOSITORY, TestRegistry, registry_path,
};
use oci_spec::image::{Arch, Os};
use std::{fs, path::Path, sync::mpsc};

const TAG: &str = "test";
const DOCKER: [&str; 3] = [
    "application/vnd.docker.distribution.manifest.v2+json",
    "application/vnd.docker.container.image.v1+json",
    "application/vnd.docker.image.rootfs.diff.tar.gzip",
];
const OCI_INDEX: &str = "application/vnd.oci.image.index.v1+json";

#[tokio::test]
async fn tag_pull_preserves_raw_oci_manifest_and_imports_blobs() {
    let image = Image::new(OCI, LAYER.len());
    let registry = TestRegistry::start(image.routes(TAG), false);
    let root = tempfile::tempdir().unwrap();
    let reference = ImageReference::parse(registry.reference(TAG)).unwrap();
    let destination = root.path().join("layout");
    let (send, events) = mpsc::channel();
    let layout = pull_to_oci(
        &reference,
        &destination,
        &options(root.path(), "{}"),
        &|event| {
            let update = match event {
                PullProgress::BlobStarted {
                    digest,
                    kind: BlobKind::Layer,
                    size,
                } if digest.as_str() == image.layer.digest => ("started", size),
                PullProgress::BlobAdvanced { digest, downloaded }
                    if digest.as_str() == image.layer.digest =>
                {
                    ("advanced", downloaded)
                }
                PullProgress::BlobVerified { digest } if digest.as_str() == image.layer.digest => {
                    ("verified", 0)
                }
                _ => return,
            };
            send.send(update).unwrap();
        },
    )
    .await
    .unwrap();

    let events: Vec<_> = events.try_iter().collect();
    assert_eq!(events.first(), Some(&("started", LAYER.len() as u64)));
    assert_eq!(events.last(), Some(&("verified", 0)));
    assert_eq!(events[events.len() - 2], ("advanced", LAYER.len() as u64));
    assert_eq!(layout.path(), destination);
    assert_layout(&image, &layout);
    let store_path = root.path().join("store");
    let stored = ContentStore::new(&store_path)
        .import_layout(&reference, &layout)
        .unwrap();
    assert_eq!(stored.manifest_digest().as_str(), image.manifest.digest);
    assert_blobs(&image, &store_path.join("blobs"));
}

#[tokio::test]
async fn pull_overlaps_distinct_blob_requests() {
    let image = Image::new(OCI, LAYER.len());
    let (report, overlap) = mpsc::channel();
    let registry = TestRegistry::start_with_blob_gate(image.routes(TAG), false, Some(report));
    let root = tempfile::tempdir().unwrap();
    let layout = pull_to_oci(
        &ImageReference::parse(registry.reference(TAG)).unwrap(),
        &root.path().join("layout"),
        &options(root.path(), "{}"),
        &|_| {},
    )
    .await
    .unwrap();

    assert!(
        overlap.try_recv().is_ok(),
        "no second blob GET before the first response"
    );
    assert_layout(&image, &layout);
}

#[tokio::test]
async fn basic_auth_pull_preserves_raw_docker_schema2_manifest() {
    let image = Image::new(DOCKER, LAYER.len());
    let registry = TestRegistry::start(image.routes(TAG), true);
    let root = tempfile::tempdir().unwrap();
    let auth = format!(
        r#"{{"auths":{{"{}/{REPOSITORY}":{{"auth":"{BASIC_CREDENTIALS}"}}}}}}"#,
        registry.address
    );
    let layout = pull_to_oci(
        &ImageReference::parse(registry.reference(TAG)).unwrap(),
        &root.path().join("layout"),
        &options(root.path(), &auth),
        &|_| {},
    )
    .await
    .unwrap();

    assert_layout(&image, &layout);
}

#[tokio::test]
async fn digest_pinned_index_selects_the_host_manifest() {
    let image = Image::new(OCI, LAYER.len());
    let decoy = Blob::new(OCI[0], [image.manifest.body.as_slice(), b" "].concat());
    let host_arch = Arch::default().to_string();
    let other_arch = if host_arch == "arm64" {
        "amd64"
    } else {
        "arm64"
    };
    let platform_entry = |manifest: &Blob, arch: &str| {
        format!(
            r#"{{{},"platform":{{"architecture":"{arch}","os":"{}"}}}}"#,
            manifest.descriptor_fields(manifest.body.len()),
            Os::default()
        )
    };
    let index = Blob::new(
        OCI_INDEX,
        format!(
            r#"{{"schemaVersion":2,"mediaType":"{OCI_INDEX}","manifests":[{},{}]}}"#,
            platform_entry(&decoy, other_arch),
            platform_entry(&image.manifest, &host_arch)
        ),
    );
    let registry = TestRegistry::start(
        image
            .routes(&image.manifest.digest)
            .into_iter()
            .chain([index.route("manifests", &index.digest)]),
        false,
    );
    let root = tempfile::tempdir().unwrap();
    let layout = pull_to_oci(
        &ImageReference::parse(registry.reference(&index.digest)).unwrap(),
        &root.path().join("layout"),
        &options(root.path(), "{}"),
        &|_| {},
    )
    .await
    .unwrap();

    assert_layout(&image, &layout);
    assert!(layout.single_manifest().unwrap().platform().is_some());
    ContentStore::new(root.path().join("store"))
        .import_ingest(
            &ImageReference::parse(registry.reference(&index.digest)).unwrap(),
            &layout,
        )
        .unwrap();
    let decoy_path = registry_path("manifests", &decoy.digest);
    assert!(!registry.requests.try_iter().any(|path| path == decoy_path));
}

#[tokio::test]
async fn bad_layer_digest_or_size_does_not_publish_a_layout() {
    let mut corrupt = LAYER.to_vec();
    corrupt[0] ^= 1;
    for (body, declared_size, case) in [
        (corrupt.as_slice(), LAYER.len(), "same size, wrong digest"),
        (LAYER, LAYER.len() + 1, "correct digest, short body"),
    ] {
        let image = Image::new(OCI, declared_size);
        let [manifest, config, mut layer] = image.routes(TAG);
        layer.1.body = body.to_vec();
        let registry = TestRegistry::start([manifest, config, layer], false);
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("layout");
        let (verified, confirmations) = mpsc::channel();
        let result = pull_to_oci(
            &ImageReference::parse(registry.reference(TAG)).unwrap(),
            &destination,
            &options(root.path(), "{}"),
            &|event| {
                if let PullProgress::BlobVerified { digest } = event {
                    verified.send(digest.to_string()).unwrap();
                }
            },
        )
        .await;
        assert!(
            !confirmations
                .try_iter()
                .any(|digest| digest == image.layer.digest)
        );

        let layer_path = registry_path("blobs", &image.layer.digest);
        assert!(
            registry.requests.try_iter().any(|path| path == layer_path),
            "layer endpoint was not reached: {result:?}"
        );
        assert!(result.is_err(), "pull accepted {case}");
        assert!(
            !destination.join("index.json").exists(),
            "pull published {case}"
        );
    }
}

fn options(root: &Path, auth: &str) -> PullOptions {
    let auth_file = root.join("auth.json");
    fs::write(&auth_file, auth).unwrap();
    PullOptions {
        auth_file: Some(auth_file),
        plain_http: true,
    }
}

#[tokio::test]
async fn nested_indexes_without_platforms_are_searched_for_a_host_image() {
    let image = Image::new(OCI, LAYER.len());
    let child = |arch: &str| {
        Blob::new(
            OCI_INDEX,
            format!(
                r#"{{"schemaVersion":2,"mediaType":"{OCI_INDEX}","manifests":[{{{},"platform":{{"architecture":"{arch}","os":"{}"}}}}]}}"#,
                image.manifest.descriptor_fields(image.manifest.body.len()),
                Os::default()
            ),
        )
    };
    let first = child("unknown");
    let second = child(&Arch::default().to_string());
    let parent = Blob::new(
        OCI_INDEX,
        format!(
            r#"{{"schemaVersion":2,"mediaType":"{OCI_INDEX}","manifests":[{{{}}},{{{}}}]}}"#,
            first.descriptor_fields(first.body.len()),
            second.descriptor_fields(second.body.len())
        ),
    );
    let registry = TestRegistry::start(
        image.routes(&image.manifest.digest).into_iter().chain([
            parent.route("manifests", TAG),
            first.route("manifests", &first.digest),
            second.route("manifests", &second.digest),
        ]),
        false,
    );
    let root = tempfile::tempdir().unwrap();
    let layout = pull_to_oci(
        &ImageReference::parse(registry.reference(TAG)).unwrap(),
        &root.path().join("layout"),
        &options(root.path(), "{}"),
        &|_| {},
    )
    .await
    .unwrap();
    assert_layout(&image, &layout);
}

fn assert_layout(image: &Image, layout: &OciImageLayout) {
    let expected = ContentDigest::parse(&image.manifest.digest).unwrap();
    assert_eq!(layout.manifest_digests(), &[expected]);
    assert_blobs(image, &layout.blobs_dir());
}

fn assert_blobs(image: &Image, blobs: &Path) {
    for blob in [&image.manifest, &image.config, &image.layer] {
        let (algorithm, hash) = blob.digest.split_once(':').unwrap();
        let path = blobs.join(algorithm).join(hash);
        assert_eq!(
            fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
            blob.body
        );
    }
}
