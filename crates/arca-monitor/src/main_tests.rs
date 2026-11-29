use super::*;

#[test]
fn normal_exit_is_propagated() {
    let process_exit = ProcessExit {
        exit_code: Some(7),
        signal: None,
        core_dumped: false,
    };

    assert_eq!(process_exit.shell_status(), 7);
}

#[test]
fn signal_uses_shell_convention() {
    let process_exit = ProcessExit {
        exit_code: None,
        signal: Some(15),
        core_dumped: false,
    };

    assert_eq!(process_exit.shell_status(), 143);
}

#[test]
fn invalid_exit_state_uses_monitor_error_code() {
    let process_exit = ProcessExit {
        exit_code: None,
        signal: None,
        core_dumped: false,
    };

    assert_eq!(
        process_exit.shell_status(),
        MONITOR_ERROR_EXIT_CODE
    );
}
