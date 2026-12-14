//! The floating speech bubble (macOS).
//!
//! `make_overlay` converts the bubble's Tauri window into an `NSPanel`
//! subclass with tauri-nspanel 2.1 (`canBecomeKeyWindow` and
//! `canBecomeMainWindow` are NO, floating, never hides on deactivate), then
//! adds the non-activating style mask, sets the level to
//! `NSStatusWindowLevel` (25), the collection behavior to
//! canJoinAllSpaces | fullScreenAuxiliary | stationary | ignoresCycle, and
//! ignores mouse events unless `interactive`. It reuses a panel that already
//! exists for the window label, and it works whether or not
//! `tauri_nspanel::init()` was registered (with the plugin, the panel is also
//! reachable through `ManagerExt::get_webview_panel`).
//!
//! `show_overlay` uses `orderFrontRegardless` (never `makeKeyAndOrderFront`),
//! `hide_overlay` uses `orderOut:`. All AppKit work runs on the main thread:
//! inline when called there, otherwise through `run_on_main_thread`.
//!
//! `bubble_position` returns the top-left corner Tauri's `set_position`
//! expects: logical points, origin at the top-left of the primary screen, y
//! growing downward. AppKit screen frames use points with the origin at the
//! bottom-left of the primary screen and y growing upward, so
//! `tauri_y = primary_height - cocoa_top_edge` (the same flip tao uses).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use core_foundation::base::{CFRelease, CFTypeRef};
use objc2::MainThreadMarker;
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSScreen, NSWindowStyleMask};
use tauri::Manager;
use tauri_nspanel::{CollectionBehavior, ManagerExt, PanelHandle, PanelLevel, WebviewPanelManager, WebviewWindowExt};

use super::super::PlatformError;
use super::{ffi, main_thread};

/// Gap between the bubble's bottom edge and the bottom of the usable screen
/// area (above the Dock), in points.
pub(crate) const BUBBLE_GAP: f64 = 8.0;
/// Rough Dock allowance used only when AppKit cannot be reached in time.
const DOCK_ALLOWANCE: f64 = 72.0;
const MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(2);
const POSITION_TIMEOUT: Duration = Duration::from_millis(300);

mod panel_class {
    // `tauri_panel!` adds `use` items for objc2 names to the module it expands
    // in, so it lives in its own module.
    tauri_nspanel::tauri_panel! {
        panel!(FlowShipOverlayPanel {
            config: {
                // Only while the user types a note to Flow in the agent overlay's banner.
                can_become_key_window: super::TYPING.load(std::sync::atomic::Ordering::SeqCst),
                can_become_main_window: false,
                is_floating_panel: true,
                hides_on_deactivate: false
            }
        })
    }
}
use panel_class::FlowShipOverlayPanel;

/// The agent overlay may become the key window: the user is typing a note in
/// its banner. The panel stays non-activating, so FlowShip never becomes the
/// front app and the app Flow works in keeps its place.
static TYPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Panels created by this module, by window label.
static PANELS: Mutex<Vec<(String, PanelHandle<tauri::Wry>)>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/* ------------------------------------------------------------- public API */

pub(crate) fn make_overlay(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    let target = window.clone();
    run_on_main_and_wait(window, move || configure(&target, interactive))
}

pub(crate) fn show_overlay(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    let target = window.clone();
    run_on_main_detached(window, move || match existing_panel(&target) {
        Some(panel) => panel.order_front_regardless(),
        None => order_native_window(&target, true),
    })
}

pub(crate) fn hide_overlay(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    let target = window.clone();
    run_on_main_detached(window, move || match existing_panel(&target) {
        Some(panel) => panel.hide(),
        None => order_native_window(&target, false),
    })
}

/// Lets the overlay take clicks (the pointer is over one of its buttons) or
/// pass every click through to the apps under it.
pub(crate) fn set_overlay_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    let target = window.clone();
    run_on_main_detached(window, move || {
        if let Some(panel) = existing_panel(&target) {
            panel.set_ignores_mouse_events(!interactive);
        }
    })
}

/// Gives the overlay the keyboard (`on`: the panel becomes key without
/// activating FlowShip, and its page gets the keystrokes) or gives it back to
/// the app in front (the panel leaves the screen for an instant and comes
/// back, which hands key status back to that app's window).
pub(crate) fn set_overlay_typing(window: &tauri::WebviewWindow, on: bool) -> Result<(), PlatformError> {
    let target = window.clone();
    run_on_main_and_wait(window, move || {
        let panel = existing_panel(&target).ok_or_else(|| PlatformError::Other("the overlay is not a panel".into()))?;
        if on {
            TYPING.store(true, std::sync::atomic::Ordering::SeqCst);
            panel.set_ignores_mouse_events(false);
            panel.order_front_regardless();
            panel.make_key_window();
            focus_webview(&target);
            return Ok(());
        }
        let was_typing = TYPING.swap(false, std::sync::atomic::Ordering::SeqCst);
        if was_typing && panel.as_panel().isKeyWindow() {
            // resignKeyWindow alone leaves the keyboard nowhere; ordering out
            // hands it back to the front app's window, and the ring comes back
            // in the same pass of the run loop, so nothing flickers.
            panel.hide();
            panel.order_front_regardless();
        }
        Ok(())
    })
}

/// Makes the page's web view the first responder, so a field it focuses gets the keys.
fn focus_webview(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| {
        let view = webview.inner();
        let Ok(ns_window) = webview_ns_window(view) else { return };
        // SAFETY: both are live AppKit objects owned by Tauri, used on the main thread.
        unsafe {
            let ns_window: &AnyObject = &*ns_window.cast::<AnyObject>();
            let view: &AnyObject = &*view.cast::<AnyObject>();
            let _: bool = msg_send![ns_window, makeFirstResponder: view];
        }
    });
}

fn webview_ns_window(view: *mut std::ffi::c_void) -> Result<*mut std::ffi::c_void, ()> {
    if view.is_null() {
        return Err(());
    }
    // SAFETY: `view` is the live WKWebView; `window` exists on every NSView.
    let window: *mut AnyObject = unsafe { msg_send![&*view.cast::<AnyObject>(), window] };
    if window.is_null() { Err(()) } else { Ok(window.cast()) }
}

/// Where the pointer is, in points from the top-left of the main display.
/// CoreGraphics, so any thread may ask.
pub(crate) fn pointer_location() -> Option<(f64, f64)> {
    // SAFETY: creates and releases a NULL-source event just to read the cursor.
    unsafe {
        let event = ffi::CGEventCreate(ptr::null_mut());
        if event.is_null() {
            return None;
        }
        let point = ffi::CGEventGetLocation(event);
        CFRelease(event as CFTypeRef);
        Some((point.x, point.y))
    }
}

/// The camera housing at the top of the main display (MacBooks since 2021):
/// its left edge and width from the display's left, and its height (the
/// safe-area inset). `None` on a display without one, and before macOS 12.
pub(crate) fn main_screen_notch() -> Option<super::super::Notch> {
    main_thread::run_on_main(POSITION_TIMEOUT, appkit_notch).flatten()
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct EdgeInsets {
    top: f64,
    left: f64,
    bottom: f64,
    right: f64,
}

// SAFETY: the same layout and encoding as AppKit's NSEdgeInsets (four CGFloats).
unsafe impl objc2::Encode for EdgeInsets {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct("NSEdgeInsets", &[<f64 as objc2::Encode>::ENCODING; 4]);
}

/// Main thread only (NSScreen).
fn appkit_notch() -> Option<super::super::Notch> {
    let mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let screens = NSScreen::screens(mtm);
        let screen = screens.firstObject()?;
        notch_of(&screen)
    })
}

/// The camera housing of one screen, measured from its safe area and the
/// two auxiliary areas beside the camera. Main thread only.
pub(super) fn notch_of(screen: &NSScreen) -> Option<super::super::Notch> {
    let has = |name: &std::ffi::CStr| -> bool {
        let selector = objc2::runtime::Sel::register(name);
        // SAFETY: respondsToSelector: exists on every NSObject.
        unsafe { msg_send![screen, respondsToSelector: selector] }
    };
    if !has(c"safeAreaInsets") || !has(c"auxiliaryTopLeftArea") || !has(c"auxiliaryTopRightArea") {
        return None;
    }
    // SAFETY: the selectors exist (checked above) and return these types.
    let (insets, left, right): (EdgeInsets, objc2_foundation::NSRect, objc2_foundation::NSRect) =
        unsafe { (msg_send![screen, safeAreaInsets], msg_send![screen, auxiliaryTopLeftArea], msg_send![screen, auxiliaryTopRightArea]) };
    let frame = screen.frame();
    notch_from(frame.origin.x, insets.top, (left.origin.x, left.size.width), right.origin.x)
}

/// The notch from a screen's left edge, its safe-area top inset, the area left
/// of the camera (x, width) and where the area right of it starts. None when
/// any part says there is no camera housing.
pub(crate) fn notch_from(frame_x: f64, safe_top: f64, left: (f64, f64), right_x: f64) -> Option<super::super::Notch> {
    let start = left.0 + left.1;
    let width = right_x - start;
    (safe_top > 0.0 && width > 0.0 && left.1 > 0.0).then_some(super::super::Notch { x: start - frame_x, width, height: safe_top })
}

pub(crate) fn bubble_position(width: f64, height: f64) -> (f64, f64) {
    let (width, height) = (positive_or_zero(width), positive_or_zero(height));
    main_thread::run_on_main(POSITION_TIMEOUT, move || appkit_bubble_position(width, height)).flatten().unwrap_or_else(|| display_bubble_position(width, height))
}

/* ---------------------------------------------------------- panel set-up */

fn configure(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    let panel = panel_for(window)?;
    // `setFloatingPanel:` also resets the level to NSFloatingWindowLevel, so it
    // must come before `set_level`.
    panel.set_floating_panel(true);
    panel.set_hides_on_deactivate(false);
    panel.set_works_when_modal(true);
    if let Err(error) = panel.add_style_mask(NSWindowStyleMask::NonactivatingPanel) {
        log::warn!("bubble panel: {error}");
    }
    panel.set_collection_behavior(CollectionBehavior::new().can_join_all_spaces().full_screen_auxiliary().stationary().ignores_cycle().value());
    panel.set_level(PanelLevel::Status.value());
    panel.set_ignores_mouse_events(!interactive);
    Ok(())
}

fn plugin_registered(window: &tauri::WebviewWindow) -> bool {
    window.try_state::<WebviewPanelManager<tauri::Wry>>().is_some()
}

/// The panel for this window, if one was already made (by us or through the plugin).
fn existing_panel(window: &tauri::WebviewWindow) -> Option<PanelHandle<tauri::Wry>> {
    let label = window.label();
    if let Some((_, panel)) = lock(&PANELS).iter().find(|(l, _)| l == label) {
        return Some(panel.clone());
    }
    // `get_webview_panel` panics without the plugin's state, so check first.
    if plugin_registered(window) {
        return window.get_webview_panel(label).ok();
    }
    None
}

fn panel_for(window: &tauri::WebviewWindow) -> Result<PanelHandle<tauri::Wry>, PlatformError> {
    if let Some(panel) = existing_panel(window) {
        return Ok(panel);
    }
    let converted: PanelHandle<tauri::Wry> =
        if plugin_registered(window) { window.to_panel::<FlowShipOverlayPanel>().map_err(panel_error)? } else { Arc::new(FlowShipOverlayPanel::from_window(window).map_err(panel_error)?) };
    lock(&PANELS).push((window.label().to_string(), converted.clone()));
    Ok(converted)
}

fn panel_error(error: tauri::Error) -> PlatformError {
    PlatformError::Other(format!("could not turn the bubble window into a panel: {error}"))
}

/// Fallback for a window that was never made into a panel.
fn order_native_window(window: &tauri::WebviewWindow, show: bool) {
    let Ok(ns_window) = window.ns_window() else {
        return;
    };
    if ns_window.is_null() {
        return;
    }
    // SAFETY: `ns_window` is the live NSWindow Tauri owns, used on the main
    // thread; both selectors exist on every NSWindow.
    unsafe {
        let ns_window: &AnyObject = &*ns_window.cast::<AnyObject>();
        if show {
            let _: () = msg_send![ns_window, orderFrontRegardless];
        } else {
            let _: () = msg_send![ns_window, orderOut: ptr::null::<AnyObject>()];
        }
    }
}

/* -------------------------------------------------- main-thread plumbing */

pub(super) fn run_on_main_and_wait<F>(window: &tauri::WebviewWindow, f: F) -> Result<(), PlatformError>
where
    F: FnOnce() -> Result<(), PlatformError> + Send + 'static,
{
    let guarded = move || catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(PlatformError::Other("bubble set-up failed".into())));
    if main_thread::is_main_thread() {
        return guarded();
    }
    let (tx, rx) = mpsc::sync_channel(1);
    window
        .run_on_main_thread(move || {
            let _ = tx.send(guarded());
        })
        .map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))?;
    rx.recv_timeout(MAIN_THREAD_TIMEOUT).unwrap_or_else(|_| Err(PlatformError::Other("the main thread did not answer in time".into())))
}

fn run_on_main_detached<F>(window: &tauri::WebviewWindow, f: F) -> Result<(), PlatformError>
where
    F: FnOnce() + Send + 'static,
{
    let guarded = move || {
        let _ = catch_unwind(AssertUnwindSafe(f));
    };
    if main_thread::is_main_thread() {
        guarded();
        return Ok(());
    }
    window.run_on_main_thread(guarded).map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))
}

/* ------------------------------------------------------------- position */

/// An axis-aligned rectangle (origin plus size), in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

fn positive_or_zero(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 { value } else { 0.0 }
}

/// Main thread only (NSScreen).
fn appkit_bubble_position(width: f64, height: f64) -> Option<(f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let mut frames = Vec::new();
        let mut visible = Vec::new();
        for screen in NSScreen::screens(mtm).iter() {
            let f = screen.frame();
            let v = screen.visibleFrame();
            frames.push(Rect { x: f.origin.x, y: f.origin.y, w: f.size.width, h: f.size.height });
            visible.push(Rect { x: v.origin.x, y: v.origin.y, w: v.size.width, h: v.size.height });
        }
        let primary_height = frames.first()?.h;
        let mouse = NSEvent::mouseLocation();
        let index = screen_index_for_point(&frames, mouse.x, mouse.y).unwrap_or(0);
        Some(bubble_top_left(*visible.get(index)?, primary_height, width, height, BUBBLE_GAP))
    })
}

/// Fallback when the main thread is busy: CoreGraphics display bounds (already
/// in top-left global coordinates) minus a rough Dock allowance.
fn display_bubble_position(width: f64, height: f64) -> (f64, f64) {
    // SAFETY: creates and releases a NULL-source event just to read the cursor.
    let cursor = unsafe {
        let event = ffi::CGEventCreate(ptr::null_mut());
        if event.is_null() {
            ffi::CGPoint::default()
        } else {
            let point = ffi::CGEventGetLocation(event);
            CFRelease(event as CFTypeRef);
            point
        }
    };
    let mut display = 0u32;
    let mut count = 0u32;
    // SAFETY: valid out pointers for one display id.
    let found = unsafe { ffi::CGGetDisplaysWithPoint(cursor, 1, &mut display, &mut count) } == 0 && count > 0;
    // SAFETY: plain display queries.
    let bounds = unsafe { ffi::CGDisplayBounds(if found { display } else { ffi::CGMainDisplayID() }) };
    let bounds = Rect { x: bounds.origin.x, y: bounds.origin.y, w: bounds.size.width, h: bounds.size.height };
    fallback_top_left(bounds, width, height)
}

/// Index of the screen whose frame contains the point (Cocoa coordinates).
/// Edges count as inside, since the pointer can sit exactly on a top edge.
pub(crate) fn screen_index_for_point(frames: &[Rect], x: f64, y: f64) -> Option<usize> {
    frames.iter().position(|f| x >= f.x && x <= f.x + f.w && y >= f.y && y <= f.y + f.h)
}

/// Bottom-centre of `visible` (Cocoa coordinates), converted to the top-left
/// corner in Tauri coordinates.
pub(crate) fn bubble_top_left(visible: Rect, primary_height: f64, width: f64, height: f64, gap: f64) -> (f64, f64) {
    let x = if width >= visible.w { visible.x } else { visible.x + (visible.w - width) / 2.0 };
    let cocoa_top = visible.y + gap + height;
    (x, primary_height - cocoa_top)
}

/// Bottom-centre of a display given in top-left coordinates, leaving room for a Dock.
pub(crate) fn fallback_top_left(bounds: Rect, width: f64, height: f64) -> (f64, f64) {
    let x = bounds.x + ((bounds.w - width) / 2.0).max(0.0);
    let y = bounds.y + bounds.h - height - DOCK_ALLOWANCE - BUBBLE_GAP;
    (x, y.max(bounds.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: Rect = Rect { x: 0.0, y: 0.0, w: 1512.0, h: 982.0 };
    /// A second display to the right, its bottom 200 pt above the primary's.
    const SECOND: Rect = Rect { x: 1512.0, y: 200.0, w: 1920.0, h: 1080.0 };

    #[test]
    fn picks_the_screen_under_the_pointer() {
        let frames = [PRIMARY, SECOND];
        assert_eq!(screen_index_for_point(&frames, 100.0, 100.0), Some(0));
        assert_eq!(screen_index_for_point(&frames, 2000.0, 900.0), Some(1));
        // Exactly on the primary's top edge.
        assert_eq!(screen_index_for_point(&frames, 10.0, 982.0), Some(0));
        assert_eq!(screen_index_for_point(&frames, -50.0, 10.0), None);
    }

    #[test]
    fn bottom_centre_on_the_primary_screen() {
        // Visible frame: Dock 70 pt at the bottom, menu bar 37 pt at the top.
        let visible = Rect { x: 0.0, y: 70.0, w: 1512.0, h: 875.0 };
        let (x, y) = bubble_top_left(visible, PRIMARY.h, 200.0, 48.0, 8.0);
        assert_eq!(x, 656.0);
        // Cocoa top edge = 70 + 8 + 48 = 126, so 982 - 126 = 856 from the top.
        assert_eq!(y, 856.0);
    }

    #[test]
    fn bottom_centre_on_a_secondary_screen() {
        let visible = Rect { x: 1512.0, y: 200.0, w: 1920.0, h: 1055.0 };
        let (x, y) = bubble_top_left(visible, PRIMARY.h, 300.0, 50.0, 0.0);
        assert_eq!(x, 1512.0 + 810.0);
        // Tauri y is measured down from the primary screen's top edge.
        assert_eq!(y, 982.0 - 250.0);
    }

    #[test]
    fn oversized_bubble_is_left_aligned() {
        let visible = Rect { x: 10.0, y: 0.0, w: 100.0, h: 100.0 };
        assert_eq!(bubble_top_left(visible, 100.0, 300.0, 10.0, 0.0).0, 10.0);
    }

    #[test]
    fn fallback_stays_on_the_display() {
        let bounds = Rect { x: 0.0, y: 0.0, w: 1000.0, h: 800.0 };
        let (x, y) = fallback_top_left(bounds, 200.0, 50.0);
        assert_eq!(x, 400.0);
        assert_eq!(y, 800.0 - 50.0 - DOCK_ALLOWANCE - BUBBLE_GAP);
        let (_, y) = fallback_top_left(bounds, 200.0, 5000.0);
        assert_eq!(y, 0.0);
    }

    #[test]
    fn the_notch_is_measured_from_the_areas_beside_the_camera() {
        // 14-inch MacBook Pro: the area left of the camera ends at 663.5, the right one starts at 848.5, the safe area is 32.
        let n = notch_from(0.0, 32.0, (0.0, 663.5), 848.5).unwrap();
        assert_eq!((n.x, n.width, n.height), (663.5, 185.0, 32.0));
        // On a screen to the right of the main one, x is from that screen's own left edge.
        let n = notch_from(1920.0, 32.0, (1920.0, 663.5), 2768.5).unwrap();
        assert_eq!(n.x, 663.5);
        // No safe area, or no gap between the areas: no notch.
        assert!(notch_from(0.0, 0.0, (0.0, 663.5), 848.5).is_none());
        assert!(notch_from(0.0, 32.0, (0.0, 0.0), 0.0).is_none());
        assert!(notch_from(0.0, 32.0, (0.0, 756.0), 756.0).is_none());
    }

    #[test]
    fn bad_sizes_become_zero() {
        assert_eq!(positive_or_zero(f64::NAN), 0.0);
        assert_eq!(positive_or_zero(-3.0), 0.0);
        assert_eq!(positive_or_zero(12.5), 12.5);
    }
}
