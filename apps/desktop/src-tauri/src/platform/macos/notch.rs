//! The notch surface's native parts (macOS): the screen it sits on, its
//! window's frame, the pointer coming onto it or leaving it, and display
//! changes.
//!
//! The pointer is watched with one `NSTrackingArea` on the window's content
//! view (mouse entered and exited, active always, the view's visible rect),
//! so AppKit reports the two crossings whichever app is in front and
//! FlowShip never has to ask where the pointer is. Nothing here runs while
//! the pointer stays put: no timer, no polling. The area follows the window
//! as it grows and shrinks.
//!
//! Display changes come from `NSApplicationDidChangeScreenParametersNotification`.

use std::ptr;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSScreen};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::super::{NotchScreen, PlatformError};
use super::{main_thread, overlay};

const SCREEN_TIMEOUT: Duration = Duration::from_millis(300);
/// The menu bar's height when the visible frame does not say (the menu bar hides itself).
const MENU_BAR_FALLBACK: f64 = 24.0;
/// NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect.
const TRACKING_OPTIONS: usize = 0x01 | 0x80 | 0x200;

type Hover = Box<dyn Fn(bool) + Send + Sync>;

/// Who hears the pointer's crossings. One notch surface, so one listener.
static HOVER: Mutex<Option<Hover>> = Mutex::new(None);
/// The tracking area is added once per window.
static TRACKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn hover(inside: bool) {
    if let Some(listener) = lock(&HOVER).as_ref() {
        listener(inside);
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class adds no ivars.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FlowShipNotchPointer"]
    struct PointerOwner;

    unsafe impl NSObjectProtocol for PointerOwner {}

    impl PointerOwner {
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            hover(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            hover(false);
        }
    }
);

/* ------------------------------------------------------------- the screen */

pub(crate) fn notch_screen() -> Option<NotchScreen> {
    main_thread::run_on_main(SCREEN_TIMEOUT, appkit_screen).flatten()
}

/// Main thread only (NSScreen). The first screen is the one with the menu bar.
fn appkit_screen() -> Option<NotchScreen> {
    let mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let screens = NSScreen::screens(mtm);
        let screen = screens.firstObject()?;
        let frame = screen.frame();
        let visible = screen.visibleFrame();
        // This is the main display, so it is also the one the flip is measured from.
        let primary = frame.size.height;
        Some(screen_from((frame.origin.x, frame.origin.y, frame.size.width, frame.size.height), (visible.origin.y, visible.size.height), primary, overlay::notch_of(&screen)))
    })
}

/// The main display's highest refresh rate in frames a second (120 on a ProMotion display), for the fade test.
pub(crate) fn main_screen_hz() -> Option<i64> {
    main_thread::run_on_main(SCREEN_TIMEOUT, || {
        let mtm = MainThreadMarker::new()?;
        autoreleasepool(|_| NSScreen::screens(mtm).firstObject().map(|s| s.maximumFramesPerSecond() as i64))
    })
    .flatten()
}

/// A screen in top-left points from AppKit's bottom-left frame: `frame` is
/// (x, y, width, height), `visible` the visible frame's (y, height), and
/// `primary` the main display's height, which the flip is measured from.
pub(crate) fn screen_from(frame: (f64, f64, f64, f64), visible: (f64, f64), primary: f64, notch: Option<super::super::Notch>) -> NotchScreen {
    let (x, y, width, height) = frame;
    let top = y + height;
    let visible_top = visible.0 + visible.1;
    let bar = top - visible_top;
    // A notch's safe area is the menu bar's height there; a hidden menu bar leaves no gap to measure.
    let menu_bar = if bar > 0.5 { bar } else { notch.map(|n| n.height).unwrap_or(MENU_BAR_FALLBACK) };
    NotchScreen { x, y: primary - top, width, height, notch, menu_bar }
}

/* ------------------------------------------------------------- the frame */

pub(crate) fn place_overlay(window: &tauri::WebviewWindow, x: f64, y: f64, width: f64, height: f64) -> Result<(), PlatformError> {
    if ![x, y, width, height].iter().all(|v| v.is_finite()) || width <= 0.0 || height <= 0.0 {
        return Err(PlatformError::Other("the overlay's frame is not a real size".into()));
    }
    let target = window.clone();
    overlay::run_on_main_and_wait(window, move || {
        let mtm = MainThreadMarker::new().ok_or_else(|| PlatformError::Other("not on the main thread".into()))?;
        let primary = NSScreen::screens(mtm).firstObject().map(|s| s.frame().size.height).ok_or_else(|| PlatformError::Other("no screen".into()))?;
        let ns_window = target.ns_window().map_err(|e| PlatformError::Other(format!("no window: {e}")))?;
        if ns_window.is_null() {
            return Err(PlatformError::Other("no window".into()));
        }
        let frame = NSRect::new(NSPoint::new(x, primary - (y + height)), NSSize::new(width, height));
        // SAFETY: the live NSWindow Tauri owns, on the main thread; setFrame:display: exists on every NSWindow.
        unsafe {
            let ns_window: &AnyObject = &*ns_window.cast::<AnyObject>();
            let _: () = msg_send![ns_window, setFrame: frame, display: true];
        }
        Ok(())
    })
}

/* --------------------------------------------------------- the pointer */

pub(crate) fn track_pointer(window: &tauri::WebviewWindow, on_change: Hover) -> Result<(), PlatformError> {
    *lock(&HOVER) = Some(on_change);
    let label = window.label().to_string();
    if lock(&TRACKED).contains(&label) {
        return Ok(());
    }
    let target = window.clone();
    overlay::run_on_main_and_wait(window, move || {
        let mtm = MainThreadMarker::new().ok_or_else(|| PlatformError::Other("not on the main thread".into()))?;
        let ns_window = target.ns_window().map_err(|e| PlatformError::Other(format!("no window: {e}")))?;
        if ns_window.is_null() {
            return Err(PlatformError::Other("no window".into()));
        }
        let class = AnyClass::get(c"NSTrackingArea").ok_or_else(|| PlatformError::Other("no NSTrackingArea".into()))?;
        // SAFETY: live AppKit objects on the main thread. The area is made with
        // alloc and init (+1), handed to the view (which keeps it), and our
        // reference is released when `area` drops. NSTrackingArea does not
        // keep its owner, so the owner is kept for the life of the app.
        unsafe {
            let ns_window: &AnyObject = &*ns_window.cast::<AnyObject>();
            let content: *mut AnyObject = msg_send![ns_window, contentView];
            if content.is_null() {
                return Err(PlatformError::Other("the window has no content view".into()));
            }
            let content: &AnyObject = &*content;
            let owner: Retained<PointerOwner> = msg_send![PointerOwner::alloc(mtm), init];
            let bounds: NSRect = msg_send![content, bounds];
            let allocated: *mut AnyObject = msg_send![class, alloc];
            let made: *mut AnyObject = msg_send![allocated, initWithRect: bounds, options: TRACKING_OPTIONS, owner: &*owner, userInfo: ptr::null::<AnyObject>()];
            let area = Retained::from_raw(made).ok_or_else(|| PlatformError::Other("could not make the tracking area".into()))?;
            let _: () = msg_send![content, addTrackingArea: &*area];
            std::mem::forget(owner);
        }
        lock(&TRACKED).push(target.label().to_string());
        Ok(())
    })
}

/* ------------------------------------------------------ display changes */

pub(crate) fn on_screens_changed(callback: Box<dyn Fn() + Send + Sync>) {
    main_thread::spawn_on_main(move || {
        let Some(center_class) = AnyClass::get(c"NSNotificationCenter") else { return };
        let name = NSString::from_str("NSApplicationDidChangeScreenParametersNotification");
        let block = RcBlock::new(move |_note: *mut AnyObject| callback());
        // SAFETY: -addObserverForName:object:queue:usingBlock: takes a name, a
        // nil sender, a nil queue (the block runs where the notification is
        // posted, the main thread) and a block (NSNotification *); the center
        // copies the block and keeps the observer for the life of the app.
        unsafe {
            let center: *mut AnyObject = msg_send![center_class, defaultCenter];
            if center.is_null() {
                return;
            }
            let _observer: *mut AnyObject = msg_send![&*center, addObserverForName: &*name, object: ptr::null::<AnyObject>(), queue: ptr::null::<AnyObject>(), usingBlock: &*block];
        }
    });
}

/* ------------------------------------------------- the pointer's moves */

/// NSEventMaskMouseMoved | NSEventMaskLeftMouseDragged | NSEventMaskRightMouseDragged | NSEventMaskOtherMouseDragged.
const MOVE_MASK: u64 = (1 << 5) | (1 << 6) | (1 << 7) | (1 << 27);

/// The two monitors while they are installed (raw pointers, owned by AppKit until removed).
static MOVE_MONITORS: Mutex<Option<(usize, usize)>> = Mutex::new(None);

type Moves = Box<dyn Fn(f64, f64) + Send + Sync>;

/// Calls `on_move` with the pointer's position (points from the main
/// display's top-left) each time the pointer moves anywhere, or stops when
/// None. A global monitor hears moves over other apps and a local one over
/// FlowShip's own windows; mouse moves need no permission. Between moves
/// nothing runs, and nothing at all once stopped.
pub(crate) fn watch_moves(on_move: Option<Moves>) {
    main_thread::spawn_on_main(move || {
        let Some(class) = AnyClass::get(c"NSEvent") else { return };
        let mut installed = lock(&MOVE_MONITORS);
        // SAFETY: +addGlobalMonitorForEventsMatchingMask:handler:,
        // +addLocalMonitorForEventsMatchingMask:handler: and +removeMonitor:
        // on the main thread; AppKit copies each block and keeps each monitor
        // until it is removed. The local block hands the event on unchanged.
        unsafe {
            match on_move {
                None => {
                    if let Some((global, local)) = installed.take() {
                        let _: () = msg_send![class, removeMonitor: global as *mut AnyObject];
                        let _: () = msg_send![class, removeMonitor: local as *mut AnyObject];
                    }
                }
                Some(on_move) => {
                    if installed.is_some() {
                        return;
                    }
                    let on_move = std::sync::Arc::new(on_move);
                    let here = move || {
                        let Some(mtm) = MainThreadMarker::new() else { return };
                        let at = NSEvent::mouseLocation();
                        let Some(primary) = NSScreen::screens(mtm).firstObject().map(|s| s.frame().size.height) else { return };
                        (on_move)(at.x, primary - at.y);
                    };
                    let here = std::sync::Arc::new(here);
                    let global_here = here.clone();
                    let global_block = RcBlock::new(move |_event: *mut AnyObject| global_here());
                    let local_here = here.clone();
                    let local_block = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
                        local_here();
                        event
                    });
                    let global: *mut AnyObject = msg_send![class, addGlobalMonitorForEventsMatchingMask: MOVE_MASK, handler: &*global_block];
                    let local: *mut AnyObject = msg_send![class, addLocalMonitorForEventsMatchingMask: MOVE_MASK, handler: &*local_block];
                    if !global.is_null() && !local.is_null() {
                        *installed = Some((global as usize, local as usize));
                    }
                }
            }
        }
    });
}

/* ------------------------------------------------- the person went elsewhere */

/// What each notification means, for the log.
const AWAY: [(&str, &str, bool); 5] = [
    ("NSWorkspaceDidActivateApplicationNotification", "another app came forward", false),
    ("NSWorkspaceActiveSpaceDidChangeNotification", "another Space", false),
    ("NSWorkspaceScreensDidSleepNotification", "the screen slept", false),
    ("NSWorkspaceSessionDidResignActiveNotification", "the session was switched away", false),
    // Posted to every app when the screen locks.
    ("com.apple.screenIsLocked", "the screen locked", true),
];

pub(crate) fn on_person_away(callback: Box<dyn Fn(&'static str) + Send + Sync>) {
    let callback = std::sync::Arc::new(callback);
    main_thread::spawn_on_main(move || {
        // SAFETY: the shared workspace's notification center, the distributed
        // center, and -addObserverForName:object:queue:usingBlock: with a nil
        // sender and a nil queue (the block runs where it is posted); each
        // center copies its block and keeps the observer for the life of the app.
        unsafe {
            let workspace: *mut AnyObject = match AnyClass::get(c"NSWorkspace") {
                Some(class) => msg_send![class, sharedWorkspace],
                None => ptr::null_mut(),
            };
            let local: *mut AnyObject = if workspace.is_null() { ptr::null_mut() } else { msg_send![&*workspace, notificationCenter] };
            let distributed: *mut AnyObject = match AnyClass::get(c"NSDistributedNotificationCenter") {
                Some(class) => msg_send![class, defaultCenter],
                None => ptr::null_mut(),
            };
            for (name, why, global) in AWAY {
                let center = if global { distributed } else { local };
                if center.is_null() {
                    continue;
                }
                let heard = callback.clone();
                let block = RcBlock::new(move |_note: *mut AnyObject| heard(why));
                let name = NSString::from_str(name);
                let _observer: *mut AnyObject = msg_send![&*center, addObserverForName: &*name, object: ptr::null::<AnyObject>(), queue: ptr::null::<AnyObject>(), usingBlock: &*block];
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Notch;

    #[test]
    fn the_owners_macbook_screen_in_top_left_points() {
        // 14-inch MacBook Pro: 1512 by 982, menu bar 32 (the safe area), Dock at the bottom.
        let notch = Some(Notch { x: 664.0, width: 185.0, height: 32.0 });
        let s = screen_from((0.0, 0.0, 1512.0, 982.0), (70.0, 880.0), 982.0, notch);
        assert_eq!((s.x, s.y, s.width, s.height), (0.0, 0.0, 1512.0, 982.0));
        assert_eq!(s.menu_bar, 32.0);
        assert_eq!(s.notch, notch);
    }

    #[test]
    fn a_hidden_menu_bar_falls_back_to_the_notch_or_the_usual_height() {
        let notch = Some(Notch { x: 664.0, width: 185.0, height: 32.0 });
        assert_eq!(screen_from((0.0, 0.0, 1512.0, 982.0), (0.0, 982.0), 982.0, notch).menu_bar, 32.0);
        assert_eq!(screen_from((0.0, 0.0, 1920.0, 1080.0), (0.0, 1080.0), 1080.0, None).menu_bar, MENU_BAR_FALLBACK);
    }

    #[test]
    fn a_main_screen_above_or_beside_others_flips_from_its_own_top() {
        // An external display as the main screen: no notch, menu bar 25.
        let s = screen_from((0.0, 0.0, 2560.0, 1440.0), (0.0, 1415.0), 1440.0, None);
        assert_eq!(s.y, 0.0);
        assert_eq!(s.menu_bar, 25.0);
        assert!(s.notch.is_none());
    }
}
