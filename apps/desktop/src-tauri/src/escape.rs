//! One Esc for the whole app, routed on the existing key listener (no second
//! event tap). While dictating, Esc cancels dictation exactly as before.
//! Otherwise, while an Agent run is on screen (Watch or Ninja), another agent
//! is acting through Flow (the `uia` layer), or Flow is speaking, Esc stops
//! all of it, system-wide. Esc is captured (kept from the front app) only
//! while one of those is true.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};

static DICTATION: AtomicBool = AtomicBool::new(false);
static AGENT: AtomicBool = AtomicBool::new(false);
/// An action through the `uia` layer is on screen.
static UI: AtomicBool = AtomicBool::new(false);
static SPEAKING: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Who an Escape press belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Cancel the recording (the dictation state machine handles it).
    Dictation,
    /// Stop the Agent run on screen and anything Flow is saying.
    StopAgent,
    /// Nobody wants it (it was not captured).
    Ignore,
}

/// Dictation wins while it records; then Agent and speech.
pub fn route_for(dictation: bool, agent: bool, speaking: bool) -> Route {
    if dictation {
        Route::Dictation
    } else if agent || speaking {
        Route::StopAgent
    } else {
        Route::Ignore
    }
}

/// Esc is kept from the front app only while someone wants it.
pub fn capture_for(dictation: bool, agent: bool, speaking: bool) -> bool {
    dictation || agent || speaking
}

/// An Agent run or a `uia` action has Esc.
fn acting() -> bool {
    AGENT.load(Ordering::SeqCst) || UI.load(Ordering::SeqCst)
}

fn apply() {
    crate::platform::set_capture_escape(capture_for(DICTATION.load(Ordering::SeqCst), acting(), SPEAKING.load(Ordering::SeqCst)));
}

/// Lets the router stop Agent runs and speech. Called once at startup.
pub fn install(app: AppHandle) {
    let _ = APP.set(app);
}

/// The dictation state machine wants Esc (it is recording) or not.
pub fn set_dictation(on: bool) {
    DICTATION.store(on, Ordering::SeqCst);
    apply();
}

/// An Agent run is on screen (the overlay is active) or not.
pub fn set_agent(on: bool) {
    if AGENT.swap(on, Ordering::SeqCst) != on {
        apply();
    }
}

/// Another agent's action through the `uia` layer is on screen or not.
pub fn set_ui(on: bool) {
    if UI.swap(on, Ordering::SeqCst) != on {
        apply();
    }
}

/// Flow is speaking or not.
pub fn set_speaking(on: bool) {
    if SPEAKING.swap(on, Ordering::SeqCst) != on {
        apply();
    }
}

pub fn route() -> Route {
    route_for(DICTATION.load(Ordering::SeqCst), acting(), SPEAKING.load(Ordering::SeqCst))
}

/// Esc while Agent or speech has it: stop the run on screen and the speech.
pub fn stop_agent_and_speech() {
    let Some(app) = APP.get() else { return };
    log::info!("escape: stopping the Agent run, actions through Flow, and speech");
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        agent.stop_active();
    }
    if let Some(uia) = app.try_state::<crate::uia::UiaState>() {
        uia.stop(None);
    }
    if let Some(mcp) = app.try_state::<crate::mcp::McpState>() {
        mcp.stop(None);
    }
    crate::voice::stop(app);
}

/// The user started talking (dictation began): Flow stops speaking at once.
pub fn barge_in() {
    if SPEAKING.load(Ordering::SeqCst)
        && let Some(app) = APP.get()
    {
        crate::voice::stop(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    use crate::platform::KeyEvent;

    #[test]
    fn dictation_keeps_escape_while_it_records() {
        assert_eq!(route_for(true, true, true), Route::Dictation);
        assert_eq!(route_for(false, true, false), Route::StopAgent);
        assert_eq!(route_for(false, false, true), Route::StopAgent);
        assert_eq!(route_for(false, false, false), Route::Ignore);
    }

    #[test]
    fn escape_is_captured_only_while_someone_wants_it() {
        assert!(!capture_for(false, false, false));
        assert!(capture_for(true, false, false));
        assert!(capture_for(false, true, false));
        assert!(capture_for(false, false, true));
    }

    /// Live, on a Mac: the real key listener while an Agent run holds Esc. Posts
    /// one Esc press and one F18 press through the system's event stream, and
    /// watches with a second, listen-only tap behind FlowShip's: Esc must reach
    /// FlowShip and stop there, while F18 (no default action) passes on as a
    /// control. Needs Accessibility for the process that runs it.
    /// `cargo test -p flowship escape_is_taken_from_the_front_app -- --ignored --nocapture`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn escape_is_taken_from_the_front_app_while_agent_runs() {
        use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
        use core_graphics::event::{CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, CallbackResult, EventField};
        use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
        use std::sync::{Arc, Mutex};
        use std::time::Duration;
        const ESCAPE: i64 = 53;
        const F18: i64 = 79;

        let (tx, rx) = std::sync::mpsc::channel();
        crate::platform::start_key_listener(crate::platform::Trigger::RightCommand, tx).expect("the key listener needs Accessibility");
        let passed: Arc<Mutex<Vec<i64>>> = Arc::default();
        let seen = passed.clone();
        let observer = std::thread::spawn(move || {
            CGEventTap::with_enabled(
                CGEventTapLocation::Session,
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::ListenOnly,
                vec![CGEventType::KeyDown],
                move |_, _, event| {
                    seen.lock().unwrap().push(event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE));
                    CallbackResult::Keep
                },
                || CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, Duration::from_secs(3), false),
            )
            .expect("the observing tap needs Accessibility");
        });
        std::thread::sleep(Duration::from_millis(400));

        set_agent(true);
        assert_eq!(route(), Route::StopAgent);
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState).unwrap();
        for key in [ESCAPE, F18] {
            for down in [true, false] {
                CGEvent::new_keyboard_event(source.clone(), key as u16, down).unwrap().post(CGEventTapLocation::HID);
            }
        }
        let got = rx.recv_timeout(Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(400));
        set_agent(false);
        observer.join().unwrap();
        let passed = passed.lock().unwrap().clone();
        println!("FlowShip got {got:?}; keys that reached the apps behind it: {passed:?}");
        assert_eq!(got, Ok(KeyEvent::Escape));
        assert!(passed.contains(&F18), "the control key should pass");
        assert!(!passed.contains(&ESCAPE), "Esc should stop at FlowShip");
    }
}
