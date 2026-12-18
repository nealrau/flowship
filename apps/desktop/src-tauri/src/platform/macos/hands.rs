//! The person's hands on the Mac while Flow drives it in Watch mode
//! (`crate::converse`): an event tap that sees pointer moves, keys, clicks
//! and scrolls, and reports the person's own (`watch_user_input`). Events
//! FlowShip posts itself carry `SYNTHETIC_EVENT_TAG` and are never reported.
//!
//! It runs only while a Watch task runs: started when the task starts, torn
//! down when the last one ends. Nothing watches while Flow is idle.
//!
//! It is an active tap (`kCGEventTapOptionDefault`), which needs only
//! Accessibility, the permission Flow already has to act; a listen-only tap
//! would make macOS ask for Input Monitoring over the person's app. Its
//! callback hands every event back unchanged on every path: it only looks.
//! What it reports is the kind of input and where it happened (for keys,
//! nowhere); never which key.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_foundation::base::{CFRelease, CFTypeRef, kCFAllocatorDefault};
use core_foundation::mach_port::{CFMachPortCreateRunLoopSource, CFMachPortInvalidate};
use core_foundation::runloop::{CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRemoveSource, CFRunLoopRunInMode, kCFRunLoopCommonModes, kCFRunLoopDefaultMode};
use flowship_core::converse::Input;

use super::ffi::{self, CFMachPortRef, CGEventRef, CGEventTapProxy};
use super::keys::SYNTHETIC_EVENT_TAG;

/// CGEventType values the watch subscribes to.
const LEFT_DOWN: u32 = 1;
const RIGHT_DOWN: u32 = 3;
const MOVED: u32 = 5;
const LEFT_DRAGGED: u32 = 6;
const RIGHT_DRAGGED: u32 = 7;
const SCROLL: u32 = 22;
const OTHER_DOWN: u32 = 25;
const OTHER_DRAGGED: u32 = 27;
const WATCHED: [u32; 9] = [LEFT_DOWN, RIGHT_DOWN, MOVED, LEFT_DRAGGED, RIGHT_DRAGGED, ffi::kCGEventKeyDown, SCROLL, OTHER_DOWN, OTHER_DRAGGED];

/// `kCGTailAppendEventTap`: behind every other tap, FlowShip's key tap included.
const TAIL_APPEND: u32 = 1;

fn mask() -> u64 {
    WATCHED.iter().fold(0u64, |m, t| m | (1u64 << t))
}

/// What an event is, as the person's input; None for FlowShip's own or one not watched.
fn input_of(event_type: u32, tag: i64, at: impl FnOnce() -> (f64, f64)) -> Option<Input> {
    if tag == SYNTHETIC_EVENT_TAG {
        return None;
    }
    match event_type {
        MOVED | LEFT_DRAGGED | RIGHT_DRAGGED | OTHER_DRAGGED => {
            let (x, y) = at();
            Some(Input::Pointer { x, y })
        }
        ffi::kCGEventKeyDown => Some(Input::Key),
        LEFT_DOWN | RIGHT_DOWN | OTHER_DOWN => Some(Input::Click),
        SCROLL => Some(Input::Scroll),
        _ => None,
    }
}

type Handler = Box<dyn Fn(Input, Option<(f64, f64)>) + Send + Sync>;

struct Context {
    handler: Handler,
    port: std::cell::Cell<CFMachPortRef>,
}

/// The watch running now: set to stop it. One at a time.
static RUNNING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Starts the watch with `handler`, or stops it with None. True when a watch runs after the call.
pub(crate) fn watch_user_input(handler: Option<Handler>) -> bool {
    let mut running = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(stop) = running.take() {
        stop.store(true, Ordering::SeqCst);
    }
    let Some(handler) = handler else { return false };
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
    let thread_stop = stop.clone();
    let spawned = std::thread::Builder::new().name("flowship-hands-watch".into()).spawn(move || run(handler, thread_stop, ready_tx));
    let ok = spawned.is_ok() && ready_rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false);
    if ok {
        *running = Some(stop);
    } else {
        stop.store(true, Ordering::SeqCst);
    }
    ok
}

fn run(handler: Handler, stop: Arc<AtomicBool>, ready: std::sync::mpsc::Sender<bool>) {
    let context = Box::into_raw(Box::new(Context { handler, port: std::cell::Cell::new(ptr::null_mut()) }));
    // SAFETY: `callback` matches CGEventTapCallBack; `context` outlives the tap (freed after it is invalidated below).
    let port = unsafe { ffi::CGEventTapCreate(ffi::kCGSessionEventTap, TAIL_APPEND, ffi::kCGEventTapOptionDefault, mask(), callback, context.cast()) };
    if port.is_null() {
        // SAFETY: no tap exists, so nothing else can reach `context`.
        drop(unsafe { Box::from_raw(context) });
        let _ = ready.send(false);
        return;
    }
    // SAFETY: only this thread uses the context.
    unsafe { (*context).port.set(port) };
    // SAFETY: `port` is a live CFMachPortRef.
    let source = unsafe { CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port.cast(), 0) };
    if source.is_null() {
        // SAFETY: tear down the unused tap, then free the context nobody else holds.
        unsafe {
            CFMachPortInvalidate(port.cast());
            CFRelease(port as CFTypeRef);
            drop(Box::from_raw(context));
        }
        let _ = ready.send(false);
        return;
    }
    // SAFETY: this thread's run loop; `source` and `port` are live.
    let run_loop = unsafe {
        let run_loop = CFRunLoopGetCurrent();
        CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
        ffi::CGEventTapEnable(port, true);
        run_loop
    };
    let _ = ready.send(true);
    while !stop.load(Ordering::SeqCst) {
        // SAFETY: runs this thread's run loop for a quarter second at a time, so a stop is seen soon.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0) };
    }
    // SAFETY: tear down in reverse order on the owning thread; after this no callback can run, so freeing the context is sound.
    unsafe {
        ffi::CGEventTapEnable(port, false);
        CFRunLoopRemoveSource(run_loop, source, kCFRunLoopCommonModes);
        CFMachPortInvalidate(port.cast());
        CFRelease(source as CFTypeRef);
        CFRelease(port as CFTypeRef);
        drop(Box::from_raw(context));
    }
}

unsafe extern "C" fn callback(_proxy: CGEventTapProxy, event_type: u32, event: CGEventRef, user_info: *mut c_void) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    // SAFETY: `user_info` is the Context made by `run`, which outlives the tap; this runs on that thread only.
    let context = unsafe { &*user_info.cast::<Context>() };
    if event_type == ffi::kCGEventTapDisabledByTimeout || event_type == ffi::kCGEventTapDisabledByUserInput {
        // SAFETY: the port is live while the tap runs.
        unsafe { ffi::CGEventTapEnable(context.port.get(), true) };
        return event;
    }
    if event.is_null() {
        return event;
    }
    // A panic must never unwind into CoreGraphics; the event goes on whatever happens.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `event` is the live, non-null CGEventRef handed to this callback.
        let tag = unsafe { ffi::CGEventGetIntegerValueField(event, ffi::kCGEventSourceUserData) };
        let at = || {
            // SAFETY: as above.
            let p = unsafe { ffi::CGEventGetLocation(event) };
            (p.x, p.y)
        };
        if let Some(input) = input_of(event_type, tag, at) {
            // Where it happened, so only input on what Flow drives pauses it (converse.rs).
            let place = match input {
                Input::Pointer { x, y } => Some((x, y)),
                Input::Click | Input::Scroll => Some(at()),
                Input::Key => None,
            };
            (context.handler)(input, place);
        }
    }));
    event
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_persons_own_input_is_reported() {
        let at = || (10.0, 20.0);
        // FlowShip's own events are never the person's.
        for t in WATCHED {
            assert_eq!(input_of(t, SYNTHETIC_EVENT_TAG, at), None, "type {t}");
        }
        assert_eq!(input_of(MOVED, 0, at), Some(Input::Pointer { x: 10.0, y: 20.0 }));
        assert_eq!(input_of(LEFT_DRAGGED, 0, at), Some(Input::Pointer { x: 10.0, y: 20.0 }));
        assert_eq!(input_of(ffi::kCGEventKeyDown, 7, at), Some(Input::Key));
        assert_eq!(input_of(LEFT_DOWN, 0, at), Some(Input::Click));
        assert_eq!(input_of(OTHER_DOWN, 0, at), Some(Input::Click));
        assert_eq!(input_of(SCROLL, 0, at), Some(Input::Scroll));
        // Modifier keys alone (holding fn to talk to Flow) are not using the Mac.
        assert_eq!(input_of(ffi::kCGEventFlagsChanged, 0, at), None);
        assert_eq!(mask() & (1 << ffi::kCGEventFlagsChanged), 0);
        assert_eq!(mask(), WATCHED.iter().fold(0, |m, t| m | (1u64 << t)));
    }
}
