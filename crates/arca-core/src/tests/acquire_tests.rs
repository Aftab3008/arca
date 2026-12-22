use super::{Engine, EngineError, ImageReference, PullOptions, PullPolicy};
use crate::{ContentStore, ContentStoreError, EnginePaths};
use arca_runtime::{Runtime, RuntimeConfig};
use arca_test_support::registry::{Image, LAYER, OCI, TestRegistry, registry_path};
use std::{fs, path::Path};

fn engine(root: &Path) -> Engine {
    let paths = EnginePaths::new(root.join("runtime"), root.join("data"), root.join("state"));
    paths.create_required_directories().unwrap();
    Engine {
        runtime: Runtime::new(RuntimeConfig::new(paths.runtime_root())),
        content_store: ContentStore::new(paths.images_dir()),
        paths,
    }
}

#[tokio::test]
async fn never_reports_a_missing_image_without_pulling() {
    let root = tempfile::tempdir().unwrap();
    let engine = engine(root.path());
    let registry = TestRegistry::start([], false);
    let image = ImageReference::parse(registry.reference("test")).unwrap();
    let result = engine.ensure_image(&image, PullPolicy::Never).await;
    assert!(
        matches!(result, Err(EngineError::ImageNotFound { reference }) if reference == image.as_str())
    );
    assert!(registry.requests.try_recv().is_err());
    assert!(!engine.paths.images_dir().join("index.json").exists());
}

#[tokio::test]
async fn missing_pulls_once_and_always_pulls_again() {
    let root = tempfile::tempdir().unwrap();
    let engine = engine(root.path());
    let fixture = Image::new(OCI, LAYER.len());
    let registry = TestRegistry::start(fixture.routes("test"), false);
    let image = ImageReference::parse(registry.reference("test")).unwrap();
    let auth = root.path().join("auth.json");
    fs::write(&auth, "{}").unwrap();
    let options = PullOptions {
        plain_http: true,
        auth_file: Some(auth),
    };
    assert_eq!(PullPolicy::default(), PullPolicy::Missing);

    for (policy, should_pull) in [
        (PullPolicy::Missing, true),
        (PullPolicy::Missing, false),
        (PullPolicy::Never, false),
        (PullPolicy::Always, true),
    ] {
        let stored = engine
            .ensure_image_with_options(&image, policy, &options)
            .await
            .unwrap();
        assert_eq!(stored.manifest_digest().as_str(), fixture.manifest.digest);
        let requests: Vec<_> = registry.requests.try_iter().collect();
        if should_pull {
            assert!(requests.contains(&registry_path("manifests", "test")));
        } else {
            assert!(requests.is_empty(), "unexpected requests: {requests:?}");
        }
    }
}

#[tokio::test]
async fn corrupt_local_metadata_is_not_a_cache_miss() {
    let root = tempfile::tempdir().unwrap();
    let engine = engine(root.path());
    let registry = TestRegistry::start([], false);
    let image = ImageReference::parse(registry.reference("test")).unwrap();
    fs::write(engine.paths.images_dir().join("index.json"), b"{").unwrap();
    for policy in [PullPolicy::Missing, PullPolicy::Never] {
        let result = engine
            .ensure_image_with_progress(&image, policy, &PullOptions::default(), &|_| {
                panic!("storage failures must not trigger a registry pull")
            })
            .await;
        assert!(matches!(
            result,
            Err(EngineError::ContentStore(
                ContentStoreError::ReadIndex { .. }
            ))
        ));
    }
    assert!(registry.requests.try_recv().is_err());
}
