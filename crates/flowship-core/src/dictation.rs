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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Hold to talk, release to insert.
    Hold,
    /// Latched: keep talking with hands free; tap the key again to finish.
    HandsFree,
    /// Voice edit of the selection ("make this more formal").
    Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    TriggerDown,
    TriggerUp,
    SpaceWithTrigger,
    CommandWithTrigger,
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
        Dictation {
            state: State::Idle,
            max_ms,
            double_tap_enabled,
        }
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.state, State::Pressed { .. } | State::Recording { .. })
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle | State::Cancelled { .. })
    }

    pub fn handle(&mut self, event: Event, now: u64) -> Vec<Action> {
        use Action::*;
        let mut out = Vec::new();
        self.state = match (self.state, event) {
            /* ---------- starting ---------- */
            (State::Idle | State::Cancelled { .. }, Event::TriggerDown) => {
                out.push(StartRecording);
                out.push(CaptureEscape(true));
                State::Pressed {
                    down_at: now,
                    mic_live: false,
                }
            }
            (State::Pressed { down_at, .. }, Event::MicLive) => State::Pressed {
                down_at,
                mic_live: true,
            },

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
            (State::Pressed { down_at, .. }, Event::Tick)
                if now.saturating_sub(down_at) >= TAP_MS =>
            {
                State::Recording {
                    mode: Mode::Hold,
                    started_at: down_at,
                    trigger_down: true,
                    warned: false,
                }
            }
            (State::AwaitSecondTap { .. }, Event::TriggerDown) => {
                out.push(SetMode(Mode::HandsFree));
                State::Recording {
                    mode: Mode::HandsFree,
                    started_at: now,
                    trigger_down: true,
                    warned: false,
                }
            }
            (State::AwaitSecondTap { up_at }, Event::Tick)
                if now.saturating_sub(up_at) >= DOUBLE_TAP_WINDOW_MS =>
            {
                out.push(Cancel { undoable: false });
                out.push(CaptureEscape(false));
                out.push(HideBubble);
                State::Idle
            }

            /* ---------- chords while holding ---------- */
            (State::Pressed { down_at, .. }, Event::SpaceWithTrigger) => {
                out.push(SetMode(Mode::HandsFree));
                State::Recording {
                    mode: Mode::HandsFree,
                    started_at: down_at,
                    trigger_down: true,
                    warned: false,
                }
            }
            (
                State::Recording {
                    mode: Mode::Hold,
                    started_at,
                    trigger_down,
                    warned,
                },
                Event::SpaceWithTrigger,
            ) => {
                out.push(SetMode(Mode::HandsFree));
                State::Recording {
                    mode: Mode::HandsFree,
                    started_at,
                    trigger_down,
                    warned,
                }
            }
            (State::Pressed { down_at, .. }, Event::CommandWithTrigger) => {
                out.push(SetMode(Mode::Command));
                State::Recording {
                    mode: Mode::Command,
                    started_at: down_at,
                    trigger_down: true,
                    warned: false,
                }
            }
            (
                State::Recording {
                    mode: Mode::Hold,
                    started_at,
                    trigger_down,
                    warned,
                },
                Event::CommandWithTrigger,
            ) => {
                out.push(SetMode(Mode::Command));
                State::Recording {
                    mode: Mode::Command,
                    started_at,
                    trigger_down,
                    warned,
                }
            }
            (State::Pressed { .. }, Event::OtherWithTrigger) => {
                out.push(Cancel { undoable: false });
                out.push(CaptureEscape(false));
                out.push(HideBubble);
                State::Idle
            }
            (
                State::Recording {
                    mode: Mode::Hold,
                    started_at,
                    ..
                },
                Event::OtherWithTrigger,
            ) if now.saturating_sub(started_at) < STRAY_KEY_WINDOW_MS => {
                out.push(Cancel { undoable: false });
                out.push(CaptureEscape(false));
                out.push(HideBubble);
                State::Idle
            }

            /* ---------- finishing ---------- */
            (
                State::Recording {
                    mode: Mode::Hold | Mode::Command,
                    ..
                },
                Event::TriggerUp,
            ) => {
                let mode = match self.state {
                    State::Recording { mode, .. } => mode,
                    _ => Mode::Hold,
                };
                out.push(StopAndProcess(mode));
                out.push(CaptureEscape(false));
                State::Processing
            }
            (
                State::Recording {
                    mode: Mode::HandsFree,
                    started_at,
                    warned,
                    ..
                },
                Event::TriggerUp,
            ) => State::Recording {
                mode: Mode::HandsFree,
                started_at,
                trigger_down: false,
                warned,
            },
            (
                State::Recording {
                    mode: Mode::HandsFree,
                    trigger_down: false,
                    ..
                },
                Event::TriggerDown,
            )
            | (
                State::Recording {
                    mode: Mode::HandsFree,
                    ..
                },
                Event::StopClicked,
            ) => {
                out.push(StopAndProcess(Mode::HandsFree));
                out.push(CaptureEscape(false));
                State::Processing
            }

            /* ---------- cancel and undo ---------- */
            (
                State::Pressed { .. } | State::Recording { .. },
                Event::Escape | Event::CancelClicked,
            ) => {
                out.push(Cancel { undoable: true });
                out.push(CaptureEscape(false));
                State::Cancelled {
                    until: now + UNDO_WINDOW_MS,
                }
            }
            (State::Cancelled { until }, Event::UndoClicked) if now <= until => {
                out.push(Undo);
                State::Processing
            }
            (State::Cancelled { until }, Event::Tick) if now > until => State::Idle,

            /* ---------- time limit ---------- */
            (
                State::Recording {
                    mode,
                    started_at,
                    trigger_down,
                    warned,
                },
                Event::Tick,
            ) => {
                let elapsed = now.saturating_sub(started_at);
                if elapsed >= self.max_ms {
                    out.push(StopAndProcess(mode));
                    out.push(CaptureEscape(false));
                    State::Processing
                } else if !warned && elapsed + WARN_BEFORE_MAX_MS >= self.max_ms {
                    out.push(WarnTimeLimit {
                        remaining_ms: self.max_ms - elapsed,
                    });
                    State::Recording {
                        mode,
                        started_at,
                        trigger_down,
                        warned: true,
                    }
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
        let (d, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::MicLive, 80),
            (Event::Tick, 600),
            (Event::TriggerUp, 2400),
        ]);
        assert!(a.contains(&StartRecording));
        assert!(a.contains(&StopAndProcess(Mode::Hold)));
        assert!(!d.is_recording());
    }

    #[test]
    fn short_tap_is_not_speech() {
        let (d, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::TriggerUp, 200),
            (Event::Tick, 800),
        ]);
        assert!(a.contains(&Cancel { undoable: false }));
        assert!(a.contains(&HideBubble));
        assert!(d.is_idle());
    }

    #[test]
    fn double_tap_latches_hands_free_and_tap_finishes() {
        let (_, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::TriggerUp, 150),
            (Event::TriggerDown, 400),
            (Event::TriggerUp, 480),
            (Event::Tick, 5000),
            (Event::TriggerDown, 9000),
        ]);
        assert!(a.contains(&SetMode(Mode::HandsFree)));
        assert_eq!(
            a.iter()
                .filter(|x| matches!(x, StopAndProcess(Mode::HandsFree)))
                .count(),
            1
        );
    }

    #[test]
    fn fn_space_latches_and_stop_button_finishes() {
        let (_, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::SpaceWithTrigger, 300),
            (Event::TriggerUp, 500),
            (Event::StopClicked, 4000),
        ]);
        assert!(a.contains(&SetMode(Mode::HandsFree)));
        assert!(a.contains(&StopAndProcess(Mode::HandsFree)));
    }

    #[test]
    fn command_chord_processes_as_command() {
        let (_, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::MicLive, 50),
            (Event::CommandWithTrigger, 200),
            (Event::TriggerUp, 1500),
        ]);
        assert!(a.contains(&StopAndProcess(Mode::Command)));
    }

    #[test]
    fn stray_key_early_in_a_hold_cancels() {
        let (d, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::Tick, 600),
            (Event::OtherWithTrigger, 700),
        ]);
        assert!(a.contains(&Cancel { undoable: false }));
        assert!(d.is_idle());
    }

    #[test]
    fn escape_cancels_with_undo_window() {
        let (_, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::Tick, 600),
            (Event::Escape, 2000),
            (Event::UndoClicked, 4000),
        ]);
        assert!(a.contains(&Cancel { undoable: true }));
        assert!(a.contains(&Undo));
        let (_, late) = run(&[
            (Event::TriggerDown, 0),
            (Event::Tick, 600),
            (Event::Escape, 2000),
            (Event::Tick, 5100),
            (Event::UndoClicked, 5200),
        ]);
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
        let (_, a) = run(&[
            (Event::TriggerDown, 0),
            (Event::MicLive, 20),
            (Event::Tick, 600),
            (Event::TriggerUp, 1200),
        ]);
        assert_eq!(a.iter().filter(|x| **x == CaptureEscape(true)).count(), 1);
        assert_eq!(a.iter().filter(|x| **x == CaptureEscape(false)).count(), 1);
    }
}
