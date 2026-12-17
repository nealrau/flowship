//! One Esc for the whole app, routed on the existing key listener (no second
//! event tap). While dictating, Esc cancels dictation exactly as before.
//! Otherwise, while an Agent run is on screen (Watch or Ghost), another agent
//! is acting through Flow (the `uia` layer), or Flow is speaking, Esc stops
//! all of it, system-wide: Esc twice within a second while Flow acts (the
//! first press quiets Flow's voice and the notch says "Press Esc again to
//! stop"), once while Flow only speaks. Esc is captured (kept from the front
//! app) only while one of those is true.

use flowship_core::converse::{DoubleEsc, EscPress};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tauri::{AppHandle, Manager};

static DICTATION: AtomicBool = AtomicBool::new(false);
static AGENT: AtomicBool = AtomicBool::new(false);
/// An action through the `uia` layer is on screen.
static UI: AtomicBool = AtomicBool::new(false);
static SPEAKING: AtomicBool = AtomicBool::new(false);
/// The user is typing a note to Flow in the overlay's banner: Esc closes the box.
static NOTE: AtomicBool = AtomicBool::new(false);
/// The user is typing a request in the notch's field: Esc closes the panel and gives the keyboard back.
static FIELD: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AppHandle> = OnceLock::new();
/// Esc presses while Flow acts: the first arms, the second within a second stops.
static PRESSES: Mutex<DoubleEsc> = Mutex::new(DoubleEsc::new());
static EPOCH: OnceLock<Instant> = OnceLock::new();

/// Who an Escape press belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Cancel the recording (the dictation state machine handles it).
    Dictation,
    /// Stop the Agent run on screen and anything Flow is saying.
    StopAgent,
    /// Close the note box on the overlay; Flow goes on.
    CloseNote,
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

/// An Agent run, a `uia` action, or a request the always-on listener heard
/// has Esc. The heard request counts from the start of its pause to the end
/// of its run (`wake::HeardSlot`), and every run counts from Run or Approve
/// until it returns (`agent::Going`), each on its own: none of them switches
/// the Agent flag, so the end of a pause or of one run cannot turn Esc off
/// for a run that is still going.
pub(crate) fn acting() -> bool {
    acting_for(AGENT.load(Ordering::SeqCst), UI.load(Ordering::SeqCst), crate::wake::heard_busy(), crate::agent::run_going())
}

/// Esc belongs to Agent while any of these is on screen or going.
pub fn acting_for(agent: bool, ui: bool, heard: bool, going: bool) -> bool {
    agent || ui || heard || going
}

/// The overlay's own flag (an Agent run is on screen), for tests.
#[cfg(test)]
pub(crate) fn agent_flag() -> bool {
    AGENT.load(Ordering::SeqCst)
}

fn apply() {
    crate::platform::set_capture_escape(capture_for(DICTATION.load(Ordering::SeqCst), acting(), SPEAKING.load(Ordering::SeqCst)));
}

/// Something that counts in `acting` changed outside this module (a heard
/// request took or left its slot): capture Esc, or let it go.
pub fn refresh() {
    apply();
}

/// Flow is speaking now.
pub fn speaking() -> bool {
    SPEAKING.load(Ordering::SeqCst)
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
    let route = route_for(DICTATION.load(Ordering::SeqCst), acting(), SPEAKING.load(Ordering::SeqCst));
    note_route(route, NOTE.load(Ordering::SeqCst) || FIELD.load(Ordering::SeqCst))
}

/// While the note box on the overlay or the notch's field has the keyboard, Esc closes it instead of stopping Flow.
pub fn note_route(route: Route, note: bool) -> Route {
    if note && route == Route::StopAgent { Route::CloseNote } else { route }
}

/// The note box on the overlay is open or closed.
pub fn set_note(on: bool) {
    NOTE.store(on, Ordering::SeqCst);
}

/// The note box on the overlay is open.
pub fn note_open() -> bool {
    NOTE.load(Ordering::SeqCst)
}

/// The notch's request field has the keyboard (true) or let go.
pub fn set_field(on: bool) {
    FIELD.store(on, Ordering::SeqCst);
}

/// Esc while the note box or the notch's field is open: close it.
pub fn close_note() {
    let Some(app) = APP.get() else { return };
    // The notch's panel closes and its field lets go, a note in it included.
    if FIELD.load(Ordering::SeqCst) || NOTE.load(Ordering::SeqCst) {
        crate::notch::escape(app);
    }
    // A note box elsewhere (the agent overlay where there is no notch).
    if NOTE.load(Ordering::SeqCst) {
        crate::agent::close_note_why(app, "Esc");
    }
}

/// What one Esc press does when it belongs to Agent and speech.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// Flow only speaks: it stops at once.
    Stop,
    /// Flow acts: its voice goes quiet and the notch says "Press Esc again to stop" for a second.
    Hint,
}

/// One press: Flow acting needs two within `DOUBLE_ESC_MS`, so a stray Esc meant for the app in front never ends a task.
pub fn on_press(acting: bool, presses: &mut DoubleEsc, now_ms: u64) -> Pressed {
    if !acting {
        presses.reset();
        return Pressed::Stop;
    }
    match presses.press(now_ms) {
        EscPress::Armed => Pressed::Hint,
        EscPress::Stop => Pressed::Stop,
    }
}

/// Esc when it belongs to Agent and speech (not dictation, not a note box).
pub fn pressed() {
    let now = EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64;
    let what = on_press(acting(), &mut PRESSES.lock().unwrap_or_else(|p| p.into_inner()), now);
    match what {
        Pressed::Stop => stop_agent_and_speech(),
        Pressed::Hint => {
            log::info!("escape: once while Flow acts; a second press within a second stops it");
            if let Some(app) = APP.get() {
                crate::voice::stop(app);
                crate::converse::esc_hint(app);
            }
        }
    }
}

/// Esc while Agent or speech has it: stop the run on screen and the speech.
pub fn stop_agent_and_speech() {
    // The request the wake word listener heard, in its pause, being planned, or running (idea 1): first, and always.
    crate::wake::cancel_heard();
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
    fn escape_closes_an_open_note_box_instead_of_stopping_flow() {
        assert_eq!(note_route(Route::StopAgent, true), Route::CloseNote);
        assert_eq!(note_route(Route::StopAgent, false), Route::StopAgent);
        // Dictation still gets its Esc while the box is open.
        assert_eq!(note_route(Route::Dictation, true), Route::Dictation);
        assert_eq!(note_route(Route::Ignore, true), Route::Ignore);
    }

    #[test]
    fn escape_counts_a_heard_request_on_its_own() {
        // A heard request has Esc by itself, and nothing about it can take Esc from an Agent run.
        assert!(acting_for(false, false, true, false), "a heard request in its pause, being planned, or running");
        assert!(acting_for(true, false, false, false), "an Agent run, with or without a heard request");
        assert!(acting_for(false, false, false, true), "a run that is going, whatever the overlay last showed");
        assert!(acting_for(true, false, true, true) && acting_for(false, true, false, false));
        assert!(!acting_for(false, false, false, false));
        assert_eq!(route_for(false, acting_for(false, false, true, false), false), Route::StopAgent);
    }

    #[test]
    fn escape_twice_within_a_second_stops_flow_while_it_acts() {
        let mut presses = DoubleEsc::default();
        // Flow only speaks: one press stops it, every time.
        assert_eq!(on_press(false, &mut presses, 0), Pressed::Stop);
        assert_eq!(on_press(false, &mut presses, 10), Pressed::Stop);
        // Flow acts: the first press only shows the hint, the second within a second stops.
        assert_eq!(on_press(true, &mut presses, 1_000), Pressed::Hint);
        assert_eq!(on_press(true, &mut presses, 1_800), Pressed::Stop);
        // Slower than a second: each press is a first press.
        assert_eq!(on_press(true, &mut presses, 5_000), Pressed::Hint);
        assert_eq!(on_press(true, &mut presses, 6_200), Pressed::Hint);
        assert_eq!(on_press(true, &mut presses, 6_900), Pressed::Stop);
        // A press while Flow was only speaking never counts as the first of two.
        assert_eq!(on_press(true, &mut presses, 9_000), Pressed::Hint);
        assert_eq!(on_press(false, &mut presses, 9_100), Pressed::Stop);
        assert_eq!(on_press(true, &mut presses, 9_200), Pressed::Hint, "the speech-only press cleared the first one");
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
