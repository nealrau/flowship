//! Where Flow's cursor points in Watch mode: the frame of the frontmost
//! ordinary window that is not FlowShip's own. macOS reads window bounds from
//! the window server list (no permission is needed for bounds); other systems
//! return None and the cursor parks near the top of the screen instead.
//!
//! This belongs in the platform layer; it lives here until the platform layer
//! gains a window-frame helper, so that layer stays with its owner.

use super::types::Rect;

/// Windows smaller than this on either side (status items, tool tips,
/// toolbars and strips) are not targets.
#[cfg(target_os = "macos")]
const MIN_SIDE: f64 = 150.0;

#[cfg(target_os = "macos")]
pub fn front_window_frame() -> Option<Rect> {
    use core_foundation::base::{CFType, CFTypeRef, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::window::{copy_window_info, kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly, kCGWindowOwnerPID};
    use std::ffi::c_void;

    fn value(dict: &CFDictionary, key: *const c_void) -> Option<CFType> {
        let raw: *const c_void = *dict.find(key)?;
        if raw.is_null() {
            return None;
        }
        // SAFETY: values in a window-info dictionary are CF objects owned by the dictionary;
        // the get rule retains them for the lifetime of the wrapper.
        Some(unsafe { CFType::wrap_under_get_rule(raw as CFTypeRef) })
    }
    fn number(dict: &CFDictionary, key: *const c_void) -> Option<f64> {
        value(dict, key)?.downcast::<CFNumber>()?.to_f64()
    }
    // SAFETY: these are constant CFString keys exported by CoreGraphics.
    let key = |k: CFStringRef| unsafe { CFString::wrap_under_get_rule(k) };
    let (layer_key, pid_key, bounds_key) = unsafe { (key(kCGWindowLayer), key(kCGWindowOwnerPID), key(kCGWindowBounds)) };
    let names = [CFString::from_static_string("X"), CFString::from_static_string("Y"), CFString::from_static_string("Width"), CFString::from_static_string("Height")];
    let own_pid = f64::from(std::process::id());

    // Front to back, on screen only.
    let list = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID)?;
    for item in list.iter() {
        let raw: *const c_void = *item;
        // SAFETY: each entry of the window list is a CFDictionary owned by the list.
        let Some(dict) = (unsafe { CFType::wrap_under_get_rule(raw as CFTypeRef) }).downcast::<CFDictionary>() else { continue };
        if number(&dict, layer_key.as_concrete_TypeRef() as *const c_void) != Some(0.0) {
            continue;
        }
        if number(&dict, pid_key.as_concrete_TypeRef() as *const c_void) == Some(own_pid) {
            continue;
        }
        let Some(bounds) = value(&dict, bounds_key.as_concrete_TypeRef() as *const c_void).and_then(|b| b.downcast::<CFDictionary>()) else { continue };
        let parts: Vec<Option<f64>> = names.iter().map(|n| number(&bounds, n.as_concrete_TypeRef() as *const c_void)).collect();
        if let [Some(x), Some(y), Some(width), Some(height)] = parts[..]
            && width >= MIN_SIDE
            && height >= MIN_SIDE
        {
            return Some(Rect { x, y, width, height });
        }
    }
    None
}

/// Windows: the frontmost ordinary window by z-order (idea 9, `platform::windows`).
#[cfg(target_os = "windows")]
pub fn front_window_frame() -> Option<Rect> {
    let (x, y, width, height) = crate::platform::windows::front_window_frame(150.0)?;
    Some(Rect { x, y, width, height })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn front_window_frame() -> Option<Rect> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn reading_the_window_list_never_fails() {
        // There may be no window at all on a build machine; only the call itself is checked.
        if let Some(frame) = super::front_window_frame() {
            assert!(frame.width >= 150.0 && frame.height >= 150.0);
        }
    }
}
