//! The see-and-act layer on macOS.
//!
//! - Reading: the Accessibility API, most attributes of an element in one
//!   round trip (`AXUIElementCopyMultipleAttributeValues`). Every element gets
//!   a 0.5 s messaging timeout, a walk stops after 2.5 s, and an app that
//!   cannot answer (`kAXErrorCannotComplete`) ends the walk at once.
//! - Acting: accessibility actions and attribute writes; keys and scroll
//!   wheels are posted to the target process with `CGEventPostToPid` and
//!   tagged so FlowShip's own key tap ignores them. The pointer never moves.
//! - Typing into the front app uses FlowShip's dictation insertion
//!   (`platform::insert_text`); into a background app, `AXSelectedText`, then
//!   keystrokes posted to the process. Text for a web page is always typed as
//!   keystrokes: pages only react to key events (an inserted string never
//!   reaches their scripts, which leaves math editors and checked answers empty).
//! - Math in web pages: scripts, roots, and fractions name which child is the
//!   base, the exponent, the index (`AXMathBase`, `AXMathSuperscript`, ...);
//!   the walk records it in `Info::slot` so the text reading gets it right.
//! - Web content: Chrome-family browsers get `AXEnhancedUserInterface` for
//!   ten seconds at a time (left on, it upsets window managers); Electron apps
//!   get `AXManualAccessibility`.

use super::{AppRef, Chord, Frame, Info, Node, Platform, UiaError, WindowRef, menu_title_matches};
use accessibility_sys::{
    AXIsProcessTrusted, AXUIElementCopyActionNames, AXUIElementCopyAttributeValue, AXUIElementCopyAttributeValues, AXUIElementCopyElementAtPosition,
    AXUIElementCopyMultipleAttributeValues, AXUIElementCreateApplication, AXUIElementCreateSystemWide, AXUIElementGetPid, AXUIElementGetTypeID,
    AXUIElementIsAttributeSettable, AXUIElementPerformAction, AXUIElementRef, AXUIElementSetAttributeValue, AXUIElementSetMessagingTimeout, AXValueGetType,
    AXValueGetTypeID, AXValueGetValue, AXValueRef, kAXErrorActionUnsupported, kAXErrorAttributeUnsupported, kAXErrorCannotComplete, kAXErrorInvalidUIElement,
    kAXErrorSuccess, kAXValueTypeCGPoint, kAXValueTypeCGSize,
};
use core_foundation::array::{CFArray, CFArrayGetCount, CFArrayGetValueAtIndex, CFArrayRef};
use core_foundation::base::{CFEqual, CFGetTypeID, CFHash, CFRelease, CFRetain, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use std::collections::HashSet;
use std::ffi::{c_ulong, c_void};
use std::ptr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Per request to the target app.
const REQUEST_TIMEOUT: f32 = 0.5;
/// For one walk of a window.
const WALK_BUDGET: Duration = Duration::from_millis(2_500);
const MAX_DEPTH: usize = 60;
/// How long Chrome-family browsers keep their web tree switched on for Flow.
const ENHANCED_FOR: Duration = Duration::from_secs(10);
/// Matches `platform::macos::keys::SYNTHETIC_EVENT_TAG` ("FLSHIP"): FlowShip's
/// key tap passes events carrying it through untouched.
const SYNTHETIC_EVENT_TAG: i64 = 0x464C_5348_4950;
/// `kCGEventSourceUserData`.
const FIELD_SOURCE_USER_DATA: u32 = 42;
/// `kAXValueTypeAXError`: CopyMultipleAttributeValues' stand-in for a missing value.
const AX_VALUE_ERROR: u32 = 5;
/// Characters per keystroke event when typing (the event holds up to 20 UTF-16 units).
const KEYSTROKE_UNITS: usize = 16;

const CHROME_FAMILY: &[&str] = &[
    "com.google.Chrome",
    "org.chromium.Chromium",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Size {
    width: f64,
    height: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state: i32) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(source: *mut c_void, key: u16, down: bool) -> *mut c_void;
    fn CGEventCreateScrollWheelEvent2(source: *mut c_void, units: u32, count: u32, wheel1: i32, wheel2: i32, wheel3: i32) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventSetLocation(event: *mut c_void, point: Point);
    fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
    fn CGEventKeyboardSetUnicodeString(event: *mut c_void, length: c_ulong, string: *const u16);
    fn CGEventPostToPid(pid: i32, event: *mut c_void);
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

// libproc, part of libSystem.
unsafe extern "C" {
    fn proc_listallpids(buffer: *mut c_void, size: i32) -> i32;
}

/// Every process id, read fresh. NSWorkspace's list of running apps only
/// updates while the main run loop runs, which threads without one never see.
fn all_pids() -> Vec<i32> {
    let mut pids = vec![0i32; 4096];
    let bytes = i32::try_from(pids.len() * std::mem::size_of::<i32>()).unwrap_or(i32::MAX);
    // SAFETY: the buffer holds `bytes` bytes; the call returns how many pids it wrote.
    let count = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(count).unwrap_or(0).min(4096));
    pids.retain(|p| *p > 0);
    pids
}

/// An owned (+1) `AXUIElementRef`.
pub struct Ax(AXUIElementRef);

// SAFETY: AXUIElement is an immutable CF object; the AX API may be used from any thread.
unsafe impl Send for Ax {}
// SAFETY: as above; nothing in Ax is mutated after creation.
unsafe impl Sync for Ax {}

impl Drop for Ax {
    fn drop(&mut self) {
        // SAFETY: we own exactly one retain of a non-null element.
        unsafe { CFRelease(self.0 as CFTypeRef) };
    }
}

impl Clone for Ax {
    fn clone(&self) -> Self {
        // SAFETY: the element is live; the clone owns the new retain.
        unsafe { CFRetain(self.0 as CFTypeRef) };
        Ax(self.0)
    }
}

/// This process: FlowShip.
fn own_pid() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(i32::MAX)
}

fn pid_of(raw: AXUIElementRef) -> Option<i32> {
    let mut pid = 0;
    // SAFETY: a live element, valid out pointer.
    let err = unsafe { AXUIElementGetPid(raw, &mut pid) };
    (err == kAXErrorSuccess && pid > 0).then_some(pid)
}

/// An on-screen window from the window server: owner, layer, and frame in screen points.
struct ScreenWindow {
    pid: i32,
    layer: i64,
    frame: [f64; 4],
}

impl ScreenWindow {
    fn contains(&self, x: f64, y: f64) -> bool {
        let [left, top, width, height] = self.frame;
        x >= left && x < left + width && y >= top && y < top + height
    }
}

/// On-screen windows, front to back. The window server answers; no app is asked.
fn screen_windows() -> Vec<ScreenWindow> {
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFStringRef;
    use core_graphics::window::{
        copy_window_info, kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly,
        kCGWindowOwnerPID,
    };

    fn value(dict: &CFDictionary, key: *const c_void) -> Option<CFType> {
        let raw: *const c_void = *dict.find(key)?;
        if raw.is_null() {
            return None;
        }
        // SAFETY: values in a window-info dictionary are CF objects owned by the
        // dictionary; the get rule retains them for the wrapper's lifetime.
        Some(unsafe { CFType::wrap_under_get_rule(raw as CFTypeRef) })
    }
    fn number(dict: &CFDictionary, key: *const c_void) -> Option<f64> {
        value(dict, key)?.downcast::<CFNumber>()?.to_f64()
    }
    // SAFETY: constant CFString keys exported by CoreGraphics.
    let key = |k: CFStringRef| unsafe { CFString::wrap_under_get_rule(k) };
    let (layer_key, pid_key, bounds_key) = unsafe { (key(kCGWindowLayer), key(kCGWindowOwnerPID), key(kCGWindowBounds)) };
    let names = [CFString::from_static_string("X"), CFString::from_static_string("Y"), CFString::from_static_string("Width"), CFString::from_static_string("Height")];
    let Some(list) = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list.iter() {
        let raw: *const c_void = *item;
        // SAFETY: each entry of the window list is a CFDictionary owned by the list.
        let Some(dict) = (unsafe { CFType::wrap_under_get_rule(raw as CFTypeRef) }).downcast::<CFDictionary>() else { continue };
        let (Some(pid), Some(layer)) = (number(&dict, pid_key.as_concrete_TypeRef() as *const c_void), number(&dict, layer_key.as_concrete_TypeRef() as *const c_void)) else {
            continue;
        };
        let Some(bounds) = value(&dict, bounds_key.as_concrete_TypeRef() as *const c_void).and_then(|b| b.downcast::<CFDictionary>()) else { continue };
        let parts: Vec<Option<f64>> = names.iter().map(|n| number(&bounds, n.as_concrete_TypeRef() as *const c_void)).collect();
        if let [Some(x), Some(y), Some(width), Some(height)] = parts[..] {
            out.push(ScreenWindow { pid: pid as i32, layer: layer as i64, frame: [x, y, width, height] });
        }
    }
    out
}

/// The app whose window is frontmost under FlowShip's own: what "the front
/// app" means while FlowShip is in front (the user pressed Tell Flow, or typed
/// the request in FlowShip).
fn app_under_flowship() -> Option<i32> {
    let own = own_pid();
    screen_windows()
        .into_iter()
        .filter(|w| w.pid != own && w.layer == 0 && w.frame[2] >= 50.0 && w.frame[3] >= 50.0)
        .find(|w| running(w.pid).is_some())
        .map(|w| w.pid)
}

/// Whether a hit test at this point would be answered by FlowShip itself: its
/// window is the first at the spot that takes clicks. The overlay covers the
/// whole screen but lets clicks through except while the pointer is on its
/// banner.
fn flowship_at(x: f64, y: f64) -> bool {
    let own = own_pid();
    for w in screen_windows().into_iter().filter(|w| w.contains(x, y)) {
        if w.pid == own {
            let overlay = w.layer > 0 && w.frame[2] >= 400.0 && w.frame[3] >= 300.0;
            if !overlay || crate::platform::overlay_takes_clicks() {
                return true;
            }
            continue;
        }
        if w.layer == 0 {
            return false;
        }
    }
    false
}

impl Ax {
    /// Takes a +1 reference and caps how long requests to it may wait.
    ///
    /// Never one of FlowShip's own elements (D89): requests to them are
    /// answered in this process on the calling thread, and WebKit stops the
    /// app when that is not the main thread. Flow never works in FlowShip
    /// itself, so without a handle no request can reach it.
    fn owned(raw: AXUIElementRef) -> Option<Ax> {
        if raw.is_null() {
            return None;
        }
        if pid_of(raw) == Some(own_pid()) {
            // SAFETY: we own exactly this one retain and give it up.
            unsafe { CFRelease(raw as CFTypeRef) };
            return None;
        }
        // SAFETY: a live element; the timeout applies to this reference only.
        unsafe { AXUIElementSetMessagingTimeout(raw, REQUEST_TIMEOUT) };
        Some(Ax(raw))
    }

    /// Retains an element found inside another CF value.
    fn retained(raw: CFTypeRef) -> Option<Ax> {
        // SAFETY: `raw` is checked for null and for its type before use.
        unsafe {
            if raw.is_null() || CFGetTypeID(raw) != AXUIElementGetTypeID() {
                return None;
            }
            CFRetain(raw);
        }
        Ax::owned(raw as AXUIElementRef)
    }

    fn application(pid: i32) -> Option<Ax> {
        if pid <= 0 {
            return None;
        }
        // SAFETY: creates a new reference that we own.
        Ax::owned(unsafe { AXUIElementCreateApplication(pid) })
    }

    fn system() -> Option<Ax> {
        // SAFETY: creates a new reference that we own.
        let raw = unsafe { AXUIElementCreateSystemWide() };
        (!raw.is_null()).then_some(Ax(raw))
    }

    fn copy(&self, attribute: &str) -> Result<CFType, i32> {
        let name = CFString::new(attribute);
        let mut value: CFTypeRef = ptr::null();
        // SAFETY: live element and name; on success `value` is +1.
        let err = unsafe { AXUIElementCopyAttributeValue(self.0, name.as_concrete_TypeRef(), &mut value) };
        if err != kAXErrorSuccess || value.is_null() {
            return Err(if err == kAXErrorSuccess { kAXErrorAttributeUnsupported } else { err });
        }
        // SAFETY: a non-null +1 reference that we now own.
        Ok(unsafe { CFType::wrap_under_create_rule(value) })
    }

    fn string(&self, attribute: &str) -> Option<String> {
        self.copy(attribute).ok()?.downcast::<CFString>().map(|s| s.to_string())
    }

    fn boolean(&self, attribute: &str) -> Option<bool> {
        as_bool(&self.copy(attribute).ok()?)
    }

    fn element(&self, attribute: &str) -> Option<Ax> {
        let value = self.copy(attribute).ok()?;
        Ax::retained(value.as_CFTypeRef())
    }

    /// Up to `max` elements of an array attribute such as `AXChildren`.
    fn elements(&self, attribute: &str, max: usize) -> Vec<Ax> {
        let name = CFString::new(attribute);
        let mut array: CFArrayRef = ptr::null();
        // SAFETY: live element and name; on success `array` is a +1 CFArray.
        let err = unsafe { AXUIElementCopyAttributeValues(self.0, name.as_concrete_TypeRef(), 0, isize::try_from(max).unwrap_or(isize::MAX), &mut array) };
        if err != kAXErrorSuccess || array.is_null() {
            return Vec::new();
        }
        let mut out = Vec::new();
        // SAFETY: `array` is a live CFArray we own; items follow the get rule.
        unsafe {
            let count = CFArrayGetCount(array).max(0);
            for i in 0..count {
                if let Some(item) = Ax::retained(CFArrayGetValueAtIndex(array, i)) {
                    out.push(item);
                }
            }
            CFRelease(array as CFTypeRef);
        }
        out
    }

    fn action_names(&self) -> Vec<String> {
        let mut array: CFArrayRef = ptr::null();
        // SAFETY: live element; on success `array` is a +1 CFArray of CFStrings.
        let err = unsafe { AXUIElementCopyActionNames(self.0, &mut array) };
        if err != kAXErrorSuccess || array.is_null() {
            return Vec::new();
        }
        // SAFETY: we own the array; wrapping hands its release to `names`.
        let names: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(array) };
        names.iter().filter_map(|n| n.downcast::<CFString>().map(|s| s.to_string())).collect()
    }

    fn perform(&self, action: &str) -> i32 {
        let name = CFString::new(action);
        // SAFETY: live element and name.
        unsafe { AXUIElementPerformAction(self.0, name.as_concrete_TypeRef()) }
    }

    fn settable(&self, attribute: &str) -> bool {
        let name = CFString::new(attribute);
        let mut settable: u8 = 0;
        // SAFETY: live element and name, valid out pointer.
        let err = unsafe { AXUIElementIsAttributeSettable(self.0, name.as_concrete_TypeRef(), &mut settable) };
        err == kAXErrorSuccess && settable != 0
    }

    fn set(&self, attribute: &str, value: &CFType) -> i32 {
        let name = CFString::new(attribute);
        // SAFETY: live element and CF objects; AX copies the value.
        unsafe { AXUIElementSetAttributeValue(self.0, name.as_concrete_TypeRef(), value.as_CFTypeRef()) }
    }

    fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: live element, valid out pointer.
        let err = unsafe { AXUIElementGetPid(self.0, &mut pid) };
        (err == kAXErrorSuccess && pid > 0).then_some(pid)
    }
}

fn as_bool(value: &CFType) -> Option<bool> {
    if let Some(b) = value.downcast::<CFBoolean>() {
        return Some(bool::from(b));
    }
    value.downcast::<CFNumber>().and_then(|n| n.to_i64()).map(|n| n != 0)
}

/// A value as text: strings as they are, numbers without a needless ".0", booleans as 1 or 0.
fn as_text(value: &CFType) -> Option<String> {
    if let Some(s) = value.downcast::<CFString>() {
        return Some(s.to_string());
    }
    if let Some(b) = value.downcast::<CFBoolean>() {
        return Some(if bool::from(b) { "1".into() } else { "0".into() });
    }
    let n = value.downcast::<CFNumber>()?;
    match n.to_i64() {
        Some(i) if n.to_f64().is_none_or(|f| f.fract() == 0.0) => Some(i.to_string()),
        _ => n.to_f64().map(|f| format!("{f:.3}").trim_end_matches('0').trim_end_matches('.').to_string()),
    }
}

/// An `AXValue` holding a point or a size.
fn ax_value<T: Default>(value: &CFType, kind: u32) -> Option<T> {
    let raw = value.as_CFTypeRef();
    // SAFETY: `raw` is live while `value` is held; the type is checked before reading.
    unsafe {
        if CFGetTypeID(raw) != AXValueGetTypeID() || AXValueGetType(raw as AXValueRef) != kind {
            return None;
        }
        let mut out = T::default();
        AXValueGetValue(raw as AXValueRef, kind, (&raw mut out).cast::<c_void>()).then_some(out)
    }
}

const ATTRIBUTES: [&str; 15] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXValue",
    "AXPlaceholderValue",
    "AXIdentifier",
    "AXHelp",
    "AXEnabled",
    "AXFocused",
    "AXPosition",
    "AXSize",
    "AXSelected",
    "AXElementBusy",
    "AXRoleDescription",
];

/// Math layouts whose children have named places, and the attributes that name them.
const MATH_SLOTS: &[(&str, &[(&str, &str)])] = &[
    ("AXMathSubscriptSuperscript", &[("AXMathBase", "base"), ("AXMathSubscript", "sub"), ("AXMathSuperscript", "sup")]),
    ("AXMathUnderOver", &[("AXMathBase", "base"), ("AXMathUnder", "under"), ("AXMathOver", "over")]),
    ("AXMathRoot", &[("AXMathRootRadicand", "radicand"), ("AXMathRootIndex", "index")]),
    ("AXMathFraction", &[("AXMathFractionNumerator", "numerator"), ("AXMathFractionDenominator", "denominator")]),
];

/// Roles whose actions are worth a second round trip.
fn may_act(role: &str) -> bool {
    !matches!(role, "AXStaticText" | "AXSplitGroup" | "AXLayoutArea" | "AXUnknown" | "AXSplitter" | "AXValueIndicator" | "AXMatte" | "AXRuler" | "AXGrowArea")
}

fn may_take_value(role: &str) -> bool {
    matches!(role, "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSlider" | "AXIncrementor" | "AXCheckBox" | "AXDateField" | "AXColorWell" | "AXPopUpButton" | "AXStepper")
}

/// Everything Flow needs about an element; `Err(dead)` when the app stopped answering.
fn read_info(element: &Ax) -> Result<Option<Info>, ()> {
    let names: Vec<CFString> = ATTRIBUTES.iter().map(|a| CFString::new(a)).collect();
    let request = CFArray::from_CFTypes(&names);
    let mut values: CFArrayRef = ptr::null();
    // SAFETY: live element and array; on success `values` is a +1 CFArray in request order.
    let err = unsafe { AXUIElementCopyMultipleAttributeValues(element.0, request.as_concrete_TypeRef(), 0, &mut values) };
    if err == kAXErrorCannotComplete {
        return Err(());
    }
    if err != kAXErrorSuccess || values.is_null() {
        return Ok(None);
    }
    // SAFETY: we own the array.
    let values: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(values) };
    let get = |i: usize| -> Option<CFType> {
        let item = values.get(isize::try_from(i).ok()?)?;
        let item: CFType = item.clone();
        // Missing attributes come back as an AXValue holding an error.
        let raw = item.as_CFTypeRef();
        // SAFETY: `raw` is live while `item` is held.
        let is_error = unsafe { CFGetTypeID(raw) == AXValueGetTypeID() && AXValueGetType(raw as AXValueRef) == AX_VALUE_ERROR };
        (!is_error).then_some(item)
    };
    let text = |i: usize| get(i).and_then(|v| v.downcast::<CFString>().map(|s| s.to_string())).unwrap_or_default();
    let role = text(0);
    if role.is_empty() {
        return Ok(None);
    }
    let subrole = text(1);
    let secure = role == "AXSecureTextField" || subrole == "AXSecureTextField";
    let position: Option<Point> = get(10).and_then(|v| ax_value(&v, kAXValueTypeCGPoint));
    let size: Option<Size> = get(11).and_then(|v| ax_value(&v, kAXValueTypeCGSize));
    let frame: Option<Frame> = match (position, size) {
        (Some(p), Some(s)) => Some([p.x, p.y, s.width, s.height]),
        _ => None,
    };
    let actions = if may_act(&role) { element.action_names() } else { Vec::new() };
    let value_settable = may_take_value(&role) && !secure && element.settable("AXValue");
    Ok(Some(Info {
        subrole,
        title: text(2),
        description: text(3),
        // A secure field's value is never read out, not even as bullets.
        value: if secure { None } else { get(4).and_then(|v| as_text(&v)) },
        placeholder: text(5),
        identifier: text(6),
        help: text(7),
        enabled: get(8).and_then(|v| as_bool(&v)).unwrap_or(true),
        focused: get(9).and_then(|v| as_bool(&v)).unwrap_or(false),
        frame,
        actions,
        value_settable,
        selected: get(12).and_then(|v| as_bool(&v)).unwrap_or(false),
        busy: get(13).and_then(|v| as_bool(&v)).unwrap_or(false),
        role_description: text(14),
        slot: "",
        role,
    }))
}

fn ax_error(err: i32, what: &str) -> UiaError {
    match err {
        e if e == kAXErrorActionUnsupported || e == kAXErrorAttributeUnsupported => UiaError::NotPossible(format!("The app does not let Flow {what}.")),
        e if e == kAXErrorInvalidUIElement => UiaError::Stale,
        e if e == kAXErrorCannotComplete => {
            UiaError::Failed(format!("The app did not answer in time when Flow tried to {what}; it may still have done it. Read the screen before trying again."))
        }
        e => UiaError::Failed(format!("Flow could not {what} (accessibility error {e})."))
    }
}

/// The macOS platform. Remembers which apps it switched web content on for.
#[derive(Default)]
pub struct Mac {
    /// Electron apps that already got `AXManualAccessibility`.
    manual: Mutex<HashSet<i32>>,
    /// Chrome-family apps with `AXEnhancedUserInterface` on, and since when.
    enhanced: std::sync::Arc<Mutex<Vec<(i32, Instant)>>>,
}

fn app_ref(app: &NSRunningApplication) -> AppRef {
    AppRef {
        name: app.localizedName().map(|s| s.to_string()).unwrap_or_default(),
        bundle_id: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(),
        pid: app.processIdentifier(),
    }
}

fn running(pid: i32) -> Option<AppRef> {
    autoreleasepool(|_| NSRunningApplication::runningApplicationWithProcessIdentifier(pid).map(|a| app_ref(&a)))
}

/// A running app by "pid:123", bundle id, or name.
fn find_running_app(query: &str) -> Result<AppRef, UiaError> {
    if let Some(pid) = query.strip_prefix("pid:").and_then(|p| p.parse().ok()) {
        return running(pid).ok_or_else(|| UiaError::NoApp(query.to_string()));
    }
    let wanted = query.trim().to_lowercase();
    let apps: Vec<(AppRef, bool)> = autoreleasepool(|_| {
        let list = NSWorkspace::sharedWorkspace().runningApplications();
        (0..list.count()).map(|i| list.objectAtIndex(i)).map(|a| (app_ref(&a), a.activationPolicy() == NSApplicationActivationPolicy::Regular)).collect()
    });
    let exact = |a: &AppRef| a.bundle_id.to_lowercase() == wanted || a.name.to_lowercase() == wanted;
    let near = |a: &AppRef| a.name.to_lowercase().contains(&wanted);
    let pick = |apps: &[(AppRef, bool)], test: &dyn Fn(&AppRef) -> bool| apps.iter().filter(|(a, _)| test(a)).max_by_key(|(_, regular)| *regular).map(|(a, _)| a.clone());
    if let Some(app) = pick(&apps, &exact) {
        return Ok(app);
    }
    // An app that started since the list was last updated: ask about each process.
    let fresh: Vec<(AppRef, bool)> = autoreleasepool(|_| {
        all_pids()
            .into_iter()
            .filter_map(NSRunningApplication::runningApplicationWithProcessIdentifier)
            .map(|a| (app_ref(&a), a.activationPolicy() == NSApplicationActivationPolicy::Regular))
            .collect()
    });
    pick(&fresh, &exact).or_else(|| pick(&fresh, &near).filter(|_| wanted.len() >= 3)).ok_or_else(|| UiaError::NoApp(query.to_string()))
}

fn is_electron(pid: i32) -> bool {
    autoreleasepool(|_| {
        let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else { return false };
        let Some(path) = app.bundleURL().and_then(|u| u.path()).map(|p| p.to_string()) else { return false };
        std::path::Path::new(&path).join("Contents/Frameworks/Electron Framework.framework").exists()
    })
}

impl Mac {
    fn app_element(&self, app: &AppRef) -> Result<Ax, UiaError> {
        Ax::application(app.pid).ok_or_else(|| UiaError::NoApp(app.name.clone()))
    }

    /// Chrome-family browsers build their web tree for assistive technology;
    /// this asks for it and switches it off again after a while.
    fn enhance(&self, app: &AppRef, element: &Ax) {
        let mut on = self.enhanced.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(entry) = on.iter_mut().find(|(pid, _)| *pid == app.pid) {
            entry.1 = Instant::now();
            return;
        }
        if element.boolean("AXEnhancedUserInterface") == Some(true) {
            // Someone else (VoiceOver) turned it on; leave it alone.
            return;
        }
        if element.set("AXEnhancedUserInterface", &CFBoolean::true_value().as_CFType()) != kAXErrorSuccess {
            return;
        }
        on.push((app.pid, Instant::now()));
        drop(on);
        // The tree builds in the background; give it a moment the first time.
        std::thread::sleep(Duration::from_millis(250));
        let (enhanced, pid) = (self.enhanced.clone(), app.pid);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(ENHANCED_FOR);
                let mut on = enhanced.lock().unwrap_or_else(|p| p.into_inner());
                let Some(index) = on.iter().position(|(p, _)| *p == pid) else { return };
                if on[index].1.elapsed() < ENHANCED_FOR {
                    continue;
                }
                on.remove(index);
                drop(on);
                if let Some(element) = Ax::application(pid) {
                    element.set("AXEnhancedUserInterface", &CFBoolean::false_value().as_CFType());
                }
                return;
            }
        });
    }
}

impl Platform for Mac {
    type Handle = Ax;

    fn trusted(&self) -> bool {
        // SAFETY: plain query without arguments.
        unsafe { AXIsProcessTrusted() }
    }

    fn front_app(&self) -> Result<AppRef, UiaError> {
        let own = own_pid();
        let front = autoreleasepool(|_| NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()));
        // FlowShip in front (Tell Flow, or a request typed in it): the app under it.
        // The system-wide element is not asked then; it would ask FlowShip.
        let pid = if front == Some(own) {
            app_under_flowship()
        } else {
            Ax::system().and_then(|s| s.element("AXFocusedApplication")).and_then(|a| a.pid()).or(front).filter(|p| *p != own).or_else(app_under_flowship)
        };
        pid.and_then(running).ok_or_else(|| UiaError::NoApp("the front app".into()))
    }

    fn find_app(&self, query: &str) -> Result<AppRef, UiaError> {
        let found = find_running_app(query)?;
        if found.pid == own_pid() {
            return Err(UiaError::NoApp(format!("{} (Flow does not work in its own windows)", found.name)));
        }
        Ok(found)
    }

    fn prepare(&self, app: &AppRef) {
        let Ok(element) = self.app_element(app) else { return };
        if CHROME_FAMILY.iter().any(|id| app.bundle_id.starts_with(id)) {
            self.enhance(app, &element);
            return;
        }
        let first = self.manual.lock().unwrap_or_else(|p| p.into_inner()).insert(app.pid);
        if first && is_electron(app.pid) {
            // Electron honors this, sometimes while reporting an error.
            element.set("AXManualAccessibility", &CFBoolean::true_value().as_CFType());
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    fn front_window(&self, app: &AppRef) -> Option<(Ax, WindowRef)> {
        let element = self.app_element(app).ok()?;
        let window = element.element("AXFocusedWindow").or_else(|| element.element("AXMainWindow")).or_else(|| element.elements("AXWindows", 1).into_iter().next())?;
        let info = read_info(&window).ok().flatten()?;
        let frame = info.frame.unwrap_or([0.0; 4]);
        Some((window, WindowRef { title: info.title, frame }))
    }

    fn same(&self, a: &Ax, b: &Ax) -> bool {
        // SAFETY: both references are live CF objects.
        unsafe { CFEqual(a.0 as CFTypeRef, b.0 as CFTypeRef) != 0 }
    }

    fn hash(&self, h: &Ax) -> u64 {
        // SAFETY: a live CF object.
        unsafe { CFHash(h.0 as CFTypeRef) as u64 }
    }

    fn walk(&self, root: &Ax, max_nodes: usize) -> Vec<Node<Ax>> {
        let deadline = Instant::now() + WALK_BUDGET;
        let mut out = Vec::new();
        let mut stack = vec![(root.clone(), 0usize, "")];
        while let Some((element, depth, slot)) = stack.pop() {
            if out.len() >= max_nodes || Instant::now() >= deadline {
                break;
            }
            let mut info = match read_info(&element) {
                Ok(Some(info)) => info,
                Ok(None) => continue,
                // The app stopped answering: keep what was read.
                Err(()) => break,
            };
            info.slot = slot;
            if depth < MAX_DEPTH {
                // Scripts, roots, and fractions name which child is which.
                let places: Vec<(Ax, &'static str)> = MATH_SLOTS
                    .iter()
                    .find(|(subrole, _)| *subrole == info.subrole)
                    .map(|(_, attributes)| attributes.iter().filter_map(|(attribute, name)| element.element(attribute).map(|e| (e, *name))).collect())
                    .unwrap_or_default();
                let children = element.elements("AXChildren", max_nodes.saturating_sub(out.len()));
                for child in children.into_iter().rev() {
                    let place = places.iter().find(|(e, _)| self.same(e, &child)).map(|(_, name)| *name).unwrap_or("");
                    stack.push((child, depth + 1, place));
                }
            }
            out.push(Node { handle: element, info, depth });
        }
        out
    }

    fn read(&self, h: &Ax) -> Option<Info> {
        read_info(h).ok().flatten()
    }

    fn context(&self, h: &Ax) -> String {
        let mut current = h.clone();
        for _ in 0..40 {
            let role = current.string("AXRole").unwrap_or_default();
            if role == "AXSheet" || role == "AXWindow" {
                let subrole = current.string("AXSubrole").unwrap_or_default();
                let dialog = role == "AXSheet" || matches!(subrole.as_str(), "AXDialog" | "AXSystemDialog" | "AXFloatingWindow");
                let title = current.string("AXTitle").unwrap_or_default();
                if !dialog {
                    return title;
                }
                // The message of the dialog: its title and every line of text in it.
                let mut lines: Vec<String> = Vec::new();
                if !title.trim().is_empty() {
                    lines.push(title);
                }
                for node in self.walk(&current, 200) {
                    if node.info.role == "AXStaticText" && let Some(text) = node.info.value.filter(|t| !t.trim().is_empty()) {
                        lines.push(text);
                    }
                }
                return lines.join(" ");
            }
            match current.element("AXParent") {
                Some(parent) => current = parent,
                None => break,
            }
        }
        String::new()
    }

    fn focused(&self, app: &AppRef) -> Option<Ax> {
        self.app_element(app).ok()?.element("AXFocusedUIElement")
    }

    fn perform(&self, h: &Ax, ax_action: &str) -> Result<(), UiaError> {
        match h.perform(ax_action) {
            e if e == kAXErrorSuccess => Ok(()),
            e => Err(ax_error(e, &format!("do {}", ax_action.trim_start_matches("AX").to_lowercase()))),
        }
    }

    fn set_value(&self, h: &Ax, info: &Info, value: &str) -> Result<(), UiaError> {
        let current = h.copy("AXValue").ok();
        let typed: CFType = match current {
            Some(ref c) if c.downcast::<CFBoolean>().is_some() || matches!(info.role.as_str(), "AXCheckBox") => {
                let on = match value.trim().to_lowercase().as_str() {
                    "true" | "1" | "on" | "yes" | "checked" => true,
                    "false" | "0" | "off" | "no" | "unchecked" => false,
                    _ => return Err(UiaError::NotPossible("Set a checkbox with \"true\" or \"false\".".into())),
                };
                if c.downcast::<CFBoolean>().is_some() { CFBoolean::from(on).as_CFType() } else { CFNumber::from(i64::from(on)).as_CFType() }
            }
            Some(ref c) if c.downcast::<CFNumber>().is_some() => {
                let number: f64 = value.trim().parse().map_err(|_| UiaError::NotPossible(format!("{} takes a number.", if info.title.is_empty() { "That control" } else { &info.title })))?;
                CFNumber::from(number).as_CFType()
            }
            _ => CFString::new(value).as_CFType(),
        };
        match h.set("AXValue", &typed) {
            e if e == kAXErrorSuccess => Ok(()),
            e => Err(ax_error(e, "set that value")),
        }
    }

    fn pick(&self, h: &Ax, title: &str) -> Result<(), UiaError> {
        self.perform(h, "AXPress")?;
        std::thread::sleep(Duration::from_millis(200));
        let menu = h.elements("AXChildren", 8).into_iter().find(|c| c.string("AXRole").as_deref() == Some("AXMenu"));
        let Some(menu) = menu else {
            return Err(UiaError::NotPossible("That pop-up button did not open a menu.".into()));
        };
        let items = menu.elements("AXChildren", 500);
        let titles: Vec<String> = items.iter().filter_map(|i| i.string("AXTitle")).filter(|t| !t.is_empty()).collect();
        if let Some(item) = items.iter().find(|i| i.string("AXTitle").is_some_and(|t| menu_title_matches(title, &t))) {
            return self.perform(item, "AXPress");
        }
        menu.perform("AXCancel");
        let shown: Vec<String> = titles.into_iter().take(12).collect();
        Err(UiaError::NotFound(format!("That pop-up has no item \"{title}\". Its items include: {}.", shown.join(", "))))
    }

    fn focus(&self, h: &Ax) -> Result<(), UiaError> {
        if h.string("AXRole").as_deref() == Some("AXWindow") {
            h.set("AXMain", &CFBoolean::true_value().as_CFType());
            return self.perform(h, "AXRaise");
        }
        match h.set("AXFocused", &CFBoolean::true_value().as_CFType()) {
            e if e == kAXErrorSuccess => Ok(()),
            e => Err(ax_error(e, "focus that element")),
        }
    }

    fn menu_item(&self, app: &AppRef, path: &[String]) -> Result<(Ax, Info), UiaError> {
        let element = self.app_element(app)?;
        let bar = element.element("AXMenuBar").ok_or_else(|| UiaError::NotFound(format!("{} has no menu bar Flow can read.", app.name)))?;
        let mut items = bar.elements("AXChildren", 64);
        let mut found: Option<Ax> = None;
        for (depth, title) in path.iter().enumerate() {
            let titles: Vec<String> = items.iter().filter_map(|i| i.string("AXTitle")).filter(|t| !t.is_empty()).collect();
            let item = items.iter().find(|i| i.string("AXTitle").is_some_and(|t| menu_title_matches(title, &t))).cloned();
            let Some(item) = item else {
                let place = if depth == 0 { "the menu bar".to_string() } else { format!("the {} menu", path[..depth].join(" > ")) };
                let shown: Vec<String> = titles.into_iter().take(16).collect();
                return Err(UiaError::NotFound(format!("{} in {} has no \"{title}\". It has: {}.", place, app.name, shown.join(", "))));
            };
            if depth + 1 < path.len() {
                let submenu = item.elements("AXChildren", 4).into_iter().find(|c| c.string("AXRole").as_deref() == Some("AXMenu"));
                let Some(submenu) = submenu else {
                    return Err(UiaError::NotFound(format!("\"{}\" in {} has no submenu.", path[..=depth].join(" > "), app.name)));
                };
                items = submenu.elements("AXChildren", 500);
            }
            found = Some(item);
        }
        let item = found.ok_or_else(|| UiaError::NotFound("The menu path is empty.".into()))?;
        let info = read_info(&item).ok().flatten().ok_or(UiaError::Stale)?;
        Ok((item, info))
    }

    fn insert(&self, app: &AppRef, target: &Ax, text: &str, front: bool, stopped: &dyn Fn() -> bool) -> Result<&'static str, UiaError> {
        if front {
            let ctx = crate::platform::capture_context(0);
            if ctx.secure {
                return Err(UiaError::Refused("That field is a password field, so Flow will not type into it.".into()));
            }
            if ctx.editable {
                return match crate::platform::insert_text(text, &ctx) {
                    Ok(crate::platform::InsertMethod::Paste) => Ok("paste"),
                    Ok(crate::platform::InsertMethod::Accessibility) => Ok("accessibility"),
                    Ok(crate::platform::InsertMethod::Typing) => Ok("keys"),
                    Ok(crate::platform::InsertMethod::Clipboard) => Err(UiaError::NotPossible("Nothing there takes text.".into())),
                    Err(crate::platform::PlatformError::SecureField) => Err(UiaError::Refused("That field is a password field, so Flow will not type into it.".into())),
                    Err(e) => Err(UiaError::Failed(format!("Typing failed: {e}"))),
                };
            }
        }
        // In the background: insert at the element's caret, else type it to the
        // app. Web pages only notice real key events (an inserted string never
        // reaches their scripts, so math editors and checked answer boxes stay
        // empty), so text in a web page is always typed.
        if !in_web_page(target) && target.set("AXSelectedText", &CFString::new(text).as_CFType()) == kAXErrorSuccess {
            return Ok("accessibility");
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        for chunk in units.chunks(KEYSTROKE_UNITS) {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            post_unicode(app.pid, chunk)?;
            std::thread::sleep(Duration::from_millis(8));
        }
        Ok("keys")
    }

    fn key(&self, pid: i32, chord: &Chord) -> Result<(), UiaError> {
        post_key(pid, chord.code, chord.flags)
    }

    fn scroll(&self, pid: i32, at: (f64, f64), lines_x: i32, lines_y: i32) -> Result<(), UiaError> {
        // SAFETY: each created object is checked for null, used, and released once.
        unsafe {
            let source = CGEventSourceCreate(0);
            let event = CGEventCreateScrollWheelEvent2(source, 1, 2, lines_y, lines_x, 0);
            if !source.is_null() {
                CFRelease(source as CFTypeRef);
            }
            if event.is_null() {
                return Err(UiaError::Failed("Flow could not make a scroll event.".into()));
            }
            CGEventSetLocation(event, Point { x: at.0, y: at.1 });
            CGEventSetIntegerValueField(event, FIELD_SOURCE_USER_DATA, SYNTHETIC_EVENT_TAG);
            CGEventPostToPid(pid, event);
            CFRelease(event as CFTypeRef);
        }
        Ok(())
    }

    fn secure_input(&self) -> bool {
        // SAFETY: plain query without arguments.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    fn is_front(&self, app: &AppRef) -> bool {
        self.front_app().is_ok_and(|f| f.pid == app.pid)
    }

    fn activate(&self, app: &AppRef) -> bool {
        if let Ok(element) = self.app_element(app)
            && element.set("AXFrontmost", &CFBoolean::true_value().as_CFType()) == kAXErrorSuccess
        {
            std::thread::sleep(Duration::from_millis(150));
            return true;
        }
        autoreleasepool(|_| {
            NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid).is_some_and(|a| a.activateWithOptions(NSApplicationActivationOptions::empty()))
        })
    }

    fn tabs(&self, app: &AppRef) -> Vec<(Ax, Info, String)> {
        let Ok(element) = self.app_element(app) else { return Vec::new() };
        let deadline = Instant::now() + WALK_BUDGET;
        let mut out = Vec::new();
        for window in element.elements("AXChildren", 64) {
            if window.string("AXRole").as_deref() != Some("AXWindow") {
                continue;
            }
            let title = window.string("AXTitle").unwrap_or_default();
            // Only the window's chrome: the tab bar sits outside the page.
            let mut stack = vec![(window.clone(), 0usize)];
            while let Some((e, depth)) = stack.pop() {
                if Instant::now() >= deadline {
                    return out;
                }
                let Ok(Some(info)) = read_info(&e) else { continue };
                if info.role == "AXRadioButton" && info.subrole == "AXTabButton" {
                    out.push((e, info, title.clone()));
                    continue;
                }
                if depth >= 8 || matches!(info.role.as_str(), "AXWebArea" | "AXScrollArea" | "AXTextField" | "AXTextArea" | "AXMenuBar" | "AXMenu") {
                    continue;
                }
                for child in e.elements("AXChildren", 500).into_iter().rev() {
                    stack.push((child, depth + 1));
                }
            }
        }
        out
    }

    fn raise_window_of(&self, element: &Ax) -> bool {
        let mut current = element.clone();
        for _ in 0..40 {
            if current.string("AXRole").as_deref() == Some("AXWindow") {
                let raised = current.perform("AXRaise") == kAXErrorSuccess;
                current.set("AXMain", &CFBoolean::true_value().as_CFType());
                return raised;
            }
            match current.element("AXParent") {
                Some(parent) => current = parent,
                None => return false,
            }
        }
        false
    }

    fn visible_at(&self, x: f64, y: f64, pid: i32) -> bool {
        // A FlowShip window over the spot would answer the hit test in this
        // process, off the main thread (D89); it also means the spot is covered.
        if flowship_at(x, y) {
            return false;
        }
        let Some(system) = Ax::system() else { return false };
        let mut raw: AXUIElementRef = ptr::null_mut();
        // SAFETY: live system-wide element, valid out pointer; the result is +1.
        let err = unsafe { AXUIElementCopyElementAtPosition(system.0, x as f32, y as f32, &mut raw) };
        if err != kAXErrorSuccess {
            return false;
        }
        Ax::owned(raw).and_then(|e| e.pid()) == Some(pid)
    }
}

/// The element sits inside a web page (an `AXWebArea` above it).
fn in_web_page(element: &Ax) -> bool {
    let mut current = element.element("AXParent");
    for _ in 0..60 {
        let Some(e) = current else { return false };
        match e.string("AXRole").as_deref() {
            Some("AXWebArea") => return true,
            Some("AXWindow") | Some("AXApplication") => return false,
            _ => current = e.element("AXParent"),
        }
    }
    false
}

fn post_key(pid: i32, code: u16, flags: u64) -> Result<(), UiaError> {
    // SAFETY: each created object is checked for null, used, and released once.
    unsafe {
        let source = CGEventSourceCreate(0);
        for down in [true, false] {
            let event = CGEventCreateKeyboardEvent(source, code, down);
            if event.is_null() {
                if !source.is_null() {
                    CFRelease(source as CFTypeRef);
                }
                return Err(UiaError::Failed("Flow could not make a key event.".into()));
            }
            CGEventSetFlags(event, flags);
            CGEventSetIntegerValueField(event, FIELD_SOURCE_USER_DATA, SYNTHETIC_EVENT_TAG);
            CGEventPostToPid(pid, event);
            CFRelease(event as CFTypeRef);
        }
        if !source.is_null() {
            CFRelease(source as CFTypeRef);
        }
    }
    Ok(())
}

/// Types up to 20 UTF-16 units as one keystroke carrying the text.
fn post_unicode(pid: i32, units: &[u16]) -> Result<(), UiaError> {
    // SAFETY: each created object is checked for null, used, and released once;
    // `units` outlives the call that copies it.
    unsafe {
        let source = CGEventSourceCreate(0);
        for down in [true, false] {
            let event = CGEventCreateKeyboardEvent(source, 0, down);
            if event.is_null() {
                if !source.is_null() {
                    CFRelease(source as CFTypeRef);
                }
                return Err(UiaError::Failed("Flow could not make a key event.".into()));
            }
            CGEventKeyboardSetUnicodeString(event, units.len() as c_ulong, units.as_ptr());
            CGEventSetIntegerValueField(event, FIELD_SOURCE_USER_DATA, SYNTHETIC_EVENT_TAG);
            CGEventPostToPid(pid, event);
            CFRelease(event as CFTypeRef);
        }
        if !source.is_null() {
            CFRelease(source as CFTypeRef);
        }
    }
    Ok(())
}
