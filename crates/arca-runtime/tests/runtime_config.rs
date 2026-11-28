use std::path::Path;

use arca_runtime::{Runtime, RuntimeConfig};

#[test]
fn runtime_uses_configured_root() {
    let runtime = Runtime::new(RuntimeConfig::new("/tmp/arca-runtime-test"));

    assert_eq!(runtime.root(), Path::new("/tmp/arca-runtime-test"));
}
