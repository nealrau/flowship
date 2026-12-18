//! Obvious mode's writing: "write a warm greeting to Ashlee", "draft a polite
//! decline", "rewrite this to be friendlier", "translate hello to Spanish".
//! Reads the words only. A request is taken when every word of it fits: what
//! is written is on the list below, short, and needs nothing but the words
//! of the request. Anything with a page, a file, a fact to look up, a
//! condition or an action in it is left to the full agent.

use super::{COMMANDS, Lookup, SITES, Words};
use crate::known::{Known, KnownKind, squash};
use crate::smart::AppKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// New text from the words of the request.
    Write,
    /// The selected text, changed as asked.
    Rewrite,
    Translate,
    /// A title for the selected text.
    Title,
    /// The selected text in a few sentences.
    Summary,
}

impl Task {
    pub fn id(self) -> &'static str {
        match self {
            Task::Write => "write",
            Task::Rewrite => "rewrite",
            Task::Translate => "translate",
            Task::Title => "title",
            Task::Summary => "summary",
        }
    }

    fn parse(id: &str) -> Option<Task> {
        [Task::Write, Task::Rewrite, Task::Translate, Task::Title, Task::Summary].into_iter().find(|t| t.id() == id)
    }
}

/// One obvious piece of writing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writing {
    pub task: Task,
    /// What to write ("a warm greeting to Ashlee"), the words to translate, or the change to make.
    pub ask: String,
    pub language: Option<String>,
    /// It works on the selected text. Without a selection the request is not obvious.
    pub selection: bool,
    /// It is an email or a text to someone: obvious only while the caret is in a message field,
    /// because elsewhere the person may mean a new message in another app.
    pub message: bool,
    /// Several short items or a poem: no greeting or sign-off around it.
    pub items: bool,
    /// Whom it is to, in the person's words ("my team", "Ashlee").
    pub to: Option<String>,
    /// It is written to someone and the request does not say whom ("write a warm greeting to").
    pub open: bool,
    /// The answer to a question ("how do you say hello in Spanish"): shown, never typed.
    pub show: bool,
}

impl Writing {
    fn new(task: Task, ask: impl Into<String>) -> Writing {
        Writing { task, ask: ask.into(), language: None, selection: false, message: false, items: false, to: None, open: false, show: false }
    }

    pub fn title(&self) -> String {
        match self.task {
            Task::Write => format!("Write {}", self.ask),
            Task::Rewrite => "Change the selected text".into(),
            Task::Translate if self.selection => format!("Translate the selected text into {}", self.language.as_deref().unwrap_or("another language")),
            Task::Translate => format!("Translate \u{201c}{}\u{201d} into {}", self.ask, self.language.as_deref().unwrap_or("another language")),
            Task::Title => "Write a title for the selected text".into(),
            Task::Summary => "Summarize the selected text".into(),
        }
    }

    pub fn line(&self) -> String {
        match self.task {
            Task::Write => format!("Wrote {}", self.ask),
            Task::Rewrite => "Changed the selected text".into(),
            Task::Translate => "Translated it".into(),
            Task::Title => "Wrote a title".into(),
            Task::Summary => "Wrote a summary".into(),
        }
    }

    /// The step's arguments; `from_args` reads them back.
    pub fn args(&self) -> Vec<(String, String)> {
        let mut args = vec![("task".to_string(), self.task.id().to_string()), ("request".to_string(), self.ask.clone())];
        if let Some(language) = &self.language {
            args.push(("language".into(), language.clone()));
        }
        if let Some(to) = &self.to {
            args.push(("to".into(), to.clone()));
        }
        for (name, on) in [("selection", self.selection), ("message", self.message), ("items", self.items), ("open", self.open), ("show", self.show)] {
            if on {
                args.push((name.into(), "yes".into()));
            }
        }
        args
    }

    pub fn from_args(args: &[(String, String)]) -> Option<Writing> {
        let get = |name: &str| args.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim()).filter(|v| !v.is_empty());
        let on = |name: &str| get(name) == Some("yes");
        Some(Writing {
            task: Task::parse(get("task")?)?,
            ask: get("request")?.to_string(),
            language: get("language").map(str::to_string),
            selection: on("selection"),
            message: on("message"),
            items: on("items"),
            to: get("to").map(str::to_string),
            open: on("open"),
            show: on("show"),
        })
    }
}

/* ------------------------------------------------------------------ words */

/// How writing is asked for.
const VERBS: &[&str] = &["write", "write up", "write out", "draft", "draft up", "compose", "make", "create", "type", "type up", "type out", "give me", "come up with"];
/// "Write" as the recognizer mishears it, before an article only.
const MISHEARD_WRITE: &[&str] = &["right", "rite", "ride"];
/// Phrases the recognizer mishears, as they were meant.
const MISHEARD: &[(&str, &str)] = &[
    ("worm greeting", "warm greeting"),
    ("warm reading", "warm greeting"),
    ("thank you know", "thank you note"),
    ("thank you knows", "thank you notes"),
    ("out of offers", "out of office"),
    ("polite the client", "polite decline"),
];
const ONE: &[&str] = &["a", "an", "one", "some", "my", "a little"];
const SEVERAL: &[&str] = &["two", "three", "four", "five", "2", "3", "4", "5", "a few", "a couple of", "a couple", "some"];
/// How a text should sound, or how short it is.
const TONES: &[&str] = &[
    "warm",
    "friendly",
    "short",
    "quick",
    "polite",
    "formal",
    "informal",
    "casual",
    "nice",
    "kind",
    "heartfelt",
    "funny",
    "professional",
    "brief",
    "sweet",
    "cheerful",
    "sincere",
    "thoughtful",
    "little",
    "simple",
    "cute",
    "happy",
    "lovely",
    "gentle",
    "respectful",
    "concise",
    "catchy",
    "good",
    "great",
    "basic",
    "upbeat",
    "cheery",
    "playful",
    "silly",
    "fun",
    "light",
    "clever",
    "creative",
    "genuine",
    "personal",
    "gracious",
    "graceful",
    "grateful",
    "neutral",
    "encouraging",
    "supportive",
    "apologetic",
    "enthusiastic",
    "excited",
    "positive",
    "tactful",
    "firm",
    "diplomatic",
    "humorous",
    "witty",
    "tiny",
    "generic",
    "standard",
    "courteous",
    "welcoming",
    "tender",
    "one-line",
    "one-sentence",
    "two-sentence",
];
/// Two-word lengths: "a one line apology", "a two sentence thank you note".
const LENGTHS: &[&str] = &["one line", "two line", "three line", "four line", "one sentence", "two sentence", "three sentence", "very short", "really short", "super short"];
const JOINS: &[&str] = &["and", "but", "very", "really", "super", "pretty", "quite", "more"];
/// What a note can be for.
const OCCASIONS: &[&str] = &[
    "birthday",
    "happy birthday",
    "belated birthday",
    "thank you",
    "thank-you",
    "thanks",
    "get well",
    "get well soon",
    "congratulations",
    "congratulation",
    "congrats",
    "congratulatory",
    "welcome",
    "welcome back",
    "farewell",
    "goodbye",
    "good morning",
    "good night",
    "goodnight",
    "good luck",
    "holiday",
    "christmas",
    "merry christmas",
    "new year",
    "new year's",
    "happy new year",
    "valentine's day",
    "mother's day",
    "father's day",
    "anniversary",
    "graduation",
    "sympathy",
    "condolence",
    "condolences",
    "apology",
    "sorry",
    "follow up",
    "follow-up",
    "followup",
    "check in",
    "check-in",
    "out of office",
    "out-of-office",
    "away",
    "vacation",
    "rsvp",
    "thinking of you",
    "appreciation",
    "encouragement",
    "invitation",
    "reminder",
    "decline",
    "rejection",
    "retirement",
    "wedding",
];
/// What it is written as.
const FORMS: &[&str] = &["note", "message", "greeting", "card", "card message", "wish", "wishes", "line", "reply", "response", "notes", "messages", "greetings", "lines"];
/// The same when it is meant for a message field.
const MESSAGE_FORMS: &[&str] = &["email", "e-mail", "text", "text message", "sms", "dm"];
/// Written to someone, and complete without a form.
const TO_SOMEONE: &[&str] = &[
    "greeting",
    "greetings",
    "hello",
    "thank you",
    "thank-you",
    "thanks",
    "apology",
    "decline",
    "rejection",
    "congratulations",
    "congrats",
    "invitation",
    "invite",
    "goodbye",
    "farewell",
    "welcome",
    "compliment",
    "compliments",
    "condolences",
    "birthday wish",
    "birthday wishes",
    "rsvp",
    "well wishes",
    "words of encouragement",
    "get well wish",
];
/// Complete without a form, and written to nobody.
const ITEMS: &[&str] = &[
    "haiku",
    "haikus",
    "limerick",
    "limericks",
    "poem",
    "rhyme",
    "caption",
    "captions",
    "subject line",
    "subject lines",
    "title",
    "titles",
    "headline",
    "headlines",
    "tagline",
    "taglines",
    "slogan",
    "slogans",
    "pun",
    "puns",
    "joke",
    "jokes",
    "email subject line",
    "email subject lines",
];
const AWAY: &[&str] = &["out of office", "out-of-office"];
/// Where the words said after this are what the text has to say.
const SAYING: &[&str] = &[
    "saying",
    "that says",
    "to say",
    "telling",
    "that tells",
    "thanking",
    "asking",
    "wishing",
    "letting",
    "declining",
    "explaining",
    "apologizing",
    "congratulating",
    "inviting",
    "reminding",
    "welcoming",
];
/// Words for things the model does not have: the screen, files, the web, what is new. One of them and
/// the request is not obvious.
const OUTSIDE: &[&str] = &[
    "this",
    "that",
    "these",
    "those",
    "it",
    "page",
    "pages",
    "file",
    "files",
    "document",
    "doc",
    "docs",
    "article",
    "attached",
    "attachment",
    "screen",
    "tab",
    "tabs",
    "window",
    "spreadsheet",
    "slide",
    "slides",
    "folder",
    "website",
    "site",
    "link",
    "clipboard",
    "latest",
    "current",
    "news",
    "score",
    "weather",
    "price",
    "prices",
    "stock",
    "stocks",
    "above",
    "below",
    "calendar",
    "inbox",
    "notes",
    "thread",
    "conversation",
    "transcript",
    "homework",
    "assignment",
    "worksheet",
    "quiz",
    "facts",
    "statistics",
    "sources",
    "citations",
    "everyone's",
    "each",
];
/// Something that was written or made elsewhere: naming it needs to know what it is about.
const HOLDERS: &[&str] =
    &["essay", "report", "paper", "story", "post", "photo", "picture", "pic", "video", "presentation", "project", "blog", "song", "book", "podcast", "email", "newsletter", "poem", "speech"];
/// A condition, a second thing to do, or a change of mind.
const TURNS: &[&str] = &["if", "when", "whenever", "unless", "then", "but", "once", "while", "after", "before", "instead", "actually", "except", "or", "every", "don't", "not", "never"];
/// Doing something with the text, which is never obvious ("... and send it").
const ACTS: &[&str] =
    &["send", "post", "publish", "submit", "share", "email", "text", "message", "save", "print", "upload", "attach", "schedule", "forward", "tweet", "deliver", "delete", "open", "call"];
/// Places a text would be put, which are not people.
const PLACES: &[&str] =
    &["twitter", "x", "slack", "discord", "tiktok", "snapchat", "threads", "channel", "group chat", "chat", "wall", "timeline", "story", "website", "blog", "list", "myself and send"];

const LANGUAGES: &[&str] = &[
    "Arabic",
    "Bengali",
    "Bulgarian",
    "Catalan",
    "Chinese",
    "Croatian",
    "Czech",
    "Danish",
    "Dutch",
    "English",
    "Estonian",
    "Finnish",
    "French",
    "German",
    "Greek",
    "Hebrew",
    "Hindi",
    "Hungarian",
    "Indonesian",
    "Irish",
    "Italian",
    "Japanese",
    "Korean",
    "Latin",
    "Latvian",
    "Lithuanian",
    "Malay",
    "Mandarin",
    "Norwegian",
    "Persian",
    "Polish",
    "Portuguese",
    "Romanian",
    "Russian",
    "Serbian",
    "Slovak",
    "Slovenian",
    "Spanish",
    "Swahili",
    "Swedish",
    "Tagalog",
    "Tamil",
    "Thai",
    "Turkish",
    "Ukrainian",
    "Urdu",
    "Vietnamese",
    "Welsh",
];

/// The longest content a request may carry, in words.
const MAX_CONTENT: usize = 40;
/// The longest topic, reason or name.
const MAX_PHRASE: usize = 10;

fn language(word: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.eq_ignore_ascii_case(word)).copied()
}

/// The words with what the recognizer commonly mishears put right. Only
/// where the misheard words make no sense in a request to write.
fn put_right(text: &str) -> String {
    let mut out = text.to_string();
    let find = |s: &str, what: &str| {
        let at = s.to_ascii_lowercase().find(what)?;
        let end = at + what.len();
        (s[..at].ends_with(' ') && (end == s.len() || s[end..].starts_with(' '))).then_some((at, end))
    };
    for (heard, meant) in MISHEARD {
        if let Some((at, end)) = find(&out, heard) {
            out.replace_range(at..end, meant);
        }
    }
    let lower = out.to_ascii_lowercase();
    for heard in MISHEARD_WRITE {
        if let Some(rest) = lower.strip_prefix(heard)
            && [" a ", " an ", " me a ", " two ", " three "].iter().any(|next| rest.starts_with(next))
        {
            out.replace_range(..heard.len(), "write");
            break;
        }
    }
    out
}

/* -------------------------------------------------------------- recognize */

/// The writing a request asks for, when all of it is obvious. `said` is the
/// request without its polite words.
pub(super) fn read(said: &str, look: &Lookup) -> Option<Writing> {
    let said = put_right(said);
    let w = Words::of(&said);
    if w.len() < 2 || w.stops[..w.len() - 1].iter().any(|stop| *stop) {
        return None;
    }
    translate(&w).or_else(|| selected(&w)).or_else(|| new_text(&w, look))
}

/// The selected text, as it is pointed at.
const POINTS: &[&str] = &[
    "this",
    "it",
    "that",
    "the selection",
    "my selection",
    "the selected text",
    "what i selected",
    "what i highlighted",
    "the highlighted text",
    "this text",
    "this sentence",
    "this paragraph",
    "this message",
    "this email",
    "this note",
    "this line",
    "this part",
    "this section",
    "that sentence",
    "that paragraph",
];
/// How selected text can be changed.
const STYLES: &[&str] = &[
    "friendlier",
    "friendly",
    "warmer",
    "warm",
    "nicer",
    "nice",
    "shorter",
    "short",
    "longer",
    "formal",
    "informal",
    "casual",
    "professional",
    "polite",
    "politer",
    "clearer",
    "clear",
    "simpler",
    "simple",
    "concise",
    "confident",
    "direct",
    "kinder",
    "kind",
    "softer",
    "stronger",
    "funnier",
    "funny",
    "tighter",
    "brief",
    "briefer",
    "persuasive",
    "enthusiastic",
    "excited",
    "natural",
    "readable",
    "respectful",
    "upbeat",
    "positive",
    "list",
    "bullets",
    "bullet",
    "points",
    "bulleted",
    "numbered",
];
/// Words that may stand around them.
const STYLE_FILLER: &[&str] =
    &["more", "less", "much", "a", "an", "bit", "little", "way", "tone", "and", "sound", "be", "to", "so", "it's", "is", "it", "sounds", "in", "into", "as", "slightly", "very"];

fn is_styled(words: &[String]) -> bool {
    words.len() <= 10 && words.iter().any(|w| STYLES.contains(&w.as_str())) && words.iter().all(|w| STYLES.contains(&w.as_str()) || STYLE_FILLER.contains(&w.as_str()))
}

/// Changes to the selected text: "rewrite this to be friendlier", "make it
/// shorter", "fix the grammar in this", "give me a title for this".
fn selected(w: &Words) -> Option<Writing> {
    let end = w.len();
    let on_selection = |task: Task| Writing { selection: true, ..Writing::new(task, w.said(0, end)) };
    let points_to_end = |at: usize| at < end && w.any_at(at, POINTS) == Some(end - at);
    if let Some(n) = w.any_at(0, &["summarize", "summarise", "sum up", "give me a summary of", "write a summary of"]) {
        return points_to_end(n).then(|| on_selection(Task::Summary));
    }
    if let Some(n) = w.any_at(0, &["give me a title for", "write a title for", "come up with a title for", "title", "give me a good title for", "write me a title for", "make a title for"]) {
        return points_to_end(n).then(|| on_selection(Task::Title));
    }
    if let Some(n) = w.any_at(0, &["proofread", "shorten", "simplify", "rewrite", "rephrase", "reword"])
        && points_to_end(n)
    {
        return Some(on_selection(Task::Rewrite));
    }
    if let Some(n) = w.any_at(0, &["fix", "correct", "check"]) {
        let at = n + w.any_at(n, &["the", "any", "my"]).unwrap_or(0);
        let what = w.any_at(at, &["grammar", "spelling", "punctuation", "typos", "spelling and grammar", "grammar and spelling", "grammar and punctuation", "spelling mistakes", "mistakes"])?;
        let of = w.any_at(at + what, &["in", "of", "on"])?;
        return points_to_end(at + what + of).then(|| on_selection(Task::Rewrite));
    }
    let n = w.any_at(0, &["rewrite", "rephrase", "reword", "make", "turn"])?;
    let point = w.any_at(n, POINTS)?;
    is_styled(&w.low[n + point..]).then(|| on_selection(Task::Rewrite))
}

/// "Translate hello to Spanish", "translate this into French", "how do you say thank you in Italian".
fn translate(w: &Words) -> Option<Writing> {
    let end = w.len();
    let (from, joins, show): (usize, &[&str], bool) = if let Some(n) = w.any_at(0, &["how do you say", "how do i say", "how would you say", "how to say"]) {
        (n, &["in"], true)
    } else {
        (w.any_at(0, &["translate"])?, &["to", "into", "in"], false)
    };
    let to = language(&w.low[end - 1])?;
    if end < from + 3 || !joins.contains(&w.low[end - 2].as_str()) {
        return None;
    }
    let last = end - 2;
    let pointed = w.any_at(from, POINTS) == Some(last - from);
    if pointed {
        // "How do you say this in Spanish" points at something Flow would have to find.
        return (!show).then(|| Writing { language: Some(to.into()), selection: true, ..Writing::new(Task::Translate, w.said(0, end)) });
    }
    let words = &w.low[from..last];
    let elsewhere = words.iter().any(|word| {
        HOLDERS.contains(&word.as_str())
            || (OUTSIDE.contains(&word.as_str()) && !matches!(word.as_str(), "this" | "that" | "it" | "these" | "those" | "weather" | "news" | "each" | "price" | "current"))
    });
    if last - from > 20 || elsewhere {
        return None;
    }
    Some(Writing { language: Some(to.into()), show, ..Writing::new(Task::Translate, w.said(from, last)) })
}

/// What kind of text is asked for.
struct Artifact {
    words: usize,
    message: bool,
    items: bool,
    /// "A message", "a note": with nothing to say it needs to be told more.
    bare: bool,
    away: bool,
    /// Named as a piece of writing ("thank you note"), so it needs no article to be one.
    form: bool,
}

fn artifact(w: &Words, at: usize) -> Option<Artifact> {
    let mut best: Option<Artifact> = None;
    let mut take = |found: Artifact| {
        if best.as_ref().is_none_or(|b| found.words > b.words) {
            best = Some(found);
        }
    };
    if let Some(words) = w.any_at(at, TO_SOMEONE) {
        take(Artifact { words, message: false, items: false, bare: false, away: false, form: false });
    }
    if let Some(words) = w.any_at(at, ITEMS) {
        take(Artifact { words, message: false, items: true, bare: false, away: false, form: false });
    }
    let occasion = w.any_at(at, OCCASIONS).unwrap_or(0);
    let away = w.any_at(at, AWAY).is_some();
    if away {
        take(Artifact { words: occasion, message: false, items: false, bare: false, away, form: false });
    }
    for (forms, message) in [(FORMS, false), (MESSAGE_FORMS, true)] {
        if let Some(form) = w.any_at(at + occasion, forms) {
            // "A reply" alone answers something the model has not read.
            let reply = matches!(w.low[at + occasion].as_str(), "reply" | "response");
            if occasion == 0 && reply {
                continue;
            }
            take(Artifact { words: occasion + form, message, items: false, bare: occasion == 0 && !w.low[at].starts_with("greeting"), away, form: occasion > 0 });
        }
    }
    best
}

/// A topic, a reason or a name: short, and about nothing the model would have to look at.
fn plain(w: &Words, from: usize, to: usize) -> bool {
    let words = &w.low[from..to];
    (1..=MAX_PHRASE).contains(&words.len())
        && !words.iter().any(|word| OUTSIDE.contains(&word.as_str()) || TURNS.contains(&word.as_str()))
        && !words.windows(2).any(|pair| pair[0] == "and" && COMMANDS.contains(&pair[1].as_str()))
}

/// Who a text is to is a person or people, not an app, a site or a place to post.
fn is_reader(w: &Words, from: usize, to: usize, look: &Lookup) -> bool {
    let said = w.low[from..to].join(" ");
    let bare = ["the ", "my ", "our ", "a "].iter().find_map(|lead| said.strip_prefix(lead)).unwrap_or(&said);
    let key = squash(bare);
    plain(w, from, to)
        && to - from <= 6
        && !PLACES.iter().any(|p| bare == *p || bare.ends_with(&format!(" {p}")))
        && !look.apps.iter().any(|a| squash(a) == key)
        && !SITES.iter().any(|(site, _, _)| *site == key)
        && !look.known.iter().any(|k| matches!(k.kind, KnownKind::App | KnownKind::Site) && squash(&k.name) == key)
}

/// After "for": someone ("Mom", "my teacher"), not a reason ("the gift", "being late", "my mistake").
fn is_someone(w: &Words, from: usize, to: usize) -> bool {
    const REASONS: &[&str] =
        &["mistake", "behavior", "behaviour", "absence", "lateness", "part", "party", "birthday", "graduation", "wedding", "gift", "help", "error", "tone", "delay", "class", "order"];
    w.raw[from].starts_with(char::is_uppercase) || (matches!(w.low[from].as_str(), "my" | "our") && to - from >= 2 && !REASONS.contains(&w.low[to - 1].as_str()))
}

/// "In two sentences", "in one line", "in a friendly tone".
fn manner(rest: &[String]) -> bool {
    let counted = |n: &String| ONE.contains(&n.as_str()) || SEVERAL.contains(&n.as_str());
    match rest {
        [n, unit] => counted(n) && matches!(unit.as_str(), "sentence" | "sentences" | "line" | "lines"),
        [a, tone, way] => a == "a" && TONES.contains(&tone.as_str()) && matches!(way.as_str(), "tone" | "way"),
        _ => false,
    }
}

/// Words that open the next part of a request to write.
const CLAUSES: &[&str] = &[
    "to",
    "for",
    "about",
    "saying",
    "that",
    "telling",
    "thanking",
    "asking",
    "wishing",
    "letting",
    "declining",
    "explaining",
    "apologizing",
    "congratulating",
    "inviting",
    "reminding",
    "welcoming",
    "in",
    "from",
    "until",
    "till",
];
/// What a request that trailed off ends with ("write a warm greeting to").
const DANGLING: &[&str] = &[
    "to",
    "to my",
    "to the",
    "to a",
    "to our",
    "for",
    "for my",
    "for the",
    "for a",
    "about",
    "about the",
    "about my",
    "saying",
    "that says",
    "that",
    "from",
    "in",
    "and",
    "to um",
    "to uh",
    "um",
    "uh",
    "with",
];

fn new_text(w: &Words, look: &Lookup) -> Option<Writing> {
    let verb = w.any_at(0, VERBS)?;
    let mut at = verb;
    if w.low[verb - 1] != "me" {
        at += w.any_at(at, &["me", "us", "up"]).unwrap_or(0);
    }
    let from = at;
    let several = w.any_at(at, SEVERAL);
    let article = several.or_else(|| w.any_at(at, ONE));
    at += article.unwrap_or(0);
    let mut toned = false;
    while at < w.len() {
        // The longest reading of what is written wins over a tone: "thank you", "good morning message".
        if artifact(w, at).is_some() {
            break;
        }
        let n = w.any_at(at, LENGTHS).or_else(|| w.any_at(at, TONES)).or_else(|| w.any_at(at, JOINS))?;
        toned = true;
        at += n;
    }
    let what = artifact(w, at)?;
    let named = w.low[at..at + what.words].join(" ");
    at += what.words;
    // "Type hello" and "write thank you" are the words to type, not something to think up.
    if article.is_none() && (w.low[0] == "type" || !(toned || what.form)) {
        return None;
    }
    // Making a card or an invitation means drawing one, or an event in a calendar.
    if matches!(w.low[0].as_str(), "make" | "create") && ["card", "invite", "invitation"].iter().any(|thing| named.ends_with(thing)) {
        return None;
    }

    let mut end = w.len();
    // "Write a warm greeting to": what it trailed off on is not part of it.
    while let Some(cut) = w.ends_with(end, DANGLING).filter(|cut| *cut >= at) {
        end = cut;
    }
    let mut reader: Option<String> = None;
    let (mut content, mut topic, mut holder) = (false, false, false);
    let mut to_language = None;
    while at < end {
        // What it has to say: the person's own words, to the end.
        if let Some(n) = w.any_at(at, SAYING) {
            let said = &w.low[at + n..end];
            let acts = said.windows(2).any(|pair| matches!(pair[0].as_str(), "and" | "then") && ACTS.contains(&pair[1].as_str()));
            const THINGS: &[&str] = &["page", "document", "article", "file", "email", "screen", "website", "attachment"];
            let points = said.windows(2).any(|pair| matches!(pair[0].as_str(), "this" | "that" | "the") && THINGS.contains(&pair[1].as_str()));
            if said.is_empty() || said.len() > MAX_CONTENT || acts || points {
                return None;
            }
            content = true;
            break;
        }
        if let Some(n) = w.any_at(at, &["and make it", "and keep it", "make it", "keep it", "that's", "that is", "which is"]) {
            let styled = |word: &String| TONES.contains(&word.as_str()) || STYLES.contains(&word.as_str()) || JOINS.contains(&word.as_str());
            return (at + n < end && w.low[at + n..end].iter().all(styled)).then(|| finish(w, from, end, &what, several.is_some(), reader, to_language)).flatten();
        }
        let clause = w.low[at].as_str();
        let start = at + 1;
        let next = (start + 1..end).find(|i| CLAUSES.contains(&w.low[*i].as_str()) || w.any_at(*i, &["and make it", "and keep it"]).is_some()).unwrap_or(end);
        if start >= end {
            return None;
        }
        match clause {
            "to" if !what.items && is_reader(w, start, next, look) => reader = Some(w.said(start, next)),
            "for" if is_reader(w, start, next, look) && is_someone(w, start, next) => reader = Some(w.said(start, next)),
            // "For Mom", "for being late", "for my essay about bees".
            "for" if what.items => {
                holder |= w.low[start..next].iter().any(|word| HOLDERS.contains(&word.as_str()));
                topic |= !holder;
                if !plain(w, start, next) {
                    return None;
                }
            }
            "for" if plain(w, start, next) => topic = true,
            "about" if !what.bare && plain(w, start, next) => topic = true,
            "in" => {
                let rest = &w.low[start..next];
                if rest.len() == 1 && language(&rest[0]).is_some() {
                    to_language = language(&rest[0]);
                } else if !manner(rest) {
                    return None;
                }
            }
            "from" if w.low[start..next] == ["me"] || (what.away && plain(w, start, next)) => {}
            "until" | "till" if what.away && plain(w, start, next) => {}
            _ => return None,
        }
        at = next;
    }
    // "A message to Sam" says nothing yet; "a nice message to Grandma" does.
    let enough = !what.bare || content || (toned && reader.is_some() && !topic);
    // A title for "my essay" needs the essay, unless the request says what it is about.
    let about = w.low[..end].iter().any(|word| word == "about");
    if !enough || (holder && !about) || (what.items && !topic && needs_topic(w, from, end)) {
        return None;
    }
    finish(w, from, end, &what, several.is_some(), reader, to_language)
}

/// Titles and captions are about something; a joke or a haiku need not be.
fn needs_topic(w: &Words, from: usize, to: usize) -> bool {
    w.low[from..to].iter().any(|word| ["title", "headline", "caption", "tagline", "slogan", "line"].iter().any(|t| word.trim_end_matches('s') == *t))
}

fn finish(w: &Words, from: usize, end: usize, what: &Artifact, several: bool, reader: Option<String>, language: Option<&'static str>) -> Option<Writing> {
    let mut ask = w.said(from, end);
    // "An out of office" is the reply an email account sends.
    if what.away && !what.form {
        ask = format!("{ask} reply");
    }
    // "About 500 words": long, which is the agent's work.
    let long = w.low[from..end].windows(2).any(|pair| pair[1].starts_with("word") && pair[0].replace(',', "").parse::<u32>().is_ok_and(|n| n > 150));
    if long {
        return None;
    }
    Some(Writing {
        language: language.map(str::to_string),
        message: what.message,
        items: what.items || several,
        open: reader.is_none() && !what.items && !what.away,
        to: reader,
        ..Writing::new(Task::Write, ask)
    })
}

/// The changed text without the emojis the model added to it.
pub fn without_new_emoji(changed: &str, original: &str) -> String {
    let emoji = |c: char| matches!(c as u32, 0x2600..=0x27BF | 0x1F000..=0x1FAFF | 0xFE0F | 0x200D);
    if original.chars().any(emoji) || !changed.chars().any(emoji) {
        return changed.to_string();
    }
    let kept: String = changed.chars().filter(|c| !emoji(*c)).collect();
    kept.lines().map(|l| l.trim_end().replace("  ", " ")).collect::<Vec<_>>().join("\n").trim().to_string()
}

/* ------------------------------------------------------------ the reader */

/// Who a text is to, when the field it goes into says so for certain: the
/// one name in an email's To line, or the person a chat is with. `people`
/// are the names this computer knows. None when there is any doubt: the text
/// then greets without a name. Read on this computer and given only to the
/// on-device model.
pub fn reader(kind: AppKind, title: &str, nearby: &str, people: &[Known], own: &[String]) -> Option<String> {
    let first = |name: &str| -> Option<String> {
        let words: Vec<&str> = name.split_whitespace().collect();
        let is_name = |word: &&str| word.chars().next().is_some_and(char::is_uppercase) && word.chars().all(|c| c.is_alphabetic() || matches!(c, '\'' | '\u{2019}' | '-' | '.'));
        let one = (1..=3).contains(&words.len()) && words.iter().all(is_name) && words[0].chars().count() >= 2;
        (one && !own.iter().any(|o| o.eq_ignore_ascii_case(words[0]))).then(|| words[0].to_string())
    };
    match kind {
        AppKind::Email => {
            let lines: Vec<&str> = nearby.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            let mut found: Vec<String> = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                let named = match line.strip_prefix("To:").map(str::trim) {
                    Some("") => lines.get(i + 1).copied(),
                    Some(rest) => Some(rest),
                    None if *line == "To" => lines.get(i + 1).copied(),
                    None => None,
                };
                if let Some(named) = named {
                    // "Ashlee Kim <ashlee@example.com>" is one person; "Ashlee, Bob" is two.
                    let name = named.split('<').next().unwrap_or_default().trim().trim_matches('"').trim();
                    found.push(first(name)?);
                }
            }
            found.dedup();
            (found.len() == 1).then(|| found.remove(0))
        }
        AppKind::PersonalChat | AppKind::WorkChat => {
            let title = title.trim();
            let direct = title.split(" (DM)").next().filter(|name| name.len() < title.len());
            let name = direct.unwrap_or_else(|| title.split([',', '|', '\u{2013}']).next().unwrap_or(title).split(" - ").next().unwrap_or(title).trim());
            let known = people.iter().any(|p| p.kind == KnownKind::Person && p.name.eq_ignore_ascii_case(name));
            // "Ashlee, Bob" is a group.
            (direct.is_some() || (known && !title.contains(','))).then(|| first(name)).flatten()
        }
        _ => None,
    }
}
