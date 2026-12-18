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
//! - Ghost mode's idle times come from an event tap (the input watch) that
//!   skips events carrying FlowShip's tag, so Flow's own paste never counts
//!   as the user's input. The tap is active, which needs Accessibility only
//!   (a listen-only tap would need Input Monitoring, and macOS would ask for
//!   it over the user's app); it hands every event on unchanged and keeps two
//!   timestamps. Without the tap, or while Secure Event Input hides keys from
//!   taps, the hardware state answers and says it may include Flow's own events.

use super::{AppRef, Chord, Frame, Info, Node, Platform, UiaError, WindowRef, menu_title_matches};
use accessibility_sys::{
    AXIsProcessTrusted, AXUIElementCopyActionNames, AXUIElementCopyAttributeValue, AXUIElementCopyAttributeValues, AXUIElementCopyElementAtPosition, AXUIElementCopyMultipleAttributeValues,
    AXUIElementCreateApplication, AXUIElementCreateSystemWide, AXUIElementGetPid, AXUIElementGetTypeID, AXUIElementIsAttributeSettable, AXUIElementPerformAction, AXUIElementRef,
    AXUIElementSetAttributeValue, AXUIElementSetMessagingTimeout, AXValueGetType, AXValueGetTypeID, AXValueGetValue, AXValueRef, kAXErrorActionUnsupported, kAXErrorAttributeUnsupported,
    kAXErrorCannotComplete, kAXErrorInvalidUIElement, kAXErrorSuccess, kAXValueTypeCGPoint, kAXValueTypeCGSize,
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
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Per request to the target app.
const REQUEST_TIMEOUT: f32 = 0.5;
/// For one walk of a window.
const WALK_BUDGET: Duration = Duration::from_millis(2_500);
const MAX_DEPTH: usize = 60;
/// How long Chrome-family browsers keep their web tree switched on for Flow.
const ENHANCED_FOR: Duration = Duration::from_secs(10);
/// Matches `platform::macos::keys::SYNTHETIC_EVENT_TAG` ("FLSHIP"): FlowShip's
/// key tap passes events carrying it through untouched. That module is
/// private to `platform`, so a test checks the two are equal.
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
    fn CFPreferencesCopyAppValue(key: core_foundation::string::CFStringRef, application: core_foundation::string::CFStringRef) -> CFTypeRef;
    fn CGEventCreate(source: *mut c_void) -> *mut c_void;
    fn CGEventCreateMouseEvent(source: *mut c_void, kind: u32, point: Point, button: u32) -> *mut c_void;
    fn CGEventGetLocation(event: *mut c_void) -> Point;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, events: u64, callback: InputTapCallback, info: *mut c_void) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventTapIsEnabled(tap: *mut c_void) -> bool;
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CGWarpMouseCursorPosition(point: Point) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

type InputTapCallback = unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void;

/// `kCGEventSourceStateHIDSystemState`. It counts every event that enters the
/// HID stream, Flow's own paste (`CGEventPost` at the HID tap) included, so it
/// is only the fallback when the input watch cannot run.
const HID_SYSTEM_STATE: i32 = 1;
/// CGEventType values: a key going down, a modifier key (the dictation
/// trigger), and mouse buttons going down.
const KEY_DOWN: u32 = 10;
const FLAGS_CHANGED: u32 = 12;
const MOUSE_DOWNS: [u32; 3] = [1, 3, 25];
/// `kCGEventTapDisabledByTimeout` and `...ByUserInput`.
const TAP_DISABLED: [u32; 2] = [0xFFFF_FFFE, 0xFFFF_FFFF];
/// `kCGSessionEventTap`.
const SESSION_TAP: u32 = 1;
/// `kCGTailAppendEventTap`: behind every other tap, FlowShip's key tap included.
const TAIL_APPEND: u32 = 1;
/// `kCGEventTapOptionDefault`: the input watch is an active tap. An active
/// tap needs Accessibility only, which Ghost mode already has; a listen-only
/// tap (`kCGEventTapOptionListenOnly`, 1) needs Input Monitoring, and macOS
/// would ask for it over the user's app in the middle of a run. An active
/// tap's callback decides what happens to each event, so `watch_event` hands
/// every event back unchanged.
const INPUT_WATCH_OPTION: u32 = 0;
/// The event types the input watch subscribes to.
const WATCHED: [u32; 5] = [KEY_DOWN, FLAGS_CHANGED, MOUSE_DOWNS[0], MOUSE_DOWNS[1], MOUSE_DOWNS[2]];

/// The input watch's event mask.
fn watch_mask() -> u64 {
    WATCHED.iter().fold(0u64, |mask, t| mask | (1u64 << t))
}

/// What the user did, as the input watch sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UserEvent {
    Key,
    Click,
}

/// An event the input watch saw: the user's key or click, or nothing. Events
/// FlowShip posts (Flow's paste and keys, dictation's paste) carry its tag and
/// are never the user's, the same rule as FlowShip's key tap.
fn user_event(event_type: u32, tag: i64) -> Option<UserEvent> {
    if tag == SYNTHETIC_EVENT_TAG {
        return None;
    }
    match event_type {
        KEY_DOWN | FLAGS_CHANGED => Some(UserEvent::Key),
        t if MOUSE_DOWNS.contains(&t) => Some(UserEvent::Click),
        _ => None,
    }
}

/// When the user last pressed a key and last clicked, as the input watch saw
/// it: milliseconds since `EPOCH`. These two numbers are all it keeps.
struct Stamps {
    key_ms: AtomicU64,
    click_ms: AtomicU64,
}

impl Stamps {
    const fn new() -> Stamps {
        Stamps { key_ms: AtomicU64::new(0), click_ms: AtomicU64::new(0) }
    }

    fn record(&self, event: UserEvent, at_ms: u64) {
        match event {
            UserEvent::Key => self.key_ms.store(at_ms, Ordering::Relaxed),
            UserEvent::Click => self.click_ms.store(at_ms, Ordering::Relaxed),
        }
    }
}

static STAMPS: Stamps = Stamps::new();
static EPOCH: OnceLock<Instant> = OnceLock::new();
/// The input watch's tap, once it runs. It stays for the life of the app.
static INPUT_TAP: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
/// Whether the input watch may try to start (`WatchGate`).
static INPUT_WATCH: Mutex<WatchGate> = Mutex::new(WatchGate { failed: false });

/// When the input watch may try to create its tap. Never without
/// Accessibility (asked with `AXIsProcessTrusted`, which never shows a
/// prompt), and after a try failed not again until Accessibility was seen
/// off and then on (a new grant). So no retry can bring up a prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WatchGate {
    /// A try failed while Accessibility said yes.
    failed: bool,
}

impl WatchGate {
    /// `trusted`: what `AXIsProcessTrusted` says now.
    fn may_try(&mut self, trusted: bool) -> bool {
        if !trusted {
            // A later yes is a new grant: the watch may try once more then.
            self.failed = false;
            return false;
        }
        !self.failed
    }
}

fn now_ms() -> u64 {
    u64::try_from(EPOCH.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// What the input watch does with one event, apart from the tap so a test
/// can call it. The tap is active, so what this returns goes on to the apps:
/// it hands back the very event it was given on every path (a null would take
/// the user's key or click away from the whole system). It reads FlowShip's
/// tag with `tag_of`, stores the time of a user's key or click, and returns:
/// no lock, no log, no allocation. `turn_on` turns the tap back on after
/// macOS turned it off.
fn watch_event(stamps: &Stamps, event_type: u32, event: *mut c_void, tag_of: impl FnOnce(*mut c_void) -> i64, now: impl FnOnce() -> u64, turn_on: impl FnOnce()) -> *mut c_void {
    if TAP_DISABLED.contains(&event_type) {
        turn_on();
        return event;
    }
    if !event.is_null()
        && let Some(user) = user_event(event_type, tag_of(event))
    {
        stamps.record(user, now());
    }
    event
}

/// Turns the input watch's tap back on (macOS turns a tap off when it was slow).
fn turn_input_watch_on() {
    let tap = INPUT_TAP.load(Ordering::SeqCst);
    if !tap.is_null() {
        // SAFETY: the tap lives for the rest of the process.
        unsafe { CGEventTapEnable(tap, true) };
    }
}

/// The input watch's callback: it never changes, holds or drops an event.
unsafe extern "C" fn input_tap(_proxy: *mut c_void, event_type: u32, event: *mut c_void, _info: *mut c_void) -> *mut c_void {
    // The release build aborts on any panic (`panic = "abort"` in the
    // workspace Cargo.toml), so this catch only helps in debug builds and
    // tests, where it keeps a panic from unwinding into CoreGraphics and the
    // event still goes on. What protects the user's input in the shipped app
    // is that nothing here can panic: no indexing, no unwrap, no allocation.
    std::panic::catch_unwind(move || {
        watch_event(
            &STAMPS,
            event_type,
            event,
            // SAFETY: `watch_event` passes only the live, non-null CGEventRef handed to this callback.
            |e| unsafe { CGEventGetIntegerValueField(e, FIELD_SOURCE_USER_DATA) },
            now_ms,
            turn_input_watch_on,
        )
    })
    .unwrap_or(event)
}

/// Starts the input watch: an active event tap on its own thread that sees
/// every key and click, hands each one on unchanged, and keeps the time of
/// the last one without FlowShip's tag. True once it runs; it then stays
/// for the life of the app. It starts with the hardware idle times.
fn start_input_watch() -> bool {
    let since = |kind: u32| {
        // SAFETY: plain query with constant arguments.
        let s = unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, kind) };
        if s.is_finite() && s >= 0.0 { (s * 1000.0) as u64 } else { u64::MAX }
    };
    let now = now_ms();
    STAMPS.key_ms.store(now.saturating_sub(since(KEY_DOWN)), Ordering::Relaxed);
    STAMPS.click_ms.store(now.saturating_sub(MOUSE_DOWNS.iter().map(|k| since(*k)).min().unwrap_or(u64::MAX)), Ordering::Relaxed);
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let spawned = std::thread::Builder::new().name("flowship-input-watch".into()).spawn(move || {
        use core_foundation::base::kCFAllocatorDefault;
        use core_foundation::mach_port::{CFMachPortCreateRunLoopSource, CFMachPortInvalidate};
        use core_foundation::runloop::{CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRun, kCFRunLoopCommonModes};
        // SAFETY: `input_tap` matches CGEventTapCallBack and uses no user info.
        let tap = unsafe { CGEventTapCreate(SESSION_TAP, TAIL_APPEND, INPUT_WATCH_OPTION, watch_mask(), input_tap, ptr::null_mut()) };
        if tap.is_null() {
            let _ = tx.send(false);
            return;
        }
        // SAFETY: `tap` is a live CFMachPort returned above.
        let source = unsafe { CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap.cast(), 0) };
        if source.is_null() {
            // SAFETY: tear down the unused tap.
            unsafe {
                CFMachPortInvalidate(tap.cast());
                CFRelease(tap as CFTypeRef);
            }
            let _ = tx.send(false);
            return;
        }
        INPUT_TAP.store(tap, Ordering::SeqCst);
        // SAFETY: this thread's run loop; `source` and `tap` stay alive for the process.
        unsafe {
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
        }
        let _ = tx.send(true);
        // SAFETY: runs this thread's run loop for the rest of the process.
        unsafe { CFRunLoopRun() };
    });
    spawned.is_ok() && rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}

/// The input watch runs and is on (starting it the first time, or again
/// after a new Accessibility grant; see `WatchGate`).
fn input_watch_on() -> bool {
    let tap = INPUT_TAP.load(Ordering::SeqCst);
    if !tap.is_null() {
        // SAFETY: the tap lives for the rest of the process.
        if unsafe { CGEventTapIsEnabled(tap) } {
            return true;
        }
        // SAFETY: as above. Off for now: this answer uses the fallback.
        unsafe { CGEventTapEnable(tap, true) };
        return false;
    }
    let mut gate = INPUT_WATCH.lock().unwrap_or_else(|p| p.into_inner());
    // Another caller may have started it while this one waited for the lock.
    if !INPUT_TAP.load(Ordering::SeqCst).is_null() {
        return true;
    }
    // SAFETY: plain query without arguments; unlike AXIsProcessTrustedWithOptions it never shows a prompt.
    let trusted = unsafe { AXIsProcessTrusted() };
    if !gate.may_try(trusted) {
        return false;
    }
    if start_input_watch() {
        true
    } else {
        log::warn!("uia: the input watch could not start; until Accessibility is granted again Ghost mode cannot tell Flow's own paste from the user's keys");
        gate.failed = true;
        false
    }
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
    use core_graphics::window::{copy_window_info, kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly, kCGWindowOwnerPID};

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
    screen_windows().into_iter().filter(|w| w.pid != own && w.layer == 0 && w.frame[2] >= 50.0 && w.frame[3] >= 50.0).find(|w| running(w.pid).is_some()).map(|w| w.pid)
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
    // Plain text is not pressed, so its actions are not asked for; a web page's list option is text
    // with a title of its own (WebKit names options so), and it is pressed to choose it.
    let actions = if may_act(&role) || (role == "AXStaticText" && !text(2).trim().is_empty()) { element.action_names() } else { Vec::new() };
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
        e if e == kAXErrorCannotComplete => UiaError::Failed(format!("The app did not answer in time when Flow tried to {what}; it may still have done it. Read the screen before trying again.")),
        e => UiaError::Failed(format!("Flow could not {what} (accessibility error {e}).")),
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
    AppRef { name: app.localizedName().map(|s| s.to_string()).unwrap_or_default(), bundle_id: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(), pid: app.processIdentifier() }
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
        let window =
            element.element("AXFocusedWindow").filter(|w| !covers_main(w, &element)).or_else(|| element.element("AXMainWindow")).or_else(|| element.elements("AXWindows", 1).into_iter().next())?;
        let info = read_info(&window).ok().flatten()?;
        let frame = info.frame.unwrap_or([0.0; 4]);
        Some((window, WindowRef { title: info.title, frame }))
    }

    fn windows(&self, app: &AppRef) -> Option<Vec<Ax>> {
        let element = self.app_element(app).ok()?;
        Some(every_window(&element))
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
                    if node.info.role == "AXStaticText"
                        && let Some(text) = node.info.value.filter(|t| !t.trim().is_empty())
                    {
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
        let open_menu = || h.elements("AXChildren", 8).into_iter().find(|c| c.string("AXRole").as_deref() == Some("AXMenu"));
        // The menu opens inside the pop-up (or menu button), in an app in the background too.
        let menu = match open_menu() {
            Some(menu) => menu,
            None => {
                let opener = if h.action_names().iter().any(|a| a == "AXPress") { "AXPress" } else { "AXShowMenu" };
                self.perform(h, opener)?;
                let started = Instant::now();
                loop {
                    if let Some(menu) = open_menu() {
                        break menu;
                    }
                    if started.elapsed() >= Duration::from_millis(1_500) {
                        return Err(UiaError::NotPossible("That pop-up did not open a menu Flow can read. Read the screen to see what it shows.".into()));
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        };
        let items = menu.elements("AXChildren", 500);
        // Separators have no title: they keep their place, and nothing matches them.
        let titles: Vec<String> = items.iter().map(|i| i.string("AXTitle").unwrap_or_default()).collect();
        if let Some(i) = super::typing::pick_option(&titles, title) {
            self.perform(&items[i], "AXPress")?;
            // Wait for the menu to close, so a reading right after shows the choice.
            let started = Instant::now();
            while open_menu().is_some() && started.elapsed() < Duration::from_millis(600) {
                std::thread::sleep(Duration::from_millis(30));
            }
            return Ok(());
        }
        menu.perform("AXCancel");
        Err(UiaError::NotFound(format!("That pop-up has no item \"{title}\". Its items include: {}.", super::typing::some_options(&titles, 20))))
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
            // A stop, or the user typing there again, since Flow took the focus: nothing goes out.
            if stopped() {
                return Err(UiaError::Stopped);
            }
            let ctx = crate::platform::capture_context(0);
            if ctx.secure {
                return Err(UiaError::Refused("That field is a password field, so Flow will not type into it.".into()));
            }
            if ctx.editable && typed_by_hand(text) {
                // Typed as a person types it, key by key, where the user watches.
                type_keys(app.pid, text, stopped)?;
                return Ok("keys");
            }
            if ctx.editable {
                // Flow's own typing: the user's clipboard always comes back, and
                // the text is never left on it when the paste cannot be done.
                return match crate::platform::insert_text_only(text, &ctx) {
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
        // empty), so text in a web page is typed first.
        let web = in_web_page(target);
        if super::typing::has_moves(text) {
            // Math for an editor: only real keys build it, and its text never reads back as typed.
            type_keys(app.pid, text, stopped)?;
            return Ok("keys");
        }
        if !web && target.set("AXSelectedText", &CFString::new(text).as_CFType()) == kAXErrorSuccess {
            return Ok("accessibility");
        }
        let before = target.string("AXValue");
        if typed_by_hand(text) {
            // One key per character, as a page expects from a person.
            type_keys(app.pid, text, stopped)?;
        } else {
            let units: Vec<u16> = text.encode_utf16().collect();
            for chunk in units.chunks(KEYSTROKE_UNITS) {
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                post_unicode(app.pid, chunk)?;
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        if !web || front {
            return Ok("keys");
        }
        // A browser in the background often drops keys sent to it (Ghost
        // mode). Read the field back by the whole text. Only when nothing at
        // all landed is the text inserted at the caret instead; part of it is
        // reported as it is, never typed again on top.
        std::thread::sleep(Duration::from_millis(120));
        let dropped = || {
            UiaError::NotPossible(format!(
                "{} did not take the typing while it is in the background. In Chrome, the FlowShip extension can type in a background tab; otherwise use Watch mode for this step.",
                app.name
            ))
        };
        match super::typed_state(before.as_deref(), target.string("AXValue").as_deref(), text) {
            super::Typed::All | super::Typed::Unknown => Ok("keys"),
            super::Typed::Part(now) => Err(UiaError::Interrupted(
                format!("{} took only part of the typing while it is in the background; the field now says \"{now}\". Read it before typing more.", app.name),
                format!("{} took only part of the typing while it is in the background.", app.name),
            )),
            super::Typed::Nothing => {
                if target.set("AXSelectedText", &CFString::new(text).as_CFType()) != kAXErrorSuccess {
                    return Err(dropped());
                }
                std::thread::sleep(Duration::from_millis(60));
                match super::typed_state(before.as_deref(), target.string("AXValue").as_deref(), text) {
                    super::Typed::All | super::Typed::Unknown => Ok("accessibility"),
                    super::Typed::Part(now) => Err(UiaError::Interrupted(
                        format!("{} took only part of the text; the field now says \"{now}\". Read it before typing more.", app.name),
                        format!("{} took only part of the text.", app.name),
                    )),
                    super::Typed::Nothing => Err(dropped()),
                }
            }
        }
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

    fn input_idle(&self) -> Option<super::InputIdle> {
        // The input watch leaves Flow's own events out. While Secure Event
        // Input is on, taps do not see keys, so the hardware state answers.
        if !self.secure_input() && input_watch_on() {
            let now = now_ms();
            let ago = |at: &AtomicU64| Duration::from_millis(now.saturating_sub(at.load(Ordering::SeqCst)));
            return Some(super::InputIdle { keys: ago(&STAMPS.key_ms), clicks: ago(&STAMPS.click_ms), flow_excluded: true });
        }
        // SAFETY: plain queries with constant arguments.
        let since = |kind: u32| unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, kind) };
        let seconds = |v: f64| (v.is_finite() && v >= 0.0).then(|| Duration::from_secs_f64(v));
        let keys = seconds(since(KEY_DOWN))?;
        let clicks = MOUSE_DOWNS.iter().filter_map(|k| seconds(since(*k))).min()?;
        Some(super::InputIdle { keys, clicks, flow_excluded: false })
    }

    fn menu_shortcut(&self, item: &Ax) -> Option<String> {
        let key = item.string("AXMenuItemCmdChar").filter(|c| !c.trim().is_empty())?;
        // Bits: 1 Shift, 2 Option, 4 Control, 8 no Command.
        let bits = item.copy("AXMenuItemCmdModifiers").ok().and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i64()).unwrap_or(0);
        let mut keys = Vec::new();
        for (bit, name) in [(4, "ctrl"), (2, "option"), (1, "shift")] {
            if bits & bit != 0 {
                keys.push(name);
            }
        }
        if bits & 8 == 0 {
            keys.insert(0, "cmd");
        }
        Some(format!("{}+{}", keys.join("+"), key.trim().to_lowercase()).trim_start_matches('+').to_string())
    }

    fn in_web(&self, element: &Ax) -> bool {
        in_web_page(element)
    }

    fn type_keys(&self, pid: i32, text: &str, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        type_keys(pid, text, stopped)
    }

    fn parent(&self, element: &Ax) -> Option<Ax> {
        element.element("AXParent")
    }

    fn window_of(&self, element: &Ax) -> Option<Ax> {
        let mut current = element.clone();
        for _ in 0..40 {
            if current.string("AXRole").as_deref() == Some("AXWindow") {
                return Some(current);
            }
            current = current.element("AXParent")?;
        }
        None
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
        autoreleasepool(|_| NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid).is_some_and(|a| a.activateWithOptions(NSApplicationActivationOptions::empty())))
    }

    fn tabs(&self, app: &AppRef) -> Vec<(Ax, Info, String)> {
        let Ok(element) = self.app_element(app) else { return Vec::new() };
        let deadline = Instant::now() + WALK_BUDGET;
        let mut out = Vec::new();
        for window in every_window(&element) {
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

    fn element_at(&self, x: f64, y: f64, pid: Option<i32>) -> Option<(Ax, Info, AppRef)> {
        // A FlowShip window over the spot would answer the hit test in this process (D89), and Flow never acts there.
        if flowship_at(x, y) {
            return None;
        }
        let root = match pid {
            Some(pid) => Ax::application(pid)?,
            None => Ax::system()?,
        };
        let mut raw: AXUIElementRef = ptr::null_mut();
        // SAFETY: live element, valid out pointer; the result is +1.
        let err = unsafe { AXUIElementCopyElementAtPosition(root.0, x as f32, y as f32, &mut raw) };
        if err != kAXErrorSuccess {
            return None;
        }
        let element = Ax::owned(raw)?;
        let owner = element.pid()?;
        let info = self.read(&element)?;
        let app = self.find_app(&format!("pid:{owner}")).ok()?;
        Some((element, info, app))
    }

    fn pointer(&self, event: &super::pointer::PointerEvent, pid: Option<i32>) -> Result<(), UiaError> {
        post_pointer(event, pid)
    }

    fn web_pointer(&self, app: &AppRef, area: Option<super::Frame>, events: &[super::pointer::PointerEvent]) -> Result<super::PageResult, UiaError> {
        if !super::pointer::is_safari(app) {
            return Err(UiaError::NotPossible(format!("Flow runs a page's own script only in Safari, not in {}.", app.name)));
        }
        let script = super::pointer::page_script(events, area);
        let tell = format!("tell application id \"{}\" to do JavaScript (item 1 of argv) in current tab of front window", app.bundle_id);
        let (status, out, err) = run_osascript(&["-e", "on run argv", "-e", &tell, "-e", "end run", &script], Duration::from_secs(6))?;
        if let Some(result) = page_answer(status, &out, &err) {
            return result;
        }
        Err(UiaError::Failed(format!("Safari did not run the page's script ({}).", err.lines().next().unwrap_or("no answer").trim())))
    }

    fn real_pointer(&self, events: &[super::pointer::PointerEvent], stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        use super::pointer::{Button, PointerEvent};
        let saved = self.pointer_location().ok_or_else(|| UiaError::NotPossible("Flow cannot tell where your pointer is.".into()))?;
        let mut expect = saved;
        let mut outcome = Ok(());
        for event in events {
            if stopped() {
                outcome = Err(UiaError::Stopped);
                break;
            }
            // The person's hand on the pointer: it is not where Flow left it.
            if let Some(now) = self.pointer_location()
                && ((now.0 - expect.0).powi(2) + (now.1 - expect.1).powi(2)).sqrt() > 2.0
            {
                outcome = Err(UiaError::interrupted("You moved your pointer while Flow used it for a moment, so Flow let go and left it with you.".to_string()));
                break;
            }
            match *event {
                PointerEvent::Move { at } => warp(at),
                PointerEvent::Down { button, .. } => {
                    // Noted first: whoever lets go finds it, whatever happens here after.
                    REAL_DOWN.store(
                        match button {
                            Button::Left => 1,
                            Button::Right => 2,
                            Button::Middle => 3,
                        },
                        Ordering::SeqCst,
                    );
                    post_pointer_hid(event)?;
                }
                PointerEvent::Up { .. } => {
                    // Already let go by the emergency stop: not twice.
                    if REAL_DOWN.swap(0, Ordering::SeqCst) != 0 {
                        post_pointer_hid(event)?;
                    }
                }
                PointerEvent::Dragged { .. } | PointerEvent::Scroll { .. } => post_pointer_hid(event)?,
            }
            if let PointerEvent::Move { at } | PointerEvent::Down { at, .. } | PointerEvent::Up { at, .. } | PointerEvent::Dragged { at, .. } = *event {
                expect = at;
            }
            std::thread::sleep(event.brief_pause());
        }
        // Never leave a button down.
        release_real_button(expect);
        // The pointer goes back to where the person left it, unless they took it.
        if !matches!(outcome, Err(UiaError::Interrupted(..))) {
            warp(saved);
        }
        outcome
    }

    fn pointer_still(&self) -> Option<Duration> {
        // Hardware state: moves and drags of the person's pointer (a warp makes no event).
        // SAFETY: plain queries with constant arguments.
        let since = |kind: u32| unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, kind) };
        let seconds = [MOUSE_MOVED, LEFT_DRAGGED, 7, 27].iter().map(|k| since(*k)).filter(|v| v.is_finite() && *v >= 0.0).fold(f64::INFINITY, f64::min);
        seconds.is_finite().then(|| Duration::from_secs_f64(seconds))
    }

    fn hold_modifiers(&self, flags: u64) {
        HELD_MODIFIERS.store(flags, Ordering::SeqCst);
    }

    fn select(&self, row: &Ax) -> Result<(), UiaError> {
        // The row's own selected state, where the app lets it be set.
        if row.settable("AXSelected") && row.set("AXSelected", &CFBoolean::true_value().as_CFType()) == kAXErrorSuccess {
            return Ok(());
        }
        // Else its table, outline or list: its selected rows become this one.
        let mut current = row.element("AXParent");
        for _ in 0..4 {
            let Some(container) = current else { break };
            if matches!(container.string("AXRole").as_deref(), Some("AXTable" | "AXOutline" | "AXList" | "AXBrowser")) && container.settable("AXSelectedRows") {
                // SAFETY: one live AXUIElement, retained by the array (kCFTypeArrayCallBacks) and released with it.
                let rows: CFArray<CFType> = unsafe {
                    let values = [row.0 as *const c_void];
                    let array = core_foundation::array::CFArrayCreate(ptr::null(), values.as_ptr(), 1, &core_foundation::array::kCFTypeArrayCallBacks);
                    CFArray::wrap_under_create_rule(array)
                };
                return match container.set("AXSelectedRows", &rows.as_CFType()) {
                    e if e == kAXErrorSuccess => Ok(()),
                    e => Err(ax_error(e, "select that row")),
                };
            }
            current = container.element("AXParent");
        }
        Err(UiaError::NotPossible("That row cannot be selected through Accessibility.".into()))
    }

    fn reduce_motion(&self) -> bool {
        // The Accessibility setting "Reduce motion", as System Settings keeps it.
        let key = CFString::new("reduceMotion");
        let domain = CFString::new("com.apple.universalaccess");
        // SAFETY: both strings live for the call; the result is +1 and released once.
        unsafe {
            let value = CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef());
            if value.is_null() {
                return false;
            }
            let on = core_foundation::base::CFGetTypeID(value) == core_foundation::boolean::CFBooleanGetTypeID() && value == core_foundation::boolean::kCFBooleanTrue as CFTypeRef;
            CFRelease(value);
            on
        }
    }

    fn pointer_location(&self) -> Option<(f64, f64)> {
        // SAFETY: a null source makes an event that only carries the current location; released once.
        unsafe {
            let event = CGEventCreate(ptr::null_mut());
            if event.is_null() {
                return None;
            }
            let at = CGEventGetLocation(event);
            CFRelease(event as CFTypeRef);
            Some((at.x, at.y))
        }
    }
}

/// CGEventType values for the pointer.
const MOUSE_MOVED: u32 = 5;
const LEFT_DOWN: u32 = 1;
const LEFT_UP: u32 = 2;
const RIGHT_DOWN: u32 = 3;
const RIGHT_UP: u32 = 4;
const LEFT_DRAGGED: u32 = 6;
const OTHER_DOWN: u32 = 25;
const OTHER_UP: u32 = 26;
/// `kCGMouseEventClickState`: 1 for a click, 2 for the second click of a double click.
const FIELD_CLICK_STATE: u32 = 1;
/// Modifier flags Flow's next pointer events carry (`Platform::hold_modifiers`): a shift-click or a
/// command-click in the app, with nothing pressed on the person's keyboard.
static HELD_MODIFIERS: AtomicU64 = AtomicU64::new(0);

/// Posts one pointer event to app `pid` only, tagged as FlowShip's own. Flow acts with its own cursor:
/// nothing goes in at the HID level, so the person's pointer never moves.
fn post_pointer(event: &super::pointer::PointerEvent, pid: Option<i32>) -> Result<(), UiaError> {
    let Some(pid) = pid else {
        return Err(UiaError::NotPossible("Flow acts with its own cursor and never moves your pointer.".into()));
    };
    let made = make_pointer_event(event)?;
    // SAFETY: a live event, posted and released once.
    unsafe {
        CGEventPostToPid(pid, made);
        CFRelease(made as CFTypeRef);
    }
    Ok(())
}

/// The button of the real pointer Flow holds down now: 0 none, 1 left, 2 right, 3 middle.
static REAL_DOWN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Lets go of the real pointer's button, when Flow holds one. Once, whoever asks first.
fn release_real_button(at: (f64, f64)) {
    use super::pointer::{Button, PointerEvent};
    let button = match REAL_DOWN.swap(0, Ordering::SeqCst) {
        1 => Button::Left,
        2 => Button::Right,
        3 => Button::Middle,
        _ => return,
    };
    let _ = post_pointer_hid(&PointerEvent::Up { at, button, count: 1 });
}

/// See `super::let_go_of_input`.
pub(crate) fn let_go_of_input() {
    HELD_MODIFIERS.store(0, Ordering::SeqCst);
    if REAL_DOWN.load(Ordering::SeqCst) != 0 {
        release_real_button(crate::platform::pointer_location().unwrap_or((0.0, 0.0)));
    }
}

/// `kCGHIDEventTap`: where the system's own pointer events enter.
const HID_TAP: u32 = 0;

/// Posts one pointer event at the system's input level, tagged as FlowShip's own (`real_pointer` only).
fn post_pointer_hid(event: &super::pointer::PointerEvent) -> Result<(), UiaError> {
    let made = make_pointer_event(event)?;
    // SAFETY: a live event, posted and released once.
    unsafe {
        CGEventPost(HID_TAP, made);
        CFRelease(made as CFTypeRef);
    }
    Ok(())
}

/// Moves the real pointer to `at` without an event, and lets the person's hand move it at once after
/// (no quarter second of suppressed input).
fn warp(at: (f64, f64)) {
    // SAFETY: plain calls with a point and a flag.
    unsafe {
        CGWarpMouseCursorPosition(Point { x: at.0, y: at.1 });
        CGAssociateMouseAndMouseCursorPosition(1);
    }
}

/// Runs osascript with `args`, giving up after `limit`: (succeeded, stdout, stderr).
fn run_osascript(args: &[&str], limit: Duration) -> Result<(bool, String, String), UiaError> {
    use std::io::Read as _;
    let mut child = flowship_mcp::process::command("/usr/bin/osascript")
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| UiaError::Failed(format!("Flow could not ask Safari: {e}")))?;
    let began = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if began.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(UiaError::Failed("Safari did not answer in time.".into()));
            }
        }
    };
    let (mut out, mut err) = (String::new(), String::new());
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    Ok((status.success(), out, err))
}

/// What Safari's answer to the page script says, when it says anything Flow knows.
pub(crate) fn page_answer(ok: bool, out: &str, err: &str) -> Option<Result<super::PageResult, UiaError>> {
    if err.contains("Allow JavaScript from Apple Events") {
        return Some(Ok(super::PageResult::ScriptsOff));
    }
    if err.contains("-1743") || err.contains("Not authorized to send Apple events") {
        return Some(Err(UiaError::NotPossible("FlowShip may not control Safari yet: allow it in System Settings, Privacy & Security, Automation".into())));
    }
    if !ok {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(out.trim()).ok()?;
    let changed = v.get("changed")?.as_bool()?;
    Some(Ok(if changed { super::PageResult::Changed } else { super::PageResult::Unchanged }))
}

/// One pointer event, tagged as FlowShip's own, with the modifiers Flow holds; the caller posts and releases it.
fn make_pointer_event(event: &super::pointer::PointerEvent) -> Result<*mut c_void, UiaError> {
    use super::pointer::{Button, PointerEvent};
    let button_code = |b: Button| match b {
        Button::Left => 0u32,
        Button::Right => 1,
        Button::Middle => 2,
    };
    // SAFETY: each created object is checked for null, used, and released once.
    unsafe {
        let source = CGEventSourceCreate(0);
        let made = match *event {
            PointerEvent::Move { at } => CGEventCreateMouseEvent(source, MOUSE_MOVED, Point { x: at.0, y: at.1 }, 0),
            PointerEvent::Down { at, button, .. } => {
                let kind = match button {
                    Button::Left => LEFT_DOWN,
                    Button::Right => RIGHT_DOWN,
                    Button::Middle => OTHER_DOWN,
                };
                CGEventCreateMouseEvent(source, kind, Point { x: at.0, y: at.1 }, button_code(button))
            }
            PointerEvent::Up { at, button, .. } => {
                let kind = match button {
                    Button::Left => LEFT_UP,
                    Button::Right => RIGHT_UP,
                    Button::Middle => OTHER_UP,
                };
                CGEventCreateMouseEvent(source, kind, Point { x: at.0, y: at.1 }, button_code(button))
            }
            PointerEvent::Dragged { at, button } => CGEventCreateMouseEvent(source, LEFT_DRAGGED, Point { x: at.0, y: at.1 }, button_code(button)),
            PointerEvent::Scroll { at, dx, dy } => {
                let e = CGEventCreateScrollWheelEvent2(source, 1, 2, dy, dx, 0);
                if !e.is_null() {
                    CGEventSetLocation(e, Point { x: at.0, y: at.1 });
                }
                e
            }
        };
        if !source.is_null() {
            CFRelease(source as CFTypeRef);
        }
        if made.is_null() {
            return Err(UiaError::Failed("Flow could not make a pointer event.".into()));
        }
        if let PointerEvent::Down { count, .. } | PointerEvent::Up { count, .. } = *event {
            CGEventSetIntegerValueField(made, FIELD_CLICK_STATE, i64::from(count));
        }
        let held = HELD_MODIFIERS.load(Ordering::SeqCst);
        if held != 0 {
            CGEventSetFlags(made, held);
        }
        CGEventSetIntegerValueField(made, FIELD_SOURCE_USER_DATA, SYNTHETIC_EVENT_TAG);
        Ok(made)
    }
}

/// The focused window is only a full-screen cover over the app's main window:
/// a video a browser plays in full screen. It holds the picture and nothing
/// else, so the main window (the page, the tab bar) is the one to read.
fn covers_main(focused: &Ax, app: &Ax) -> bool {
    if focused.string("AXSubrole").as_deref() != Some("AXDialog") || focused.boolean("AXFullScreen") != Some(true) {
        return false;
    }
    // SAFETY: both references are live CF objects.
    app.element("AXMainWindow").is_some_and(|main| unsafe { CFEqual(main.0 as CFTypeRef, focused.0 as CFTypeRef) == 0 } && main.string("AXSubrole").as_deref() == Some("AXStandardWindow"))
}

/// What opening an app by name would meet (`uia::opening`).
pub(crate) fn opening(name: &str) -> super::Opening {
    let wanted = name.trim().to_lowercase();
    let own = crate::brand::app_name().to_lowercase();
    if wanted == own || wanted == format!("{own}.app") {
        return super::Opening::Own;
    }
    // Only an exact name or bundle id: "Notes" must not find "Quick Notes".
    let apps: Vec<AppRef> = autoreleasepool(|_| {
        let list = NSWorkspace::sharedWorkspace().runningApplications();
        (0..list.count()).map(|i| list.objectAtIndex(i)).filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular).map(|a| app_ref(&a)).collect()
    });
    let Some(app) = apps.into_iter().find(|a| a.name.to_lowercase() == wanted || a.bundle_id.to_lowercase() == wanted) else { return super::Opening::No };
    if app.pid == own_pid() {
        return super::Opening::Own;
    }
    // Running with no window (the last one was closed): opening it is what brings a window back.
    match Ax::application(app.pid) {
        Some(element) if !every_window(&element).is_empty() => super::Opening::Running(app),
        _ => super::Opening::No,
    }
}

/// Brings a running app to the front, with no reopen event: no new window, no second copy.
pub(crate) fn bring_up(app: &AppRef) -> bool {
    autoreleasepool(|_| {
        NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid).is_some_and(|a| {
            a.unhide();
            a.activateWithOptions(NSApplicationActivationOptions::empty())
        })
    })
}

/// Every window of an app that Accessibility will give: the listed ones, and
/// the main and focused windows, which the list leaves out while another
/// window of the app covers them. A browser playing a video in full screen
/// lists only the video's window; its real window, with the tab bar, is then
/// only the app's main window. Each window once, the listed ones first.
fn every_window(app: &Ax) -> Vec<Ax> {
    let mut found: Vec<Ax> = Vec::new();
    let listed = app.elements("AXWindows", 200).into_iter().chain(app.elements("AXChildren", 64));
    for window in listed.chain(app.element("AXMainWindow")).chain(app.element("AXFocusedWindow")) {
        if window.string("AXRole").as_deref() != Some("AXWindow") {
            continue;
        }
        // SAFETY: both references are live CF objects.
        if found.iter().any(|w| unsafe { CFEqual(w.0 as CFTypeRef, window.0 as CFTypeRef) != 0 }) {
            continue;
        }
        found.push(window);
    }
    found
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

/// Text Flow types key by key like a person (`typing::key_by_key`): math for
/// an editor always; other text when it is short and on one line. Longer text
/// is pasted or inserted at once (Agent speed).
fn typed_by_hand(text: &str) -> bool {
    super::typing::key_by_key(text)
}

/// Types `text` one key at a time, as a person does: each character is the key
/// a person presses for it (with Shift where they hold it) carrying the
/// character itself, with the waits of the pace set now (`typing::pauses`). Pages see
/// real keys, so a math editor turns "/" into a fraction and "^" into an
/// exponent. `typing::MOVE_RIGHT` presses the Right arrow.
fn type_keys(pid: i32, text: &str, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
    let pauses = super::typing::pauses(text);
    for (c, pause) in text.chars().zip(pauses) {
        if stopped() {
            return Err(UiaError::Stopped);
        }
        if c == super::typing::MOVE_RIGHT {
            post_key(pid, 124, 0)?;
        } else {
            post_char(pid, c)?;
        }
        std::thread::sleep(Duration::from_millis(u64::from(pause)));
    }
    Ok(())
}

/// One character as one key press: the key a person presses for it, carrying the character.
fn post_char(pid: i32, c: char) -> Result<(), UiaError> {
    let chord = super::keys::typed_key(c);
    let mut units = [0u16; 2];
    let units = c.encode_utf16(&mut units);
    // SAFETY: each created object is checked for null, used, and released once;
    // `units` outlives the call that copies it.
    unsafe {
        let source = CGEventSourceCreate(0);
        for down in [true, false] {
            let event = CGEventCreateKeyboardEvent(source, chord.map_or(0, |k| k.code), down);
            if event.is_null() {
                if !source.is_null() {
                    CFRelease(source as CFTypeRef);
                }
                return Err(UiaError::Failed("Flow could not make a key event.".into()));
            }
            CGEventSetFlags(event, chord.map_or(0, |k| k.flags));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghost_run_input_watch_never_counts_flows_own_events() {
        // Flow's paste (Cmd+V posted at the HID tap) and its keys carry the tag: not the user.
        assert_eq!(user_event(KEY_DOWN, SYNTHETIC_EVENT_TAG), None);
        assert_eq!(user_event(FLAGS_CHANGED, SYNTHETIC_EVENT_TAG), None);
        assert_eq!(user_event(MOUSE_DOWNS[0], SYNTHETIC_EVENT_TAG), None);
        // The user's own keys, modifier keys (the dictation trigger) and clicks count.
        assert_eq!(user_event(KEY_DOWN, 0), Some(UserEvent::Key));
        assert_eq!(user_event(FLAGS_CHANGED, 0), Some(UserEvent::Key));
        for click in MOUSE_DOWNS {
            assert_eq!(user_event(click, 0), Some(UserEvent::Click));
        }
        // Key up, pointer moves and scrolling are not input that means the user is back.
        assert_eq!(user_event(11, 0), None);
        assert_eq!(user_event(5, 0), None);
        assert_eq!(user_event(22, 0), None);
    }

    // No test here creates a real event tap, posts an event, reads the real
    // idle state or shows a prompt: the watch's logic is called directly with
    // a stand-in for an event that it never reads.

    /// A stand-in for a CGEventRef: the watch only hands it on and asks `tag_of` about it.
    fn stand_in(byte: &mut u8) -> *mut c_void {
        (byte as *mut u8).cast()
    }

    fn times(stamps: &Stamps) -> (u64, u64) {
        (stamps.key_ms.load(Ordering::SeqCst), stamps.click_ms.load(Ordering::SeqCst))
    }

    #[test]
    fn ghost_run_input_watch_is_an_active_tap() {
        // kCGEventTapOptionDefault (0), not kCGEventTapOptionListenOnly (1): an
        // active tap needs Accessibility only; a listen-only one makes macOS ask
        // for Input Monitoring over the user's app.
        assert_eq!(INPUT_WATCH_OPTION, 0);
        assert_eq!((SESSION_TAP, TAIL_APPEND), (1, 1), "the session's events, behind every other tap");
        // The one tap here is created with those constants, not numbers written in place.
        let source = include_str!("macos.rs");
        let code = &source[..source.find("#[cfg(test)]\nmod tests {").expect("the tests module")];
        let calls: Vec<&str> = code.lines().map(str::trim).filter(|l| l.contains("CGEventTapCreate(") && !l.starts_with("fn ") && !l.starts_with("//")).collect();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(calls[0].contains("CGEventTapCreate(SESSION_TAP, TAIL_APPEND, INPUT_WATCH_OPTION, watch_mask(), input_tap, "), "{}", calls[0]);
        // It subscribes to key downs, modifier keys and mouse buttons going down, nothing else.
        assert_eq!(watch_mask(), (1 << 1) | (1 << 3) | (1 << 10) | (1 << 12) | (1 << 25));
    }

    #[test]
    fn ghost_run_input_watch_hands_every_event_back_unchanged() {
        let stamps = Stamps::new();
        let mut byte = 0u8;
        let event = stand_in(&mut byte);
        let subscribed: Vec<u32> = (0u32..64).filter(|t| watch_mask() & (1u64 << t) != 0).collect();
        let mut watched = WATCHED.to_vec();
        watched.sort_unstable();
        assert_eq!(subscribed, watched);
        // Every type it subscribes to, and the two "tap turned off" notices, with any tag.
        for event_type in subscribed.iter().chain(&TAP_DISABLED) {
            for tag in [0, SYNTHETIC_EVENT_TAG, 7] {
                let mut turned_on = false;
                let back = watch_event(&stamps, *event_type, event, |_| tag, || 5, || turned_on = true);
                assert_eq!(back, event, "type {event_type:#x}, tag {tag:#x}: the same event goes on");
                assert_eq!(turned_on, TAP_DISABLED.contains(event_type), "only a turned-off tap is turned on again");
                let back = watch_event(&stamps, *event_type, ptr::null_mut(), |_| -> i64 { panic!("a null event is never read") }, || 5, || {});
                assert!(back.is_null(), "a null event is handed back as it came");
            }
        }
        // The callback itself, on the paths that never read an event: the same event comes back.
        for event_type in TAP_DISABLED {
            // SAFETY: no tap exists in tests, so turning it on does nothing; the stand-in is not read.
            assert_eq!(unsafe { input_tap(ptr::null_mut(), event_type, event, ptr::null_mut()) }, event);
        }
        for event_type in WATCHED {
            // SAFETY: a null event is never read.
            assert!(unsafe { input_tap(ptr::null_mut(), event_type, ptr::null_mut(), ptr::null_mut()) }.is_null());
        }
    }

    #[test]
    fn ghost_run_input_watch_times_only_the_users_own_input() {
        let stamps = Stamps::new();
        let mut byte = 0u8;
        let event = stand_in(&mut byte);
        // FlowShip's own events (Flow's paste and keys, dictation's paste) carry its tag: not the user.
        for event_type in WATCHED {
            watch_event(&stamps, event_type, event, |_| SYNTHETIC_EVENT_TAG, || 1_000, || {});
        }
        assert_eq!(times(&stamps), (0, 0));
        // The user's key sets the key time only; a modifier key (the dictation trigger) is a key.
        watch_event(&stamps, KEY_DOWN, event, |_| 0, || 1_234, || {});
        assert_eq!(times(&stamps), (1_234, 0));
        watch_event(&stamps, FLAGS_CHANGED, event, |_| 0, || 1_500, || {});
        assert_eq!(times(&stamps), (1_500, 0));
        // The user's click sets the click time only.
        for (i, click) in MOUSE_DOWNS.iter().enumerate() {
            let at = 2_000 + i as u64;
            watch_event(&stamps, *click, event, |_| 0, || at, || {});
            assert_eq!(times(&stamps), (1_500, at));
        }
        // A tagged event after the user's leaves their times as they were.
        watch_event(&stamps, KEY_DOWN, event, |_| SYNTHETIC_EVENT_TAG, || 3_000, || {});
        // A "tap turned off" notice is no input.
        for event_type in TAP_DISABLED {
            watch_event(&stamps, event_type, event, |_| 0, || 9_999, || {});
        }
        assert_eq!(times(&stamps), (1_500, 2_002));
    }

    #[test]
    fn canvas_safaris_answers_to_the_page_script() {
        let off = "execution error: Safari got an error: You must enable 'Allow JavaScript from Apple Events' in the Developer section of Safari Settings to use 'do JavaScript'. (8)";
        assert_eq!(page_answer(false, "", off), Some(Ok(super::super::PageResult::ScriptsOff)));
        assert!(matches!(page_answer(false, "", "Not authorized to send Apple events to Safari. (-1743)"), Some(Err(UiaError::NotPossible(_)))));
        assert_eq!(page_answer(true, "{\"changed\":true}\n", ""), Some(Ok(super::super::PageResult::Changed)));
        assert_eq!(page_answer(true, "{\"changed\":false}", ""), Some(Ok(super::super::PageResult::Unchanged)));
        assert_eq!(page_answer(false, "", "some other error"), None);
        assert_eq!(page_answer(true, "missing value", ""), None);
    }

    #[test]
    fn ghost_run_input_watch_uses_flowships_one_tag() {
        // FlowShip's key tap (platform/macos/keys.rs, a private module this
        // layer cannot import) and the input watch must agree on the tag, or
        // Flow's own paste would count as the user's input again.
        let keys = include_str!("../platform/macos/keys.rs");
        let line = keys.lines().find(|l| l.contains("const SYNTHETIC_EVENT_TAG: i64 =")).expect("the key tap's tag");
        let value = line.split('=').nth(1).expect("a value").trim().trim_end_matches(';').replace('_', "");
        let theirs = i64::from_str_radix(value.trim_start_matches("0x"), 16).expect("a hex number");
        assert_eq!(theirs, SYNTHETIC_EVENT_TAG);
        assert_eq!(SYNTHETIC_EVENT_TAG.to_be_bytes()[2..], *b"FLSHIP");
    }

    #[test]
    fn ghost_run_input_watch_never_tries_without_accessibility() {
        let mut gate = WatchGate::default();
        // Without Accessibility the tap is never created, however often Ghost mode asks.
        for _ in 0..3 {
            assert!(!gate.may_try(false));
        }
        assert!(gate.may_try(true));
        // A try that failed is not repeated on a timer, so no retry can bring up a prompt...
        gate.failed = true;
        for _ in 0..3 {
            assert!(!gate.may_try(true));
        }
        // ...until a new grant: Accessibility seen off, then on.
        assert!(!gate.may_try(false));
        assert!(gate.may_try(true));
    }
}
