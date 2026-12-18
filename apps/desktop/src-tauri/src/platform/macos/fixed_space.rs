//! One window-server Space of FlowShip's own that every overlay lives in, so
//! the overlays hold still while the desktops slide.
//!
//! `canJoinAllSpaces | stationary` keeps an overlay on every Space, but when
//! the person swipes between desktops or into a full-screen app, macOS still
//! draws such a window as part of each sliding Space: the notch surface slid
//! sideways with the menu bar while the camera housing stayed put, so for the
//! length of the swipe there were two notches (owner's screenshot,
//! 2026-12-17). A window in a Space that is always shown at its own absolute
//! level is composited above the sliding desktops instead and never moves.
//! This is what notch apps do (NotchDrop, boring.notch).
//!
//! The Space's level is the overlay window level (102, kCGOverlayWindowLevel):
//! above full-screen apps, the Dock and the menu bar, and below the screen
//! saver and the lock screen's shield, which sit at far higher levels.
//!
//! The SkyLight calls are private, so they are looked up at run time with
//! dlsym. Where any is missing the overlays keep the plain collection
//! behavior and nothing else changes. Main thread only.

use std::ffi::{CStr, c_int, c_void};
use std::sync::OnceLock;

use core_foundation::array::CFArray;
use core_foundation::base::TCFType;
use core_foundation::number::CFNumber;

use super::ffi;

const SKYLIGHT: &CStr = c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
/// Asks for a Space the window server shows over the desktops, not one the
/// person can switch to (and not one Finder draws desktop icons in).
const SPACE_FLAGS: c_int = 1;

type MainConnection = unsafe extern "C" fn() -> c_int;
type SpaceCreate = unsafe extern "C" fn(c_int, c_int, *const c_void) -> u64;
type SpaceSetLevel = unsafe extern "C" fn(c_int, u64, c_int) -> c_int;
type ShowSpaces = unsafe extern "C" fn(c_int, *const c_void) -> c_int;
type AddWindows = unsafe extern "C" fn(c_int, *const c_void, *const c_void) -> c_int;

struct Space {
    connection: c_int,
    id: u64,
    add: AddWindows,
}

static SPACE: OnceLock<Option<Space>> = OnceLock::new();

fn symbol<T>(handle: *mut c_void, name: &CStr) -> Option<T> {
    // SAFETY: dlsym with a handle dlopen returned and a NUL-terminated name;
    // the pointer is only turned into `T`, the function type the SkyLight
    // export has, when it is not null.
    let found = unsafe { ffi::dlsym(handle, name.as_ptr()) };
    if found.is_null() {
        return None;
    }
    // SAFETY: `T` is always one of the `extern "C" fn` types above, pointer sized.
    Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&found) })
}

fn make(level: i64) -> Option<Space> {
    // SAFETY: dlopen of a system framework path; the handle is kept for the life of the app.
    let handle = unsafe { ffi::dlopen(SKYLIGHT.as_ptr(), ffi::RTLD_LAZY) };
    if handle.is_null() {
        log::warn!("overlay space: SkyLight could not be opened; overlays slide with the desktops");
        return None;
    }
    let connection_fn: MainConnection = symbol(handle, c"SLSMainConnectionID")?;
    let create: SpaceCreate = symbol(handle, c"SLSSpaceCreate")?;
    let set_level: SpaceSetLevel = symbol(handle, c"SLSSpaceSetAbsoluteLevel")?;
    let show: ShowSpaces = symbol(handle, c"SLSShowSpaces")?;
    let add: AddWindows = symbol(handle, c"SLSAddWindowsToSpaces")?;
    // SAFETY: each call is the SkyLight export looked up above, called with this
    // process's own connection and plain values or a CFArray it outlives.
    unsafe {
        let connection = connection_fn();
        let id = create(connection, SPACE_FLAGS, std::ptr::null());
        if id == 0 {
            log::warn!("overlay space: the window server made no Space; overlays slide with the desktops");
            return None;
        }
        set_level(connection, id, level as c_int);
        let spaces = CFArray::from_CFTypes(&[CFNumber::from(id as i64)]);
        show(connection, spaces.as_concrete_TypeRef().cast());
        log::info!("overlay space: made Space {id} at level {level}; overlays stay still while the desktops slide");
        Some(Space { connection, id, add })
    }
}

/// Puts the window with this window-server number into FlowShip's fixed Space
/// (made the first time). Doing it again for the same window changes nothing.
/// Main thread only.
pub(crate) fn pin(window_number: isize, level: i64) {
    if window_number <= 0 {
        return;
    }
    let Some(space) = SPACE.get_or_init(|| make(level)) else { return };
    let windows = CFArray::from_CFTypes(&[CFNumber::from(window_number as i64)]);
    let spaces = CFArray::from_CFTypes(&[CFNumber::from(space.id as i64)]);
    // SAFETY: SLSAddWindowsToSpaces with our own connection, a window this
    // process owns, and two CFArrays of CFNumbers that live past the call.
    unsafe {
        (space.add)(space.connection, windows.as_concrete_TypeRef().cast(), spaces.as_concrete_TypeRef().cast());
    }
}
