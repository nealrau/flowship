//! Running short AppKit and Text Input Source work on the main thread.
//!
//! Some APIs FlowShip needs (`NSScreen`, `TISCopyCurrentKeyboardLayoutInputSource`)
//! must run on the main thread; recent macOS versions assert and crash when TIS
//! is called elsewhere. The platform functions can be called from any thread, so
//! this module hops to the main dispatch queue and waits with a timeout. It never
//! blocks forever: if the main thread is busy, the caller gets `None` and uses a
//! fallback.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::time::Duration;

use super::ffi;

type Job = Box<dyn FnOnce() + Send + 'static>;

pub(crate) fn is_main_thread() -> bool {
    objc2::MainThreadMarker::new().is_some()
}

/// Runs `f` on the main thread and waits up to `timeout` for its result.
/// Runs inline when already on the main thread. Returns `None` on timeout or panic.
pub(crate) fn run_on_main<T, F>(timeout: Duration, f: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    if is_main_thread() {
        return catch_unwind(AssertUnwindSafe(f)).ok();
    }
    let (tx, rx) = mpsc::sync_channel::<T>(1);
    spawn_on_main(move || {
        if let Ok(value) = catch_unwind(AssertUnwindSafe(f)) {
            // The receiver may have timed out and gone; that is fine.
            let _ = tx.send(value);
        }
    });
    rx.recv_timeout(timeout).ok()
}

/// Queues `f` on the main thread without waiting. Runs inline on the main thread.
pub(crate) fn spawn_on_main<F>(f: F)
where
    F: FnOnce() + Send + 'static,
{
    if is_main_thread() {
        let _ = catch_unwind(AssertUnwindSafe(f));
        return;
    }
    let job: Box<Job> = Box::new(Box::new(f));
    let context = Box::into_raw(job).cast::<c_void>();
    // SAFETY: `context` is a leaked `Box<Job>` that `trampoline` reclaims exactly
    // once; the main queue pointer comes from libdispatch and lives forever.
    unsafe { ffi::dispatch_async_f(ffi::main_queue(), context, trampoline) };
}

/// Queues `f` on the main thread without waiting, even when called there:
/// it runs on a later turn of the main run loop, after the caller returns.
pub(crate) fn post_on_main<F>(f: F)
where
    F: FnOnce() + Send + 'static,
{
    let job: Box<Job> = Box::new(Box::new(f));
    let context = Box::into_raw(job).cast::<c_void>();
    // SAFETY: as in `spawn_on_main`.
    unsafe { ffi::dispatch_async_f(ffi::main_queue(), context, trampoline) };
}

unsafe extern "C" fn trampoline(context: *mut c_void) {
    if context.is_null() {
        return;
    }
    // SAFETY: `context` was produced by `Box::into_raw(Box<Job>)` in `spawn_on_main`
    // and libdispatch calls this function exactly once with it.
    let job = unsafe { Box::from_raw(context.cast::<Job>()) };
    // A panic must not unwind into libdispatch.
    let _ = catch_unwind(AssertUnwindSafe(job));
}
