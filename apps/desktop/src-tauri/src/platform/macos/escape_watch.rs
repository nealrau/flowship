//! A passive key watch for Flow's drawings (agent/draw.rs): while drawings
//! are on screen, any key the person presses anywhere (Esc included) clears
//! them. It only listens: a global and a local `NSEvent` key-down monitor
//! hear the press, and the key still goes to the app in front (nothing is
//! captured, unlike the Esc that stops a run, escape.rs). Keys FlowShip posts
//! itself (they carry `SYNTHETIC_EVENT_TAG`) and held-key repeats are not
//! the person's and are never reported. Installed only while drawings are up.

use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject};

use super::main_thread;

/// NSEventMaskKeyDown.
const KEY_DOWN_MASK: u64 = 1 << 10;
/// The Escape key's virtual key code.
const ESCAPE: u16 = 53;

/// The global and local monitors while installed (raw pointers, owned by AppKit until removed).
static MONITORS: Mutex<Option<(usize, usize)>> = Mutex::new(None);

/// The person's own key press: None for a repeat or a key FlowShip posted, else whether it was Esc.
fn person_key(event: *mut AnyObject) -> Option<bool> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is the live key-down NSEvent a monitor was handed, on
    // the main thread; -keyCode, -isARepeat and -CGEvent only read it, and
    // the CGEventRef is owned by the NSEvent (not released here).
    unsafe {
        let code: u16 = msg_send![&*event, keyCode];
        let repeat: bool = msg_send![&*event, isARepeat];
        if repeat || super::notch::posted_by_flowship(event) {
            return None;
        }
        Some(code == ESCAPE)
    }
}

/// Calls `on_key(is_escape)` for each key the person presses, or stops watching when None.
/// Queued on the main thread, so a handler may stop the watch it runs in.
pub(crate) fn watch_keys(on_escape: Option<Box<dyn Fn(bool) + Send + Sync>>) {
    main_thread::post_on_main(move || {
        let Some(class) = AnyClass::get(c"NSEvent") else { return };
        let mut installed = MONITORS.lock().unwrap_or_else(|p| p.into_inner());
        // SAFETY: +addGlobalMonitorForEventsMatchingMask:handler:,
        // +addLocalMonitorForEventsMatchingMask:handler: and +removeMonitor:
        // on the main thread; AppKit copies each block and keeps each monitor
        // until it is removed. The local block returns the event it was given,
        // so the key goes on unchanged.
        unsafe {
            match on_escape {
                None => {
                    if let Some((global, local)) = installed.take() {
                        let _: () = msg_send![class, removeMonitor: global as *mut AnyObject];
                        let _: () = msg_send![class, removeMonitor: local as *mut AnyObject];
                    }
                }
                Some(on_escape) => {
                    if installed.is_some() {
                        return;
                    }
                    let on_escape = Arc::new(on_escape);
                    let heard = on_escape.clone();
                    let global_block = RcBlock::new(move |event: *mut AnyObject| {
                        if let Some(esc) = person_key(event) {
                            heard(esc);
                        }
                    });
                    let heard = on_escape.clone();
                    let local_block = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
                        if let Some(esc) = person_key(event) {
                            heard(esc);
                        }
                        event
                    });
                    let global: *mut AnyObject = msg_send![class, addGlobalMonitorForEventsMatchingMask: KEY_DOWN_MASK, handler: &*global_block];
                    let local: *mut AnyObject = msg_send![class, addLocalMonitorForEventsMatchingMask: KEY_DOWN_MASK, handler: &*local_block];
                    if !global.is_null() && !local.is_null() {
                        *installed = Some((global as usize, local as usize));
                    }
                }
            }
        }
    });
}
