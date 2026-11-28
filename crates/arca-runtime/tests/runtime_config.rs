use std::path::Path;

use arca_runtime::{Runtime, RuntimeConfig};

#[test]
fn runtime_uses_configured_root() {
    let runtime = Runtime::new(RuntimeConfig::new("/tmp/arca-runtime-test"));

    assert_eq!(runtime.root(), Path::new("/tmp/arca-runtime-test"));
}

#[test]
fn container_id_validation_uses_libcontainer_rules() {
    assert!(Runtime::validate_container_id("arca-container_1").is_ok());
    assert!(Runtime::validate_container_id("../escape").is_err());
}
