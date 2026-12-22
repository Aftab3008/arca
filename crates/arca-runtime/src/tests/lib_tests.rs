use std::path::Path;

use super::{Runtime, RuntimeConfig};

#[test]
fn runtime_uses_configured_root() {
    let runtime = Runtime::new(RuntimeConfig::new("/tmp/arca-runtime-test"));

    assert_eq!(runtime.root(), Path::new("/tmp/arca-runtime-test"));
}

#[test]
fn container_ids_are_safe_paths_and_positional_arguments() {
    assert!(Runtime::validate_container_id("arca-container_1").is_ok());
    for id in [
        "",
        ".",
        "..",
        "../escape",
        "--help",
        "a b",
        "monitors",
        "a/b",
    ] {
        assert!(Runtime::validate_container_id(id).is_err(), "{id}");
    }
}
