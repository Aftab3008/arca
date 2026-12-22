use arca_monitor::{ExitRecord, exit_record_path};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

// The fake create process exits with 0, leaving a different process for the
// monitor to adopt. The child has a bounded wait in case start never runs.
const RUNTIME: &str = r#"#!/bin/sh
set -eu
test "$1" = --root
root=$2
shift 2
test "$1" = --systemd-cgroup
shift
printf '%s\n' "$1" >> "$root/actions"
case "$1" in
    create)
        test "$2" = --bundle && test -f "$3/config.json" || exit 90
        test "$4" = --pid-file && test "$6" = demo || exit 91
        case "$SCENARIO" in
            duplicate) exit 1 ;;
            badpid) echo -1 > "$5"; exit 0 ;;
            nostart) echo 42 > "$5"; exit 0 ;;
        esac
        (
            for n in 1 2 3 4 5 6 7 8 9 10; do
                if test -f "$root/go"; then echo workload; exit 7; fi
                sleep 0.05
            done
            exit 92
        ) &
        echo $! > "$5" ;;
    start)
        test "$2" = demo
        test "$SCENARIO" != nostart
        touch "$root/go" ;;
    delete) test "$2" = --force && test "$3" = demo ;;
    *) exit 93 ;;
esac
"#;

fn monitor(scenario: &str, expected_actions: &str) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let executable = root.join("mock runtime");
    fs::write(&executable, RUNTIME).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("config.json"), "{}").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_arca-monitor"));
    command
        .env("SCENARIO", scenario)
        .env("ARCA_RUNTIME", &executable);
    if scenario == "success" {
        command
            .env("ARCA_RUNTIME", "does-not-exist")
            .arg("--runtime")
            .arg(&executable);
    }
    let output = command
        .args([
            "--container-id",
            "demo",
            "--systemd-cgroup",
            "--runtime-root",
        ])
        .arg(root)
        .arg("--bundle")
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("actions")).unwrap(),
        expected_actions
    );
    let record = exit_record_path(root, "demo");
    if scenario == "success" {
        assert_eq!(output.status.code(), Some(7), "{output:?}");
        assert_eq!(output.stdout, b"workload\n");
        let exit: ExitRecord = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
        assert_eq!(exit.exit_code, Some(7));
        assert!(exit.init_pid > 0);
    } else {
        assert_eq!(output.status.code(), Some(125), "{output:?}");
        assert!(!record.exists());
    }
}

#[test]
fn adopted_workload_drives_exit_record_and_shell_status() {
    monitor("success", "create\nstart\ndelete\n");
}

#[test]
fn cleanup_only_after_successful_create() {
    monitor("duplicate", "create\n");
    monitor("badpid", "create\ndelete\n");
    monitor("nostart", "create\nstart\ndelete\n");
}
