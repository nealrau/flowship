//! Trackpad haptics for the notch (owner's request, 2026-12-17: "Give
//! haptic feedback on the trackpad for hovering on the notch, dehovering,
//! like atoll and response completion. Make it feel dynamic.").
//!
//! NSHapticFeedbackManager's default performer plays one of three patterns
//! on a Force Touch trackpad. macOS only plays them while a finger is on the
//! trackpad, so nothing happens with a mouse, and the person never feels one
//! they could not have caused. A sequence (several taps a few milliseconds
//! apart) is played on the main thread, each tap at its own time.

use std::time::Duration;

use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject};

use super::main_thread;

/// NSHapticFeedbackPattern values.
const GENERIC: isize = 0;
const ALIGNMENT: isize = 1;
const LEVEL_CHANGE: isize = 2;
/// NSHapticFeedbackPerformanceTimeNow.
const NOW: usize = 1;

fn tap(pattern: isize) {
    // SAFETY: +[NSHapticFeedbackManager defaultPerformer] returns the shared
    // performer (an object conforming to NSHapticFeedbackPerformer), and
    // -performFeedbackPattern:performanceTime: takes two NSInteger/NSUInteger
    // enum values; called on the main thread. A nil class or performer does nothing.
    unsafe {
        let Some(class) = AnyClass::get(c"NSHapticFeedbackManager") else { return };
        let performer: *mut AnyObject = msg_send![class, defaultPerformer];
        if performer.is_null() {
            return;
        }
        let _: () = msg_send![&*performer, performFeedbackPattern: pattern, performanceTime: NOW];
    }
}

/// Plays `taps`: each is a pattern and its time in milliseconds from the
/// first tap. Returns at once.
pub(crate) fn play(taps: &'static [(super::super::HapticTap, u64)]) {
    for &(kind, after_ms) in taps {
        let pattern = match kind {
            super::super::HapticTap::Generic => GENERIC,
            super::super::HapticTap::Alignment => ALIGNMENT,
            super::super::HapticTap::Level => LEVEL_CHANGE,
        };
        if after_ms == 0 {
            main_thread::spawn_on_main(move || tap(pattern));
        } else {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(after_ms));
                main_thread::spawn_on_main(move || tap(pattern));
            });
        }
    }
}
