//! Raw C declarations for the macOS functions FlowShip calls directly.
//!
//! Only plain C entry points live here (CoreGraphics events, Carbon text input
//! sources, CoreServices key translation, CoreFoundation preferences, IOKit
//! access checks, libdispatch, dlopen). Objective-C APIs go through `objc2`
//! and the Accessibility C API goes through `accessibility-sys`.
//!
//! Every declaration matches the macOS 27.2 SDK headers. Callers own the
//! safety reasoning; each call site carries a `SAFETY` comment.

#![allow(non_upper_case_globals, non_snake_case, dead_code)]

use std::ffi::{c_char, c_int, c_void};

use core_foundation::string::CFStringRef;

pub(crate) type CFTypeRef = *const c_void;
pub(crate) type CFMachPortRef = *mut c_void;
pub(crate) type CGEventRef = *mut c_void;
pub(crate) type CGEventSourceRef = *mut c_void;
pub(crate) type CGEventTapProxy = *mut c_void;
pub(crate) type CGEventMask = u64;
pub(crate) type CGEventFlags = u64;
pub(crate) type CGDirectDisplayID = u32;

/// `CGEventTapCallBack`: returns the event to pass it on, or NULL to drop it.
pub(crate) type CGEventTapCallBack = unsafe extern "C" fn(CGEventTapProxy, u32, CGEventRef, *mut c_void) -> CGEventRef;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CGSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

/* ------------------------------------------------- CoreGraphics constants */

// CGEventTapLocation
pub(crate) const kCGHIDEventTap: u32 = 0;
pub(crate) const kCGSessionEventTap: u32 = 1;
// CGEventTapPlacement
pub(crate) const kCGHeadInsertEventTap: u32 = 0;
// CGEventTapOptions
pub(crate) const kCGEventTapOptionDefault: u32 = 0;

// CGEventType
pub(crate) const kCGEventLeftMouseDown: u32 = 1;
pub(crate) const kCGEventRightMouseDown: u32 = 3;
pub(crate) const kCGEventOtherMouseDown: u32 = 25;
pub(crate) const kCGEventKeyDown: u32 = 10;
pub(crate) const kCGEventKeyUp: u32 = 11;
pub(crate) const kCGEventFlagsChanged: u32 = 12;
pub(crate) const kCGEventTapDisabledByTimeout: u32 = 0xFFFF_FFFE;
pub(crate) const kCGEventTapDisabledByUserInput: u32 = 0xFFFF_FFFF;

// CGEventField
pub(crate) const kCGKeyboardEventAutorepeat: u32 = 8;
pub(crate) const kCGKeyboardEventKeycode: u32 = 9;
pub(crate) const kCGEventSourceUserData: u32 = 42;

// CGEventSourceStateID
pub(crate) const kCGEventSourceStateCombinedSessionState: i32 = 0;
pub(crate) const kCGEventSourceStateHIDSystemState: i32 = 1;

// CGEventFilterMask and CGEventSuppressionState (CGRemoteOperation.h)
pub(crate) const kCGEventFilterMaskPermitLocalMouseEvents: u32 = 0x1;
pub(crate) const kCGEventFilterMaskPermitSystemDefinedEvents: u32 = 0x4;
pub(crate) const kCGEventSuppressionStateSuppressionInterval: u32 = 0;

// CGEventFlags (IOLLEvent.h NX_* masks)
pub(crate) const kCGEventFlagMaskShift: u64 = 0x0002_0000;
pub(crate) const kCGEventFlagMaskControl: u64 = 0x0004_0000;
pub(crate) const kCGEventFlagMaskAlternate: u64 = 0x0008_0000;
pub(crate) const kCGEventFlagMaskCommand: u64 = 0x0010_0000;
pub(crate) const kCGEventFlagMaskSecondaryFn: u64 = 0x0080_0000;
pub(crate) const NX_DEVICELCTLKEYMASK: u64 = 0x01;
pub(crate) const NX_DEVICELSHIFTKEYMASK: u64 = 0x02;
pub(crate) const NX_DEVICERSHIFTKEYMASK: u64 = 0x04;
pub(crate) const NX_DEVICERCTLKEYMASK: u64 = 0x2000;
pub(crate) const NX_DEVICELCMDKEYMASK: u64 = 0x08;
pub(crate) const NX_DEVICERCMDKEYMASK: u64 = 0x10;
pub(crate) const NX_DEVICELALTKEYMASK: u64 = 0x20;
pub(crate) const NX_DEVICERALTKEYMASK: u64 = 0x40;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CGEventTapCreate(tap: u32, place: u32, options: u32, events_of_interest: CGEventMask, callback: CGEventTapCallBack, user_info: *mut c_void) -> CFMachPortRef;
    pub(crate) fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    pub(crate) fn CGEventTapIsEnabled(tap: CFMachPortRef) -> bool;
    pub(crate) fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    pub(crate) fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    pub(crate) fn CGEventGetFlags(event: CGEventRef) -> CGEventFlags;
    pub(crate) fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
    pub(crate) fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    pub(crate) fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    pub(crate) fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, virtual_key: u16, key_down: bool) -> CGEventRef;
    pub(crate) fn CGEventPost(tap: u32, event: CGEventRef);
    pub(crate) fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    pub(crate) fn CGEventSourceSetUserData(source: CGEventSourceRef, user_data: i64);
    pub(crate) fn CGEventSourceSetLocalEventsFilterDuringSuppressionState(source: CGEventSourceRef, filter: u32, state: u32);
    pub(crate) fn CGEventSourceFlagsState(state_id: i32) -> CGEventFlags;
    pub(crate) fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
    pub(crate) fn CGPreflightListenEventAccess() -> bool;
    pub(crate) fn CGPreflightScreenCaptureAccess() -> bool;
    pub(crate) fn CGRequestScreenCaptureAccess() -> bool;
    pub(crate) fn CGRequestListenEventAccess() -> bool;
    pub(crate) fn CGPreflightPostEventAccess() -> bool;
    pub(crate) fn CGGetDisplaysWithPoint(point: CGPoint, max_displays: u32, displays: *mut CGDirectDisplayID, matching_display_count: *mut u32) -> i32;
    pub(crate) fn CGDisplayBounds(display: CGDirectDisplayID) -> CGRect;
    pub(crate) fn CGMainDisplayID() -> CGDirectDisplayID;
}

/* ------------------------------------------- Carbon (HIToolbox) and friends */

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    /// `Boolean` (unsigned char): non-zero when any process has Secure Event Input on.
    pub(crate) fn IsSecureEventInputEnabled() -> u8;
    /// Copy rule: the caller releases the returned `TISInputSourceRef`.
    pub(crate) fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
    /// Get rule: returns a `CFDataRef` owned by the input source.
    pub(crate) fn TISGetInputSourceProperty(source: *mut c_void, key: CFStringRef) -> *mut c_void;
    pub(crate) static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
    pub(crate) fn LMGetKbdType() -> u8;
}

// UCKeyTranslate constants (UnicodeUtilities.h)
pub(crate) const kUCKeyActionDown: u16 = 0;
pub(crate) const kUCKeyTranslateNoDeadKeysMask: u32 = 1;
/// `(cmdKey >> 8) & 0xFF`: the Command bit in UCKeyTranslate's modifier state.
pub(crate) const UC_COMMAND_MODIFIER: u32 = 1;

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn UCKeyTranslate(
        key_layout: *const c_void,
        virtual_key_code: u16,
        key_action: u16,
        modifier_key_state: u32,
        keyboard_type: u32,
        key_translate_options: u32,
        dead_key_state: *mut u32,
        max_string_length: usize,
        actual_string_length: *mut usize,
        unicode_string: *mut u16,
    ) -> i32;
}

/* ------------------------------------------------ CoreFoundation and IOKit */

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    /// Copy rule: the caller releases the returned value (may be NULL).
    pub(crate) fn CFPreferencesCopyAppValue(key: CFStringRef, application_id: CFStringRef) -> CFTypeRef;
    pub(crate) fn CFPreferencesAppSynchronize(application_id: CFStringRef) -> u8;
    /// `CFPreferencesSetValue` for one user and host (NULL value removes the key).
    pub(crate) fn CFPreferencesSetValue(key: CFStringRef, value: CFTypeRef, application_id: CFStringRef, user_name: CFStringRef, host_name: CFStringRef);
    pub(crate) fn CFPreferencesSynchronize(application_id: CFStringRef, user_name: CFStringRef, host_name: CFStringRef) -> u8;
    pub(crate) static kCFPreferencesCurrentUser: CFStringRef;
    pub(crate) static kCFPreferencesAnyHost: CFStringRef;
}

// IOHIDRequestType and IOHIDAccessType (IOKit/hidsystem/IOHIDLib.h)
pub(crate) const kIOHIDRequestTypeListenEvent: u32 = 1;
pub(crate) const kIOHIDAccessTypeGranted: u32 = 0;
pub(crate) const kIOHIDAccessTypeDenied: u32 = 1;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn IOHIDCheckAccess(request_type: u32) -> u32;
    pub(crate) fn IOHIDRequestAccess(request_type: u32) -> bool;
}

/* --------------------------------------------------- libSystem (dispatch, dl) */

pub(crate) const RTLD_LAZY: c_int = 0x1;

unsafe extern "C" {
    /// The main dispatch queue object. Only its address is ever used
    /// (`dispatch_get_main_queue()` is a macro for `&_dispatch_main_q`).
    static _dispatch_main_q: u8;
    pub(crate) fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: unsafe extern "C" fn(*mut c_void));
    pub(crate) fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    pub(crate) fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// `dispatch_get_main_queue()`. Only the address of the libdispatch main queue
/// object is taken (a safe operation); it is never read or written from Rust.
pub(crate) fn main_queue() -> *const c_void {
    (&raw const _dispatch_main_q).cast::<c_void>()
}
