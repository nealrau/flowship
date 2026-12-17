//! The window server's list of windows, front to back (`flowship --layers`).
//!
//! CGWindowListCopyWindowInfo needs no permission for what is read here: the
//! owner's name and pid, the layer (window level), the bounds and whether the
//! window is on screen. Window titles are not read.

use core_foundation::base::TCFType;
use core_graphics::window::{copy_window_info, kCGNullWindowID, kCGWindowListExcludeDesktopElements, kCGWindowListOptionAll, kCGWindowListOptionOnScreenOnly};
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
use objc2_foundation::NSString;

use super::super::WindowRow;
use super::ffi;

/// Every window the window server lists, front to back: only those on screen
/// in the current Spaces, or all of them (hidden ones too).
pub(crate) fn window_list(on_screen_only: bool) -> Vec<WindowRow> {
    let options = if on_screen_only { kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements } else { kCGWindowListOptionAll };
    let Some(list) = copy_window_info(options, kCGNullWindowID) else { return Vec::new() };
    autoreleasepool(|_| {
        // SAFETY: a CFArray of CFDictionary is toll-free bridged to NSArray of
        // NSDictionary; the array lives until `list` is dropped, after this block.
        unsafe {
            let array: &AnyObject = &*(list.as_concrete_TypeRef() as *const AnyObject);
            let count: usize = msg_send![array, count];
            (0..count)
                .filter_map(|i| {
                    let item: *mut AnyObject = msg_send![array, objectAtIndex: i];
                    item.as_ref().map(|dict| row_of(dict))
                })
                .collect()
        }
    })
}

/// The name and pid of the app in front.
pub(crate) fn front_app() -> Option<(String, i32)> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some((app.localizedName().map(|n| n.to_string()).unwrap_or_default(), app.processIdentifier()))
    })
}

/// Brings the app `pid` forward again (its own key window and focused field, as it left them). After a Watch
/// task, for the app the person was in (`agent::give_back_front`). Never FlowShip: the caller checks.
pub(crate) fn bring_back(pid: i32) -> bool {
    autoreleasepool(|_| NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|a| a.activateWithOptions(NSApplicationActivationOptions::empty())))
}

/// The main display's bounds, in points from its top-left.
pub(crate) fn main_display() -> (f64, f64, f64, f64) {
    // SAFETY: plain display queries.
    let b = unsafe { ffi::CGDisplayBounds(ffi::CGMainDisplayID()) };
    (b.origin.x, b.origin.y, b.size.width, b.size.height)
}

/// SAFETY: `dict` is an NSDictionary from the window list.
unsafe fn row_of(dict: &AnyObject) -> WindowRow {
    // SAFETY: as the function's contract; every value read is an NSNumber,
    // an NSString or an NSDictionary of NSNumbers, or missing (nil).
    unsafe {
        let bounds = value(dict, "kCGWindowBounds");
        WindowRow {
            number: number(value(dict, "kCGWindowNumber")) as u32,
            owner: string(value(dict, "kCGWindowOwnerName")),
            pid: number(value(dict, "kCGWindowOwnerPID")) as i32,
            layer: number(value(dict, "kCGWindowLayer")) as i64,
            alpha: if value(dict, "kCGWindowAlpha").is_null() { 1.0 } else { number(value(dict, "kCGWindowAlpha")) },
            on_screen: number(value(dict, "kCGWindowIsOnscreen")) != 0.0,
            x: bounds.as_ref().map(|b| number(value(b, "X"))).unwrap_or_default(),
            y: bounds.as_ref().map(|b| number(value(b, "Y"))).unwrap_or_default(),
            width: bounds.as_ref().map(|b| number(value(b, "Width"))).unwrap_or_default(),
            height: bounds.as_ref().map(|b| number(value(b, "Height"))).unwrap_or_default(),
        }
    }
}

/// SAFETY: `dict` is an NSDictionary.
unsafe fn value(dict: &AnyObject, key: &str) -> *mut AnyObject {
    let key = NSString::from_str(key);
    // SAFETY: -objectForKey: on an NSDictionary; nil when the key is missing.
    unsafe { msg_send![dict, objectForKey: &*key] }
}

/// SAFETY: `value` is nil or an NSNumber.
unsafe fn number(value: *mut AnyObject) -> f64 {
    match unsafe { value.as_ref() } {
        // SAFETY: -doubleValue exists on NSNumber.
        Some(v) => unsafe { msg_send![v, doubleValue] },
        None => 0.0,
    }
}

/// SAFETY: `value` is nil or an NSString.
unsafe fn string(value: *mut AnyObject) -> String {
    match unsafe { value.as_ref() } {
        Some(v) => {
            // SAFETY: -UTF8String on an NSString; the bytes live while the string does.
            let bytes: *const std::ffi::c_char = unsafe { msg_send![v, UTF8String] };
            if bytes.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(bytes) }.to_string_lossy().into_owned() }
        }
        None => String::new(),
    }
}
