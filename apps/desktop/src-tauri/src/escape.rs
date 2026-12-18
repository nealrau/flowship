//! One Esc for the whole app, routed on the existing key listener (no second
//! event tap). While dictating, Esc cancels dictation exactly as before.
//! Otherwise, while an Agent run is on screen (Watch or Ghost), another agent
//! is acting through Flow (the `uia` layer), or Flow is speaking, Esc stops
//! all of it, system-wide: Esc twice within a second while Flow acts (the
//! first press quiets Flow's voice and the notch says "Press Esc again to
//! stop"), once while Flow only speaks. Esc is captured (kept from the front
//! app) only while one of those is true.
//!
//! A question waiting in the approval queue comes before Flow acting: once
//! it has been on screen for its guard, the first Esc denies it (Tab allows
//! it), and that Esc does not count toward the double-Esc stop. The key tap
//! answers it before this router sees the key (`flowship_core::answer_keys`),
//! so `owner` is the whole order and `route` is the part of it that reaches
//! here. Dictation and typing to Flow (the note box, the notch's field) come
//! first: while either has the keyboard, the tap takes neither key.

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

/// Dictation wins while it records; then Agent and speech. (The router before
/// questions; `owner` keeps it, and the tests hold the two together.)
#[cfg(test)]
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
    publish_typing();
}

/// The person talks or types to Flow now: dictation records, or the note box or the notch's field has the keyboard.
fn typing() -> bool {
    NOTE.load(Ordering::SeqCst) || FIELD.load(Ordering::SeqCst)
}

/// Tells the key tap whether Tab and Esc may answer a question (`answer_keys_blocked`).
fn publish_typing() {
    crate::platform::set_answer_typing(answer_keys_blocked(DICTATION.load(Ordering::SeqCst), typing()));
}

/// Who one Esc press belongs to, in this order:
/// 1. Dictation, while it records: Esc cancels the recording.
/// 2. The note box or the notch's field, while it has the keyboard: Esc
///    closes the box when Flow acts or speaks, and otherwise stays with the
///    field (it is not captured).
/// 3. A question in the approval queue, past its guard: Esc denies it.
/// 4. Flow acting or speaking: Esc stops it (twice within a second while it acts).
/// 5. Nobody: the key goes to the app in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Dictation,
    CloseNote,
    Question,
    StopAgent,
    Nobody,
}

pub fn owner(dictation: bool, typing: bool, question: bool, acting: bool, speaking: bool) -> Owner {
    if dictation {
        Owner::Dictation
    } else if typing {
        if acting || speaking { Owner::CloseNote } else { Owner::Nobody }
    } else if question {
        Owner::Question
    } else if acting || speaking {
        Owner::StopAgent
    } else {
        Owner::Nobody
    }
}

/// The key tap leaves Tab and Esc alone while dictation or typing comes first (`owner`, 1 and 2).
pub fn answer_keys_blocked(dictation: bool, typing: bool) -> bool {
    dictation || typing
}

/// Tab or Esc answered a question: the double-Esc count starts over, so
/// that press never pairs with an Esc before or after it.
pub fn question_answered() {
    PRESSES.lock().unwrap_or_else(|p| p.into_inner()).reset();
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

/// Where an Esc the key tap passed on goes. A question never reaches here:
/// the tap answered it first (`owner`, 3), so it is left out.
pub fn route() -> Route {
    match owner(DICTATION.load(Ordering::SeqCst), typing(), false, acting(), SPEAKING.load(Ordering::SeqCst)) {
        Owner::Dictation => Route::Dictation,
        Owner::CloseNote => Route::CloseNote,
        Owner::StopAgent => Route::StopAgent,
        Owner::Question | Owner::Nobody => Route::Ignore,
    }
}

/// While the note box on the overlay or the notch's field has the keyboard, Esc closes it instead of stopping Flow.
#[cfg(test)]
pub fn note_route(route: Route, note: bool) -> Route {
    if note && route == Route::StopAgent { Route::CloseNote } else { route }
}

/// The note box on the overlay is open or closed.
pub fn set_note(on: bool) {
    NOTE.store(on, Ordering::SeqCst);
    publish_typing();
}

/// The note box on the overlay is open.
pub fn note_open() -> bool {
    NOTE.load(Ordering::SeqCst)
}

/// The notch's request field has the keyboard (true) or let go.
pub fn set_field(on: bool) {
    FIELD.store(on, Ordering::SeqCst);
    publish_typing();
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
    crate::lesson::halt(app, crate::lesson::Halt::Stop);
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
    fn escape_order_puts_a_waiting_question_after_dictation_and_typing_and_before_a_running_task() {
        // dictation, typing, question, acting, speaking
        assert_eq!(owner(true, true, true, true, true), Owner::Dictation);
        assert_eq!(owner(false, true, true, true, false), Owner::CloseNote, "the note box closes first");
        assert_eq!(owner(false, true, true, false, false), Owner::Nobody, "the field keeps its own Esc");
        assert_eq!(owner(false, false, true, true, true), Owner::Question, "a waiting question before the double-Esc stop");
        assert_eq!(owner(false, false, true, false, false), Owner::Question);
        assert_eq!(owner(false, false, false, true, false), Owner::StopAgent);
        assert_eq!(owner(false, false, false, false, true), Owner::StopAgent);
        assert_eq!(owner(false, false, false, false, false), Owner::Nobody);
        // The key tap takes Esc for a question exactly where the order gives it to the question.
        for bits in 0..32u8 {
            let b = |i: u8| bits & (1 << i) != 0;
            let (dictation, typing, acting, speaking) = (b(0), b(1), b(3), b(4));
            assert_eq!(owner(dictation, typing, true, acting, speaking) == Owner::Question, !answer_keys_blocked(dictation, typing), "{bits:05b}");
            // Without a question the order is the router's as it always was.
            let old = note_route(route_for(dictation, acting, speaking), typing);
            let new = match owner(dictation, typing, false, acting, speaking) {
                Owner::Dictation => Route::Dictation,
                Owner::CloseNote => Route::CloseNote,
                Owner::StopAgent => Route::StopAgent,
                Owner::Question | Owner::Nobody => Route::Ignore,
            };
            assert_eq!(new, old, "{bits:05b}");
        }
    }

    #[test]
    fn escape_that_answers_a_question_never_counts_toward_the_double_esc_stop() {
        let press = |at: u64| on_press(true, &mut PRESSES.lock().unwrap_or_else(|p| p.into_inner()), at);
        // Flow acts: one Esc arms the stop.
        assert_eq!(press(1_000), Pressed::Hint);
        // A question came up and the next Esc denied it: the tap took that Esc, and the count starts over.
        question_answered();
        // The Esc after it, still within the second, is a first press again: it does not stop Flow.
        assert_eq!(press(1_600), Pressed::Hint);
        assert_eq!(press(1_900), Pressed::Stop);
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
