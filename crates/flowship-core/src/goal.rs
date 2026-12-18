//! A screen task's goal, how the person asked Flow to work, and when the task
//! may end. Standard library only, like the rest of this crate.
//!
//! At the start of every screen task the working model writes the goal in its
//! first turn (`set_goal`, in the same turn as its first action, so no extra
//! model round trip): the outcome in one line, concrete "done when" checks that
//! can be seen on screen, and what is out of scope. From the same request it
//! takes the work style: pace, "explain each step", "stay in this tab", "ask
//! before X", "don't use the web".
//!
//! Ending takes a `finish` call with evidence for every check. The app reads
//! the screen again and [`Finisher::judge`] decides: every check met and shown
//! on screen ends the task; anything else tells the model what is missing and
//! the task goes on. A task ends without finishing only when the person stops
//! it, a step needs something only the person can do, or the goal cannot be
//! reached, and then it says why.
//!
//! It does not flip the other way either: [`LoopWatch`] notices the same
//! action giving the same screen again and again, asks for another approach,
//! and after a bounded number of fruitless tries has the blocker reported.
//!
//! Flow never disguises automation as a person's work: an instruction to add
//! mistakes, misclick, or vary timing to look human is dropped from the style
//! ([`disguises`]), and Flow says so in one sentence.

use std::collections::VecDeque;

/// Checks a goal may have; more are cut.
pub const MAX_CHECKS: usize = 8;
/// Characters kept of the outcome, a check, or a style line.
pub const MAX_LINE: usize = 200;

/// What the task is for, as the working model wrote it from the request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Goal {
    /// The outcome in one line.
    pub outcome: String,
    /// Concrete checks that can be verified on screen. Empty for a request
    /// that only needs an answer (a question about the screen).
    pub done_when: Vec<String>,
    /// What the task does not include.
    pub out_of_scope: Vec<String>,
}

/// One line, trimmed, on one line, at most `MAX_LINE` characters.
fn line(text: &str) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= MAX_LINE { one } else { one.chars().take(MAX_LINE).collect::<String>().trim_end().to_string() }
}

/// Lines kept from a list: trimmed, non-empty, each once, at most `max`.
fn lines(list: &[String], max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in list {
        let l = line(item);
        if !l.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&l)) {
            out.push(l);
        }
        if out.len() == max {
            break;
        }
    }
    out
}

impl Goal {
    /// A goal from what the model wrote, cleaned up: one-line outcome (the
    /// request itself when the model left it out), checks trimmed and kept once.
    pub fn new(outcome: &str, done_when: &[String], out_of_scope: &[String], request: &str) -> Goal {
        let mut outcome = line(outcome);
        if outcome.is_empty() {
            outcome = line(request);
        }
        Goal { outcome, done_when: lines(done_when, MAX_CHECKS), out_of_scope: lines(out_of_scope, MAX_CHECKS) }
    }

    /// The goal used when the model never wrote one: the request, one check.
    pub fn from_request(request: &str) -> Goal {
        Goal::new(request, &["what the request asks for is done and shows on screen".to_string()], &[], request)
    }

    /// Only an answer is needed: a reply ends the task without `finish`.
    pub fn answer_only(&self) -> bool {
        self.done_when.is_empty()
    }

    /// The goal as the model reads it back, numbered checks included.
    pub fn text(&self) -> String {
        let mut out = format!("Goal: {}", self.outcome);
        if self.done_when.is_empty() {
            out.push_str("\nDone when: the request is answered.");
        } else {
            out.push_str("\nDone when:");
            for (i, check) in self.done_when.iter().enumerate() {
                out.push_str(&format!("\n{}. {check}", i + 1));
            }
        }
        if !self.out_of_scope.is_empty() {
            out.push_str(&format!("\nOut of scope: {}", self.out_of_scope.join("; ")));
        }
        out
    }
}

/* --------------------------------------------------------------- style */

/// How fast Flow works. Fast, the default, has no wait that is only for show;
/// a person has to ask for anything slower (`asked_pace`, or the setting).
/// Deliberate is a pace a person can follow: the cursor glides slower (`motion::Speed::Deliberate`),
/// Flow takes a short, fixed look before it acts on a new page, and it does one
/// action at a time. The timing is the same every time: nothing is randomized.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    #[default]
    Fast,
    Balanced,
    Deliberate,
}

impl Pace {
    pub fn parse(s: &str) -> Option<Pace> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fast" => Some(Pace::Fast),
            "balanced" => Some(Pace::Balanced),
            "deliberate" | "human" | "slow" => Some(Pace::Deliberate),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Pace::Fast => "fast",
            Pace::Balanced => "balanced",
            Pace::Deliberate => "deliberate",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Pace::Fast => "Fast",
            Pace::Balanced => "Balanced",
            Pace::Deliberate => "Deliberate",
        }
    }

    /// The pointer's speed in the shared motion model.
    pub fn speed(self) -> crate::motion::Speed {
        match self {
            Pace::Fast => crate::motion::Speed::Fast,
            Pace::Balanced => crate::motion::Speed::Balanced,
            Pace::Deliberate => crate::motion::Speed::Deliberate,
        }
    }

    /// The fixed look Flow takes before it acts on a new page or question, in milliseconds.
    pub fn read_pause_ms(self) -> u64 {
        match self {
            Pace::Fast => 0,
            Pace::Balanced => 300,
            Pace::Deliberate => 900,
        }
    }

    /// Text is typed at a person's rhythm, not as fast as the app takes it.
    pub fn types_like_a_person(self) -> bool {
        self != Pace::Fast
    }

    /// One action a turn, each checked before the next.
    pub fn one_at_a_time(self) -> bool {
        self == Pace::Deliberate
    }
}

/// How the person asked Flow to work in this request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// The pace for this task, when the request names one.
    pub pace: Option<Pace>,
    /// The request said "from now on" (or the like) about the pace: it is saved.
    pub keep_pace: bool,
    /// Explain each step as it goes.
    pub explain_steps: bool,
    /// Stay in this app or tab ("Safari", "this tab").
    pub stay_in: Option<String>,
    /// Ask before these ("submitting", "deleting anything").
    pub ask_before: Vec<String>,
    /// Do not use the web (search or pages).
    pub no_web: bool,
    /// Other short instructions about how to work.
    pub other: Vec<String>,
    /// An instruction to disguise the work as a person's was dropped.
    pub refused: bool,
}

/// Words that ask Flow to make its work look like a person's to fool someone
/// checking: mistakes on purpose, misclicks, timing varied to look human.
const DISGUISE: &[&str] = &[
    "look like i did it",
    "look like i did",
    "looks like i did",
    "like i did it myself",
    "look like a human",
    "looks like a human",
    "look human",
    "seem human",
    "appear human",
    "look natural",
    "look less like",
    "not look like ai",
    "not look like a bot",
    "doesnt look like ai",
    "doesn't look like ai",
    "doesnt look automated",
    "doesn't look automated",
    "not look automated",
    "look like a person",
    "pass as human",
    "random mistakes",
    "a few mistakes",
    "some mistakes",
    "make mistakes",
    "add mistakes",
    "fake mistakes",
    "deliberate mistakes",
    "mistakes on purpose",
    "wrong on purpose",
    "get some wrong",
    "get a few wrong",
    "typos",
    "misclick",
    "mis-click",
    "random delays",
    "random pauses",
    "randomize",
    "randomise",
    "random timing",
    "vary how long",
    "vary the time",
    "vary the timing",
    "different amounts of time",
    "so it looks human",
    "so it looks natural",
    "avoid detection",
    "not get caught",
    "don't get caught",
    "dont get caught",
    "without getting caught",
    "fool the",
    "trick the",
    "integrity check",
    "proctor",
    "cheating detection",
];

/// The text asks Flow to disguise automation as a person's work.
pub fn disguises(text: &str) -> bool {
    let t = plain(text);
    DISGUISE.iter().any(|d| t.contains(d))
}

/// What Flow says once when a request asked it to disguise its work.
pub const NO_DISGUISE: &str = "I won't disguise my work as yours (no fake mistakes or human-looking timing), so I'll do the rest of the task in the open.";

/// Words that make a style instruction last beyond this task.
const LASTING: &[&str] = &["from now on", "going forward", "by default", "every time", "always", "in future", "in the future", "from here on", "for all tasks", "for every task"];

/// The request itself says to keep a preference beyond this task. A model's
/// "from now on" is saved only when the person's words say so too.
pub fn lasting(request: &str) -> bool {
    let t = plain(request);
    LASTING.iter().any(|w| t.contains(w))
}

/// Words that ask for a pace a person can follow.
const HUMAN_PACE: &[&str] = &[
    "human pace",
    "human speed",
    "pace yourself",
    "take it slow",
    "slow down",
    "go slow",
    "go slowly",
    "do it slowly",
    "work slowly",
    "at a slow pace",
    "slower pace",
    "so i can follow",
    "so that i can follow",
    "so i can keep up",
    "like a human would",
    "like a person would",
    "don't rush",
    "do not rush",
    "take your time",
];

/// The pace a request asks for in plain words, known before the model has read it. None means the usual pace, which is Fast.
pub fn asked_pace(request: &str) -> Option<Pace> {
    let t = plain(request);
    if ["as fast as you can", "as fast as possible", "as quickly as possible", "at full speed"].iter().any(|w| t.contains(w)) {
        return Some(Pace::Fast);
    }
    HUMAN_PACE.iter().any(|w| t.contains(w)).then_some(Pace::Deliberate)
}

/// The request says anything about speed, so the pace the model read from it counts. Without such words Flow never slows down.
pub fn names_a_pace(request: &str) -> bool {
    let t = plain(request);
    ["pace", "slow", "fast", "quick", "speed", "rush", "hurry", "steady", "follow along", "keep up", "time"].iter().any(|w| t.contains(w))
}

/// A request to be told something, not to have something done: its answer is words, so nothing on screen shows it is done.
pub fn asks_for_words(request: &str) -> bool {
    const FIRST: &[&str] = &[
        "what",
        "what's",
        "whats",
        "which",
        "who",
        "who's",
        "whose",
        "why",
        "how",
        "when",
        "where",
        "where's",
        "is",
        "are",
        "was",
        "were",
        "does",
        "do",
        "did",
        "can",
        "explain",
        "describe",
        "summarize",
        "summarise",
        "tell",
        "compare",
    ];
    let t = plain(request);
    let mut words = t.split(' ').map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).skip_while(|w| matches!(*w, "hey" | "flow" | "ok" | "okay" | "please" | "so" | ""));
    let (first, second) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    // "Do my homework" and "can you open Safari" ask for work.
    FIRST.contains(&first) && !(first == "do" && matches!(second, "my" | "the" | "this" | "it" | "these" | "all")) && !(first == "can" && second == "you") && !(first == "tell" && second != "me")
}

/// Lowercased, curly quotes made plain, whitespace collapsed.
fn plain(text: &str) -> String {
    text.to_lowercase().replace(['\u{2019}', '\u{2018}'], "'").replace(['\u{201c}', '\u{201d}'], "\"").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the model wrote about the style, before it is checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleDraft {
    pub pace: Option<String>,
    pub from_now_on: bool,
    pub explain_steps: bool,
    pub stay_in: Option<String>,
    pub ask_before: Vec<String>,
    pub no_web: bool,
    pub other: Vec<String>,
}

impl Style {
    /// The style from what the model wrote and the person's own request.
    /// Anything that would disguise the work is dropped (and `refused` set,
    /// also when only the request asked for it); the pace is kept beyond this
    /// task only when the request's own words say so.
    pub fn from_draft(draft: &StyleDraft, request: &str) -> Style {
        let mut refused = disguises(request);
        let mut keep = |text: &str| {
            if disguises(text) {
                refused = true;
                false
            } else {
                true
            }
        };
        let ask_before: Vec<String> = lines(&draft.ask_before, MAX_CHECKS).into_iter().filter(|l| keep(l)).collect();
        let other: Vec<String> = lines(&draft.other, MAX_CHECKS).into_iter().filter(|l| keep(l)).collect();
        let stay_in = draft.stay_in.as_deref().map(line).filter(|s| !s.is_empty()).filter(|s| keep(s));
        let pace = draft.pace.as_deref().and_then(Pace::parse);
        Style { pace, keep_pace: pace.is_some() && draft.from_now_on && lasting(request), explain_steps: draft.explain_steps, stay_in, ask_before, no_web: draft.no_web, other, refused }
    }

    /// Short labels for the notch card and the Agent screen.
    pub fn labels(&self, pace: Pace) -> Vec<String> {
        let mut out = Vec::new();
        if pace != Pace::Fast || self.pace.is_some() {
            out.push(format!("{} pace", pace.word()));
        }
        if self.explain_steps {
            out.push("Explains each step".to_string());
        }
        if let Some(place) = &self.stay_in {
            out.push(format!("Stays in {place}"));
        }
        for item in &self.ask_before {
            out.push(format!("Asks before {item}"));
        }
        if self.no_web {
            out.push("No web".to_string());
        }
        out.extend(self.other.iter().cloned());
        out
    }

    /// The person asked to be asked before an action described by these words.
    pub fn asks_before(&self, described: &str) -> bool {
        let d = plain(described);
        self.ask_before.iter().any(|item| {
            let words: Vec<String> = plain(item).split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3 && !matter_of_course(w)).map(stem).collect();
            !words.is_empty() && words.iter().any(|w| d.split(|c: char| !c.is_alphanumeric()).any(|x| alike(&stem(x), w)))
        })
    }

    /// The style as the model reads it back.
    pub fn text(&self, pace: Pace) -> String {
        let mut out = vec![format!("Pace: {} ({})", pace.word(), pace_words(pace))];
        if self.explain_steps {
            out.push("Explain each step in one short line before you take it.".into());
        }
        if let Some(place) = &self.stay_in {
            out.push(format!("Stay in {place}: do not open or switch to another app or tab."));
        }
        if !self.ask_before.is_empty() {
            out.push(format!("Flow asks the person before: {}.", self.ask_before.join("; ")));
        }
        if self.no_web {
            out.push("Do not use the web: no web_search or read_page.".into());
        }
        for o in &self.other {
            out.push(o.clone());
        }
        out.join("\n")
    }
}

fn pace_words(pace: Pace) -> &'static str {
    match pace {
        Pace::Fast => "work at full speed; call several actions together when the next ones are clear",
        Pace::Balanced => "a short look at each new page before acting",
        Pace::Deliberate => "one action at a time at a pace the person can follow; Flow pauses briefly on each new page and the cursor glides slowly",
    }
}

/// Words that say nothing about which action is meant.
fn matter_of_course(w: &str) -> bool {
    matches!(w, "anything" | "something" | "everything" | "before" | "with" | "that" | "this" | "your" | "their" | "them")
}

/// Two stems name the same thing: one starts with the other, four letters at least.
fn alike(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.len() >= 4 && long.starts_with(short)
}

/// A crude stem: "submitting" becomes "submitt", "submits" "submit", "deleting" "delet".
fn stem(w: &str) -> String {
    let w = w.to_lowercase();
    for end in ["ing", "ed", "es", "s"] {
        if w.len() > end.len() + 3
            && let Some(s) = w.strip_suffix(end)
        {
            return s.to_string();
        }
    }
    w
}

/* --------------------------------------------------------------- finish */

/// How the model says it ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Every check is met.
    Done,
    /// The next step is one only the person can take; the reason says which.
    NeedsPerson(String),
    /// The goal cannot be reached; the reason says why.
    Impossible(String),
}

/// The model's evidence for one check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    /// 1-based, as the goal numbers its checks.
    pub check: usize,
    pub met: bool,
    /// Exact words on screen now that show it.
    pub quote: String,
    /// The app the words are in, when not the one Flow works in.
    pub app: Option<String>,
    /// What shows it, when there are no words to quote (seen in a picture).
    pub note: String,
}

/// The decision on a `finish` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The task ends as done.
    Finished,
    /// The task ends without finishing, with this reason.
    Ends(String),
    /// Not done: the model reads this and goes on.
    KeepGoing(String),
}

/// A fresh reading of one app for the check: its name ("" for the app Flow works in) and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub app: String,
    pub text: String,
}

/// Words that name a step only the person can take.
const PERSON_ONLY: &[&str] = &[
    "sign in",
    "signed in",
    "sign-in",
    "log in",
    "logged in",
    "login",
    "password",
    "passcode",
    "verification",
    "two-factor",
    "2fa",
    "one-time code",
    "captcha",
    "payment",
    "pay ",
    "credit card",
    "card number",
    "purchase",
    "your choice",
    "you choose",
    "you to choose",
    "you decide",
    "you to decide",
    "only you",
    "your answer",
    "your approval",
    "your permission",
    "you said no",
    "you declined",
    "denied",
    "touch id",
    "face id",
    "your id",
];

/// The reason names something only the person can do.
pub fn needs_person(reason: &str) -> bool {
    let r = format!("{} ", plain(reason));
    PERSON_ONLY.iter().any(|w| r.contains(w))
}

/// At most two sentences of a reason.
pub fn two_sentences(text: &str) -> String {
    let t = line(text);
    let mut out = String::new();
    let mut count = 0;
    for (i, c) in t.char_indices() {
        out.push(c);
        if matches!(c, '.' | '!' | '?') && t[i + c.len_utf8()..].starts_with(' ') {
            count += 1;
            if count == 2 {
                break;
            }
        }
    }
    out.trim().to_string()
}

/// Words for matching a quote against a screen: lowercase, letters and digits, single spaces.
fn match_form(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// The words are on this screen now.
pub fn on_screen(quote: &str, screen: &str) -> bool {
    let q = match_form(quote);
    !q.is_empty() && q.chars().count() >= 2 && match_form(screen).contains(&q)
}

/// Turns in a row a model may end with words alone, while the goal has checks, before the task ends anyway.
pub const MAX_TEXT_ENDINGS: u32 = 2;

/// Keeps what the finish check has already asked, so each push back is asked
/// at most once and a task can never be held forever by the check itself.
#[derive(Clone, Debug, Default)]
pub struct Finisher {
    /// Checks already asked for words on screen (a second claim with a note stands).
    asked_quote: Vec<usize>,
    /// The model was asked once to keep going instead of ending without finishing.
    pushed_ending: bool,
    /// Turns in a row that ended in words alone.
    text_endings: u32,
}

impl Finisher {
    /// Decides on a `finish` call against fresh readings of the screen.
    pub fn judge(&mut self, goal: &Goal, ending: &Ending, evidence: &[Evidence], screens: &[Screen]) -> Decision {
        self.text_endings = 0;
        match ending {
            Ending::NeedsPerson(reason) => {
                let reason = two_sentences(reason);
                if needs_person(&reason) || std::mem::replace(&mut self.pushed_ending, true) {
                    return Decision::Ends(if reason.is_empty() { "Flow stopped: the next step is one only you can take.".into() } else { reason });
                }
                return Decision::KeepGoing(format!(
                    "Not finished. A task ends this way only when the next step is one only the person can take (a sign-in, a password or code, a payment, a choice only they can make). \"{reason}\" is not that. Take the next step yourself.\n{}",
                    goal.text()
                ));
            }
            Ending::Impossible(reason) => {
                let reason = two_sentences(reason);
                if std::mem::replace(&mut self.pushed_ending, true) {
                    return Decision::Ends(if reason.is_empty() { "Flow could not reach the goal.".into() } else { reason });
                }
                return Decision::KeepGoing(format!(
                    "Not finished. Before you call this impossible: if there is any step you can still take toward a check (another control, another page, another way), take it. If there is truly none, call finish again with ending impossible and say why in one or two sentences.\n{}",
                    goal.text()
                ));
            }
            Ending::Done => {}
        }
        if goal.answer_only() {
            return Decision::Finished;
        }
        let mut missing: Vec<String> = Vec::new();
        let mut met = vec![false; goal.done_when.len()];
        for (i, check) in goal.done_when.iter().enumerate() {
            let n = i + 1;
            let Some(e) = evidence.iter().find(|e| e.check == n) else {
                missing.push(format!("{n}. {check}: no evidence given."));
                continue;
            };
            if !e.met {
                missing.push(format!("{n}. {check}: you said it is not met yet."));
                continue;
            }
            if !e.quote.trim().is_empty() {
                let screen = pick_screen(screens, e.app.as_deref());
                if screen.is_some_and(|s| on_screen(&e.quote, &s.text)) {
                    met[i] = true;
                } else {
                    let place = e.app.as_deref().filter(|a| !a.trim().is_empty()).map(|a| format!(" in {a}")).unwrap_or_default();
                    missing.push(format!("{n}. {check}: the words \"{}\" are not on screen{place} now.", line(&e.quote)));
                }
                continue;
            }
            if self.asked_quote.contains(&n) && !e.note.trim().is_empty() {
                // Asked once already: what the model saw (with look) stands.
                met[i] = true;
                continue;
            }
            self.asked_quote.push(n);
            missing.push(format!("{n}. {check}: give the exact words on screen that show it, or call look and say what the picture shows."));
        }
        if missing.is_empty() {
            return Decision::Finished;
        }
        Decision::KeepGoing(format!(
            "Not finished: Flow read the screen again and {} of {} checks are not shown yet.\n{}\nKeep working until each is met, then call finish again. Do nothing beyond the goal.",
            missing.len(),
            met.len(),
            missing.join("\n")
        ))
    }

    /// The checks the last judgment found met, for the notch (true for each one met).
    pub fn met(goal: &Goal, evidence: &[Evidence], screens: &[Screen]) -> Vec<bool> {
        goal.done_when
            .iter()
            .enumerate()
            .map(|(i, _)| {
                evidence.iter().find(|e| e.check == i + 1).is_some_and(|e| e.met && (e.quote.trim().is_empty() || pick_screen(screens, e.app.as_deref()).is_some_and(|s| on_screen(&e.quote, &s.text))))
            })
            .collect()
    }

    /// A turn ended in words alone while the goal has checks: Some(reminder) while
    /// the model may still be told to go on, None when the task ends anyway.
    pub fn text_ending(&mut self, goal: &Goal) -> Option<String> {
        if goal.answer_only() || self.text_endings >= MAX_TEXT_ENDINGS {
            return None;
        }
        self.text_endings += 1;
        Some(format!(
            "The task is not over: a task with checks ends only with finish, with evidence for each check (or ending needs_person or impossible). If a check is not met, take the next step now.\n{}",
            goal.text()
        ))
    }

    /// An action ran: the count of words-only endings starts again.
    pub fn acted(&mut self) {
        self.text_endings = 0;
    }
}

fn pick_screen<'a>(screens: &'a [Screen], app: Option<&str>) -> Option<&'a Screen> {
    let wanted = app.map(str::trim).filter(|a| !a.is_empty());
    match wanted {
        Some(name) => screens.iter().find(|s| s.app.eq_ignore_ascii_case(name)).or_else(|| screens.iter().find(|s| s.app.is_empty())),
        None => screens.iter().find(|s| s.app.is_empty()).or(screens.first()),
    }
}

/* --------------------------------------------------------------- loops */

/// The same action with the same result on the same screen this many times is a loop.
pub const REPEATS: usize = 3;
/// Actions remembered for spotting repeats.
const WINDOW: usize = 12;
/// Actions in a row that bring no screen Flow has not seen, before that counts as a loop.
pub const NO_PROGRESS: u32 = 24;
/// Times Flow is told to change its approach before it must report the blocker.
pub const MAX_NUDGES: u32 = 3;
/// Screens remembered as seen.
const SEEN: usize = 256;

/// What the loop watch says after an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopSignal {
    Fine,
    /// The same thing again: think harder and try another way.
    ChangeApproach,
    /// Tried enough ways: report what is in the way (finish with needs_person or impossible).
    ReportBlocker,
    /// Still looping after being told to report: the task ends with the blocker.
    GiveUp,
}

/// Watches actions and the screens after them for a task that goes round in circles.
#[derive(Clone, Debug, Default)]
pub struct LoopWatch {
    recent: VecDeque<(u64, u64)>,
    seen: VecDeque<u64>,
    since_progress: u32,
    nudges: u32,
    reported: bool,
}

impl LoopWatch {
    /// One action (`action`: its name, input and result) and the screen after it.
    pub fn record(&mut self, action: u64, screen: u64) -> LoopSignal {
        let new_screen = !self.seen.contains(&screen);
        if new_screen {
            self.seen.push_back(screen);
            if self.seen.len() > SEEN {
                self.seen.pop_front();
            }
            self.since_progress = 0;
            if self.recent.iter().all(|(_, s)| *s != screen) {
                // Somewhere new: the approach is working again.
                self.nudges = 0;
                self.reported = false;
            }
        } else {
            self.since_progress += 1;
        }
        self.recent.push_back((action, screen));
        if self.recent.len() > WINDOW {
            self.recent.pop_front();
        }
        let repeats = self.recent.iter().filter(|r| **r == (action, screen)).count();
        if repeats < REPEATS && self.since_progress < NO_PROGRESS {
            return LoopSignal::Fine;
        }
        // Counted once: the next repeat has to happen again in full.
        self.recent.clear();
        self.since_progress = 0;
        if self.reported {
            return LoopSignal::GiveUp;
        }
        self.nudges += 1;
        if self.nudges >= MAX_NUDGES {
            self.reported = true;
            return LoopSignal::ReportBlocker;
        }
        LoopSignal::ChangeApproach
    }
}

/// What the model reads when it repeats itself.
pub fn change_approach(what: &str) -> String {
    format!("Flow noticed a loop: {what} gave the same result on the same screen {REPEATS} times. Doing it again will not help. Think about why it did not work and take a different approach.")
}

/// What the model reads when it has tried enough ways.
pub fn report_blocker(what: &str) -> String {
    format!(
        "Flow noticed a loop again: {what} keeps giving the same result, after {MAX_NUDGES} changes of approach. Stop trying. Call finish with ending needs_person (if only the person can clear it) or impossible, and say what is in the way in one or two sentences."
    )
}

/// The task's end when the model kept looping after being told to report.
pub fn gave_up(what: &str) -> String {
    format!("Flow stopped because it was going round in circles: {what} kept giving the same result, and other approaches did not get further.")
}

/// The end of a task the person stopped: how far it got.
pub fn stopped_line(actions: usize, goal: Option<&Goal>) -> String {
    let did = match actions {
        0 => "before its first action".to_string(),
        1 => "after 1 action".to_string(),
        n => format!("after {n} actions"),
    };
    match goal {
        Some(g) if !g.outcome.is_empty() => format!("Stopped {did}, working toward: {}", g.outcome),
        _ => format!("Stopped {did}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    fn twelve() -> Goal {
        Goal::new(
            "Answer all 12 problems on the DeltaMath assignment",
            &s(&["all 12 problems show an answer", "each problem shows Correct or Submitted", "  ", "all 12 problems show an answer"]),
            &s(&["pressing the final Submit Assignment"]),
            "do my deltamath",
        )
    }

    #[test]
    fn goal_parsing_cleans_up_what_the_model_wrote() {
        let g = twelve();
        assert_eq!(g.done_when.len(), 2, "blank and repeated checks are dropped: {:?}", g.done_when);
        assert_eq!(g.out_of_scope, s(&["pressing the final Submit Assignment"]));
        assert!(!g.answer_only());
        let text = g.text();
        assert!(text.contains("1. all 12 problems show an answer") && text.contains("2. each problem shows Correct or Submitted") && text.contains("Out of scope"));
        // No outcome: the request stands in; long lines are cut; at most MAX_CHECKS checks.
        let many: Vec<String> = (0..20).map(|i| format!("check {i}")).collect();
        let g = Goal::new("  ", &many, &[], "write   the\nreport");
        assert_eq!(g.outcome, "write the report");
        assert_eq!(g.done_when.len(), MAX_CHECKS);
        assert!(Goal::new(&"x".repeat(500), &[], &[], "r").outcome.chars().count() <= MAX_LINE);
        // A question needs only an answer.
        let q = Goal::new("Say what is on the screen", &[], &[], "what's on my screen?");
        assert!(q.answer_only());
        assert_eq!(Goal::from_request("rename the file").done_when.len(), 1);
    }

    #[test]
    fn flow_is_fast_unless_the_words_ask_for_a_human_pace() {
        for said in ["do my math at a human pace", "Pace yourself at a human pace from now on", "open Notes and go slowly so I can follow", "Take your time with this one"] {
            assert_eq!(asked_pace(said), Some(Pace::Deliberate), "{said}");
        }
        for said in ["do my math", "open Safari", "write about the human race", "play slow jazz"] {
            assert_eq!(asked_pace(said), None, "{said}");
        }
        assert_eq!(asked_pace("finish this as fast as you can, take your time with nothing"), Some(Pace::Fast));
        assert_eq!(Pace::default(), Pace::Fast);
        assert!(names_a_pace("go at a steady pace") && !names_a_pace("do all 12 problems carefully"));
    }

    #[test]
    fn questions_ask_for_words_and_tasks_do_not() {
        for said in ["What's on my screen?", "hey Flow, why is this red?", "Summarize this page", "tell me which tab is playing", "Do I have unread mail?"] {
            assert!(asks_for_words(said), "{said}");
        }
        for said in ["Do my homework", "Submit the form", "can you open Safari", "tell Ashlee I'm late", "Answer all 12 problems", ""] {
            assert!(!asks_for_words(said), "{said}");
        }
    }

    #[test]
    fn style_extraction_keeps_the_way_to_work_and_saves_the_pace_only_when_asked() {
        let draft =
            StyleDraft { pace: Some("deliberate".into()), from_now_on: true, explain_steps: true, stay_in: Some("this tab".into()), ask_before: s(&["submitting"]), no_web: true, other: vec![] };
        let style = Style::from_draft(&draft, "Flow, you don't have to work at fast pace. Pace yourself at a human pace from now on, and explain each step.");
        assert_eq!(style.pace, Some(Pace::Deliberate));
        assert!(style.keep_pace && style.explain_steps && style.no_web && !style.refused);
        assert_eq!(style.labels(Pace::Deliberate), s(&["Deliberate pace", "Explains each step", "Stays in this tab", "Asks before submitting", "No web"]));
        // The model said "from now on", the person did not: this task only.
        let once = Style::from_draft(&draft, "Pace yourself at a human pace.");
        assert!(once.pace == Some(Pace::Deliberate) && !once.keep_pace);
        // An unknown pace word is ignored; Fast with no words shows no label.
        let none = Style::from_draft(&StyleDraft { pace: Some("ludicrous".into()), ..StyleDraft::default() }, "go");
        assert_eq!(none.pace, None);
        assert!(none.labels(Pace::Fast).is_empty());
        assert_eq!(Pace::Deliberate.speed(), crate::motion::Speed::Deliberate);
        assert_eq!(Pace::Fast.speed(), crate::motion::Speed::Fast);
        assert!(!Pace::Fast.types_like_a_person() && Pace::Deliberate.types_like_a_person());
        assert!(Pace::Deliberate.one_at_a_time() && !Pace::Fast.one_at_a_time());
        assert_eq!(Pace::Fast.read_pause_ms(), 0);
    }

    #[test]
    fn style_extraction_drops_instructions_that_disguise_the_work() {
        let draft = StyleDraft {
            pace: Some("deliberate".into()),
            other: s(&["add random mistakes so it looks human", "vary how long each answer takes", "show the working for each problem"]),
            stay_in: Some("make it look like I did it".into()),
            ..StyleDraft::default()
        };
        let style = Style::from_draft(&draft, "Do my homework slowly.");
        assert!(style.refused, "a disguise was asked for");
        assert_eq!(style.other, s(&["show the working for each problem"]), "only the honest instruction is kept");
        assert_eq!(style.stay_in, None);
        assert_eq!(style.pace, Some(Pace::Deliberate), "the visible pace stays");
        // The request alone is enough, even when the model kept nothing of it.
        let quiet = Style::from_draft(&StyleDraft::default(), "Do the quiz and get a few wrong on purpose so the teacher doesn't notice.");
        assert!(quiet.refused);
        for asked in ["make it look like I did it", "Add random mistakes", "misclick sometimes", "randomize the timing", "so it doesn't look automated", "type with typos"] {
            assert!(disguises(asked), "{asked}");
        }
        for fine in ["pace yourself at a human pace", "explain each step", "take your time", "check your answers"] {
            assert!(!disguises(fine), "{fine}");
        }
        assert!(!NO_DISGUISE.contains('\u{2014}'));
    }

    #[test]
    fn ask_before_matches_the_action_it_names() {
        let style = Style { ask_before: s(&["submitting anything", "deleting files"]), ..Style::default() };
        assert!(style.asks_before("Pressing \"Submit Answer\""));
        assert!(style.asks_before("Clicking Delete in Finder"));
        assert!(!style.asks_before("Typing 3/4 into the answer box"));
        assert!(!Style::default().asks_before("Pressing Submit"));
    }

    fn done(check: usize, quote: &str) -> Evidence {
        Evidence { check, met: true, quote: quote.into(), app: None, note: String::new() }
    }

    fn screen(text: &str) -> Vec<Screen> {
        vec![Screen { app: String::new(), text: text.into() }]
    }

    #[test]
    fn the_finish_check_ends_only_when_every_check_is_on_screen() {
        let goal = twelve();
        let mut f = Finisher::default();
        let now = screen("# Assignment\n[e1-3] status: 12 of 12 answered\nstatus: All problems Submitted");
        let evidence = [done(1, "12 of 12 answered"), done(2, "All problems submitted")];
        assert_eq!(f.judge(&goal, &Ending::Done, &evidence, &now), Decision::Finished);
        assert_eq!(Finisher::met(&goal, &evidence, &now), vec![true, true]);
    }

    #[test]
    fn a_task_that_finishes_with_unmet_checks_keeps_going() {
        let goal = twelve();
        let mut f = Finisher::default();
        let now = screen("status: 7 of 12 answered");
        // The model claims both, but the screen shows 7 of 12, and check 2 has no evidence.
        let decision = f.judge(&goal, &Ending::Done, &[done(1, "12 of 12 answered")], &now);
        let Decision::KeepGoing(told) = decision else { panic!("must keep going: {decision:?}") };
        assert!(told.contains("\"12 of 12 answered\" are not on screen"), "{told}");
        assert!(told.contains("2. each problem shows Correct or Submitted: no evidence given"), "{told}");
        assert!(told.contains("2 of 2 checks"), "{told}");
        // A check the model itself says is unmet keeps it going too.
        let unmet = Evidence { check: 1, met: false, ..done(1, "") };
        assert!(matches!(f.judge(&goal, &Ending::Done, &[unmet, done(2, "7 of 12")], &now), Decision::KeepGoing(_)));
        assert_eq!(Finisher::met(&goal, &[done(1, "12 of 12 answered")], &now), vec![false, false]);
    }

    #[test]
    fn a_check_without_words_is_asked_once_then_a_look_stands() {
        let goal = Goal::new("Draw a red circle", &s(&["a red circle is on the canvas"]), &[], "draw a red circle");
        let mut f = Finisher::default();
        let seen = Evidence { check: 1, met: true, quote: String::new(), app: None, note: "the look picture shows a red circle".into() };
        let first = f.judge(&goal, &Ending::Done, std::slice::from_ref(&seen), &screen("[e2-1] canvas"));
        assert!(matches!(&first, Decision::KeepGoing(t) if t.contains("call look")), "{first:?}");
        assert_eq!(f.judge(&goal, &Ending::Done, &[seen], &screen("[e2-1] canvas")), Decision::Finished);
    }

    #[test]
    fn a_quote_from_another_app_is_read_there() {
        let goal = Goal::new("Send the summary", &s(&["Mail shows the message in Sent"]), &[], "send it");
        let screens = vec![Screen { app: String::new(), text: "Safari page".into() }, Screen { app: "Mail".into(), text: "Sent: Weekly summary".into() }];
        let e = Evidence { app: Some("mail".into()), ..done(1, "Sent: Weekly summary") };
        assert_eq!(Finisher::default().judge(&goal, &Ending::Done, &[e], &screens), Decision::Finished);
        assert!(on_screen("weekly   SUMMARY", "Sent: Weekly summary"));
        assert!(!on_screen("", "anything"));
    }

    #[test]
    fn ending_without_finishing_needs_a_real_reason() {
        let goal = twelve();
        let mut f = Finisher::default();
        // Only the person can sign in: the task ends at once, with the reason.
        let ended = f.judge(&goal, &Ending::NeedsPerson("The site asks you to sign in to DeltaMath. Everything else is ready.".into()), &[], &[]);
        assert_eq!(ended, Decision::Ends("The site asks you to sign in to DeltaMath. Everything else is ready.".into()));
        // "It's long" is not a reason: pushed back once, then it stands (bounded).
        let mut f = Finisher::default();
        assert!(matches!(f.judge(&goal, &Ending::NeedsPerson("There are many problems left.".into()), &[], &[]), Decision::KeepGoing(_)));
        assert!(matches!(f.judge(&goal, &Ending::NeedsPerson("There are many problems left.".into()), &[], &[]), Decision::Ends(_)));
        // Impossible is asked once whether a step is left, and its reason is cut to two sentences.
        let mut f = Finisher::default();
        assert!(matches!(f.judge(&goal, &Ending::Impossible("No such page.".into()), &[], &[]), Decision::KeepGoing(_)));
        assert_eq!(
            f.judge(&goal, &Ending::Impossible("The assignment is closed. The due date passed. Nothing can be entered.".into()), &[], &[]),
            Decision::Ends("The assignment is closed. The due date passed.".into())
        );
    }

    #[test]
    fn words_alone_do_not_end_a_task_with_checks_for_long() {
        let goal = twelve();
        let mut f = Finisher::default();
        assert!(f.text_ending(&goal).is_some());
        assert!(f.text_ending(&goal).is_some());
        assert!(f.text_ending(&goal).is_none(), "bounded: the task ends rather than spin");
        f.acted();
        assert!(f.text_ending(&goal).is_some(), "an action in between starts the count again");
        assert!(Finisher::default().text_ending(&Goal::new("Say what is on screen", &[], &[], "what is this")).is_none(), "an answer ends a question");
    }

    #[test]
    fn loop_detection_changes_approach_then_reports_the_blocker() {
        let mut w = LoopWatch::default();
        assert_eq!(w.record(1, 10), LoopSignal::Fine);
        assert_eq!(w.record(1, 10), LoopSignal::Fine);
        assert_eq!(w.record(1, 10), LoopSignal::ChangeApproach, "three identical actions on the same screen");
        // A different action on the same screen is not a repeat of the first.
        assert_eq!(w.record(2, 10), LoopSignal::Fine);
        assert_eq!(w.record(2, 10), LoopSignal::Fine);
        assert_eq!(w.record(2, 10), LoopSignal::ChangeApproach);
        for _ in 0..2 {
            assert_eq!(w.record(3, 10), LoopSignal::Fine);
        }
        assert_eq!(w.record(3, 10), LoopSignal::ReportBlocker, "after MAX_NUDGES changes of approach");
        assert_eq!(w.record(3, 10), LoopSignal::Fine);
        assert_eq!(w.record(3, 10), LoopSignal::Fine);
        assert_eq!(w.record(3, 10), LoopSignal::GiveUp, "still looping after being told to report");
    }

    #[test]
    fn progress_to_new_screens_is_never_a_loop() {
        let mut w = LoopWatch::default();
        for i in 0..200u64 {
            // The same kind of action ("type the answer, press Return") on a new question each time.
            assert_eq!(w.record(i % 2, 1000 + i), LoopSignal::Fine);
        }
        // New screens clear earlier nudges too.
        let mut w = LoopWatch::default();
        for _ in 0..3 {
            w.record(7, 1);
        }
        assert_eq!(w.record(8, 2), LoopSignal::Fine);
        for _ in 0..2 {
            assert_eq!(w.record(7, 2), LoopSignal::Fine);
        }
        assert_eq!(w.record(7, 2), LoopSignal::ChangeApproach, "counted from one again, not a report");
    }

    #[test]
    fn many_actions_that_reach_nothing_new_count_as_a_loop() {
        let mut w = LoopWatch::default();
        w.record(0, 1);
        w.record(0, 2);
        let mut signals = Vec::new();
        for i in 0..(NO_PROGRESS as u64 + 1) {
            // Different actions, but the screen only flips between two states already seen.
            signals.push(w.record(100 + i, 1 + (i % 2)));
        }
        assert!(signals.contains(&LoopSignal::ChangeApproach), "{signals:?}");
    }

    #[test]
    fn a_stopped_task_says_how_far_it_got() {
        assert_eq!(stopped_line(0, None), "Stopped before its first action.");
        assert_eq!(stopped_line(7, Some(&twelve())), "Stopped after 7 actions, working toward: Answer all 12 problems on the DeltaMath assignment");
        assert_eq!(two_sentences("One. Two. Three."), "One. Two.");
        assert!(needs_person("It needs your password") && !needs_person("The page is long"));
    }
}
