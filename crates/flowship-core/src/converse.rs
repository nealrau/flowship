//! Talking to Flow while it works, and taking the Mac back from it: the rules,
//! apart from the microphone, the keys and the screen. Standard library only,
//! like the rest of this crate; the app side is `src-tauri/src/converse.rs`.
//!
//! - `command`: the plain words that stop, pause or resume Flow, recognised
//!   on this computer without a model.
//! - `route`: what an utterance heard while Flow works is for. Only words
//!   addressed to Flow count (they name it, they answer it within
//!   `REPLY_WINDOW_MS` of Flow speaking or asking, or the person held the
//!   Agent keys): those are a command or a note. Room talk, a television, a
//!   call or lyrics are ignored: never a note, never a hold.
//! - `DoubleEsc`: Esc twice within `DOUBLE_ESC_MS` stops Flow; the first press
//!   only says how.
//! - `Hands`: in Watch mode Flow pauses while the person touches what Flow
//!   is driving (`touches`: a key in Flow's app, a click, scroll or pointer
//!   move over its window) and goes on after `QUIET_MS` with no such input,
//!   or at once on Resume. Typing or clicking in another app never pauses it. "Wait" and "hold
//!   on" pause it until "go on" or Resume.
//! - `EchoGate`: Flow's own voice is never heard as the person. While Flow
//!   speaks nothing the microphone hears is used, except when the person
//!   talks over it clearly (barge-in): then Flow stops speaking and what they
//!   say from that moment is theirs.
//! - `Commentary`: the few moments Flow says out loud how it is going, when
//!   spoken progress is on.
//!
//! Times are milliseconds on one clock the caller chooses.

use std::ops::Range;

/* ------------------------------------------------------------ the words */

/// What a short utterance tells Flow to do, decided without a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// "Stop", "cancel", "never mind": the task ends.
    Stop,
    /// "Wait", "hold on": Flow holds its next action until it is told to go on.
    Pause,
    /// "Go on", "continue": Flow takes over again.
    Resume,
}

/// Words that may come around a command without changing it ("okay, stop please").
const FILLERS: &[&str] = &["ok", "okay", "please", "now", "hey", "flow", "just", "um", "uh", "oh", "so", "right", "alright", "and", "then", "actually"];

/// The phrases, longest first within each command so the longest match wins.
const PHRASES: &[(&str, Command)] = &[
    ("stop what you're doing", Command::Stop),
    ("stop what you are doing", Command::Stop),
    ("that's enough", Command::Stop),
    ("that is enough", Command::Stop),
    ("stop working", Command::Stop),
    ("stop there", Command::Stop),
    ("stop that", Command::Stop),
    ("stop it", Command::Stop),
    ("cancel that", Command::Stop),
    ("cancel it", Command::Stop),
    ("never mind", Command::Stop),
    ("nevermind", Command::Stop),
    ("forget it", Command::Stop),
    ("stop", Command::Stop),
    ("cancel", Command::Stop),
    ("abort", Command::Stop),
    ("enough", Command::Stop),
    ("wait a second", Command::Pause),
    ("wait a sec", Command::Pause),
    ("wait a moment", Command::Pause),
    ("wait a minute", Command::Pause),
    ("hold on a second", Command::Pause),
    ("hold on a sec", Command::Pause),
    ("hold on a moment", Command::Pause),
    ("hang on a second", Command::Pause),
    ("hang on a sec", Command::Pause),
    ("one second", Command::Pause),
    ("one sec", Command::Pause),
    ("one moment", Command::Pause),
    ("a second", Command::Pause),
    ("hold on", Command::Pause),
    ("hang on", Command::Pause),
    ("hold it", Command::Pause),
    ("wait", Command::Pause),
    ("pause", Command::Pause),
    ("you can continue", Command::Resume),
    ("you can go on", Command::Resume),
    ("keep going", Command::Resume),
    ("carry on", Command::Resume),
    ("go ahead", Command::Resume),
    ("go on", Command::Resume),
    ("continue", Command::Resume),
    ("resume", Command::Resume),
    ("unpause", Command::Resume),
];

/// An utterance longer than this is never a command: it is a note.
const MAX_COMMAND_WORDS: usize = 8;

/// The words of an utterance, lower case, punctuation gone ("Stop!" is "stop", "don't" stays one word).
fn words_of(utterance: &str) -> Vec<String> {
    utterance
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// What a whole utterance tells Flow to do, when it is nothing but a command:
/// "stop", "okay stop please", "stop stop", "hold on a second", "go on". An
/// utterance with any other word ("stop, that's the wrong file", "wait, undo
/// that", "don't stop") is not a command; it goes to the task as a note, and
/// the model reads it.
pub fn command(utterance: &str) -> Option<Command> {
    let words = words_of(utterance);
    if words.is_empty() || words.len() > MAX_COMMAND_WORDS {
        return None;
    }
    let mut found: Option<Command> = None;
    let mut at = 0;
    'words: while at < words.len() {
        for (phrase, cmd) in PHRASES {
            let parts: Vec<&str> = phrase.split(' ').collect();
            if words.len() - at >= parts.len() && parts.iter().zip(&words[at..]).all(|(p, w)| *p == w) {
                if found.is_some_and(|f| f != *cmd) {
                    return None;
                }
                found = Some(*cmd);
                at += parts.len();
                continue 'words;
            }
        }
        if FILLERS.contains(&words[at].as_str()) {
            at += 1;
            continue;
        }
        return None;
    }
    found
}

/* ------------------------------------------------------------ Esc twice */

/// Esc pressed twice within this long stops Flow.
pub const DOUBLE_ESC_MS: u64 = 1_000;

/// What one Esc press does while Flow works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscPress {
    /// The first press: Flow says "Press Esc again to stop" for `DOUBLE_ESC_MS`.
    Armed,
    /// The second press within `DOUBLE_ESC_MS`: Flow stops.
    Stop,
}

/// Esc presses while Flow works. One stray Esc (meant for the app in front)
/// never ends a task; two in a row do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoubleEsc {
    armed_at: Option<u64>,
}

impl DoubleEsc {
    pub const fn new() -> DoubleEsc {
        DoubleEsc { armed_at: None }
    }

    pub fn press(&mut self, now: u64) -> EscPress {
        match self.armed_at {
            Some(t) if now >= t && now - t <= DOUBLE_ESC_MS => {
                self.armed_at = None;
                EscPress::Stop
            }
            _ => {
                self.armed_at = Some(now);
                EscPress::Armed
            }
        }
    }

    /// The hint ("Press Esc again to stop") still shows.
    pub fn hint_shows(&self, now: u64) -> bool {
        self.armed_at.is_some_and(|t| now >= t && now - t <= DOUBLE_ESC_MS)
    }

    /// Forget a first press (the task ended).
    pub fn reset(&mut self) {
        self.armed_at = None;
    }
}

/* ------------------------------------------------------------ the person's hands */

/// Flow goes on by itself after this long with no input from the person in its app.
pub const QUIET_MS: u64 = 1_000;
/// The pointer counts as moved by the person after more than this many points of travel...
pub const MOVE_POINTS: f64 = 6.0;
/// ...within this long (a slow drift of the hand on a desk does not add up forever).
pub const MOVE_WINDOW_MS: u64 = 400;
/// After Resume, pointer moves do not pause Flow for this long, so the
/// person can move the pointer away from the Resume button. A key or a click still does.
pub const RESUME_GRACE_MS: u64 = 2_000;

/// Input from the person, as the watch sees it. Flow's own events never reach here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// The pointer is at (x, y), in points.
    Pointer {
        x: f64,
        y: f64,
    },
    Key,
    Click,
    Scroll,
}

/// Why Flow is paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The person is using the Mac (Watch mode).
    Input,
    /// The person said "wait" or "hold on".
    Voice,
}

/// Whether Flow may take its next action now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Go,
    Paused(Why),
}

/// The pause and resume state machine for one run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hands {
    last_point: Option<(f64, f64)>,
    travel: f64,
    travel_from: u64,
    last_input: Option<u64>,
    voice: bool,
    grace_until: Option<u64>,
}

impl Hands {
    pub const fn new() -> Hands {
        Hands { last_point: None, travel: 0.0, travel_from: 0, last_input: None, voice: false, grace_until: None }
    }

    /// One input event. True when it counts as the person using the Mac.
    pub fn input(&mut self, input: Input, now: u64) -> bool {
        let counts = match input {
            Input::Pointer { x, y } => {
                let Some((px, py)) = self.last_point.replace((x, y)) else { return false };
                if now.saturating_sub(self.travel_from) > MOVE_WINDOW_MS {
                    self.travel = 0.0;
                    self.travel_from = now;
                }
                let step = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                if step.is_finite() {
                    self.travel += step;
                }
                let in_grace = self.grace_until.is_some_and(|g| now < g);
                if self.travel > MOVE_POINTS && !in_grace {
                    self.travel = 0.0;
                    self.travel_from = now;
                    true
                } else {
                    false
                }
            }
            Input::Key | Input::Click | Input::Scroll => true,
        };
        if counts {
            self.last_input = Some(now);
        }
        counts
    }

    /// The person's input landed outside what Flow is driving: it never counts, and the pointer's travel starts
    /// again from its next point inside Flow's window (a jump in from elsewhere is not a move).
    pub fn elsewhere(&mut self) {
        self.last_point = None;
        self.travel = 0.0;
    }

    /// "Wait", "hold on".
    pub fn pause_by_voice(&mut self) {
        self.voice = true;
    }

    /// Resume on the notch, or "go on": Flow takes over at once.
    pub fn resume(&mut self, now: u64) {
        self.voice = false;
        self.last_input = None;
        self.travel = 0.0;
        self.grace_until = Some(now + RESUME_GRACE_MS);
    }

    pub fn hold(&self, now: u64) -> Hold {
        if self.voice {
            return Hold::Paused(Why::Voice);
        }
        match self.last_input {
            Some(t) if now.saturating_sub(t) < QUIET_MS => Hold::Paused(Why::Input),
            _ => Hold::Go,
        }
    }
}

/* ------------------------------------------------------------ what Flow is driving */

/// Where Flow is driving the Mac now (Watch mode): the app it acts in and that app's front window, in points from
/// the main display's top-left. None until Flow has acted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowsPlace {
    pub pid: Option<i32>,
    pub window: Option<[f64; 4]>,
}

/// Whether one piece of the person's input touches what Flow is driving, so Flow should pause for it: a key while
/// Flow's app is in front, or a click, scroll or pointer move over Flow's window. Input anywhere else (typing in
/// another app, the pointer elsewhere) never pauses Flow. `at` is where a click or scroll landed; `front_pid` the
/// app in front when the key was pressed.
pub fn touches(input: Input, at: Option<(f64, f64)>, front_pid: Option<i32>, place: &FlowsPlace) -> bool {
    let Some(flow) = place.pid else { return false };
    let inside = |p: Option<(f64, f64)>| match (p, place.window) {
        (Some((x, y)), Some([wx, wy, ww, wh])) => x >= wx && x <= wx + ww && y >= wy && y <= wy + wh,
        _ => false,
    };
    match input {
        Input::Key => front_pid == Some(flow),
        Input::Click | Input::Scroll => inside(at),
        Input::Pointer { x, y } => inside(Some((x, y))),
    }
}

/* ------------------------------------------------------------ words addressed to Flow */

/// After Flow speaks to the person or asks them something, their words count as a reply this long.
pub const REPLY_WINDOW_MS: u64 = 8_000;
/// While Flow waits for a reply, the person talking holds Flow's next action at most this long in one go: enough
/// to get the words, never a stall.
pub const TALK_HOLD_MS: u64 = 1_200;

/// Where an utterance came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The person held the Agent keys (fn + Control) while Flow worked: always for Flow.
    Keys,
    /// The open microphone during a task: the room.
    Room,
}

/// What an utterance heard while Flow works is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Command(Command),
    /// Words for the task, with Flow's name taken off the front.
    Note(String),
    /// Not addressed to Flow (room talk, a television, a call, lyrics): nothing happens.
    Ignored,
}

/// The utterance names Flow: the wake word ("Hey Flow") or Flow's name as a word anywhere in it. What is for Flow,
/// with the wake word or name (and a leading "hey", "ok") taken off the front.
pub fn named(utterance: &str, wake_word: &str, name: &str) -> Option<String> {
    let name = name.trim().to_lowercase();
    let wake: Vec<String> = words_of(wake_word);
    let spans = word_spans(utterance);
    let words: Vec<String> = spans.iter().map(|(_, _, w)| w.clone()).collect();
    let has_wake = !wake.is_empty() && words.windows(wake.len()).any(|w| w == wake.as_slice());
    let has_name = !name.is_empty() && words.contains(&name);
    if !has_wake && !has_name {
        return None;
    }
    // Take the name off the front: "Hey Flow, use the blue one" is "use the blue one".
    let lead: &[&str] = &["hey", "ok", "okay", "hi", "yo", "so"];
    let mut at = 0;
    while at < spans.len() && (lead.contains(&spans[at].2.as_str()) || spans[at].2 == name || wake.contains(&spans[at].2)) {
        at += 1;
    }
    let rest = if at == 0 {
        utterance.trim()
    } else if at < spans.len() {
        utterance[spans[at].0..].trim()
    } else {
        ""
    };
    Some(rest.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '-' | '!' | '?')).to_string())
}

/// What an utterance heard during a task does. `invited`: Flow spoke to the person or asked them something within
/// `REPLY_WINDOW_MS`, or the person opened the notch's microphone. Words held with the Agent keys are always for
/// Flow; words from the room only when they name Flow or Flow invited them. Everything else is ignored.
pub fn route(utterance: &str, source: Source, invited: bool, wake_word: &str, name: &str) -> Heard {
    let text = utterance.trim();
    // The speech model's word for a cough or a click ("." or "Hmm") is nothing.
    if !text.chars().any(char::is_alphanumeric) {
        return Heard::Ignored;
    }
    let words = match (source, named(text, wake_word, name)) {
        (_, Some(rest)) => rest,
        (Source::Keys, None) => text.to_string(),
        (Source::Room, None) if invited => text.to_string(),
        (Source::Room, None) => return Heard::Ignored,
    };
    if !words.chars().any(char::is_alphanumeric) {
        // Only the name ("Flow?"): nothing to act on.
        return Heard::Ignored;
    }
    match command(&words) {
        Some(c) => Heard::Command(c),
        None => Heard::Note(words),
    }
}

/// Byte start, end and the lower-case word, for each word of `text`.
fn word_spans(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}';
    for (i, c) in text.char_indices() {
        match (is_word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i, clean_word(&text[s..i])));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, text.len(), clean_word(&text[s..])));
    }
    out.retain(|(_, _, w)| !w.is_empty());
    out
}

fn clean_word(w: &str) -> String {
    w.to_lowercase().replace(['\u{2019}', '\u{2018}'], "'").trim_matches('\'').to_string()
}

/* ------------------------------------------------------------ Flow's own voice */

/// After Flow stops speaking, the room still carries its voice this long.
pub const ECHO_TAIL_MS: u64 = 400;
/// Flow's voice must have played this long before the person can talk over it (its first syllable is loud).
pub const BARGE_WARMUP_MS: u64 = 300;
/// The person's voice must stay over Flow's this long to cut it off.
pub const BARGE_MS: u64 = 250;
/// What is kept from before the moment the person was first heard over Flow (the start of their word).
pub const BARGE_LEAD_MS: u64 = 300;
/// The level the person's voice must reach, on the engine's meter (0 is -60 dBFS, 1 is full scale): about -27 dBFS, a voice close to the Mac.
pub const BARGE_FLOOR: f32 = 0.55;
/// And how far over Flow's voice as the microphone hears it: 0.12 is about 7 dB.
pub const BARGE_OVER_ECHO: f32 = 0.12;
/// How fast the estimate of Flow's voice at the microphone follows the level.
const ECHO_FOLLOW: f32 = 0.15;

/// What a level reading did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Nothing,
    /// The person talked over Flow: stop Flow's voice now.
    BargeIn,
}

/// Which audio may be the person's, around Flow's own speech. The levels are
/// an estimate: a speaker loud near the microphone can hide a quiet voice,
/// and then the person is heard once Flow stops.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EchoGate {
    speaking: bool,
    since: u64,
    ended: Option<u64>,
    echo: Option<f32>,
    loud_since: Option<u64>,
    barged: Option<u64>,
}

impl EchoGate {
    pub const fn new() -> EchoGate {
        EchoGate { speaking: false, since: 0, ended: None, echo: None, loud_since: None, barged: None }
    }

    /// Flow is speaking now (true) or not.
    pub fn speaking(&mut self, on: bool, now: u64) {
        if on == self.speaking {
            return;
        }
        self.speaking = on;
        if on {
            *self = EchoGate { speaking: true, since: now, ..EchoGate::default() };
        } else {
            self.ended = Some(now);
            self.loud_since = None;
        }
    }

    /// One level reading from the microphone.
    pub fn level(&mut self, level: f32, now: u64) -> Gate {
        if !self.speaking || self.barged.is_some() || !level.is_finite() {
            return Gate::Nothing;
        }
        if now.saturating_sub(self.since) < BARGE_WARMUP_MS {
            self.follow(level);
            return Gate::Nothing;
        }
        let over = BARGE_FLOOR.max(self.echo.unwrap_or(0.0) + BARGE_OVER_ECHO);
        if level >= over {
            let since = *self.loud_since.get_or_insert(now);
            if now.saturating_sub(since) >= BARGE_MS {
                self.barged = Some(since.saturating_sub(BARGE_LEAD_MS).max(self.since));
                return Gate::BargeIn;
            }
        } else {
            self.loud_since = None;
            self.follow(level);
        }
        Gate::Nothing
    }

    fn follow(&mut self, level: f32) {
        self.echo = Some(match self.echo {
            None => level,
            Some(e) => e + (level - e) * ECHO_FOLLOW,
        });
    }

    /// From when the audio may be the person's: None while Flow speaks and
    /// nobody talked over it (nothing the microphone hears now is used).
    pub fn open_from(&self) -> Option<u64> {
        if let Some(b) = self.barged {
            return Some(b);
        }
        if self.speaking {
            return None;
        }
        Some(self.ended.map_or(0, |e| e + ECHO_TAIL_MS))
    }

    /// Of a piece of `len` samples heard from `start` to `end`, the samples
    /// that may be the person's (an empty range: none).
    pub fn keep(&self, start: u64, end: u64, len: usize) -> Range<usize> {
        let Some(from) = self.open_from() else { return 0..0 };
        if from <= start || len == 0 {
            return 0..len;
        }
        if from >= end {
            return len..len;
        }
        let cut = ((from - start) as f64 / (end - start).max(1) as f64 * len as f64).round() as usize;
        cut.min(len)..len
    }
}

/* ------------------------------------------------------------ spoken progress */

/// Flow says how a task is going at most this often, from its own words.
pub const PROGRESS_EVERY_MS: u64 = 20_000;
/// The longest spoken progress line, in words.
pub const PROGRESS_WORDS: usize = 14;

/// A moment in a task that may be said out loud.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moment {
    /// Flow started working in an app it was not in before.
    App(String),
    /// Flow said what it is doing (its own line on screen).
    Said(String),
    /// Flow paused for the person, or goes on again.
    Paused,
    Resumed,
}

/// Picks the few moments of a task worth saying, so spoken progress is a
/// word now and then, not every step.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commentary {
    last: Option<u64>,
    app: Option<String>,
}

impl Commentary {
    pub const fn new() -> Commentary {
        Commentary { last: None, app: None }
    }

    pub fn next(&mut self, moment: Moment, now: u64) -> Option<String> {
        let line = match moment {
            Moment::App(app) => {
                let app = app.trim().to_string();
                if app.is_empty() || self.app.as_deref() == Some(app.as_str()) {
                    return None;
                }
                let first = self.app.is_none();
                self.app = Some(app.clone());
                // The first app is part of the plan Flow already said out loud.
                if first {
                    return None;
                }
                format!("Now in {app}.")
            }
            Moment::Said(text) => {
                if self.last.is_some_and(|t| now.saturating_sub(t) < PROGRESS_EVERY_MS) {
                    return None;
                }
                short_line(&text)?
            }
            Moment::Paused => "Paused while you use the Mac.".to_string(),
            Moment::Resumed => "Going on.".to_string(),
        };
        self.last = Some(now);
        Some(line)
    }
}

/// The first sentence of what Flow said, at most `PROGRESS_WORDS` words. None for a line with nothing to say.
pub fn short_line(text: &str) -> Option<String> {
    let first = text.split_inclusive(['.', '!', '?', '\n']).next().unwrap_or("").trim();
    let words: Vec<&str> = first.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    if words.len() <= PROGRESS_WORDS {
        return Some(words.join(" "));
    }
    let cut = words[..PROGRESS_WORDS].join(" ");
    Some(format!("{}.", cut.trim_end_matches([',', ';', ':', '.'])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_stop_words_are_commands() {
        for said in [
            "stop",
            "Stop.",
            "STOP!",
            "okay, stop please",
            "stop stop stop",
            "Flow, stop it",
            "cancel",
            "Cancel that.",
            "never mind",
            "Nevermind.",
            "forget it",
            "that's enough",
            "stop what you're doing",
        ] {
            assert_eq!(command(said), Some(Command::Stop), "{said}");
        }
        for said in ["wait", "Wait!", "hold on", "Hold on a second.", "hang on", "one sec", "wait a minute", "pause", "just a second"] {
            assert_eq!(command(said), Some(Command::Pause), "{said}");
        }
        for said in ["go on", "Go on.", "continue", "okay, carry on", "keep going", "go ahead", "resume", "you can continue"] {
            assert_eq!(command(said), Some(Command::Resume), "{said}");
        }
    }

    #[test]
    fn anything_more_than_a_command_is_a_note() {
        for said in [
            "",
            "   ",
            "...",
            "don't stop",
            "stop, that's the wrong file",
            "wait, undo that",
            "use the blue one",
            "go to the second tab",
            "continue with problem four",
            "never mind the email, do the doc",
            "okay",
            "please",
            "hold on to that",
        ] {
            assert_eq!(command(said), None, "{said:?}");
        }
        // Two different commands in one breath: the model decides.
        assert_eq!(command("wait, go on"), None);
        // A long string of stop words is still a sentence.
        assert_eq!(command("stop stop stop stop stop stop stop stop stop"), None);
        // Curly apostrophes from the speech model read the same.
        assert_eq!(command("that\u{2019}s enough"), Some(Command::Stop));
    }

    #[test]
    fn esc_twice_within_a_second_stops() {
        let mut esc = DoubleEsc::default();
        assert_eq!(esc.press(10_000), EscPress::Armed);
        assert!(esc.hint_shows(10_500));
        assert_eq!(esc.press(10_900), EscPress::Stop);
        assert!(!esc.hint_shows(10_901), "a stop clears the hint");
        // The next press starts over.
        assert_eq!(esc.press(10_950), EscPress::Armed);
        // Exactly at the edge still counts; just past it does not.
        assert_eq!(esc.press(11_950), EscPress::Stop);
        assert_eq!(esc.press(20_000), EscPress::Armed);
        assert!(!esc.hint_shows(21_001));
        assert_eq!(esc.press(21_001), EscPress::Armed, "too slow: a new first press");
        assert_eq!(esc.press(21_500), EscPress::Stop);
        // A clock that went back never stops Flow by itself.
        let mut esc = DoubleEsc::default();
        esc.press(5_000);
        assert_eq!(esc.press(4_000), EscPress::Armed);
        esc.reset();
        assert!(!esc.hint_shows(4_100));
    }

    #[test]
    fn the_person_using_the_mac_pauses_flow_until_they_stop() {
        let mut h = Hands::default();
        assert_eq!(h.hold(0), Hold::Go);
        // The first pointer reading only sets where it is.
        assert!(!h.input(Input::Pointer { x: 100.0, y: 100.0 }, 1_000));
        // A small tremble does not count.
        assert!(!h.input(Input::Pointer { x: 102.0, y: 101.0 }, 1_050));
        assert!(!h.input(Input::Pointer { x: 101.0, y: 102.0 }, 1_100));
        assert_eq!(h.hold(1_100), Hold::Go);
        // More than a few points does.
        assert!(h.input(Input::Pointer { x: 108.0, y: 102.0 }, 1_150));
        assert_eq!(h.hold(1_200), Hold::Paused(Why::Input));
        assert_eq!(h.hold(1_150 + QUIET_MS - 1), Hold::Paused(Why::Input));
        assert_eq!(h.hold(1_150 + QUIET_MS), Hold::Go, "Flow goes on after a quiet moment");
        // A key or a click pauses at once.
        assert!(h.input(Input::Key, 5_000));
        assert_eq!(h.hold(5_001), Hold::Paused(Why::Input));
        assert!(h.input(Input::Click, 6_000));
        assert!(h.input(Input::Scroll, 6_100));
        assert_eq!(h.hold(6_100 + QUIET_MS - 1), Hold::Paused(Why::Input));
    }

    #[test]
    fn slow_drift_does_not_add_up() {
        let mut h = Hands::default();
        h.input(Input::Pointer { x: 0.0, y: 0.0 }, 0);
        // 3 points every half second: never more than a few points inside one window.
        for i in 1..20u64 {
            assert!(!h.input(Input::Pointer { x: 3.0 * i as f64, y: 0.0 }, i * 500), "step {i}");
        }
        assert_eq!(h.hold(10_000), Hold::Go);
    }

    #[test]
    fn resume_takes_over_at_once_and_lets_the_pointer_leave() {
        let mut h = Hands::default();
        h.input(Input::Pointer { x: 0.0, y: 0.0 }, 0);
        assert!(h.input(Input::Pointer { x: 50.0, y: 0.0 }, 100));
        assert_eq!(h.hold(200), Hold::Paused(Why::Input));
        h.resume(300);
        assert_eq!(h.hold(300), Hold::Go);
        // Moving away from the Resume button does not pause again.
        assert!(!h.input(Input::Pointer { x: 200.0, y: 0.0 }, 400));
        assert_eq!(h.hold(500), Hold::Go);
        // A key still does.
        assert!(h.input(Input::Key, 600));
        assert_eq!(h.hold(700), Hold::Paused(Why::Input));
        // After the grace, moves count again.
        h.resume(1_000);
        assert!(h.input(Input::Pointer { x: 400.0, y: 0.0 }, 1_000 + RESUME_GRACE_MS + 10));
    }

    #[test]
    fn wait_holds_until_go_on() {
        let mut h = Hands::default();
        h.pause_by_voice();
        assert_eq!(h.hold(0), Hold::Paused(Why::Voice));
        assert_eq!(h.hold(60_000), Hold::Paused(Why::Voice), "a spoken wait does not run out by itself");
        h.resume(60_000);
        assert_eq!(h.hold(60_001), Hold::Go);
        // A spoken wait outranks input.
        h.input(Input::Key, 70_000);
        h.pause_by_voice();
        assert_eq!(h.hold(70_001), Hold::Paused(Why::Voice));
    }

    #[test]
    fn flows_own_voice_is_never_the_person() {
        let mut g = EchoGate::default();
        assert_eq!(g.open_from(), Some(0), "nothing said yet: everything is the person's");
        assert_eq!(g.keep(0, 600, 9_600), 0..9_600);
        g.speaking(true, 1_000);
        assert_eq!(g.open_from(), None);
        assert_eq!(g.keep(900, 1_500, 9_600), 0..0, "audio heard while Flow speaks is dropped");
        // Flow's voice at the microphone, even loud, is not a barge-in.
        for t in (1_000..3_000).step_by(33) {
            assert_eq!(g.level(0.5 + if t % 2 == 0 { 0.05 } else { 0.0 }, t), Gate::Nothing, "t {t}");
        }
        g.speaking(false, 3_000);
        assert_eq!(g.open_from(), Some(3_000 + ECHO_TAIL_MS), "the room's echo after it is dropped too");
        // A piece across the end of the tail keeps only what came after it.
        assert_eq!(g.keep(3_000, 4_000, 16_000), 6_400..16_000);
        assert_eq!(g.keep(2_000, 3_100, 1_000), 1_000..1_000);
        assert_eq!(g.keep(3_500, 4_100, 9_600), 0..9_600);
        // Not speaking: levels do nothing.
        assert_eq!(g.level(0.99, 5_000), Gate::Nothing);
    }

    #[test]
    fn the_person_talking_over_flow_cuts_it_off() {
        let mut g = EchoGate::default();
        g.speaking(true, 0);
        // Flow's voice settles around 0.45 at the microphone.
        for t in (0..1_000).step_by(33) {
            g.level(0.45, t);
        }
        // A loud first syllable of Flow's own voice in the warm-up never counts.
        let mut w = EchoGate::default();
        w.speaking(true, 0);
        assert_eq!(w.level(0.95, 100), Gate::Nothing);
        assert_eq!(w.level(0.95, 290), Gate::Nothing);
        // A short loud blip is not enough.
        assert_eq!(g.level(0.8, 1_000), Gate::Nothing);
        assert_eq!(g.level(0.8, 1_100), Gate::Nothing);
        assert_eq!(g.level(0.4, 1_150), Gate::Nothing);
        assert_eq!(g.open_from(), None);
        // The person's voice, clearly over Flow's, for long enough.
        assert_eq!(g.level(0.75, 2_000), Gate::Nothing);
        assert_eq!(g.level(0.78, 2_100), Gate::Nothing);
        assert_eq!(g.level(0.76, 2_250), Gate::BargeIn);
        assert_eq!(g.open_from(), Some(2_000 - BARGE_LEAD_MS), "from just before they were first heard");
        // Once is enough; Flow's voice stops and their words are kept.
        assert_eq!(g.level(0.8, 2_300), Gate::Nothing);
        g.speaking(false, 2_320);
        assert_eq!(g.open_from(), Some(1_700));
        assert_eq!(g.keep(1_200, 2_200, 1_000), 500..1_000);
        // Flow speaking again starts over.
        g.speaking(true, 9_000);
        assert_eq!(g.open_from(), None);
    }

    #[test]
    fn a_quiet_voice_under_a_loud_speaker_waits_for_flow_to_stop() {
        let mut g = EchoGate::default();
        g.speaking(true, 0);
        for t in (0..1_000).step_by(33) {
            g.level(0.62, t);
        }
        // Under the floor plus the margin over Flow's voice: never a barge-in.
        for t in (1_000..3_000).step_by(33) {
            assert_eq!(g.level(0.70, t), Gate::Nothing);
        }
        assert_eq!(g.level(f32::NAN, 3_100), Gate::Nothing);
    }

    #[test]
    fn spoken_progress_is_a_word_now_and_then() {
        let mut c = Commentary::default();
        assert_eq!(c.next(Moment::App("Safari".into()), 0), None, "the first app was in the plan Flow said");
        assert_eq!(c.next(Moment::Said("Opening the weather page.".into()), 1_000).as_deref(), Some("Opening the weather page."));
        assert_eq!(c.next(Moment::Said("Reading the forecast.".into()), 5_000), None, "too soon after the last");
        assert_eq!(c.next(Moment::App("Safari".into()), 6_000), None, "the same app again");
        assert_eq!(c.next(Moment::App("Notes".into()), 7_000).as_deref(), Some("Now in Notes."));
        assert_eq!(c.next(Moment::Said("Writing it down.".into()), 7_000 + PROGRESS_EVERY_MS - 1), None);
        assert_eq!(c.next(Moment::Said("Writing it down. Then saving.".into()), 7_000 + PROGRESS_EVERY_MS).as_deref(), Some("Writing it down."));
        assert_eq!(c.next(Moment::Paused, 30_000).as_deref(), Some("Paused while you use the Mac."));
        assert_eq!(c.next(Moment::Resumed, 30_001).as_deref(), Some("Going on."));
        assert_eq!(c.next(Moment::Said("   ".into()), 90_000), None);
    }

    #[test]
    fn a_long_line_is_cut_to_a_few_words() {
        let long = "Problem 3 asks for the value of x in three x plus five equals twenty so I am solving it now";
        let short = short_line(long).unwrap();
        assert_eq!(short.split_whitespace().count(), PROGRESS_WORDS);
        assert!(short.ends_with('.'));
        assert_eq!(short_line("Done!").as_deref(), Some("Done!"));
        assert_eq!(short_line(""), None);
    }

    #[test]
    fn only_input_on_what_flow_drives_pauses_it() {
        let place = FlowsPlace { pid: Some(42), window: Some([100.0, 100.0, 800.0, 600.0]) };
        // Typing in another app (the person chatting in their own app) never pauses Flow.
        assert!(!touches(Input::Key, None, Some(7), &place));
        assert!(touches(Input::Key, None, Some(42), &place), "a key in Flow's app");
        // A click or scroll over Flow's window counts; anywhere else does not.
        assert!(touches(Input::Click, Some((500.0, 400.0)), Some(7), &place));
        assert!(!touches(Input::Click, Some((50.0, 50.0)), Some(42), &place));
        assert!(touches(Input::Scroll, Some((150.0, 150.0)), None, &place));
        assert!(!touches(Input::Click, None, Some(42), &place), "no place for the click: never a pause");
        assert!(touches(Input::Pointer { x: 899.0, y: 699.0 }, None, None, &place));
        assert!(!touches(Input::Pointer { x: 1000.0, y: 400.0 }, None, None, &place));
        // Before Flow acts anywhere, nothing pauses it.
        assert!(!touches(Input::Key, None, Some(42), &FlowsPlace::default()));
        // And it goes on after about a second without input there.
        assert_eq!(QUIET_MS, 1_000);
    }

    #[test]
    fn a_pointer_coming_in_from_elsewhere_is_not_a_move() {
        let mut h = Hands::new();
        h.input(Input::Pointer { x: 0.0, y: 0.0 }, 0);
        h.elsewhere();
        // First point inside after being elsewhere: only a start, not 500 points of travel.
        assert!(!h.input(Input::Pointer { x: 500.0, y: 0.0 }, 10));
        assert_eq!(h.hold(20), Hold::Go);
        assert!(h.input(Input::Pointer { x: 520.0, y: 0.0 }, 30));
    }

    #[test]
    fn only_words_addressed_to_flow_count() {
        let w = "Hey Flow";
        let n = "flow";
        // Room talk, a television, a call: ignored, however it sounds.
        for said in ["so I told him we'd meet at six", "and now the weather for the weekend", "stop", "wait", "okay go ahead", "can you send me that file"] {
            assert_eq!(route(said, Source::Room, false, w, n), Heard::Ignored, "{said}");
        }
        // Named: a command or a note, with the name taken off.
        assert_eq!(route("Flow, stop", Source::Room, false, w, n), Heard::Command(Command::Stop));
        assert_eq!(route("Hey Flow, wait a second", Source::Room, false, w, n), Heard::Command(Command::Pause));
        assert_eq!(route("hey flow use the blue one", Source::Room, false, w, n), Heard::Note("use the blue one".into()));
        assert_eq!(route("use the blue one, Flow", Source::Room, false, w, n), Heard::Note("use the blue one, Flow".into()));
        assert_eq!(route("Flow?", Source::Room, false, w, n), Heard::Ignored);
        assert_eq!(route("workflow is broken", Source::Room, false, w, n), Heard::Ignored, "the name as a word, not inside one");
        // A reply right after Flow spoke or asked counts without the name.
        assert_eq!(route("the second one", Source::Room, true, w, n), Heard::Note("the second one".into()));
        assert_eq!(route("stop", Source::Room, true, w, n), Heard::Command(Command::Stop));
        // Held with the Agent keys: always for Flow.
        assert_eq!(route("stop", Source::Keys, false, w, n), Heard::Command(Command::Stop));
        assert_eq!(route("use the blue one", Source::Keys, false, w, n), Heard::Note("use the blue one".into()));
        assert_eq!(route(" . ", Source::Keys, false, w, n), Heard::Ignored);
        // The person's own wake words.
        assert_eq!(route("computer, cancel", Source::Room, false, "computer", n), Heard::Command(Command::Stop));
        const { assert!(TALK_HOLD_MS <= 1_200 && REPLY_WINDOW_MS == 8_000) };
    }
}
