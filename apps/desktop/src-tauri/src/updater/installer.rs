//! The Windows install's rules (idea 15 on Windows, W42), apart from Windows so they are tested on the Mac.
//! `windows.rs` does the work: it writes the verified installer, holds it so nothing can change it, sets aside
//! the helper programs another app still runs, starts the installer, and FlowShip quits.
//!
//! The installer is the NSIS setup program FlowShip ships (per user, `installMode: currentUser`), started
//! the way the updater plugin starts it in passive mode: `/P` shows only a progress bar and asks nothing,
//! `/UPDATE` tells it this is an update, `/R` starts FlowShip again when it is done, `/ARGS` passes no
//! arguments to it. Windows asks nothing either: the installer needs no administrator, and a file
//! FlowShip wrote itself carries no download mark for SmartScreen to ask about.

/// The arguments the installer is started with (the updater plugin's for `installMode: passive`, with a restart).
pub const ARGS: [&str; 4] = ["/P", "/UPDATE", "/R", "/ARGS"];

/// The helper programs FlowShip ships beside its own: another app may be running one (Claude Code runs the
/// Flow MCP bridge), and Windows does not let the installer replace a program that runs.
pub const HELPERS: [&str; 2] = ["flowship-mcp", "flowship-voice"];

/// A helper set aside before the install carries this after its name, until the next start removes it.
pub const SET_ASIDE: &str = ".replaced";

/// The installer's file name in the update folder. It starts like the engine's own files
/// (`update-<version>-<target>`), so the engine's tidying keeps it while it is wanted and removes it after.
pub fn file_name(version: &str, target: &str) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect::<String>();
    format!("update-{}-{}-setup.exe", clean(version), clean(target))
}

/// The bytes are a Windows program: an "MZ" header whose PE offset points at a "PE\0\0" signature. A package
/// that verifies but is not a program (an archive, an old updater format) is never started.
pub fn is_windows_program(bytes: &[u8]) -> bool {
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return false;
    }
    let offset = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    offset >= 0x40 && bytes.get(offset..offset.saturating_add(4)) == Some(&b"PE\0\0"[..])
}

/// What the next start does with a helper and its set-aside copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tidy {
    /// The install wrote the new helper: the old one goes (when the app that ran it has let go of it).
    RemoveOld,
    /// The install did not finish and the helper is missing: the set-aside one comes back, so nothing is lost.
    PutBack,
    Nothing,
}

/// The next start's answer for one helper, from what is in the app's folder.
pub fn tidy(helper_there: bool, set_aside_there: bool) -> Tidy {
    match (helper_there, set_aside_there) {
        (true, true) => Tidy::RemoveOld,
        (false, true) => Tidy::PutBack,
        _ => Tidy::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest shape of a Windows program: "MZ", the PE offset at 0x3c, and the PE signature there.
    fn program(offset: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x200];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&offset.to_le_bytes());
        if let Some(at) = bytes.get_mut(offset as usize..offset as usize + 4) {
            at.copy_from_slice(b"PE\0\0");
        }
        bytes
    }

    #[test]
    fn updater_windows_only_a_windows_program_is_started() {
        assert!(is_windows_program(&program(0x80)));
        assert!(is_windows_program(&program(0x40)));
        // A zip (the old updater format), a Mac archive, text, and broken headers are not.
        assert!(!is_windows_program(b"PK\x03\x04 a zip, not a program"));
        assert!(!is_windows_program(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0]));
        assert!(!is_windows_program(&[]));
        let mut no_pe = program(0x80);
        no_pe[0x80] = b'X';
        assert!(!is_windows_program(&no_pe));
        assert!(!is_windows_program(&program(0x1000)), "a PE offset past the end");
        assert!(!is_windows_program(&program(0x10)), "a PE offset inside the header");
        let mut not_mz = program(0x80);
        not_mz[0] = b'Z';
        assert!(!is_windows_program(&not_mz));
        // A huge offset never overflows.
        let mut huge = program(0x80);
        huge[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!is_windows_program(&huge));
    }

    #[test]
    fn updater_windows_the_installer_is_passive_per_user_and_starts_flowship_again() {
        assert_eq!(ARGS, ["/P", "/UPDATE", "/R", "/ARGS"]);
        assert!(!ARGS.contains(&"/S"), "passive shows progress, it is not silent");
        let config: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(config["plugins"]["updater"]["windows"]["installMode"], "passive", "the same mode the config names");
        let windows: serde_json::Value = serde_json::from_str(include_str!("../../tauri.windows.conf.json")).unwrap();
        assert_eq!(windows["bundle"]["windows"]["nsis"]["installMode"], "currentUser", "an installer for this user needs no administrator");
    }

    #[test]
    fn updater_windows_the_installer_file_is_named_like_the_engines_files() {
        assert_eq!(file_name("0.2.0", "windows-x86_64-nsis"), "update-0.2.0-windows-x86_64-nsis-setup.exe");
        assert_eq!(file_name("0.2.0-dev.5", "windows-x86_64"), "update-0.2.0-dev.5-windows-x86_64-setup.exe");
        // Nothing in a version can leave the folder or name another file.
        assert_eq!(file_name("..\\..\\x", "windows/x"), "update-.._.._x-windows_x-setup.exe");
    }

    #[test]
    fn updater_windows_a_helper_set_aside_is_removed_or_put_back() {
        assert_eq!(tidy(true, true), Tidy::RemoveOld);
        assert_eq!(tidy(false, true), Tidy::PutBack, "an install that did not finish loses no helper");
        assert_eq!(tidy(true, false), Tidy::Nothing);
        assert_eq!(tidy(false, false), Tidy::Nothing);
        assert_eq!(HELPERS, ["flowship-mcp", "flowship-voice"]);
        // The set-aside name is not a program Windows would start by its name, and it is not one the engine's tidying keeps.
        assert_eq!(SET_ASIDE, ".replaced");
        assert!(!format!("flowship-mcp.exe{SET_ASIDE}").ends_with(".exe"));
    }
}
