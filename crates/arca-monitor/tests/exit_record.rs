use arca_monitor::{ExitRecord, exit_record_path, write_exit_record};

#[test]
fn exit_record_is_written_to_container_monitor_directory() {
    let test_root = arca_test_support::integration_test_root().join(format!(
        "arca-monitor-test-{}-{}",
        std::process::id(),
        "exit-record"
    ));
    let record = ExitRecord {
        container_id: "example".to_owned(),
        init_pid: 42,
        exit_code: Some(0),
        signal: None,
        core_dumped: false,
        exited_at_unix_seconds: 1_700_000_000,
    };

    let path = write_exit_record(&test_root, &record).expect("write exit record");
    assert_eq!(path, exit_record_path(&test_root, "example"));

    let contents = std::fs::read(&path).expect("read exit record");
    let decoded: ExitRecord = serde_json::from_slice(&contents).expect("decode exit record");
    assert_eq!(decoded, record);

    std::fs::remove_dir_all(test_root).expect("remove test directory");
}
