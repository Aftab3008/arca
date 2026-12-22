//! Opt-in test of a real rootless OCI runtime with a trusted, short-lived bundle.

use arca_test_support::integration_test_root;
use std::{env, fs, path::PathBuf, process::Command};

#[test]
#[ignore = "requires an unprivileged Linux user, ARCA_TEST_BUNDLE and an installed OCI runtime"]
fn monitor_records_workload_exit_and_cleans_up() {
    assert!(
        !nix::unistd::Uid::effective().is_root(),
        "run as an unprivileged user"
    );
    let bundle = PathBuf::from(env::var_os("ARCA_TEST_BUNDLE").expect("set ARCA_TEST_BUNDLE"));
    assert!(
        bundle.is_absolute() && bundle.join("config.json").is_file(),
        "expected an absolute OCI bundle path"
    );
    let expected: i32 = env::var("ARCA_EXPECTED_EXIT")
        .unwrap_or_else(|_| "0".into())
        .parse()
        .expect("invalid ARCA_EXPECTED_EXIT");
    let root = integration_test_root();
    fs::create_dir_all(&root).unwrap();
    let runtime = tempfile::tempdir_in(root).unwrap();
    let id = format!("arca-rootless-{}", std::process::id());
    let status = Command::new(env!("CARGO_BIN_EXE_arca-monitor"))
        .arg("--runtime-root")
        .arg(runtime.path())
        .arg("--container-id")
        .arg(&id)
        .arg("--bundle")
        .arg(bundle)
        .status()
        .unwrap();
    assert_eq!(
        status.code(),
        Some(expected),
        "unexpected monitor status: {status}"
    );
    let path = runtime.path().join("monitors").join(&id).join("exit.json");
    let record: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(record["container_id"], id);
    assert_eq!(record["exit_code"], expected);
    assert!(!runtime.path().join(id).try_exists().unwrap());
}
