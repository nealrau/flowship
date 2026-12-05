//! Whether the person is at this PC (idea 1, L13; not verified on hardware):
//! the always-on wake word listener and a heard request act only while they
//! are. The rule is plain logic in `session`; this module asks Windows.
//!
//! - The session: `WTSQuerySessionInformationW` with `WTSSessionInfoEx`, the
//!   documented query of a session's connection and lock state, asked for
//!   this process's own session each time (the listener asks about ten times a
//!   second; the call is a local query with no window or message loop).
//! - The console: `WTSGetActiveConsoleSessionId`, so a Remote Desktop session
//!   is not judged by the PC's own screen.
//! - The display: a power setting notification for
//!   `GUID_CONSOLE_DISPLAY_STATE`, registered once on the first question,
//!   with a callback that keeps the last state. Windows sends the current
//!   state right after the registration.
//!
//! wtsapi32 and the two kernel32 session functions are declared here: the
//! `windows` crate features enabled for the app do not include them.

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use ::windows::Win32::Foundation::HANDLE;
use ::windows::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING, PowerSettingRegisterNotification};
use ::windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};
use ::windows::core::GUID;

use super::session::{Display, Session, lock_flag_readable, present};

/// `GUID_CONSOLE_DISPLAY_STATE` (winnt.h): the console display is off (0), on (1) or dimmed (2).
const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
/// `WTS_CURRENT_SESSION`: the session of the calling process.
const WTS_CURRENT_SESSION: u32 = u32::MAX;
/// `WTSSessionInfoEx` in `WTS_INFO_CLASS`.
const WTS_SESSION_INFO_EX: i32 = 25;
/// `WTSGetActiveConsoleSessionId` when no session is attached to the console.
const NO_CONSOLE_SESSION: u32 = u32::MAX;

/// `WTSINFOEX_LEVEL1_W`. The `LARGE_INTEGER` times align it to 8 bytes, as in C. Every field is declared so
/// the size and layout are Windows' own; only the first three are read.
#[repr(C)]
#[allow(dead_code)]
struct WtsInfoExLevel1 {
    session_id: u32,
    session_state: i32,
    session_flags: i32,
    win_station_name: [u16; 33],
    user_name: [u16; 21],
    domain_name: [u16; 18],
    logon_time: i64,
    connect_time: i64,
    disconnect_time: i64,
    last_input_time: i64,
    current_time: i64,
    incoming_bytes: u32,
    outgoing_bytes: u32,
    incoming_frames: u32,
    outgoing_frames: u32,
    incoming_compressed_bytes: u32,
    outgoing_compressed_bytes: u32,
}

/// `WTSINFOEXW`: a level and a union whose only member is level 1.
#[repr(C)]
struct WtsInfoEx {
    level: u32,
    data: WtsInfoExLevel1,
}

#[link(name = "wtsapi32")]
unsafe extern "system" {
    fn WTSQuerySessionInformationW(server: *mut c_void, session: u32, class: i32, buffer: *mut *mut u16, bytes: *mut u32) -> i32;
    fn WTSFreeMemory(memory: *mut c_void);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn WTSGetActiveConsoleSessionId() -> u32;
}

/// The last console display state Windows reported (`Display::code`).
static DISPLAY: AtomicU8 = AtomicU8::new(255);

/// Windows can tell whether the person is here: the session query and the display notification, on Windows 10
/// or later. On an older Windows the lock flag reads the other way round (Windows 7), so it cannot, and the
/// always-on wake word cannot be turned on there (`listen::can_listen`).
pub(crate) fn user_presence_known() -> bool {
    static READABLE: OnceLock<bool> = OnceLock::new();
    *READABLE.get_or_init(|| {
        let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let build = super::util::reg_string(::windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber").and_then(|b| b.trim().parse::<u32>().ok());
        lock_flag_readable(super::hardware::reg_dword(key, "CurrentMajorVersionNumber"), build)
    })
}

/// The session is unlocked and in use, and its screen (at the PC itself) is not off. Where the lock cannot be
/// read (an older Windows), the person counts as away.
pub(crate) fn user_present() -> bool {
    if !user_presence_known() {
        return false;
    }
    watch_display();
    present(this_session(), Display::from_code(DISPLAY.load(Ordering::Relaxed)))
}

/// This process's session as Windows describes it, or None when it cannot be read.
fn this_session() -> Option<Session> {
    let mut buffer: *mut u16 = std::ptr::null_mut();
    let mut bytes = 0u32;
    // SAFETY: the local server (null), this process's session, and valid out pointers; the buffer is freed below.
    let ok = unsafe { WTSQuerySessionInformationW(std::ptr::null_mut(), WTS_CURRENT_SESSION, WTS_SESSION_INFO_EX, &mut buffer, &mut bytes) } != 0;
    if !ok || buffer.is_null() {
        return None;
    }
    let read = (bytes as usize >= std::mem::size_of::<WtsInfoEx>()).then(|| {
        // SAFETY: Windows wrote a WTSINFOEXW of at least this size at `buffer`, aligned for it (its allocator).
        let info = unsafe { &*(buffer as *const WtsInfoEx) };
        (info.level == 1).then_some((info.data.session_id, info.data.session_state, info.data.session_flags))
    });
    // SAFETY: allocated by WTSQuerySessionInformationW, freed once.
    unsafe { WTSFreeMemory(buffer.cast()) };
    let (id, state, flags) = read.flatten()?;
    // SAFETY: plain query.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    Some(Session { state, flags, on_console: console != NO_CONSOLE_SESSION && console == id })
}

/// Registers once for the console display's state. A failed registration leaves it unknown, which does not
/// count against the person (the lock and session checks still hold).
fn watch_display() {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    REGISTERED.get_or_init(|| {
        // Lives for the whole process, as the registration does.
        let params: &'static mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power_setting), Context: std::ptr::null_mut() }));
        let mut handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: a static GUID, a parameters block that is never freed, and a valid out pointer.
        let status = unsafe { PowerSettingRegisterNotification(&GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_CALLBACK, HANDLE((params as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast()), &mut handle) };
        if status.is_err() {
            log::warn!("presence: the display state is not reported ({status:?}); only the lock screen counts");
            return false;
        }
        true
    });
}

/// Windows calls this when the console display turns on, off or dims (and once right after registering).
unsafe extern "system" fn on_power_setting(_context: *const c_void, kind: u32, setting: *const c_void) -> u32 {
    if kind == PBT_POWERSETTINGCHANGE && !setting.is_null() {
        // SAFETY: for PBT_POWERSETTINGCHANGE, `setting` points at a POWERBROADCAST_SETTING whose data follows it.
        let header = unsafe { &*(setting as *const POWERBROADCAST_SETTING) };
        if header.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && header.DataLength as usize >= std::mem::size_of::<u32>() {
            // SAFETY: DataLength bytes of data start at `Data`; four of them are there.
            let data = unsafe { std::ptr::read_unaligned(header.Data.as_ptr() as *const u32) };
            DISPLAY.store(Display::from_data(data).code(), Ordering::Relaxed);
        }
    }
    0
}
