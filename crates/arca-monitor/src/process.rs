use crate::MONITOR_ERROR_EXIT_CODE;
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::Pid;

#[cfg(test)]
#[path = "tests/process_tests.rs"]
mod process_tests;

#[derive(Debug)]
pub(super) struct ProcessExit {
    pub(super) exit_code: Option<i32>,
    pub(super) signal: Option<i32>,
    pub(super) core_dumped: bool,
}

impl ProcessExit {
    pub(super) fn shell_status(&self) -> u8 {
        match (self.exit_code, self.signal) {
            (Some(exit_code), None) => u8::try_from(exit_code).unwrap_or(MONITOR_ERROR_EXIT_CODE),
            (None, Some(signal)) => signal
                .checked_add(128)
                .and_then(|status| u8::try_from(status).ok())
                .unwrap_or(MONITOR_ERROR_EXIT_CODE),
            _ => MONITOR_ERROR_EXIT_CODE,
        }
    }
}

pub(super) fn wait_for_exit(pid: i32) -> nix::Result<ProcessExit> {
    loop {
        let status = match waitpid(Pid::from_raw(pid), None) {
            Err(nix::errno::Errno::EINTR) => continue,
            result => result?,
        };
        match status {
            WaitStatus::Exited(_, exit_code) => {
                return Ok(ProcessExit {
                    exit_code: Some(exit_code),
                    signal: None,
                    core_dumped: false,
                });
            }
            WaitStatus::Signaled(_, signal, core_dumped) => {
                return Ok(ProcessExit {
                    exit_code: None,
                    signal: Some(signal as i32),
                    core_dumped,
                });
            }
            WaitStatus::StillAlive
            | WaitStatus::Stopped(_, _)
            | WaitStatus::Continued(_)
            | WaitStatus::PtraceEvent(_, _, _)
            | WaitStatus::PtraceSyscall(_) => {}
        }
    }
}
