//! The first-setup interview: its questions, their order, and what each answer changes (ideas 2 and 13). Owner: builder-shell.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! The onboarding window and Flow MCP (so Claude or Codex can ask the same
//! questions) both use this engine through `apps/desktop/src-tauri/src/interview.rs`.
//! The readers are forgiving on purpose (D77): everything an answer gives is
//! listed back to the user, who can remove anything wrong. Nothing here
//! leaves the device.
//!
//! Order: the permissions that are still missing come first (nothing works
//! without them), then the conversation, then the wake word choice.

/// How a question is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Choice,
    /// Answered by the system's own permission prompt or Settings switch, never by a client.
    Permission,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Choice => "choice",
            Kind::Permission => "permission",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub prompt: String,
    pub hint: String,
    pub kind: Kind,
    pub choices: Vec<String>,
}

/// One permission of the setup's permission pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassItem {
    /// The bridge name: `microphone`, `accessibility`, `screenRecording`, `contacts`, `fullDiskAccess`.
    pub kind: &'static str,
    pub required: bool,
}

/// Which "What Flow knows" sources are on (they decide Contacts and Full Disk Access).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Knows {
    /// Names from Contacts.
    pub contacts: bool,
    /// Site names from browser history (Safari's needs Full Disk Access).
    pub browser: bool,
}

/// Every permission FlowShip asks for, in one pass, in this order. Screen
/// Recording is part of it so it is never first asked in the middle of a
/// task; it never blocks the setup, because macOS often applies it only
/// after FlowShip restarts. Contacts joins the pass only when the Contacts
/// source of "What Flow knows" is on, Full Disk Access only when the browser
/// source is. Windows asks only for the microphone.
pub fn permission_pass(mac: bool, knows: Knows) -> Vec<PassItem> {
    if !mac {
        return vec![PassItem { kind: "microphone", required: true }];
    }
    let mut pass = vec![PassItem { kind: "microphone", required: true }, PassItem { kind: "accessibility", required: true }, PassItem { kind: "screenRecording", required: false }];
    if knows.contacts {
        pass.push(PassItem { kind: "contacts", required: false });
    }
    if knows.browser {
        pass.push(PassItem { kind: "fullDiskAccess", required: false });
    }
    pass
}

/// Who answers the interview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caller {
    /// The setup window, with the user at the keyboard.
    Setup,
    /// Another agent through Flow MCP, by the client's name. It cannot grant
    /// a permission, and what it would turn on or replace waits for the user.
    Mcp(String),
}

/// The longest answer read, in characters.
pub const MAX_ANSWER: usize = 600;
/// The longest sign-off kept as a snippet.
pub const MAX_SIGNOFF: usize = 120;

/// What the engine needs to know about the device and the settings.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub mac: bool,
    /// The "What Flow knows" sources that need a permission.
    pub knows: Knows,
    /// Permission kinds already granted.
    pub granted: Vec<String>,
    /// The device has room for the always-on wake word listener.
    pub wake_allowed: bool,
    pub wake_word: String,
    /// The name Flow calls the user, once known. Left empty for an MCP
    /// caller, so prompts carry no personal data.
    pub name: String,
    /// The name on the computer's account, which wins over a near miss ("Neil" for "Neal").
    pub account_name: String,
}

/// Which questions were answered or skipped. Saved between launches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub answered: Vec<String>,
    pub skipped: Vec<String>,
}

impl Progress {
    /// `answered=a,b;skipped=c`
    pub fn encode(&self) -> String {
        format!("answered={};skipped={}", self.answered.join(","), self.skipped.join(","))
    }

    pub fn decode(raw: &str) -> Progress {
        let mut p = Progress::default();
        for part in raw.split(';') {
            let (key, list) = part.split_once('=').unwrap_or((part, ""));
            let ids: Vec<String> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
            match key.trim() {
                "answered" => p.answered = ids,
                "skipped" => p.skipped = ids,
                _ => {}
            }
        }
        p
    }

    pub fn done(&self, id: &str) -> bool {
        self.answered.iter().any(|a| a == id) || self.skipped.iter().any(|s| s == id)
    }

    pub fn answer(&mut self, id: &str) {
        self.skipped.retain(|s| s != id);
        if !self.answered.iter().any(|a| a == id) {
            self.answered.push(id.to_string());
        }
    }

    pub fn skip(&mut self, id: &str) {
        if !self.done(id) {
            self.skipped.push(id.to_string());
        }
    }
}

/// The conversation's questions, in order (D77), then the wake word choice.
pub const CONVERSATION: [&str; 7] = ["name", "people", "words", "apps", "signoff", "talk", "wake"];

/// The answers that turn the wake word listener on or off.
pub const WAKE_YES: &str = "Yes, listen for it";
pub const WAKE_NO: &str = "No, keys only";
pub const ALLOW: &str = "Allow";
pub const NOT_NOW: &str = "Not now";

fn permission_question(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "microphone" => ("Can I use the microphone? I only listen while you hold the key, or after the wake word if you turn it on.", "macOS asks once."),
        "accessibility" => ("Can I use Accessibility? It lets me type where your cursor is and notice the trigger key.", "Turn on FlowShip in Privacy and Security, Accessibility."),
        "screenRecording" => {
            ("Can I see the window you ask me about? macOS calls this Screen Recording. I only look when a task needs it.", "Turn on FlowShip in Privacy and Security, Screen Recording.")
        }
        "contacts" => ("Can I read names from Contacts, so I spell them right? Only names, never numbers or addresses.", "macOS asks once."),
        "fullDiskAccess" => ("Can I read Safari's history for site names? macOS calls this Full Disk Access.", "Turn on FlowShip in Privacy and Security, Full Disk Access."),
        _ => return None,
    })
}

/// The question with this id, worded for this user.
pub fn question(id: &str, env: &Env) -> Option<Question> {
    let text = |prompt: String, hint: &str| Some(Question { id: id.to_string(), prompt, hint: hint.to_string(), kind: Kind::Text, choices: vec![] });
    if let Some(kind) = id.strip_prefix("permission:") {
        let (prompt, hint) = permission_question(kind)?;
        return Some(Question { id: id.to_string(), prompt: prompt.into(), hint: hint.into(), kind: Kind::Permission, choices: vec![ALLOW.into(), NOT_NOW.into()] });
    }
    let name = env.name.trim();
    match id {
        "name" => text("First things first: what should I call you?".into(), "Sam"),
        "people" => text("Who do you write to most? Say a few names and I'll spell them your way.".into(), "Ashlee, Priya, and my manager Siobhan"),
        "words" => text(
            format!("What do you work on{}? Toss me any words I might trip on: products, places, jargon.", if name.is_empty() { String::new() } else { format!(", {name}") }),
            "I'm a nurse. Words like metoprolol and telemetry",
        ),
        "apps" => text("Where will you talk to me most? Email, work chat, texts, notes, or AI apps?".into(), "Mostly Slack and email"),
        "signoff" => text("How do you usually sign off a message?".into(), "Thanks so much, Sam"),
        "talk" => text("Tell me about your day for ten seconds, any way you like. I'm listening to how you talk, not what you say.".into(), "Hold the key and just talk"),
        "wake" => {
            let word = if env.wake_word.trim().is_empty() { "Hey Flow" } else { env.wake_word.trim() };
            Some(Question {
                id: id.into(),
                prompt: format!("Last one. Should I listen for \"{word}\", so you can call me without a key? I listen on this computer only, and you can turn it off anytime."),
                hint: "The microphone light stays on while I listen.".into(),
                kind: Kind::Choice,
                choices: vec![WAKE_YES.into(), WAKE_NO.into()],
            })
        }
        _ => None,
    }
}

/// Every question that applies now, in order: missing permissions, the conversation, the wake word.
pub fn questions(env: &Env) -> Vec<String> {
    let mut ids: Vec<String> = permission_pass(env.mac, env.knows).iter().filter(|p| !env.granted.iter().any(|g| g == p.kind)).map(|p| format!("permission:{}", p.kind)).collect();
    for id in CONVERSATION {
        if id == "wake" && !env.wake_allowed {
            continue;
        }
        ids.push(id.to_string());
    }
    ids
}

/// The next question, or None when the interview is complete.
pub fn next(env: &Env, progress: &Progress) -> Option<Question> {
    questions(env).into_iter().find(|id| !progress.done(id)).and_then(|id| question(&id, env))
}

/// The questions not answered or skipped yet.
pub fn remaining(env: &Env, progress: &Progress) -> Vec<String> {
    questions(env).into_iter().filter(|id| !progress.done(id)).collect()
}

/* --------------------------------------------------------------- answers */

/// What an answer changes. The app carries it out and can undo it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    DisplayName(String),
    /// A dictionary word (a name or a work word), and how it was heard when that differs.
    Word {
        term: String,
        heard_as: Option<String>,
    },
    /// Tone per app category: (`email` | `work` | `personal` | `other`, `formal` | `casual` | `very-casual`).
    Styles(Vec<(&'static str, &'static str)>),
    /// They use AI chat apps: Smart mode and Prompt mode on.
    PromptMode,
    Snippet {
        trigger: String,
        expansion: String,
    },
    Cleanup {
        level: &'static str,
        spoken_formatting: bool,
    },
    WakeListening(bool),
    /// Ask for this permission (the app shows the system prompt or opens Settings).
    Permission(String),
}

/// One thing the user can see and remove in the summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Learned {
    pub label: String,
    pub detail: String,
    pub effect: Effect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// What Flow says back: what it took from the answer.
    pub said_back: String,
    pub learned: Vec<Learned>,
}

/// A spoken answer's raw words and length, for pace and fillers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub raw: String,
    pub duration_ms: u64,
}

/// What Flow says after a skip.
pub fn skipped_line(index: usize) -> &'static str {
    const SKIPS: [&str; 3] = ["No problem, let's keep going.", "Fair enough.", "All good, skipping that one."];
    SKIPS[index % SKIPS.len()]
}

fn learned(label: &str, detail: impl Into<String>, effect: Effect) -> Learned {
    Learned { label: label.into(), detail: detail.into(), effect }
}

/// Whether a question can be answered now: it applies and is still open.
pub fn open(id: &str, env: &Env, progress: &Progress) -> Result<(), String> {
    if question(id, env).is_none() || !questions(env).iter().any(|q| q == id) {
        return Err(format!("The interview has no question \"{id}\"."));
    }
    if progress.done(id) {
        return Err(format!("The question \"{id}\" was already answered. Change it in Settings instead."));
    }
    Ok(())
}

/// An answer as the readers take it: at most `MAX_ANSWER` characters, no
/// control characters except line breaks.
pub fn clean_answer(text: &str) -> Result<String, String> {
    if text.chars().count() > MAX_ANSWER {
        return Err(format!("That answer is too long. Keep it under {MAX_ANSWER} characters."));
    }
    Ok(text.chars().filter(|c| !c.is_control() || *c == '\n').collect::<String>().trim().to_string())
}

/// Reads one answer to an open question. An empty answer is a skip.
pub fn answer(id: &str, text: &str, heard: Option<&Heard>, env: &Env, progress: &Progress) -> Result<Reply, String> {
    open(id, env, progress)?;
    let text = clean_answer(text)?;
    let text = text.as_str();
    let reply = |said: String, learned: Vec<Learned>| Ok(Reply { said_back: said, learned });
    if let Some(kind) = id.strip_prefix("permission:") {
        let yes = !text.is_empty() && !text.eq_ignore_ascii_case(NOT_NOW) && !lower(text).starts_with("no");
        return if yes { reply("Thanks. Let's turn it on.".into(), vec![learned("Permission", kind, Effect::Permission(kind.into()))]) } else { reply(skipped_line(0).into(), vec![]) };
    }
    if text.is_empty() && id != "talk" {
        return reply(skipped_line(0).into(), vec![]);
    }
    match id {
        "name" => {
            let name = first_name(text, &env.account_name);
            if name.is_empty() {
                return reply(skipped_line(0).into(), vec![]);
            }
            reply(format!("Nice to meet you, {name}."), vec![learned("Your name", name.clone(), Effect::DisplayName(name))])
        }
        "people" | "words" => {
            let found: Vec<Term> = if id == "people" { names(text).into_iter().map(|term| Term { term, heard_as: None }).collect() } else { terms(text) };
            if found.is_empty() {
                return reply("Noted.".into(), vec![]);
            }
            let said: Vec<String> = found.iter().map(|f| f.term.clone()).collect();
            let label = if id == "people" { "A name" } else { "A word" };
            let items = found
                .into_iter()
                .map(|t| {
                    let detail = match &t.heard_as {
                        Some(h) => format!("{} (heard as {h})", t.term),
                        None => t.term.clone(),
                    };
                    learned(label, detail, Effect::Word { term: t.term, heard_as: t.heard_as })
                })
                .collect();
            let said = if id == "people" { format!("Got it. I'll spell {} just like that.", say_list(&said)) } else { format!("{}. They're in your dictionary now.", say_list(&said)) };
            reply(said, items)
        }
        "apps" => {
            let tones = app_tones(text);
            if tones.styles.is_empty() && !tones.ai_chat {
                return reply("I'll match the tone to each app as you go.".into(), vec![]);
            }
            let mut items = Vec::new();
            if !tones.styles.is_empty() {
                let detail = tones.summary.iter().filter(|s| !s.starts_with("AI")).cloned().collect::<Vec<_>>().join(", ");
                items.push(learned("Tone by app", detail, Effect::Styles(tones.styles.clone())));
            }
            if tones.ai_chat {
                items.push(learned("Prompt mode", "AI chats shaped into clear prompts", Effect::PromptMode));
            }
            reply(format!("Then I'll keep {}.", say_list(&tones.summary)), items)
        }
        "signoff" => {
            // One line, short, plain: a snippet is typed wherever the user says "sign off".
            let expansion: String = text.lines().next().unwrap_or_default().trim_matches(|c| c == '"' || c == '\'').trim().to_string();
            if expansion.is_empty() {
                return reply(skipped_line(1).into(), vec![]);
            }
            if expansion.chars().count() > MAX_SIGNOFF || text.lines().filter(|l| !l.trim().is_empty()).count() > 1 {
                return Err(format!("A sign-off is one line, up to {MAX_SIGNOFF} characters."));
            }
            reply("Say \"sign off\" anytime and I'll write that out.".into(), vec![learned("Snippet \"sign off\"", expansion.clone(), Effect::Snippet { trigger: "sign off".into(), expansion })])
        }
        "talk" => {
            let Some(heard) = heard.filter(|h| !h.raw.trim().is_empty()) else {
                return reply("Thanks. Next time, say it out loud and I'll learn your pace.".into(), vec![]);
            };
            let traits = speech_traits(&heard.raw, heard.duration_ms);
            // Medium for everyone (D80): Flow's model fixes grammar and punctuation; the ums only change what Flow says.
            let ums = traits.fillers_per_100 >= 3.0;
            let pace = if traits.words_per_minute > 0 { format!("About {} words a minute", traits.words_per_minute) } else { "Got your pace".into() };
            let said = format!(
                "{pace}{}. I'll {}.",
                if ums { ", with a few ums in there" } else { "" },
                if ums { "tidy those up and fix the punctuation for you" } else { "keep your wording and fix the punctuation" }
            );
            let detail = format!("{} words a minute, cleanup medium{}", traits.words_per_minute, if traits.spoken_punctuation { ", spoken punctuation on" } else { "" });
            reply(said, vec![learned("How you talk", detail, Effect::Cleanup { level: "medium", spoken_formatting: traits.spoken_punctuation })])
        }
        "wake" => {
            let l = lower(text);
            let yes = text == WAKE_YES || l.starts_with("yes") || l == "y" || l.contains("listen for") || l == "sure" || l == "ok" || l == "okay";
            let word = if env.wake_word.trim().is_empty() { "Hey Flow".to_string() } else { env.wake_word.trim().to_string() };
            if yes {
                reply(
                    format!("Okay. Say \"{word}\" and I'm here. Click the microphone in the menu bar to stop me listening."),
                    vec![learned("Wake word", format!("Listening for \"{word}\""), Effect::WakeListening(true))],
                )
            } else {
                reply("Okay, keys only. You can turn the wake word on in Settings.".into(), vec![learned("Wake word", "Off", Effect::WakeListening(false))])
            }
        }
        _ => Err(format!("The interview has no question \"{id}\".")),
    }
}

/* --------------------------------------------------------------- readers */

const STOP: &[&str] = &[
    "a", "an", "and", "the", "or", "but", "to", "of", "in", "on", "at", "for", "with", "my", "our", "your", "their", "his", "her", "its", "is", "are", "was", "were", "be", "been", "i", "im", "me",
    "we", "us", "you", "they", "he", "she", "it", "this", "that", "these", "those", "some", "any", "lot", "lots", "mostly", "usually", "also", "really", "very", "just", "like", "words", "word",
    "things", "thing", "stuff", "people", "person", "work", "job", "do", "does", "say", "says", "called", "name", "names", "named", "mainly", "write", "writing", "dictate", "talk", "about", "from",
];

fn lower(s: &str) -> String {
    s.to_lowercase()
}

fn is_stop(w: &str) -> bool {
    STOP.contains(&lower(w).as_str())
}

fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The word without leading and trailing punctuation (keeps inner ' and -).
fn bare(w: &str) -> &str {
    w.trim_matches(|c: char| !c.is_alphanumeric())
}

/// A hesitation sound: um, umm, uh, er, erm, hmm.
fn hesitation(w: &str) -> bool {
    let w = lower(bare(w));
    let rep = |head: &str, tail: char| w.len() > head.len() && w.starts_with(head) && w[head.len()..].chars().all(|c| c == tail);
    w == "erm" || rep("u", 'm') || rep("u", 'h') || rep("e", 'r') || rep("hm", 'm')
}

/// How many words starting at `i` are a filler ("um", "like", "you know").
fn filler_at(words: &[&str], i: usize) -> usize {
    let w = |k: usize| words.get(i + k).map(|w| lower(bare(w))).unwrap_or_default();
    if hesitation(words[i]) || w(0) == "like" {
        return 1;
    }
    match (w(0).as_str(), w(1).as_str()) {
        ("you", "know") | ("i", "mean") | ("sort", "of") | ("kind", "of") => 2,
        _ => 0,
    }
}

fn drop_fillers(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let n = filler_at(&words, i);
        if n == 0 {
            out.push(words[i].to_string());
            i += 1;
        } else {
            // Keep the punctuation that ended the filler, so a list still splits there.
            let last = words[i + n - 1];
            if (last.ends_with(',') || last.ends_with(';'))
                && let Some(prev) = out.last_mut()
                && !prev.ends_with(',')
            {
                prev.push(',');
            }
            i += n;
        }
    }
    out.join(" ")
}

/// Splits a spoken list: commas, "and", "or", "plus", ampersands, slashes, semicolons, new lines.
pub fn split_list(text: &str) -> Vec<String> {
    let cleaned = drop_fillers(text);
    let mut items = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let flush = |current: &mut Vec<String>, items: &mut Vec<String>| {
        let item = current.join(" ").replace(['.', '!', '?', '"'], "").split_whitespace().collect::<Vec<_>>().join(" ");
        if !item.is_empty() {
            items.push(item);
        }
        current.clear();
    };
    for line in cleaned.split(['\n', ';', '/', '&']) {
        for piece in line.split(',') {
            for w in piece.split_whitespace() {
                let l = lower(bare(w));
                if (l == "and" || l == "or" || l == "plus") && bare(w).len() == w.len() {
                    flush(&mut current, &mut items);
                } else {
                    current.push(w.to_string());
                }
            }
            flush(&mut current, &mut items);
        }
    }
    items
}

/// "Neal" from "N E A L": letters joined, first one capital.
fn as_word(letters: &str) -> String {
    let joined: String = letters.chars().filter(|c| c.is_alphanumeric()).collect();
    let mut c = joined.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect(),
        None => String::new(),
    }
}

/// A word spelled out loud, the word said before "spelled", and the word span spelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spelled {
    pub word: String,
    pub before: Option<String>,
    /// Indexes into the whitespace-split words: the trigger to the last letter group.
    span: (usize, usize),
}

/// A piece of a spelling: 1 to 3 letters or digits, maybe split by dots or dashes.
fn letter_group(w: &str) -> Option<usize> {
    let groups: Vec<&str> = w.split(['.', '-']).filter(|g| !g.is_empty()).collect();
    let tail_ok = w.trim_end_matches(['.', '-', ',', ';', ':', '!', '?']);
    let groups: Vec<&str> = if groups.is_empty() { return None } else { tail_ok.split(['.', '-']).filter(|g| !g.is_empty()).collect() };
    (!groups.is_empty() && groups.iter().all(|g| (1..=3).contains(&g.chars().count()) && g.chars().all(char::is_alphanumeric))).then_some(groups.len())
}

/// Words spelled out loud. Speech models write them as single letters ("V E R
/// A M A S T") or run some together ("Nea L"), so after "spelled" every short
/// piece up to the next pause is a letter group.
pub fn spelled(text: &str) -> Vec<Spelled> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<Spelled> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let trigger = lower(bare(words[i])).replace('\u{2019}', "'");
        let is_trigger = matches!(trigger.as_str(), "spelled" | "spelt" | "spelling" | "that's" | "thats");
        if is_trigger {
            let mut j = i + 1;
            let mut groups = 0;
            let mut letters = String::new();
            while j < words.len() {
                let Some(n) = letter_group(words[j]) else { break };
                groups += n;
                letters.push_str(words[j]);
                j += 1;
                if words[j - 1].ends_with([',', ';', ':', '!', '?']) {
                    break;
                }
            }
            let word = as_word(&letters);
            if groups >= 2 && word.chars().count() >= 2 {
                let before = i
                    .checked_sub(1)
                    .filter(|k| !words[*k].ends_with(['.', '!', '?']))
                    .map(|k| bare(words[k]).to_string())
                    .filter(|b| !b.is_empty() && b.chars().next().is_some_and(char::is_alphabetic) && !is_stop(b));
                out.push(Spelled { word, before, span: (i, j - 1) });
                i = j;
                continue;
            }
        }
        i += 1;
    }
    // Letters said one by one without "spelled": "it's S M I L E".
    let single = |w: &str| {
        let b = w.trim_end_matches(['.', '-', ',']);
        b.chars().count() == 1 && b.chars().all(char::is_uppercase)
    };
    let mut k = 0;
    while k < words.len() {
        if single(words[k]) && !out.iter().any(|s| (s.span.0..=s.span.1).contains(&k)) {
            let start = k;
            while k < words.len() && single(words[k]) {
                k += 1;
            }
            if k - start >= 4 {
                let word = as_word(&words[start..k].concat());
                if !out.iter().any(|o| o.word == word) {
                    out.push(Spelled { word, before: None, span: (start, k - 1) });
                }
            }
        } else {
            k += 1;
        }
    }
    out
}

/// The text without its spellings ("spelled V E R A" removed, the word before kept).
fn without_spellings(text: &str, spellings: &[Spelled]) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.iter().enumerate().filter(|(i, _)| !spellings.iter().any(|s| s.span.0 <= *i && *i <= s.span.1)).map(|(_, w)| *w).collect::<Vec<_>>().join(" ")
}

/// A sound key for names (American Soundex): Neal, Neil, and Kneel share N400... mostly.
pub fn sound_key(word: &str) -> String {
    let w: Vec<char> = word.to_lowercase().chars().filter(char::is_ascii_lowercase).collect();
    let Some(first) = w.first() else { return String::new() };
    let code = |c: char| match c {
        'b' | 'f' | 'p' | 'v' => '1',
        'c' | 'g' | 'j' | 'k' | 'q' | 's' | 'x' | 'z' => '2',
        'd' | 't' => '3',
        'l' => '4',
        'm' | 'n' => '5',
        'r' => '6',
        _ => '0',
    };
    let mut out = first.to_ascii_uppercase().to_string();
    let mut last = code(*first);
    for &c in &w[1..] {
        let k = code(c);
        if k != '0' && k != last {
            out.push(k);
        }
        if c != 'h' && c != 'w' {
            last = k;
        }
        if out.len() == 4 {
            break;
        }
    }
    while out.len() < 4 {
        out.push('0');
    }
    out
}

const LEAD_INS: &[&[&str]] = &[&["my", "name", "is"], &["they", "call", "me"], &["call", "me"], &["i", "am"], &["i'm"], &["im"], &["it's"], &["its"], &["just"], &["so"], &["well"], &["hey"], &["hi"]];

/// The name to greet. Speech models cannot hear the difference between Neal
/// and Neil, so the name on the account wins when what was heard sounds like
/// it, and a spelled name ("N E A L") wins over what was heard.
pub fn first_name(text: &str, account_name: &str) -> String {
    let cleaned = drop_fillers(&text.replace(['!', '?', ',', '"'], " "));
    let words: Vec<String> = cleaned.split_whitespace().map(|w| w.replace('\u{2019}', "'")).collect();
    let mut start = 0;
    'lead: loop {
        for lead in LEAD_INS {
            let n = lead.len();
            if words.len() > start + n - 1 && (0..n).all(|k| lower(&words[start + k]) == lead[k]) {
                start += n;
                continue 'lead;
            }
        }
        break;
    }
    let heard: String = capitalize(words.get(start).map(|w| w.trim_matches('.')).unwrap_or("")).chars().take(40).collect();
    let account = account_name.split_whitespace().next().unwrap_or("");
    let spelled_name = spelled(text).first().map(|s| s.word.clone());
    if !account.is_empty() {
        let close = |w: &str| !w.is_empty() && (lower(w) == lower(account) || sound_key(w) == sound_key(account));
        if close(&heard) || spelled_name.as_deref().is_some_and(close) {
            return account.chars().take(40).collect();
        }
    }
    spelled_name.unwrap_or(heard).chars().take(40).collect()
}

fn is_capitalized_word(w: &str) -> bool {
    let mut c = w.chars();
    c.next().is_some_and(char::is_uppercase) && w.chars().count() >= 2 && c.all(|c| c.is_alphabetic() || c == '\'' || c == '-')
}

/// People's names: in each list item, the capitalized words ("my manager Siobhan" gives Siobhan).
pub fn names(text: &str) -> Vec<String> {
    let spellings = spelled(text);
    let mut found: Vec<String> = Vec::new();
    for s in &spellings {
        if !found.contains(&s.word) {
            found.push(s.word.clone());
        }
    }
    for item in split_list(&without_spellings(text, &spellings)) {
        let words: Vec<&str> = item.split(' ').collect();
        let caps: Vec<&str> = words.iter().enumerate().filter(|(i, w)| is_capitalized_word(w) && !(*i == 0 && is_stop(w))).map(|(_, w)| *w).collect();
        let pick = if !caps.is_empty() {
            caps.join(" ")
        } else if words.len() <= 2 && !is_stop(&item) {
            words.iter().map(|w| capitalize(w)).collect::<Vec<_>>().join(" ")
        } else {
            String::new()
        };
        // A spelled name replaces the way it was heard.
        if !pick.is_empty() && !found.contains(&pick) && !found.iter().any(|f| sound_key(f) == sound_key(&pick) && !pick.contains(' ')) {
            found.push(pick);
        }
    }
    found.truncate(8);
    found
}

/// A word for the dictionary, and how it was heard when that differs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub term: String,
    pub heard_as: Option<String>,
}

fn add_term(found: &mut Vec<Term>, term: &str, heard_as: Option<&str>) {
    let t = term.trim();
    if t.chars().count() < 2 || is_stop(t) {
        return;
    }
    if let Some(same) = found.iter_mut().find(|f| lower(&f.term) == lower(t)) {
        if same.heard_as.is_none() {
            same.heard_as = heard_as.map(str::to_string);
        }
        return;
    }
    // A better spelling of a word found already replaces it.
    if let Some(h) = heard_as {
        found.retain(|f| lower(&f.term) != lower(h));
    }
    let heard_as = heard_as.filter(|h| lower(h) != lower(t)).map(str::to_string);
    found.push(Term { term: t.to_string(), heard_as });
}

const JOINERS: &[&str] = &["which", "is", "that", "it's", "its", "just", "all", "one", "word", "as", "no", "spaces", "space", "together", "written", "spelled"];

/// Work words, the way people explain them out loud: spelled ones ("Veromast,
/// spelled V E R A M A S T"), joined ones ("smile math, which is just one
/// word"), named ones ("called"), written ones (capitalized or CamelCase in
/// the middle of a sentence), and the items of a list after "like" or "such as".
pub fn terms(text: &str) -> Vec<Term> {
    let mut found: Vec<Term> = Vec::new();
    let clean = text.split_whitespace().filter(|w| !hesitation(w)).collect::<Vec<_>>().join(" ");
    let spellings = spelled(&clean);
    for s in &spellings {
        add_term(&mut found, &s.word, s.before.as_deref());
    }
    let spelled_before = |w: &str| spellings.iter().any(|s| s.before.as_deref().is_some_and(|b| lower(b) == lower(w)));
    let rest = without_spellings(&clean, &spellings);

    // Joined words: the two or three words before "one word" or "no spaces".
    let words: Vec<&str> = rest.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < words.len() {
        let a = lower(bare(words[i]));
        let b = words.get(i + 1).map(|w| lower(bare(w))).unwrap_or_default();
        let phrase = (a == "one" && b == "word") || (a == "no" && (b == "space" || b == "spaces"));
        if phrase {
            // Walk back over "which is just", then take the name's words up to the
            // first small word ("an app is smile math" gives "smile math").
            let mut parts: Vec<String> = Vec::new();
            for w in words[from.max(i.saturating_sub(6))..i].iter().rev() {
                let b = bare(w).to_string();
                let small = b.is_empty() || JOINERS.contains(&lower(&b).as_str()) || is_stop(&b);
                if small {
                    if parts.is_empty() {
                        continue;
                    }
                    break;
                }
                parts.insert(0, b);
                if parts.len() == 3 {
                    break;
                }
            }
            if parts.len() >= 2 {
                let joined: String = parts.iter().map(|p| capitalize(p)).collect();
                add_term(&mut found, &joined, Some(&lower(&parts.join(" "))));
            }
            i += 2;
            from = i;
            continue;
        }
        kept.push(words[i]);
        i += 1;
    }
    let rest = kept.join(" ");
    let words: Vec<&str> = rest.split_whitespace().collect();

    // Named words: what follows "called" or "named".
    for (i, w) in words.iter().enumerate() {
        let l = lower(bare(w));
        if (l == "called" || l == "named")
            && !w.ends_with([',', '.'])
            && let Some(first) = words.get(i + 1).map(|w| bare(w)).filter(|w| w.chars().next().is_some_and(char::is_alphabetic))
        {
            let mut named = vec![capitalize(first)];
            if !words[i + 1].ends_with([',', '.', ';'])
                && let Some(second) = words.get(i + 2).map(|w| bare(w)).filter(|w| w.chars().next().is_some_and(char::is_uppercase))
            {
                named.push(second.to_string());
            }
            if !spelled_before(first) {
                add_term(&mut found, &named.join(" "), None);
            }
        }
    }

    // Written words: capitalized or CamelCase, not at a sentence start.
    for sentence in rest.split(['.', '!', '?']) {
        let ws: Vec<&str> = sentence.split([' ', ',', ';', ':']).filter(|w| !w.is_empty()).collect();
        for (i, w) in ws.iter().enumerate() {
            let b = w.trim_matches(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'));
            let chars: Vec<char> = b.chars().collect();
            let camel = chars.windows(2).any(|p| p[0].is_lowercase() && p[1].is_uppercase())
                || (chars.len() > 2 && chars[0].is_uppercase() && chars[1].is_uppercase() && chars.iter().any(|c| c.is_lowercase()));
            let capital = chars.first().is_some_and(|c| c.is_uppercase()) && i > 0 && b != "I" && !b.starts_with("I'");
            if (camel || capital) && chars.len() >= 3 && !is_stop(b) && !spelled_before(b) {
                add_term(&mut found, b, None);
            }
        }
    }

    // A list after "like", "such as", "for example", or "including".
    let lw: Vec<String> = words.iter().map(|w| lower(bare(w))).collect();
    let start = (0..lw.len()).find_map(|i| match (lw[i].as_str(), lw.get(i + 1).map(String::as_str)) {
        ("such", Some("as")) | ("for", Some("example")) => Some(i + 2),
        ("like", _) | ("including", _) => Some(i + 1),
        _ => None,
    });
    if let Some(start) = start {
        for item in split_list(&words[start.min(words.len())..].join(" ")) {
            let ws: Vec<&str> = item.split(' ').filter(|w| !is_stop(w)).collect();
            if (1..=3).contains(&ws.len()) {
                add_term(&mut found, &ws.join(" "), None);
            }
        }
    }
    found.truncate(8);
    found
}

/// Where they dictate most, as a tone per app category.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppTones {
    pub styles: Vec<(&'static str, &'static str)>,
    /// They mentioned AI chat apps, so Prompt Mode matters to them.
    pub ai_chat: bool,
    /// Plain words for Flow's reply: "email polished", "work chat casual".
    pub summary: Vec<String>,
}

pub fn app_tones(text: &str) -> AppTones {
    let words: Vec<String> = text.split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| !w.is_empty()).map(lower).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let mut t = AppTones::default();
    if has(&["e-mail", "email", "emails", "gmail", "outlook", "mail"]) {
        t.styles.push(("email", "formal"));
        t.summary.push("email polished".into());
    }
    if has(&["slack", "teams", "discord", "chat"]) {
        t.styles.push(("work", "casual"));
        t.summary.push("work chat casual".into());
    }
    if has(&["text", "texts", "messages", "imessage", "whatsapp", "signal", "telegram", "friends"]) {
        t.styles.push(("personal", "very-casual"));
        t.summary.push("texts relaxed".into());
    }
    if has(&["note", "notes", "doc", "docs", "notion", "obsidian", "writing", "journal"]) {
        t.styles.push(("other", "formal"));
        t.summary.push("notes in full sentences".into());
    }
    t.ai_chat = has(&["chatgpt", "claude", "gemini", "perplexity", "copilot", "ai", "prompt", "prompts"]);
    if t.ai_chat {
        t.summary.push("AI chats shaped into clear prompts".into());
    }
    t
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpeechTraits {
    pub words_per_minute: u32,
    pub fillers_per_100: f64,
    /// They said punctuation out loud ("comma", "period", "new line").
    pub spoken_punctuation: bool,
}

/// How they talk, from one spoken answer: pace, fillers, spoken punctuation.
pub fn speech_traits(raw: &str, duration_ms: u64) -> SpeechTraits {
    let words: Vec<String> = raw.split_whitespace().map(|w| lower(bare(w))).collect();
    let minutes = duration_ms.max(1) as f64 / 60_000.0;
    let fillers = raw.split_whitespace().filter(|w| hesitation(w)).count();
    let joined = format!(" {} ", words.join(" "));
    let spoken = [" comma ", " period ", " full stop ", " question mark ", " new line ", " new paragraph "].iter().any(|p| joined.contains(p));
    SpeechTraits {
        words_per_minute: (words.len() as f64 / minutes).round() as u32,
        fillers_per_100: if words.is_empty() { 0.0 } else { ((fillers as f64 / words.len() as f64) * 1000.0).round() / 10.0 },
        spoken_punctuation: spoken,
    }
}

/// Joins words the way people say them: "A", "A and B", "A, B, and C".
pub fn say_list<S: AsRef<str>>(items: &[S]) -> String {
    match items {
        [] => String::new(),
        [a] => a.as_ref().to_string(),
        [a, b] => format!("{} and {}", a.as_ref(), b.as_ref()),
        _ => {
            let (last, rest) = items.split_last().unwrap();
            format!("{}, and {}", rest.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", "), last.as_ref())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env {
            mac: true,
            knows: Knows::default(),
            granted: vec!["microphone".into(), "accessibility".into(), "screenRecording".into()],
            wake_allowed: true,
            wake_word: "Hey Flow".into(),
            ..Env::default()
        }
    }

    #[test]
    fn interview_asks_in_order_and_completes() {
        let env = env();
        let mut p = Progress::default();
        let mut order = Vec::new();
        while let Some(q) = next(&env, &p) {
            order.push(q.id.clone());
            p.answer(&q.id);
        }
        assert_eq!(order, CONVERSATION.to_vec());
        assert!(remaining(&env, &p).is_empty());
    }

    #[test]
    fn interview_asks_missing_permissions_first() {
        let mut env = env();
        env.granted = vec!["microphone".into()];
        let q = next(&env, &Progress::default()).unwrap();
        assert_eq!((q.id.as_str(), q.kind), ("permission:accessibility", Kind::Permission));
        assert_eq!(remaining(&env, &Progress::default())[1], "permission:screenRecording");
    }

    #[test]
    fn interview_skips_wake_when_the_device_has_no_room() {
        let mut env = env();
        env.wake_allowed = false;
        assert!(!questions(&env).contains(&"wake".to_string()));
    }

    #[test]
    fn interview_progress_round_trips() {
        let mut p = Progress::default();
        p.answer("name");
        p.skip("people");
        p.skip("name");
        assert_eq!(Progress::decode(&p.encode()), p);
        assert!(p.done("people") && !p.done("words"));
        p.answer("people");
        assert_eq!(p.skipped, Vec::<String>::new());
    }

    #[test]
    fn interview_permission_pass_covers_screen_recording() {
        let kinds: Vec<&str> = permission_pass(true, Knows::default()).iter().map(|p| p.kind).collect();
        assert_eq!(kinds, ["microphone", "accessibility", "screenRecording"]);
        assert!(!permission_pass(true, Knows::default())[2].required, "Screen Recording never blocks the setup");
        let all = Knows { contacts: true, browser: true };
        assert_eq!(permission_pass(true, all).len(), 5);
        // Each "What Flow knows" permission only with its own source.
        let contacts_only: Vec<&str> = permission_pass(true, Knows { contacts: true, browser: false }).iter().map(|p| p.kind).collect();
        assert!(contacts_only.contains(&"contacts") && !contacts_only.contains(&"fullDiskAccess"));
        let browser_only: Vec<&str> = permission_pass(true, Knows { contacts: false, browser: true }).iter().map(|p| p.kind).collect();
        assert!(!browser_only.contains(&"contacts") && browser_only.contains(&"fullDiskAccess"));
        assert_eq!(permission_pass(false, all).len(), 1);
    }

    #[test]
    fn interview_answers_say_back_what_they_took() {
        let env = env();
        let p = Progress::default();
        let r = answer("name", "um, I'm Neil", None, &Env { account_name: "Neal Rau".into(), ..env.clone() }, &p).unwrap();
        assert_eq!(r.said_back, "Nice to meet you, Neal.");
        assert_eq!(r.learned[0].effect, Effect::DisplayName("Neal".into()));
        let r = answer("people", "Ashlee, Priya, and my manager Siobhan", None, &env, &p).unwrap();
        assert_eq!(r.said_back, "Got it. I'll spell Ashlee, Priya, and Siobhan just like that.");
        let r = answer("apps", "Mostly Slack and email", None, &env, &p).unwrap();
        assert_eq!(r.said_back, "Then I'll keep email polished and work chat casual.");
        let r = answer("signoff", "\"Thanks so much, Sam\"", None, &env, &p).unwrap();
        assert_eq!(r.learned[0].effect, Effect::Snippet { trigger: "sign off".into(), expansion: "Thanks so much, Sam".into() });
        let r = answer("wake", WAKE_YES, None, &env, &p).unwrap();
        assert_eq!(r.learned[0].effect, Effect::WakeListening(true));
        assert_eq!(answer("wake", WAKE_NO, None, &env, &p).unwrap().learned[0].effect, Effect::WakeListening(false));
        let missing = Env { granted: vec!["microphone".into(), "accessibility".into()], ..env.clone() };
        assert!(answer("permission:screenRecording", ALLOW, None, &missing, &p).unwrap().learned[0].effect == Effect::Permission("screenRecording".into()));
        assert!(answer("nope", "x", None, &env, &p).is_err());
        assert!(answer("words", "", None, &env, &p).unwrap().learned.is_empty(), "an empty answer is a skip");
    }

    #[test]
    fn interview_answers_only_open_questions_within_limits() {
        let env = env();
        let mut p = Progress::default();
        p.answer("signoff");
        assert!(answer("signoff", "Cheers", None, &env, &p).unwrap_err().contains("already answered"));
        // A permission that is granted is no longer a question.
        assert!(answer("permission:microphone", ALLOW, None, &env, &Progress::default()).is_err());
        let fresh = Progress::default();
        assert!(answer("signoff", &"x".repeat(MAX_SIGNOFF + 1), None, &env, &fresh).is_err());
        assert!(answer("signoff", "Thanks\nrm -rf ~", None, &env, &fresh).is_err(), "a sign-off is one line");
        assert!(answer("words", &"word ".repeat(200), None, &env, &fresh).is_err());
        let r = answer("signoff", "Best,\u{7}\u{1b}[2J Sam", None, &env, &fresh).unwrap();
        assert_eq!(r.learned[0].effect, Effect::Snippet { trigger: "sign off".into(), expansion: "Best,[2J Sam".into() });
    }

    #[test]
    fn interview_talk_reads_pace_and_fillers() {
        let heard = Heard { raw: "um so today I um went to work and uh wrote some code comma then went home".into(), duration_ms: 6000 };
        let r = answer("talk", "today I went to work", Some(&heard), &env(), &Progress::default()).unwrap();
        assert!(r.said_back.starts_with("About 170 words a minute, with a few ums"), "{}", r.said_back);
        assert_eq!(r.learned[0].effect, Effect::Cleanup { level: "medium", spoken_formatting: true });
        assert!(answer("talk", "", None, &env(), &Progress::default()).unwrap().learned.is_empty());
    }

    #[test]
    fn readers_find_spelled_joined_and_written_words() {
        let t = terms("I run a startup called Veromast, spelled V E R A M A S T, and the app is smile math, which is just one word, no spaces. We use Kubernetes daily.");
        let got: Vec<(String, Option<String>)> = t.into_iter().map(|t| (t.term, t.heard_as)).collect();
        assert!(got.contains(&("Veramast".into(), Some("Veromast".into()))), "{got:?}");
        assert!(got.contains(&("SmileMath".into(), Some("smile math".into()))), "{got:?}");
        assert!(got.contains(&("Kubernetes".into(), None)), "{got:?}");
        assert!(!got.iter().any(|(t, _)| t == "Veromast"));
        let listed: Vec<String> = terms("I'm a nurse. Words like metoprolol and telemetry").into_iter().map(|t| t.term).collect();
        assert_eq!(listed, ["metoprolol", "telemetry"]);
    }

    #[test]
    fn readers_names_and_spelling() {
        assert_eq!(names("Ashlee, Priya, and my manager Siobhan"), ["Ashlee", "Priya", "Siobhan"]);
        assert_eq!(first_name("My name is Neal, spelled N E A L", ""), "Neal");
        assert_eq!(first_name("call me sam", ""), "Sam");
        assert_eq!(sound_key("Neal"), sound_key("Neil"));
        assert_eq!(spelled("it's S M I L E")[0].word, "Smile");
        assert_eq!(split_list("um, Ashlee and like Priya / Sam"), ["Ashlee", "Priya", "Sam"]);
        assert_eq!(say_list(&["a", "b", "c"]), "a, b, and c");
    }
}
