//! Every program FlowShip starts is built here, so that on Windows none of them opens a console window (idea 9,
//! fifth review).
//!
//! FlowShip is a windowed program. When a windowed program starts a console program (cmd.exe, whoami, taskkill,
//! the voice worker, the model worker, Claude Code's `claude`) without `CREATE_NO_WINDOW`, Windows gives the child a
//! new, visible console window, and that window takes the foreground: in Ghost mode it would come up in front of what
//! the person is typing. Windows ignores the flag for a windowed program (the installer), so every start gets it.
//!
//! It lives in this crate because it is the one both the app and the bridge's own setup (`install`) build on. The
//! source test `windows_parity_no_process_starts_with_a_console_window` (apps/desktop/src-tauri/tests/windows_parity.rs)
//! fails when code built for Windows makes a `Command` anywhere else.

use std::ffi::OsStr;
use std::process::Command;

/// `CREATE_NO_WINDOW` (winbase.h): a console program starts without a console window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The process creation flags for a program FlowShip starts: on Windows, no console window; elsewhere there are
/// no such flags.
pub const fn console_flags(windows: bool) -> u32 {
    if windows { CREATE_NO_WINDOW } else { 0 }
}

/// A program to start, with `console_flags` applied. For tokio, wrap it: `tokio::process::Command::from(command(..))`
/// keeps the flags.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, console_flags(cfg!(windows)));
    command
}

/// `command` with more creation flags on Windows (the installer's own process group). They are added to
/// `console_flags`, never put in its place: setting `creation_flags` again on the result would drop it.
#[cfg(windows)]
pub fn command_with_flags(program: impl AsRef<OsStr>, more: u32) -> Command {
    let mut command = command(program);
    std::os::windows::process::CommandExt::creation_flags(&mut command, console_flags(true) | more);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_started_on_windows_gets_no_console_window() {
        assert_eq!(console_flags(true), 0x0800_0000, "CREATE_NO_WINDOW on Windows");
        assert_eq!(console_flags(true), CREATE_NO_WINDOW);
        assert_eq!(console_flags(false), 0, "no creation flags elsewhere");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_from_here_runs_as_before_on_the_mac() {
        let status = command("/bin/sh").args(["-c", "exit 3"]).status().expect("a shell starts");
        assert_eq!(status.code(), Some(3));
        let out = command("/bin/echo").arg("hi").output().expect("echo starts");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hi");
    }
}
