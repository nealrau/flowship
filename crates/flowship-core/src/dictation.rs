//! The dictation state machine: raw key events in, actions out.
//!
//! Timing rules follow Wispr Flow's documented behavior (see the research
//! report): a press shorter than 0.5 s is a tap, not speech; a second tap within
//! 0.5 s latches hands-free; Space while holding latches hands-free; another key
//! pressed within the first second of a hold was a shortcut, so the recording is
//! cancelled; Esc cancels and offers a 3 s undo. The machine is pure: the app
//! feeds it events with timestamps and performs the actions it returns.

pub const TAP_MS: u64 = 500;
pub const DOUBLE_TAP_WINDOW_MS: u64 = 500;
pub const STRAY_KEY_WINDOW_MS: u64 = 1000;
pub const UNDO_WINDOW_MS: u64 = 3000;
pub const DEFAULT_MAX_MS: u64 = 20 * 60 * 1000;
pub const WARN_BEFORE_MAX_MS: u64 = 60 * 1000;

use crate::bindings::Function;

/// The machine event that starts a function picked by a chord (idea 1): a
/// bound second key, or a modifier held with the trigger
/// (`bindings::modifier_function`). None for dictation, which the trigger
/// already started. Paste last drops the recording the trigger started (it
/// was not speech); the app then pastes.
pub fn chord_event(function: Function) -> Option<Event> {
    match function {
        Function::Dictation => None,
        Function::HandsFree => Some(Event::SpaceWithTrigger),
        Function::VoiceEdit => Some(Event::CommandWithTrigger),
        Function::Assistant | Function::Code => Some(Event::AssistantWithTrigger),
        Function::PasteLast => Some(Event::OtherWithTrigger),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Hold to talk, release to insert.
    Hold,
    /// Latched: keep talking with hands free; tap the key again to finish.
    HandsFree,
    /// Voice edit of the selection ("make this more formal").
    Command,
    /// What is said goes to Flow, the assistant (a bound chord, idea 1).
    Assistant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    TriggerDown,
    TriggerUp,
    SpaceWithTrigger,
    CommandWithTrigger,
    /// A chord bound to the assistant, pressed while the trigger is held (idea 1):
    /// fn + Control by default (Agent mode). Also from a hold under way.
    AssistantWithTrigger,
    /// The wake word ("Hey Flow") was heard in the live words of a dictation:
    /// the session switches to Agent mode. A hold becomes an Agent recording
    /// (release ends it); a hands-free dictation stays hands-free (a tap ends
    /// it) and the app routes its words to Flow. A voice edit is not switched.
    WakeWord,
    Escape,
    OtherWithTrigger,
    /// The bubble's stop button.
    StopClicked,
    /// The bubble's cancel button.
    CancelClicked,
    /// The bubble's undo button, within the undo window after a cancel.
    UndoClicked,
    /// The engine reports samples are flowing (the mic is really live).
    MicLive,
    /// Periodic clock tick (about every 100 ms) so timers can fire.
    Tick,
    /// Processing finished (text inserted, copied, or failed).
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open the microphone and start recording.
    StartRecording,
    /// Recording changed mode (hands-free latched, or command mode).
    SetMode(Mode),
    /// Stop recording and run the pipeline for this mode.
    StopAndProcess(Mode),
    /// Stop recording and discard. `undoable` keeps the audio for the undo window.
    Cancel { undoable: bool },
    /// Re-run a cancelled recording from its saved audio.
    Undo,
    /// Consume Esc system-wide while true.
    CaptureEscape(bool),
    /// Tell the user about the time limit.
    WarnTimeLimit { remaining_ms: u64 },
    /// Hide the bubble (after a tap that was not speech).
    HideBubble,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    /// Trigger is down; recording started; not yet known if this is a hold or a tap.
    Pressed {
        down_at: u64,
        mic_live: bool,
    },
    /// A short tap happened; waiting briefly for a second tap.
    AwaitSecondTap {
        up_at: u64,
    },
    Recording {
        mode: Mode,
        started_at: u64,
        trigger_down: bool,
        warned: bool,
    },
    Processing,
    /// Cancelled with Esc; undo is possible until the deadline.
    Cancelled {
        until: u64,
    },
}

#[derive(Clone, Debug)]
pub struct Dictation {
    state: State,
    max_ms: u64,
    double_tap_enabled: bool,
}

impl Default for Dictation {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_MS, true)
    }
}

impl Dictation {
    pub fn new(max_ms: u64, double_tap_enabled: bool) -> Self {
        Dictation { state: State::Idle, max_ms, double_tap_enabled }
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.state, State::Pressed { .. } | State::Recording { .. })
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle | State::Cancelled { .. })
    }

    /// The mode of the recording under way: a press not yet known to be a
    /// hold counts as `Hold`. None when nothing is recording.
    pub fn mode(&self) -> Option<Mode> {
        match self.state {
            State::Pressed { .. } => Some(Mode::Hold),
            State::Recording { mode, .. } => Some(mode),
            _ => None,
        }
    }

    pub fn handle(&mut self, event: Event, now: u64) -> Vec<Action> {
        use Action::*;
        let mut out = Vec::new();
        self.state = match (self.state, event) {
            /* ---------- starting ---------- */
            (State::Idle | State::Cancelled { .. }, Event::TriggerDown) => {
                out.push(StartRecording);
                out.push(CaptureEscape(true));
                State::Pressed { down_at: now, mic_live: false }
            }
            (State::Pressed { down_at, .. }, Event::MicLive) => State::Pressed { down_at, mic_live: true },

            /* ---------- tap vs hold ---------- */
            (State::Pressed { down_at, mic_live }, Event::TriggerUp) => {
                let held = now.saturating_sub(down_at);
                if held < TAP_MS {
                    if self.double_tap_enabled {
                        State::AwaitSecondTap { up_at: now }
                    } else {
                        out.push(Cancel { undoable: false });
                        out.push(CaptureEscape(false));
                        out.push(HideBubble);
                        State::Idle
                    }
                } else if !mic_live {
                    // Held long enough but the microphone never started: nothing was recorded.
                    out.push(Cancel { undoable: false });
                    out.push(CaptureEscape(false));
                    State::Idle
                } else {
                    out.push(StopAndProcess(Mode::Hold));
                    out.push(CaptureEscape(false));
                    State::Processing
                }
            }
            (State::Pressed { down_at, .. }, Event::Tick) if now.saturating_sub(down_at) >= TAP_MS => State::Recording { mode: Mode::Hold, started_at: down_at, trigger_down: true, warned: false },
            (State::AwaitSecondTap { .. }, Event::TriggerDown) => {
                out.push(SetMode(Mode::HandsFree));
                State::Recording { mode: Mode::HandsFree, started_at: now, trigger_down: true, warned: false }
            }
            (State::AwaitSecondTap { up_at }, Event::Tick) if now.saturating_sub(up_at) >= DOUBLE_TAP_WINDOW_MS => {
                out.push(Cancel { undoable: false });
                out.push(CaptureEscape(false));
                out.push(HideBubble);
                State::Idle
            }

            /* ---------- chords while holding ---------- */
            (State::Pressed { down_at, .. }, Event::SpaceWithTrigger) => {
                out.push(SetMode(Mode::HandsFree));
                State::Recording { mode: Mode::HandsFree, started_at: down_at, trigger_down: true, warned: false }
            }
            (State::Recording { mode: Mode::Hold, started_at, trigger_down, warned }, Event::SpaceWithTrigger) => {
                out.push(SetMode(Mode::HandsFree));
                State::Recording { mode: Mode::HandsFree, started_at, trigger_down, warned }
            }
            (State::Pressed { down_at, .. }, Event::CommandWithTrigger) => {
                out.push(SetMode(Mode::Command));
                State::Recording { mode: Mode::Command, started_at: down_at, trigger_down: true, warned: false }
            }
            (State::Recording { mode: Mode::Hold, started_at, trigger_down, warned }, Event::CommandWithTrigger) => {
                out.push(SetMode(Mode::Command));
                State::Recording { mode: Mode::Command, started_at, trigger_down, warned }
            }
            (State::Pressed { down_at, .. }, Event::AssistantWithTrigger) => {
                out.push(SetMode(Mode::Assistant));
                State::Recording { mode: Mode::Assistant, started_at: down_at, trigger_down: true, warned: false }
            }
            (State::Recording { mode: Mode::Hold, started_at, trigger_down, warned }, Event::AssistantWithTrigger) => {
                out.push(SetMode(Mode::Assistant));
                State::Recording { mode: Mode::Assistant, started_at, trigger_down, warned }
            }
            /* ---------- the wake word in the live words ---------- */
            (State::Pressed { down_at, .. }, Event::WakeWord) => {
                out.push(SetMode(Mode::Assistant));
                State::Recording { mode: Mode::Assistant, started_at: down_at, trigger_down: true, warned: false }
            }
            (State::Recording { mode: Mode::Hold, started_at, trigger_down, warned }, Event::WakeWord) => {
                out.push(SetMode(Mode::Assistant));
                State::Recording { mode: Mode::Assistant, started_at, trigger_down, warned }
            }
            (State::Pressed { .. }, Event::OtherWithTrigger) => {
                out.push(Cancel { undoable: false });
                out.push(CaptureEscape(false));
                out.push(HideBubble);
                State::Idle
            }
            (State::Recording { mode: Mode::Hold, started_at, .. }, Event::OtherWithTrigger) if now.saturating_sub(started_at) < STRAY_KEY_WINDOW_MS => {
                out.push(Cancel { undoable: false });
                out.push(CaptureEscape(false));
                out.push(HideBubble);
                State::Idle
            }

            /* ---------- finishing ---------- */
            (State::Recording { mode: Mode::Hold | Mode::Command | Mode::Assistant, .. }, Event::TriggerUp) => {
                let mode = match self.state {
                    State::Recording { mode, .. } => mode,
                    _ => Mode::Hold,
                };
                out.push(StopAndProcess(mode));
                out.push(CaptureEscape(false));
                State::Processing
            }
            (State::Recording { mode: Mode::HandsFree, started_at, warned, .. }, Event::TriggerUp) => State::Recording { mode: Mode::HandsFree, started_at, trigger_down: false, warned },
            (State::Recording { mode: Mode::HandsFree, trigger_down: false, .. }, Event::TriggerDown) | (State::Recording { mode: Mode::HandsFree, .. }, Event::StopClicked) => {
                out.push(StopAndProcess(Mode::HandsFree));
                out.push(CaptureEscape(false));
                State::Processing
            }

            /* ---------- cancel and undo ---------- */
            (State::Pressed { .. } | State::Recording { .. }, Event::Escape | Event::CancelClicked) => {
                out.push(Cancel { undoable: true });
                out.push(CaptureEscape(false));
                State::Cancelled { until: now + UNDO_WINDOW_MS }
            }
            (State::Cancelled { until }, Event::UndoClicked) if now <= until => {
                out.push(Undo);
                State::Processing
            }
            (State::Cancelled { until }, Event::Tick) if now > until => State::Idle,

            /* ---------- time limit ---------- */
            (State::Recording { mode, started_at, trigger_down, warned }, Event::Tick) => {
                let elapsed = now.saturating_sub(started_at);
                if elapsed >= self.max_ms {
                    out.push(StopAndProcess(mode));
                    out.push(CaptureEscape(false));
                    State::Processing
                } else if !warned && elapsed + WARN_BEFORE_MAX_MS >= self.max_ms {
                    out.push(WarnTimeLimit { remaining_ms: self.max_ms - elapsed });
                    State::Recording { mode, started_at, trigger_down, warned: true }
                } else {
                    self.state
                }
            }

            (State::Processing, Event::Finished) => State::Idle,
            (state, _) => state,
        };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn run(events: &[(Event, u64)]) -> (Dictation, Vec<Action>) {
        let mut d = Dictation::default();
        let mut all = Vec::new();
        for &(e, t) in events {
            all.extend(d.handle(e, t));
        }
        (d, all)
    }

    #[test]
    fn hold_to_talk_inserts_on_release() {
        let (d, a) = run(&[(Event::TriggerDown, 0), (Event::MicLive, 80), (Event::Tick, 600), (Event::TriggerUp, 2400)]);
        assert!(a.contains(&StartRecording));
        assert!(a.contains(&StopAndProcess(Mode::Hold)));
        assert!(!d.is_recording());
    }

    #[test]
    fn short_tap_is_not_speech() {
        let (d, a) = run(&[(Event::TriggerDown, 0), (Event::TriggerUp, 200), (Event::Tick, 800)]);
        assert!(a.contains(&Cancel { undoable: false }));
        assert!(a.contains(&HideBubble));
        assert!(d.is_idle());
    }

    #[test]
    fn double_tap_latches_hands_free_and_tap_finishes() {
        let (_, a) = run(&[(Event::TriggerDown, 0), (Event::TriggerUp, 150), (Event::TriggerDown, 400), (Event::TriggerUp, 480), (Event::Tick, 5000), (Event::TriggerDown, 9000)]);
        assert!(a.contains(&SetMode(Mode::HandsFree)));
        assert_eq!(a.iter().filter(|x| matches!(x, StopAndProcess(Mode::HandsFree))).count(), 1);
    }

    #[test]
    fn fn_space_latches_and_stop_button_finishes() {
        let (_, a) = run(&[(Event::TriggerDown, 0), (Event::SpaceWithTrigger, 300), (Event::TriggerUp, 500), (Event::StopClicked, 4000)]);
        assert!(a.contains(&SetMode(Mode::HandsFree)));
        assert!(a.contains(&StopAndProcess(Mode::HandsFree)));
    }

    #[test]
    fn command_chord_processes_as_command() {
        let (_, a) = run(&[(Event::TriggerDown, 0), (Event::MicLive, 50), (Event::CommandWithTrigger, 200), (Event::TriggerUp, 1500)]);
        assert!(a.contains(&StopAndProcess(Mode::Command)));
    }

    #[test]
    fn stray_key_early_in_a_hold_cancels() {
        let (d, a) = run(&[(Event::TriggerDown, 0), (Event::Tick, 600), (Event::OtherWithTrigger, 700)]);
        assert!(a.contains(&Cancel { undoable: false }));
        assert!(d.is_idle());
    }

    #[test]
    fn escape_cancels_with_undo_window() {
        let (_, a) = run(&[(Event::TriggerDown, 0), (Event::Tick, 600), (Event::Escape, 2000), (Event::UndoClicked, 4000)]);
        assert!(a.contains(&Cancel { undoable: true }));
        assert!(a.contains(&Undo));
        let (_, late) = run(&[(Event::TriggerDown, 0), (Event::Tick, 600), (Event::Escape, 2000), (Event::Tick, 5100), (Event::UndoClicked, 5200)]);
        assert!(!late.contains(&Undo));
    }

    #[test]
    fn held_without_mic_does_not_process() {
        let (_, a) = run(&[(Event::TriggerDown, 0), (Event::TriggerUp, 900)]);
        assert!(a.contains(&Cancel { undoable: false }));
        assert!(!a.iter().any(|x| matches!(x, StopAndProcess(_))));
    }

    #[test]
    fn time_limit_warns_then_stops() {
        let mut d = Dictation::new(10_000, true);
        d.handle(Event::TriggerDown, 0);
        d.handle(Event::MicLive, 10);
        d.handle(Event::Tick, 600);
        let warn = d.handle(Event::Tick, 9_500);
        assert!(matches!(warn.first(), Some(WarnTimeLimit { .. })));
        let stop = d.handle(Event::Tick, 10_100);
        assert!(stop.contains(&StopAndProcess(Mode::Hold)));
    }

    #[test]
    fn escape_is_captured_only_while_recording() {
        let (_, a) = run(&[(Event::TriggerDown, 0), (Event::MicLive, 20), (Event::Tick, 600), (Event::TriggerUp, 1200)]);
        assert_eq!(a.iter().filter(|x| **x == CaptureEscape(true)).count(), 1);
        assert_eq!(a.iter().filter(|x| **x == CaptureEscape(false)).count(), 1);
    }

    /// Keys as the platform listener reports them, through the same routing
    /// the app uses: a modifier picks its function (`modifier_function`), the
    /// function its event (`chord_event`).
    #[derive(Clone, Copy)]
    enum K {
        Fn,
        FnUp,
        Control,
        Option,
        Mic,
        Tick,
        Wake,
    }

    fn keys(voice_edit: VoiceEditKey, events: &[(K, u64)]) -> (Dictation, Vec<Action>) {
        let mut d = Dictation::default();
        let mut all = Vec::new();
        for &(k, t) in events {
            let event = match k {
                K::Fn => Some(Event::TriggerDown),
                K::FnUp => Some(Event::TriggerUp),
                K::Control => modifier_function(Modifier::Primary, voice_edit).and_then(chord_event),
                K::Option => modifier_function(Modifier::Secondary, voice_edit).and_then(chord_event),
                K::Mic => Some(Event::MicLive),
                K::Tick => Some(Event::Tick),
                K::Wake => Some(Event::WakeWord),
            };
            if let Some(e) = event {
                all.extend(d.handle(e, t));
            }
        }
        (d, all)
    }

    use crate::bindings::{Modifier, VoiceEditKey, modifier_function};
    const DEFAULT_EDIT: VoiceEditKey = VoiceEditKey::Secondary;

    #[test]
    fn modes_fn_alone_is_dictation() {
        let (d, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Mic, 60), (K::Tick, 600), (K::FnUp, 2400)]);
        assert_eq!(a, vec![StartRecording, CaptureEscape(true), StopAndProcess(Mode::Hold), CaptureEscape(false)]);
        assert!(!a.contains(&SetMode(Mode::Assistant)));
        assert_eq!(d.mode(), None);
    }

    #[test]
    fn modes_fn_and_control_is_agent_mode() {
        // Control down first: the listener reports the trigger and Control together.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Control, 0), (K::Mic, 60), (K::Tick, 600), (K::FnUp, 2400)]);
        assert_eq!(a, vec![StartRecording, CaptureEscape(true), SetMode(Mode::Assistant), StopAndProcess(Mode::Assistant), CaptureEscape(false)]);
        // fn a moment before Control, as fingers land.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Control, 90), (K::Mic, 120), (K::FnUp, 1800)]);
        assert!(a.contains(&SetMode(Mode::Assistant)) && a.contains(&StopAndProcess(Mode::Assistant)));
        // A quick fn + Control still asks Flow: the chord says what it is, so it is not a tap.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Control, 50), (K::Mic, 80), (K::FnUp, 300)]);
        assert!(a.contains(&StopAndProcess(Mode::Assistant)));
    }

    #[test]
    fn modes_control_added_mid_hold_switches_the_session_to_agent_mode() {
        // Long after the stray-key window: a modifier never cancels, it switches.
        let (d, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Mic, 60), (K::Tick, 600), (K::Tick, 2000), (K::Control, 2100)]);
        assert_eq!(a.last(), Some(&SetMode(Mode::Assistant)));
        assert_eq!(d.mode(), Some(Mode::Assistant));
        assert!(!a.iter().any(|x| matches!(x, Cancel { .. })));
        // Control let go before fn: still Agent mode. fn let go ends it, and Flow gets the request.
        let mut d = d;
        let up = d.handle(Event::TriggerUp, 3000);
        assert_eq!(up, vec![StopAndProcess(Mode::Assistant), CaptureEscape(false)]);
        // Pressed again later in the same hold: no second switch.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Control, 10), (K::Tick, 600), (K::Control, 900), (K::FnUp, 1200)]);
        assert_eq!(a.iter().filter(|x| **x == SetMode(Mode::Assistant)).count(), 1);
    }

    #[test]
    fn modes_voice_edits_use_option_or_the_key_the_user_chose() {
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Option, 40), (K::Mic, 60), (K::FnUp, 1500)]);
        assert!(a.contains(&StopAndProcess(Mode::Command)));
        // Voice edits set to Control: Control edits, Option does nothing and the dictation goes on.
        let (_, a) = keys(VoiceEditKey::Primary, &[(K::Fn, 0), (K::Control, 40), (K::Mic, 60), (K::FnUp, 1500)]);
        assert!(a.contains(&StopAndProcess(Mode::Command)));
        let (_, a) = keys(VoiceEditKey::Primary, &[(K::Fn, 0), (K::Mic, 60), (K::Tick, 600), (K::Option, 700), (K::FnUp, 1500)]);
        assert!(a.contains(&StopAndProcess(Mode::Hold)));
        // Voice edits off: Control is still Agent mode.
        let (_, a) = keys(VoiceEditKey::Off, &[(K::Fn, 0), (K::Control, 40), (K::Mic, 60), (K::FnUp, 1500)]);
        assert!(a.contains(&StopAndProcess(Mode::Assistant)));
    }

    #[test]
    fn modes_the_wake_word_switches_a_dictation_to_agent_mode() {
        let (d, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Mic, 60), (K::Tick, 600), (K::Wake, 2200)]);
        assert_eq!(a.last(), Some(&SetMode(Mode::Assistant)));
        assert_eq!(d.mode(), Some(Mode::Assistant));
        // Heard again in later live words: no second switch.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Mic, 60), (K::Tick, 600), (K::Wake, 2200), (K::Wake, 2700), (K::FnUp, 3000)]);
        assert_eq!(a.iter().filter(|x| **x == SetMode(Mode::Assistant)).count(), 1);
        assert!(a.contains(&StopAndProcess(Mode::Assistant)));
        // Hands-free stays hands-free (a tap ends it); the app sends its words to Flow.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::FnUp, 150), (K::Fn, 400), (K::FnUp, 480), (K::Mic, 500), (K::Wake, 3000), (K::Fn, 6000)]);
        assert!(!a.contains(&SetMode(Mode::Assistant)));
        assert!(a.contains(&StopAndProcess(Mode::HandsFree)));
        // A voice edit is never switched.
        let (_, a) = keys(DEFAULT_EDIT, &[(K::Fn, 0), (K::Option, 40), (K::Mic, 60), (K::Wake, 900), (K::FnUp, 1500)]);
        assert!(a.contains(&StopAndProcess(Mode::Command)));
        // Nothing recording: the wake word does nothing here (the always-on listener has its own path).
        let mut idle = Dictation::default();
        assert!(idle.handle(Event::WakeWord, 10).is_empty());
    }

    #[test]
    fn a_chord_bound_to_the_assistant_records_for_flow() {
        let mut d = Dictation::new(DEFAULT_MAX_MS, true);
        d.handle(Event::TriggerDown, 0);
        assert_eq!(d.handle(Event::AssistantWithTrigger, 100), vec![Action::SetMode(Mode::Assistant)]);
        d.handle(Event::MicLive, 150);
        assert!(d.handle(Event::TriggerUp, 2_000).contains(&Action::StopAndProcess(Mode::Assistant)));
        // Also from a hold already under way.
        let mut d = Dictation::new(DEFAULT_MAX_MS, true);
        d.handle(Event::TriggerDown, 0);
        d.handle(Event::Tick, 600);
        assert_eq!(d.handle(Event::AssistantWithTrigger, 700), vec![Action::SetMode(Mode::Assistant)]);
        assert!(d.handle(Event::TriggerUp, 1_500).contains(&Action::StopAndProcess(Mode::Assistant)));
    }
}
