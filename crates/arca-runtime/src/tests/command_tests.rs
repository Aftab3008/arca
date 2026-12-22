use super::{CreateContainerRequest, OciCommand, RuntimeConfig};
use std::path::Path;

#[test]
fn create_places_global_options_before_action_and_keeps_paths_intact() {
    let config = RuntimeConfig::new("/runtime root").with_executable("/bin/custom runtime");
    let request = CreateContainerRequest::new("demo", "/my bundle").with_systemd_cgroup(true);
    let command = OciCommand::Create {
        pid_file: Path::new("/tmp/init pid"),
    }
    .build(&config, &request);
    assert_eq!(command.get_program(), "/bin/custom runtime");
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "--root",
            "/runtime root",
            "--systemd-cgroup",
            "create",
            "--bundle",
            "/my bundle",
            "--pid-file",
            "/tmp/init pid",
            "demo",
        ]
    );
}

#[test]
fn start_and_delete_only_include_requested_flags() {
    let config = RuntimeConfig::new("/state");
    let request = CreateContainerRequest::new("demo", "/bundle");
    for (action, expected) in [
        (OciCommand::Start, vec!["--root", "/state", "start", "demo"]),
        (
            OciCommand::Delete { force: false },
            vec!["--root", "/state", "delete", "demo"],
        ),
        (
            OciCommand::Delete { force: true },
            vec!["--root", "/state", "delete", "--force", "demo"],
        ),
    ] {
        let command = action.build(&config, &request);
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
    }
}
