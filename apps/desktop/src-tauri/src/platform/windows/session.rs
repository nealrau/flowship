//! Whether the person is at this PC, as plain logic (idea 1, L13): the
//! always-on wake word listener runs only while they are. Standard library
//! only, so check 9.1 runs these tests on the Mac; `presence` reads the
//! values from Windows (not verified on hardware).
//!
//! The Mac's rule is "unlocked, on the console, and the display awake". The
//! Windows reading of it:
//! - unlocked: the session's lock state (`WTSQuerySessionInformationW`,
//!   `WTSSessionInfoEx`, `SessionFlags`). An unknown lock state counts as
//!   locked, so the listener never runs while FlowShip cannot tell.
//! - this session is in use: its connection state is active. A user who
//!   switched to another account, or whose Remote Desktop window was closed,
//!   leaves a disconnected session behind.
//! - the display: when this is the console session, the console display is
//!   not off. A Remote Desktop session has no console display of its own, so
//!   there only the first two count. Until Windows has said what the display
//!   is, it does not count against the person.

/// The first build of Windows 10.
pub const WINDOWS_10_FIRST_BUILD: u32 = 10240;

/// Whether the lock flag below can be read as documented here: Windows 10 or later, which FlowShip needs.
/// Windows 7 (and Server 2008 R2) report it the other way round, so on an older Windows FlowShip cannot tell
/// a locked screen and the wake word stays off. `major` is the registry's `CurrentMajorVersionNumber`, which
/// only Windows 10 and later have; `build` is `CurrentBuildNumber`, which every version has.
pub fn lock_flag_readable(major: Option<u32>, build: Option<u32>) -> bool {
    match (major, build) {
        (Some(major), _) => major >= 10,
        (None, Some(build)) => build >= WINDOWS_10_FIRST_BUILD,
        (None, None) => false,
    }
}

/// `WTS_CONNECTSTATE_CLASS`: the session is in use (a user is signed in and connected).
pub const WTS_ACTIVE: i32 = 0;
/// `SessionFlags` of `WTSINFOEX_LEVEL1_W` (Windows 8 and later; Windows 7 had the two reversed, and FlowShip
/// needs Windows 10 or later for WebView2).
pub const WTS_SESSIONSTATE_LOCK: i32 = 0;
pub const WTS_SESSIONSTATE_UNLOCK: i32 = 1;

/// What the console display is doing (`GUID_CONSOLE_DISPLAY_STATE`'s data).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    On,
    /// Dimmed before it turns off: the person may still be there.
    Dimmed,
    Off,
    /// Windows has not said yet.
    Unknown,
}

impl Display {
    /// The display state from the notification's data (0 off, 1 on, 2 dimmed).
    pub fn from_data(data: u32) -> Display {
        match data {
            0 => Display::Off,
            1 => Display::On,
            2 => Display::Dimmed,
            _ => Display::Unknown,
        }
    }

    /// The value kept between notifications.
    pub fn code(self) -> u8 {
        match self {
            Display::Off => 0,
            Display::On => 1,
            Display::Dimmed => 2,
            Display::Unknown => 255,
        }
    }

    pub fn from_code(code: u8) -> Display {
        match code {
            0 => Display::Off,
            1 => Display::On,
            2 => Display::Dimmed,
            _ => Display::Unknown,
        }
    }
}

/// What Windows says about this process's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    /// `WTS_CONNECTSTATE_CLASS`.
    pub state: i32,
    /// `SessionFlags`: lock, unlock, or unknown (any other value).
    pub flags: i32,
    /// This session is the one on the PC's own screen and keyboard (not Remote Desktop).
    pub on_console: bool,
}

/// The lock state from `SessionFlags`: Some(true) locked, Some(false) unlocked, None unknown.
pub fn locked(flags: i32) -> Option<bool> {
    match flags {
        WTS_SESSIONSTATE_LOCK => Some(true),
        WTS_SESSIONSTATE_UNLOCK => Some(false),
        _ => None,
    }
}

/// The person is at the computer: the session could be read, is in use and unlocked, and (on the console)
/// its display is not off. Anything FlowShip cannot read counts as away, except a display that has not been
/// reported yet.
pub fn present(session: Option<Session>, display: Display) -> bool {
    let Some(session) = session else { return false };
    if session.state != WTS_ACTIVE || locked(session.flags) != Some(false) {
        return false;
    }
    !(session.on_console && display == Display::Off)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_console(flags: i32) -> Option<Session> {
        Some(Session { state: WTS_ACTIVE, flags, on_console: true })
    }

    #[test]
    fn session_unlocked_and_in_use_is_present() {
        assert!(present(at_console(WTS_SESSIONSTATE_UNLOCK), Display::On));
        assert!(present(at_console(WTS_SESSIONSTATE_UNLOCK), Display::Dimmed), "a dimmed display is not away yet");
        assert!(present(at_console(WTS_SESSIONSTATE_UNLOCK), Display::Unknown), "no display report yet does not count against the person");
    }

    #[test]
    fn session_locked_or_unknown_lock_is_away() {
        assert!(!present(at_console(WTS_SESSIONSTATE_LOCK), Display::On), "the lock screen is up");
        assert!(!present(at_console(-1), Display::On), "WTS_SESSIONSTATE_UNKNOWN: cannot tell, so away");
        assert!(!present(at_console(7), Display::On));
        assert!(!present(None, Display::On), "the session could not be read");
    }

    #[test]
    fn session_switched_out_or_disconnected_is_away() {
        // WTSConnected 1, WTSDisconnected 4 (switched to another account, Remote Desktop window closed), WTSIdle 5.
        for state in [1, 4, 5] {
            assert!(!present(Some(Session { state, flags: WTS_SESSIONSTATE_UNLOCK, on_console: true }), Display::On), "state {state}");
        }
    }

    #[test]
    fn session_display_off_counts_only_on_the_console() {
        assert!(!present(at_console(WTS_SESSIONSTATE_UNLOCK), Display::Off), "the screen went dark at the PC");
        let remote = Session { state: WTS_ACTIVE, flags: WTS_SESSIONSTATE_UNLOCK, on_console: false };
        assert!(present(Some(remote), Display::Off), "over Remote Desktop the PC's own screen says nothing about the person");
        assert!(!present(Some(Session { flags: WTS_SESSIONSTATE_LOCK, ..remote }), Display::On));
    }

    #[test]
    fn session_lock_flag_is_read_only_on_windows_10_or_later() {
        assert!(lock_flag_readable(Some(10), Some(19045)), "Windows 10");
        assert!(lock_flag_readable(Some(10), Some(22631)), "Windows 11 reports major version 10 too");
        assert!(lock_flag_readable(None, Some(10240)), "the first Windows 10 build, read from the build alone");
        assert!(!lock_flag_readable(None, Some(7601)), "Windows 7: the flag is reversed there");
        assert!(!lock_flag_readable(None, Some(9600)), "Windows 8.1");
        assert!(!lock_flag_readable(Some(6), Some(9600)));
        assert!(!lock_flag_readable(None, None), "a version that cannot be read");
    }

    #[test]
    fn session_display_codes_round_trip() {
        for d in [Display::On, Display::Dimmed, Display::Off, Display::Unknown] {
            assert_eq!(Display::from_code(d.code()), d);
        }
        assert_eq!(Display::from_data(0), Display::Off);
        assert_eq!(Display::from_data(1), Display::On);
        assert_eq!(Display::from_data(2), Display::Dimmed);
        assert_eq!(Display::from_data(9), Display::Unknown);
        assert_eq!(locked(0), Some(true));
        assert_eq!(locked(1), Some(false));
        assert_eq!(locked(-1), None);
    }
}
