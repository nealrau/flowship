//! The Windows install (idea 15 on Windows, W42; not verified on hardware). The bytes that were verified
//! (the right key for the build, the signature bound to the exact version) are written to the update folder,
//! held open so no other program can change them, and that file is started as the installer; FlowShip then
//! quits, and the installer replaces it and starts it again. The rules are in `installer.rs`.
//!
//! What Windows cannot do yet: go back by itself when the new version does not start. The installer replaces
//! the app in place and keeps no copy of the old one; the window says so before Reload.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Stdio;

use super::installer::{self, ARGS, HELPERS, SET_ASIDE, Tidy};

/// Others may read the held installer (Windows does, to start it) but never write or delete it.
const FILE_SHARE_READ: u32 = 0x1;
/// Windows' "the file is in use" (ERROR_SHARING_VIOLATION).
const SHARING_VIOLATION: i32 = 32;
/// The installer runs on in its own group, and outside a job FlowShip may have been started in, so it lives on after FlowShip quits.
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// Writes the verified installer into `dir`, sets aside the helpers another app still runs from `app_dir`, and
/// starts the installer. On success FlowShip must quit at once (the caller does); on failure everything set
/// aside is put back and nothing was started.
pub fn start(dir: &Path, app_dir: &Path, version: &str, target: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("the update folder could not be made: {e}"))?;
    let path = dir.join(installer::file_name(version, target));
    let _ = std::fs::remove_file(&path);
    {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| format!("the installer could not be written: {e}"))?;
        file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|e| format!("the installer could not be written: {e}"))?;
    }
    // Held from here until it runs: nobody can write or delete it, and what is on disk is read back and must be
    // exactly the bytes that were verified.
    let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path).map_err(|e| format!("the installer could not be opened: {e}"))?;
    let mut on_disk = Vec::with_capacity(bytes.len());
    (&held).read_to_end(&mut on_disk).map_err(|e| format!("the installer could not be read back: {e}"))?;
    if on_disk != bytes {
        return Err("the installer on disk is not the one that was verified".into());
    }
    let set_aside = set_helpers_aside(app_dir);
    // The first try starts it while it is held. The hold is let go only after that try, or before the second one.
    let started = match spawn(&path) {
        // Windows may refuse to start a program while another handle is open on it: let go of the hold, then start it
        // once more. Between the two, another program of this user could change the file; that is the price of starting at all.
        Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
            log::info!("the held installer could not be started ({e}); letting go of the hold and starting it again");
            drop(held);
            spawn(&path)
        }
        first => {
            drop(held);
            first
        }
    };
    if let Err(e) = started {
        put_back(app_dir, &set_aside);
        return Err(format!("the installer did not start: {e}"));
    }
    Ok(())
}

fn spawn(path: &Path) -> std::io::Result<std::process::Child> {
    // Through `flowship_mcp::process`, which adds CREATE_NO_WINDOW to these flags (Windows ignores it for the
    // installer, a windowed program).
    let command = |flags: u32| {
        let mut c = flowship_mcp::process::command_with_flags(path, flags);
        c.args(ARGS).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c
    };
    // Outside FlowShip's job when Windows allows it; a job that forbids it refuses with "access denied".
    command(CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB).spawn().or_else(|e| if e.raw_os_error() == Some(5) { command(CREATE_NEW_PROCESS_GROUP).spawn() } else { Err(e) })
}

/// A helper that is running (Claude Code or Codex holds the Flow MCP bridge open) is renamed out of the way:
/// Windows lets a running program be renamed but not replaced. One that is not running is left for the installer.
fn set_helpers_aside(app_dir: &Path) -> Vec<String> {
    let mut moved = Vec::new();
    for helper in HELPERS {
        let exe = app_dir.join(format!("{helper}.exe"));
        if !in_use(&exe) {
            continue;
        }
        let aside = app_dir.join(format!("{helper}.exe{SET_ASIDE}"));
        let _ = std::fs::remove_file(&aside);
        match std::fs::rename(&exe, &aside) {
            Ok(()) => moved.push(helper.to_string()),
            Err(e) => log::warn!("{helper}.exe is in use and could not be set aside ({e}); the installer may ask to close it"),
        }
    }
    moved
}

fn put_back(app_dir: &Path, moved: &[String]) {
    for helper in moved {
        let _ = std::fs::rename(app_dir.join(format!("{helper}.exe{SET_ASIDE}")), app_dir.join(format!("{helper}.exe")));
    }
}

/// The program is running (or held open) so that it cannot be replaced: Windows refuses to open a running
/// program for writing with "in use". Opening it for writing changes nothing; it is closed at once.
fn in_use(path: &Path) -> bool {
    match OpenOptions::new().write(true).share_mode(0x7).open(path) {
        Ok(_) => false,
        Err(e) => e.raw_os_error() == Some(SHARING_VIOLATION),
    }
}

/// At the start after an update: a helper set aside is removed once the new one is there, or put back when the
/// install did not finish. One still held by another app is removed at a later start.
pub fn tidy_helpers(app_dir: &Path) {
    for helper in HELPERS {
        let (exe, aside) = (app_dir.join(format!("{helper}.exe")), app_dir.join(format!("{helper}.exe{SET_ASIDE}")));
        match installer::tidy(exe.exists(), aside.exists()) {
            Tidy::RemoveOld => {
                let _ = std::fs::remove_file(&aside);
            }
            Tidy::PutBack => {
                if let Err(e) = std::fs::rename(&aside, &exe) {
                    log::warn!("{helper}.exe could not be put back after an update that did not finish: {e}");
                }
            }
            Tidy::Nothing => {}
        }
    }
}
