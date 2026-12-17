//! The notch surface's native parts (macOS): the screen it sits on, its
//! window's frame, the pointer's moves, and display changes.
//!
//! The pointer is watched with a global and a local `NSEvent` monitor for
//! mouse moved and dragged (`watch_moves`), one pair per watcher (the notch,
//! the pointer companion), so AppKit reports every move whichever app is in
//! front, whether or not the notch window takes mouse events at that moment.
//! Nothing here runs while the pointer stays put: no timer, no polling.
//!
//! Display changes come from `NSApplicationDidChangeScreenParametersNotification`.

use std::ptr;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSEvent, NSScreen};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::super::{NotchScreen, PlatformError};
use super::{main_thread, overlay};

const SCREEN_TIMEOUT: Duration = Duration::from_millis(300);
/// The menu bar's height when the visible frame does not say (the menu bar hides itself).
const MENU_BAR_FALLBACK: f64 = 24.0;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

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

/// Shrinks the notch window to `clip` (at idle: the camera housing, which
/// full-screen video never reaches) or gives it back its whole frame `full`
/// (None), with the page's web view kept at `full`'s size and place on
/// screen either way: the page lays out at one size forever and nothing it
/// draws moves on screen; only how much of it the window shows changes. The
/// window's frame and the web view's frame change in the same pass of the run
/// loop, so they reach the screen together. Rects are in points from the main
/// display's top-left.
/// The window's WKWebView: the content view itself or a view under it (wry puts it in a parent view).
fn find_web_view(view: *mut AnyObject) -> *mut AnyObject {
    let Some(class) = AnyClass::get(c"WKWebView") else { return ptr::null_mut() };
    if view.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `view` is a live NSView on the main thread; isKindOfClass:, subviews, count and objectAtIndex: exist.
    unsafe {
        let is_web: bool = msg_send![&*view, isKindOfClass: class];
        if is_web {
            return view;
        }
        let subviews: *mut AnyObject = msg_send![&*view, subviews];
        if subviews.is_null() {
            return ptr::null_mut();
        }
        let count: usize = msg_send![&*subviews, count];
        for i in 0..count {
            let child: *mut AnyObject = msg_send![&*subviews, objectAtIndex: i];
            let found = find_web_view(child);
            if !found.is_null() {
                return found;
            }
        }
    }
    ptr::null_mut()
}

pub(crate) fn clip_overlay(window: &tauri::WebviewWindow, full: (f64, f64, f64, f64), clip: Option<(f64, f64, f64, f64)>) -> Result<(), PlatformError> {
    let shown = clip.unwrap_or(full);
    if ![full.0, full.1, full.2, full.3, shown.0, shown.1, shown.2, shown.3].iter().all(|v| v.is_finite()) || shown.2 <= 0.0 || shown.3 <= 0.0 || full.2 <= 0.0 || full.3 <= 0.0 {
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
        // SAFETY: the live NSWindow on the main thread; contentView exists on every window.
        let content: *mut AnyObject = unsafe { msg_send![&*ns_window.cast::<AnyObject>(), contentView] };
        let view = find_web_view(content);
        if view.is_null() {
            return Err(PlatformError::Other("no web view".into()));
        }
        let window_frame = NSRect::new(NSPoint::new(shown.0, primary - (shown.1 + shown.3)), NSSize::new(shown.2, shown.3));
        // The web view inside the window's content, bottom-left origin: where `full` is relative to `shown`.
        let view_frame = NSRect::new(NSPoint::new(full.0 - shown.0, (shown.1 + shown.3) - (full.1 + full.3)), NSSize::new(full.2, full.3));
        // SAFETY: the live NSWindow and WKWebView Tauri owns, on the main thread. setAutoresizesSubviews:,
        // superview, setFrame: and setFrame:display: exist on every NSView and NSWindow.
        unsafe {
            let ns_window: &AnyObject = &*ns_window.cast::<AnyObject>();
            let view: &AnyObject = &*view;
            // The window's content and the web view keep their own frames: the window shrinking never resizes the page.
            let parent: *mut AnyObject = msg_send![view, superview];
            if !parent.is_null() {
                let _: () = msg_send![&*parent, setAutoresizesSubviews: false];
            }
            if !content.is_null() {
                let _: () = msg_send![&*content, setAutoresizesSubviews: false];
            }
            let _: () = msg_send![ns_window, setFrame: window_frame, display: false];
            if !parent.is_null() && parent != content {
                let parent_frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(shown.2, shown.3));
                let _: () = msg_send![&*parent, setFrame: parent_frame];
            }
            let _: () = msg_send![view, setFrame: view_frame];
        }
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

/// The monitors while they are installed, by watcher (raw pointers, owned by AppKit until removed).
static MOVE_MONITORS: Mutex<Vec<(&'static str, usize, usize)>> = Mutex::new(Vec::new());

type Moves = Box<dyn Fn(f64, f64) + Send + Sync>;

/// Calls `on_move` with the pointer's position (points from the main
/// display's top-left) each time the pointer moves anywhere, or stops when
/// None. `who` names the watcher (the notch, the companion): each has its own
/// pair of monitors, so one stopping never stops the other. A global monitor
/// hears moves over other apps and a local one over FlowShip's own windows;
/// mouse moves need no permission. Between moves nothing runs, and nothing at
/// all once stopped.
pub(crate) fn watch_moves(who: &'static str, on_move: Option<Moves>) {
    main_thread::spawn_on_main(move || {
        let Some(class) = AnyClass::get(c"NSEvent") else { return };
        let mut installed = lock(&MOVE_MONITORS);
        let at = installed.iter().position(|(name, _, _)| *name == who);
        // SAFETY: +addGlobalMonitorForEventsMatchingMask:handler:,
        // +addLocalMonitorForEventsMatchingMask:handler: and +removeMonitor:
        // on the main thread; AppKit copies each block and keeps each monitor
        // until it is removed. The local block hands the event on unchanged.
        unsafe {
            match on_move {
                None => {
                    if let Some(at) = at {
                        let (_, global, local) = installed.remove(at);
                        let _: () = msg_send![class, removeMonitor: global as *mut AnyObject];
                        let _: () = msg_send![class, removeMonitor: local as *mut AnyObject];
                    }
                }
                Some(on_move) => {
                    if at.is_some() {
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
                        installed.push((who, global as usize, local as usize));
                    }
                }
            }
        }
    });
}

/* ------------------------------------------------------- mouse-downs */

/// NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown.
const CLICK_MASK: u64 = (1 << 1) | (1 << 3) | (1 << 25);

/// The mouse-down monitors while they are installed, by watcher (raw pointers, owned by AppKit until removed).
static CLICK_MONITORS: Mutex<Vec<(&'static str, usize, usize)>> = Mutex::new(Vec::new());

type Clicks = Box<dyn Fn(Option<(f64, f64)>) + Send + Sync>;

/// Where a mouse event happened, in points from the main display's
/// top-left: its own CGEvent's location, the same space as
/// `pointer_location`, whether it was heard by the global monitor (another
/// app) or the local one (a FlowShip window). Main thread only.
fn event_place(event: *mut AnyObject) -> Option<(f64, f64)> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is the live NSEvent a monitor was handed, on the main
    // thread; -CGEvent returns its CGEventRef, owned by the NSEvent (not
    // released here), or NULL; CGEventGetLocation only reads it.
    unsafe {
        let cg: *mut std::ffi::c_void = msg_send![&*event, CGEvent];
        if cg.is_null() {
            return None;
        }
        let at = super::ffi::CGEventGetLocation(cg);
        (at.x.is_finite() && at.y.is_finite()).then_some((at.x, at.y))
    }
}

/// Calls `on_click` with the place of every left, right or other mouse-down,
/// whichever app it lands on (a global monitor) or FlowShip's own windows (a
/// local one), or stops when None. Both only listen: the global one cannot
/// hold an event back, and the local one hands each event on unchanged, so
/// the click still reaches what is under it. Mouse-downs need no permission.
/// Always queued on the main thread, never run inline, so a handler may
/// stop the watch it is called from.
pub(crate) fn watch_clicks(who: &'static str, on_click: Option<Clicks>) {
    install_clicks(who, on_click, false);
}

/// The same as `watch_clicks`, hearing only the person's own clicks: a click
/// FlowShip posts itself (it carries `SYNTHETIC_EVENT_TAG`) is never reported.
/// Flow's drawings use it (agent/draw.rs): a click by the person clears them.
pub(crate) fn watch_person_clicks(who: &'static str, on_click: Option<Clicks>) {
    install_clicks(who, on_click, true);
}

/// The event was posted by FlowShip itself (its CGEvent carries `SYNTHETIC_EVENT_TAG`). Main thread only.
pub(crate) fn posted_by_flowship(event: *mut AnyObject) -> bool {
    if event.is_null() {
        return false;
    }
    // SAFETY: `event` is the live NSEvent a monitor was handed, on the main
    // thread; -CGEvent returns its CGEventRef, owned by the NSEvent (not
    // released here), or NULL; CGEventGetIntegerValueField only reads it.
    unsafe {
        let cg: *mut std::ffi::c_void = msg_send![&*event, CGEvent];
        !cg.is_null() && super::ffi::CGEventGetIntegerValueField(cg, super::ffi::kCGEventSourceUserData) == super::keys::SYNTHETIC_EVENT_TAG
    }
}

fn install_clicks(who: &'static str, on_click: Option<Clicks>, people_only: bool) {
    let job = move || {
        let Some(class) = AnyClass::get(c"NSEvent") else { return };
        let mut installed = lock(&CLICK_MONITORS);
        let at = installed.iter().position(|(name, _, _)| *name == who);
        // SAFETY: +addGlobalMonitorForEventsMatchingMask:handler:,
        // +addLocalMonitorForEventsMatchingMask:handler: and +removeMonitor:
        // on the main thread; AppKit copies each block and keeps each monitor
        // until it is removed. The local block returns the event it was given.
        unsafe {
            match on_click {
                None => {
                    if let Some(at) = at {
                        let (_, global, local) = installed.remove(at);
                        let _: () = msg_send![class, removeMonitor: global as *mut AnyObject];
                        let _: () = msg_send![class, removeMonitor: local as *mut AnyObject];
                    }
                }
                Some(on_click) => {
                    if at.is_some() {
                        return;
                    }
                    let on_click = std::sync::Arc::new(on_click);
                    let global_click = on_click.clone();
                    let global_block = RcBlock::new(move |event: *mut AnyObject| {
                        if !(people_only && posted_by_flowship(event)) {
                            global_click(event_place(event));
                        }
                    });
                    let local_click = on_click.clone();
                    let local_block = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
                        if !(people_only && posted_by_flowship(event)) {
                            local_click(event_place(event));
                        }
                        event
                    });
                    let global: *mut AnyObject = msg_send![class, addGlobalMonitorForEventsMatchingMask: CLICK_MASK, handler: &*global_block];
                    let local: *mut AnyObject = msg_send![class, addLocalMonitorForEventsMatchingMask: CLICK_MASK, handler: &*local_block];
                    if !global.is_null() && !local.is_null() {
                        installed.push((who, global as usize, local as usize));
                    }
                }
            }
        }
    };
    main_thread::post_on_main(job);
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
