//! The always-on wake word listener's rules: when heard speech opens the assistant, and what is dropped (idea 1). Owner: builder-shell.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! The listener is the user's choice, off until they say yes. While it is on:
//! the microphone feeds the voice gate; each utterance the gate lets through
//! goes to the speech model already on the device; the transcript is judged
//! here. Only what follows the wake word reaches Flow, and never a mode taken
//! from the spoken words. Every other utterance is dropped at once:
//! `Verdict::Drop` carries no text, so the caller has nothing to store, log or
//! send. A request is everything after the wake word until the speaker stops
//! (`still_talking`), up to `MAX_UTTERANCE_MS`.

use crate::device::WakeListening;
use crate::permissions::{CustomRules, PermissionMode, Rule};
use crate::wake::{Wake, find_wake, wake_at_start, wants_code};

/// The wake word when the user has not set one.
pub const DEFAULT_WAKE_WORD: &str = "Hey Flow";

/// How long to wait for the request after the wake word alone ("Hey Flow" ... "open Safari").
pub const FOLLOW_UP_MS: u64 = 6_000;

/// What to do with one utterance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The wake word and a request: hand the request to Flow.
    Request(Wake),
    /// The wake word alone: open the assistant and listen for the request.
    Listen,
    /// Not for Flow. Nothing of it is kept.
    Drop,
}

/// The wake word to listen for: the user's own, or "Hey Flow".
pub fn wake_word(setting: &str) -> &str {
    let s = setting.trim();
    if s.chars().any(char::is_alphanumeric) { s } else { DEFAULT_WAKE_WORD }
}

/// The wake word said last, with nothing after it ("... Hey Flow.").
fn wake_at_end(transcript: &str, word: &str) -> bool {
    let words: Vec<&str> = transcript.split_whitespace().collect();
    let n = word.split_whitespace().count().max(1);
    [n, 1].iter().any(|k| *k <= words.len() && wake_at_start(&words[words.len() - k..].join(" "), word).is_some_and(|rest| rest.trim().is_empty()))
}

/// A request heard by the listener: never a mode from the spoken words (a
/// voice from a video must not pick Ghost mode), and nothing said before the
/// wake word is kept.
fn heard(request: String) -> Verdict {
    let request = request.trim().trim_end_matches(['.', '!']).trim().to_string();
    let code = wants_code(&request);
    Verdict::Request(Wake { before: String::new(), request, mode: None, code })
}

/// Judges one utterance heard by the always-on listener. The wake word may
/// come after other speech (the piece before it was talk, not for Flow);
/// only what follows it is kept.
pub fn judge(transcript: &str, wake_word_setting: &str) -> Verdict {
    let word = wake_word(wake_word_setting);
    if let Some(rest) = wake_at_start(transcript, word) {
        if rest.split_whitespace().next().is_none() {
            return Verdict::Listen;
        }
        // The request rules of the wake word in a dictation (D85) where they
        // apply; a short request ("Hey Flow, weather") still counts here.
        return match find_wake(transcript, word) {
            Some(w) if w.before.trim().is_empty() => heard(w.request),
            _ => heard(rest),
        };
    }
    if let Some(w) = find_wake(transcript, word) {
        return heard(w.request);
    }
    if wake_at_end(transcript, word) {
        return Verdict::Listen;
    }
    Verdict::Drop
}

/// The permission mode a request heard by the always-on listener runs in.
/// Anyone audible near the computer could have said it, so it never runs in
/// Rogue, nor under Custom rules that allow more than Auto does: Auto at
/// most, Manual or stricter Custom rules when that is the user's setting.
pub fn heard_mode(mode: PermissionMode, rules: &CustomRules) -> PermissionMode {
    match mode {
        PermissionMode::Manual | PermissionMode::Auto => mode,
        PermissionMode::Rogue => PermissionMode::Auto,
        PermissionMode::Custom => {
            // Auto runs only look-ups and small changes in approved folders; a Custom
            // rule that allows changes, installs, deletes, sends, spending or settings allows more.
            let more =
                [rules.change, rules.install, rules.delete, rules.send, rules.spend, rules.settings].contains(&Rule::Allow) || !rules.trusted_folders.is_empty() || !rules.trusted_sites.is_empty();
            if more { PermissionMode::Auto } else { PermissionMode::Custom }
        }
    }
}

/// Where a request came from. It is set once, where the request enters
/// (`wake::hand_heard` for the listener; everything else is the person's own
/// action), and carried with the request through every layer: the plan, each
/// step, a screen task, each Buddy, the planner call and the Code draft.
/// Every limit of a heard request (L13) is asked of this type, so no layer
/// decides on its own what a heard request may do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// The person typed it, said it while holding a key or after the wake
    /// word in their own dictation, or pressed Run.
    #[default]
    Person,
    /// The always-on listener heard it. Any voice near the computer, a video
    /// included, can say the wake word.
    Heard,
}

impl Origin {
    pub fn heard(self) -> bool {
        self == Origin::Heard
    }

    /// (a) The permission mode and rules a run of this origin follows: the
    /// person's own for their own request, Auto at most for a heard one.
    /// Rules that allowed more than Auto are not carried along.
    pub fn policy(self, mode: PermissionMode, rules: &CustomRules) -> (PermissionMode, CustomRules) {
        if !self.heard() {
            return (mode, rules.clone());
        }
        match heard_mode(mode, rules) {
            PermissionMode::Custom => (PermissionMode::Custom, rules.clone()),
            capped => (capped, CustomRules::default()),
        }
    }

    /// (b) Whether a mode named in the words counts ("in ghost mode"). Never for a heard request.
    pub fn takes_mode_from_words(self) -> bool {
        !self.heard()
    }

    /// (d) Whether a step may act now. A heard request does nothing while
    /// the screen is locked or the person is away.
    pub fn may_act(self, person_present: bool) -> bool {
        !self.heard() || person_present
    }

    /// (e) Whether the request may start a Code session by itself. A heard one only fills the task box.
    pub fn may_start_code(self) -> bool {
        !self.heard()
    }

    /// Whether an answer given earlier may stand in for the person's answer
    /// now: "Allow All", a remembered yes, or a standing "always". Never for
    /// a heard request, and an answer given during one is not kept after it.
    pub fn may_use_standing_answers(self) -> bool {
        !self.heard()
    }

    /// Whether logs may hold text a model wrote for this request. For a
    /// heard request it can repeat the heard words, so logs keep kinds and lengths only.
    pub fn may_log_model_text(self) -> bool {
        !self.heard()
    }
}

/// Samples per second of the audio the listener hears.
pub const RATE: usize = 16_000;
/// The speaker has stopped when this much silence follows the last speech.
pub const END_SILENCE_MS: usize = 700;
/// The longest request the listener gathers before it judges anyway.
pub const MAX_UTTERANCE_MS: usize = 15_000;

/// Whether the speaker is still talking at the end of this audio: the voice
/// gate found speech that ends less than `END_SILENCE_MS` before the end.
pub fn still_talking(segments: &[(usize, usize)], len: usize) -> bool {
    let quiet = END_SILENCE_MS * RATE / 1000;
    segments.iter().any(|&(_, end)| end + quiet >= len)
}

/// Whether there is any speech at all.
pub fn has_speech(segments: &[(usize, usize)]) -> bool {
    segments.iter().any(|&(a, b)| b > a)
}

/// On a gated device the voice gate must hear this much speech before the recognizer starts (an estimate).
pub const GATE_MIN_SPEECH_MS: usize = 300;

/// How much speech the gate found, in milliseconds.
pub fn speech_ms(segments: &[(usize, usize)]) -> usize {
    segments.iter().map(|&(a, b)| b.saturating_sub(a)).sum::<usize>() * 1000 / RATE
}

/// Whether the recognizer may start on this audio, for how the device
/// profile says the listener runs (`device::WakeListening`, check 10.4).
/// `segments` is what the voice gate found, or None when no gate looked.
///
/// In both ways the recognizer runs once per utterance, after the speaker
/// stopped (`still_talking`), never on audio the gate called quiet. Gated
/// (lighter devices) asks for more: at least `GATE_MIN_SPEECH_MS` of speech,
/// so a click or a cough does not start it, and a gate that looked: without
/// one the caller uses `loud_ranges` instead of recognizing everything.
/// Continuous starts on any speech, and on every piece when no gate is loaded.
pub fn recognizer_may_start(segments: Option<&[(usize, usize)]>, how: WakeListening) -> bool {
    match (segments, how) {
        (_, WakeListening::Off) => false,
        (Some(s), WakeListening::Gated) => speech_ms(s) >= GATE_MIN_SPEECH_MS,
        (Some(s), WakeListening::Continuous) => has_speech(s),
        (None, WakeListening::Gated) => false,
        (None, WakeListening::Continuous) => true,
    }
}

/// A plain loudness gate, for a gated device when the voice gate model is
/// not loaded: the ranges louder than a quiet room. It is far cheaper than
/// the recognizer and keeps the wake word working there. The frame length,
/// the level and the gap are estimates.
pub fn loud_ranges(samples: &[f32]) -> Vec<(usize, usize)> {
    const FRAME: usize = RATE * 30 / 1000;
    const LEVEL: f32 = 0.012;
    const GAP: usize = RATE * 200 / 1000;
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, frame) in samples.chunks(FRAME).enumerate() {
        let rms = (frame.iter().map(|x| x * x).sum::<f32>() / frame.len().max(1) as f32).sqrt();
        if rms < LEVEL {
            continue;
        }
        let (start, end) = (i * FRAME, i * FRAME + frame.len());
        match out.last_mut() {
            Some(last) if start <= last.1 + GAP => last.1 = end,
            _ => out.push((start, end)),
        }
    }
    out
}

/// A follow-up after the wake word alone: whatever is said next is the request.
pub fn follow_up(transcript: &str) -> Verdict {
    if transcript.split_whitespace().next().is_none() {
        return Verdict::Drop;
    }
    heard(transcript.to_string())
}

/// The listener's state between utterances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Waiting for the wake word.
    Waiting,
    /// The wake word was heard alone; the next utterance before `until` (ms) is the request.
    FollowUp { until: u64 },
}

/// The listener's rules over time: the wake word alone opens a short window
/// for the request; anything else is judged on its own.
#[derive(Clone, Debug)]
pub struct Listener {
    pub state: State,
}

impl Default for Listener {
    fn default() -> Self {
        Listener { state: State::Waiting }
    }
}

impl Listener {
    pub fn heard(&mut self, transcript: &str, wake_word_setting: &str, now: u64) -> Verdict {
        if let State::FollowUp { until } = self.state {
            self.state = State::Waiting;
            if now <= until {
                // "Hey Flow" said twice is still the wake word, not the request.
                return match judge(transcript, wake_word_setting) {
                    Verdict::Drop => follow_up(transcript),
                    other => self.after(other, now),
                };
            }
        }
        let verdict = judge(transcript, wake_word_setting);
        self.after(verdict, now)
    }

    fn after(&mut self, verdict: Verdict, now: u64) -> Verdict {
        if verdict == Verdict::Listen {
            self.state = State::FollowUp { until: now + FOLLOW_UP_MS };
        }
        verdict
    }

    /// The window for a follow-up ran out.
    pub fn tick(&mut self, now: u64) {
        if let State::FollowUp { until } = self.state
            && now > until
        {
            self.state = State::Waiting;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(v: Verdict) -> String {
        match v {
            Verdict::Request(w) => w.request,
            other => panic!("expected a request, got {other:?}"),
        }
    }

    #[test]
    fn listen_wake_word_then_request_opens_the_assistant() {
        assert_eq!(request(judge("Hey Flow, open Safari and find the weather.", "Hey Flow")), "Open Safari and find the weather");
        assert_eq!(request(judge("hey flow send this email to Priya", "Hey Flow")), "Send this email to Priya");
        assert_eq!(request(judge("Hey Flow, weather", "Hey Flow")), "weather");
    }

    #[test]
    fn listen_speech_without_the_wake_word_is_dropped() {
        for said in ["I told her about the meeting tomorrow.", "and then hey flow is what I say to it", "", "Flow is great", "Hey Ashlee, the deck is ready."] {
            assert_eq!(judge(said, "Hey Flow"), Verdict::Drop, "{said}");
        }
    }

    #[test]
    fn listen_drop_keeps_nothing() {
        // The verdict for speech that is not for Flow holds no text at all.
        let v = judge("my bank PIN is 1234", "Hey Flow");
        assert_eq!(v, Verdict::Drop);
        assert!(!format!("{v:?}").contains("1234"));
    }

    #[test]
    fn listen_custom_wake_word_works_and_hey_flow_is_the_default() {
        assert_eq!(request(judge("Computer, open my calendar", "Computer")), "Open my calendar");
        assert_eq!(judge("Hey Flow, open my calendar", "Computer"), Verdict::Drop);
        assert_eq!(wake_word(""), "Hey Flow");
        assert_eq!(wake_word("  "), DEFAULT_WAKE_WORD);
        assert_eq!(request(judge("Hey Flow, open my calendar", "")), "Open my calendar");
        assert_eq!(request(judge("OK Jarvis play some music", "OK Jarvis")), "Play some music");
    }

    #[test]
    fn listen_wake_word_alone_waits_for_the_request() {
        let mut l = Listener::default();
        assert_eq!(l.heard("Hey Flow.", "Hey Flow", 1_000), Verdict::Listen);
        assert_eq!(request(l.heard("open the notes app", "Hey Flow", 3_000)), "open the notes app");
        assert_eq!(l.state, State::Waiting);
        // Too late: judged on its own, and dropped.
        assert_eq!(l.heard("Hey Flow", "Hey Flow", 10_000), Verdict::Listen);
        l.tick(10_000 + FOLLOW_UP_MS + 1);
        assert_eq!(l.heard("open the notes app", "Hey Flow", 10_000 + FOLLOW_UP_MS + 2), Verdict::Drop);
    }

    #[test]
    fn listen_never_takes_a_mode_from_the_spoken_words() {
        match judge("Hey Flow, in ghost mode, delete the files in Downloads", "Hey Flow") {
            Verdict::Request(w) => {
                assert_eq!(w.mode, None);
                assert!(w.request.to_lowercase().contains("delete the files in downloads"), "{}", w.request);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn listen_hears_the_wake_word_after_other_speech_and_keeps_only_what_follows() {
        match judge("so that was the meeting. Hey Flow, open my calendar", "Hey Flow") {
            Verdict::Request(w) => {
                assert_eq!(w.request, "Open my calendar");
                assert!(w.before.is_empty(), "what came before is not kept");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(judge("and then I said hey flow", "Hey Flow"), Verdict::Listen);
    }

    #[test]
    fn listen_waits_for_the_speaker_to_stop() {
        let second = RATE;
        assert!(still_talking(&[(0, 3 * second)], 3 * second), "speech to the very end");
        assert!(still_talking(&[(0, 3 * second - second / 2)], 3 * second), "half a second of quiet is a pause");
        assert!(!still_talking(&[(0, 2 * second)], 3 * second), "a full second of quiet is the end");
        assert!(!still_talking(&[], 3 * second));
        assert!(has_speech(&[(10, 20)]) && !has_speech(&[]));
    }

    #[test]
    fn heard_origin_caps_the_policy_and_takes_nothing_from_words_or_earlier_answers() {
        let loose = CustomRules { send: Rule::Allow, trusted_sites: vec!["example.com".into()], ..CustomRules::default() };
        // (a) Rogue and loose Custom rules become Auto, and the loose rules are not carried along.
        assert_eq!(Origin::Heard.policy(PermissionMode::Rogue, &loose), (PermissionMode::Auto, CustomRules::default()));
        assert_eq!(Origin::Heard.policy(PermissionMode::Custom, &loose), (PermissionMode::Auto, CustomRules::default()));
        assert_eq!(Origin::Heard.policy(PermissionMode::Manual, &loose).0, PermissionMode::Manual, "stricter than Auto stays");
        let strict = CustomRules { always_ask_tools: vec!["open.url".into()], ..CustomRules::default() };
        assert_eq!(Origin::Heard.policy(PermissionMode::Custom, &strict), (PermissionMode::Custom, strict.clone()), "rules that only ask stay as they are");
        // The person's own request keeps the person's own mode.
        assert_eq!(Origin::Person.policy(PermissionMode::Rogue, &loose), (PermissionMode::Rogue, loose.clone()));
        for mode in [PermissionMode::Manual, PermissionMode::Auto, PermissionMode::Rogue, PermissionMode::Custom] {
            assert_ne!(Origin::Heard.policy(mode, &loose).0, PermissionMode::Rogue, "{mode:?}");
        }
        // (b), (d), (e) and the answers, the model and the logs.
        assert!(!Origin::Heard.takes_mode_from_words() && Origin::Person.takes_mode_from_words());
        assert!(!Origin::Heard.may_act(false) && Origin::Heard.may_act(true) && Origin::Person.may_act(false));
        assert!(!Origin::Heard.may_start_code() && Origin::Person.may_start_code());
        assert!(!Origin::Heard.may_use_standing_answers() && Origin::Person.may_use_standing_answers());
        assert!(!Origin::Heard.may_log_model_text() && Origin::Person.may_log_model_text());
        assert_eq!(Origin::default(), Origin::Person, "nothing is heard unless the listener says so");
    }

    #[test]
    fn listen_gated_needs_real_speech_and_a_gate_before_the_recognizer_starts() {
        let second = RATE;
        let blip = [(0, second / 10)];
        let word = [(second, second + second / 2)];
        // Gated: 0.3 s of speech, and never without a gate's answer.
        assert!(!recognizer_may_start(Some(&blip), WakeListening::Gated), "0.1 s is a click, not speech");
        assert!(recognizer_may_start(Some(&word), WakeListening::Gated));
        assert!(!recognizer_may_start(Some(&[]), WakeListening::Gated));
        assert!(!recognizer_may_start(None, WakeListening::Gated), "no gate, no recognizer");
        // Continuous: any speech, and every piece when no gate is loaded.
        assert!(recognizer_may_start(Some(&blip), WakeListening::Continuous));
        assert!(!recognizer_may_start(Some(&[]), WakeListening::Continuous), "quiet audio never reaches the recognizer");
        assert!(recognizer_may_start(None, WakeListening::Continuous));
        assert!(!recognizer_may_start(Some(&word), WakeListening::Off) && !recognizer_may_start(None, WakeListening::Off));
        assert_eq!(speech_ms(&word), 500);
        // The plain gate: quiet stays quiet, a loud stretch is one range, and short gaps join.
        let mut audio = vec![0.001f32; 2 * second];
        assert!(loud_ranges(&audio).is_empty());
        for x in &mut audio[second / 2..second] {
            *x = 0.2;
        }
        for x in &mut audio[second + second / 10..second + second / 2] {
            *x = -0.2;
        }
        let ranges = loud_ranges(&audio);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        assert!(ranges[0].0 <= second / 2 && ranges[0].1 >= second + second / 2 - 480, "{ranges:?}");
        assert!(recognizer_may_start(Some(&ranges), WakeListening::Gated));
        assert!(loud_ranges(&[]).is_empty());
    }

    #[test]
    fn listen_heard_requests_run_in_auto_at_most() {
        let rules = CustomRules::default();
        assert_eq!(heard_mode(PermissionMode::Rogue, &rules), PermissionMode::Auto);
        assert_eq!(heard_mode(PermissionMode::Manual, &rules), PermissionMode::Manual);
        assert_eq!(heard_mode(PermissionMode::Auto, &rules), PermissionMode::Auto);
        assert_eq!(heard_mode(PermissionMode::Custom, &rules), PermissionMode::Custom, "rules that ask for everything but look-ups stay");
        let loose = CustomRules { delete: Rule::Allow, ..CustomRules::default() };
        assert_eq!(heard_mode(PermissionMode::Custom, &loose), PermissionMode::Auto);
    }
}
