//! Obvious mode: requests whose meaning is plain and whose action is harmless
//! and easy to undo run from a fixed recipe, with no model planning them.
//! "Play some Christmas music" is one: search Apple Music, play the best
//! match. So is "write a warm greeting to Ashlee", which the on-device model
//! writes (`write`), "what is 15 percent of 80", which is worked out here
//! (`compute`), and "turn on dark mode" (`system`). This module only reads
//! the words. It says which recipe a request
//! is (`recognize`) and cuts a longer request into its parts in the order
//! they were said (`split`), so "play some Christmas music, and then write
//! my essay" plays the music at once and hands the essay to the full agent.
//!
//! Careful on purpose. A request is obvious only when all of it fits one of
//! the patterns below. Anything that sends, buys, deletes or posts has no
//! pattern here, no setting but dark mode has, and neither has a request with a
//! condition, a time, a negation, another device or another player in it.
//! When unsure, it is not obvious, and the full agent takes it as before.
//! English only, like the wake word's own command list.
//!
//! The recipes become ordinary plan steps (`Quick::step`), so the permission
//! modes, Watch and Ghost, the approval queue and the rules for a heard
//! request apply to them exactly as to any other step.

use crate::agent::StepDraft;
use crate::known::{Known, KnownKind, squash};
use crate::wake::{BROWSERS, COMMANDS};

pub mod compute;
pub mod system;
pub mod write;

use system::Action;
use write::Writing;

/// The catalog tools only Obvious mode plans with. No model is offered them.
pub const TOOLS: &[&str] = &["music.play", "music.control", "volume.set", "text.write", "answer.compute", "system.quick", "note.add", "reminder.add"];

/// What kind of music a request names, as far as the words say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicKind {
    /// "play Abbey Road": an artist, a song or a genre; the search decides.
    Any,
    /// "play some Christmas music", "play some jazz".
    Genre,
    /// "play songs by Taylor Swift".
    Artist,
    /// "play Hello by Adele", "play the song Yesterday".
    Song,
    /// "play my Summer playlist": a playlist in the person's library.
    Playlist,
}

impl MusicKind {
    pub fn id(self) -> &'static str {
        match self {
            MusicKind::Any => "any",
            MusicKind::Genre => "genre",
            MusicKind::Artist => "artist",
            MusicKind::Song => "song",
            MusicKind::Playlist => "playlist",
        }
    }

    pub fn parse(id: &str) -> MusicKind {
        match id {
            "genre" => MusicKind::Genre,
            "artist" => MusicKind::Artist,
            "song" => MusicKind::Song,
            "playlist" => MusicKind::Playlist,
            _ => MusicKind::Any,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Next,
    Previous,
}

impl Control {
    pub fn id(self) -> &'static str {
        match self {
            Control::Pause => "pause",
            Control::Resume => "resume",
            Control::Next => "next",
            Control::Previous => "previous",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Volume {
    /// 0 to 100.
    Set(u8),
    Up,
    Down,
    Mute,
    Unmute,
}

/// One obvious request and the recipe that does it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quick {
    /// Search Apple Music and play the best match. `query` is what to search
    /// for ("Christmas", "Hello"), `artist` the artist a song was asked by,
    /// and `label` the words for the line on screen ("Christmas music").
    Play {
        query: String,
        kind: MusicKind,
        artist: Option<String>,
        label: String,
    },
    Control(Control),
    Volume(Volume),
    /// An installed app, by the name the computer has for it.
    OpenApp {
        name: String,
    },
    /// A web address, in `browser` when the request named one.
    OpenSite {
        name: String,
        url: String,
        browser: Option<String>,
    },
    /// Short text from the on-device model, typed where the caret is.
    Write(Writing),
    /// A question with one certain answer, in the person's words; `compute::read` reads it.
    Answer(String),
    System(Action),
    /// A page of System Settings, by the name `open.settings` takes.
    Settings(String),
    /// A new note in Notes.
    Note(String),
    /// A reminder in Reminders. `when` as it was said; `system::due` reads it.
    Reminder {
        what: String,
        when: Option<String>,
    },
}

impl Quick {
    /// Whether nothing said after it can depend on it. Music and the volume
    /// stand alone. An app or a page that was opened may be where what
    /// follows is meant to happen, so a request that opens something and
    /// then asks for more is not cut apart (`split`).
    pub fn standalone(&self) -> bool {
        !matches!(self, Quick::OpenApp { .. } | Quick::OpenSite { .. } | Quick::Settings(_) | Quick::System(Action::Lock))
    }

    /// The step's title: "Play Christmas music in Apple Music".
    pub fn title(&self) -> String {
        match self {
            Quick::Play { label, .. } => format!("Play {label} in Apple Music"),
            Quick::Control(Control::Pause) => "Pause the music".into(),
            Quick::Control(Control::Resume) => "Resume the music".into(),
            Quick::Control(Control::Next) => "Skip to the next song".into(),
            Quick::Control(Control::Previous) => "Go back to the previous song".into(),
            Quick::Volume(Volume::Set(n)) => format!("Set the volume to {n} percent"),
            Quick::Volume(Volume::Up) => "Turn the volume up".into(),
            Quick::Volume(Volume::Down) => "Turn the volume down".into(),
            Quick::Volume(Volume::Mute) => "Mute the sound".into(),
            Quick::Volume(Volume::Unmute) => "Turn the sound back on".into(),
            Quick::OpenApp { name } => format!("Open {name}"),
            Quick::OpenSite { name, browser: Some(browser), .. } => format!("Open {name} in {browser}"),
            Quick::OpenSite { name, .. } => format!("Open {name}"),
            Quick::Write(writing) => writing.title(),
            Quick::Answer(asked) => format!("Answer \u{201c}{asked}\u{201d}"),
            Quick::System(Action::DarkMode(true)) => "Turn on dark mode".into(),
            Quick::System(Action::DarkMode(false)) => "Turn off dark mode".into(),
            Quick::System(Action::Screenshot) => "Take a screenshot".into(),
            Quick::System(Action::Lock) => "Lock the screen".into(),
            Quick::Settings(page) => format!("Open the {page} settings"),
            Quick::Note(_) => "Make a note in Notes".into(),
            Quick::Reminder { what, .. } => format!("Remind you to {what}"),
        }
    }

    /// The short line the bubble shows once it is done: "Playing Christmas
    /// music in Apple Music".
    pub fn line(&self) -> String {
        match self {
            Quick::Play { label, .. } => format!("Playing {label} in Apple Music"),
            Quick::Control(Control::Pause) => "Paused the music".into(),
            Quick::Control(Control::Resume) => "Playing again".into(),
            Quick::Control(Control::Next) => "Skipped to the next song".into(),
            Quick::Control(Control::Previous) => "Went back to the previous song".into(),
            Quick::Volume(Volume::Set(n)) => format!("Volume set to {n} percent"),
            Quick::Volume(Volume::Up) => "Turned the volume up".into(),
            Quick::Volume(Volume::Down) => "Turned the volume down".into(),
            Quick::Volume(Volume::Mute) => "Muted the sound".into(),
            Quick::Volume(Volume::Unmute) => "The sound is back on".into(),
            Quick::OpenApp { name } => format!("Opened {name}"),
            Quick::OpenSite { name, browser: Some(browser), .. } => format!("Opened {name} in {browser}"),
            Quick::OpenSite { name, .. } => format!("Opened {name}"),
            Quick::Write(writing) => writing.line(),
            Quick::Answer(_) => "Answered".into(),
            Quick::System(Action::DarkMode(true)) => "Dark mode is on".into(),
            Quick::System(Action::DarkMode(false)) => "Dark mode is off".into(),
            Quick::System(Action::Screenshot) => "Took a screenshot".into(),
            Quick::System(Action::Lock) => "Locked the screen".into(),
            Quick::Settings(page) => format!("Opened the {page} settings"),
            Quick::Note(_) => "Made a note in Notes".into(),
            Quick::Reminder { .. } => "Added to Reminders".into(),
        }
    }

    /// The plan step that runs the recipe. Its risk and whether it waits for
    /// an OK come from the tool catalog and the permission mode, as for any step.
    pub fn step(&self) -> StepDraft {
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        let (tool, args) = match self {
            Quick::Play { query, kind, artist, label } => {
                let mut args = vec![pair("query", query), pair("kind", kind.id()), pair("label", label)];
                if let Some(artist) = artist {
                    args.push(pair("artist", artist));
                }
                ("music.play", args)
            }
            Quick::Control(control) => ("music.control", vec![pair("action", control.id())]),
            Quick::Volume(Volume::Set(n)) => ("volume.set", vec![pair("level", &n.to_string())]),
            Quick::Volume(Volume::Up) => ("volume.set", vec![pair("change", "up")]),
            Quick::Volume(Volume::Down) => ("volume.set", vec![pair("change", "down")]),
            Quick::Volume(Volume::Mute) => ("volume.set", vec![pair("change", "mute")]),
            Quick::Volume(Volume::Unmute) => ("volume.set", vec![pair("change", "unmute")]),
            Quick::OpenApp { name } => ("open.app", vec![pair("name", name)]),
            Quick::OpenSite { url, browser: Some(browser), .. } => ("browser.open_tab", vec![pair("browser", browser), pair("url", url)]),
            Quick::OpenSite { url, .. } => ("open.url", vec![pair("url", url)]),
            Quick::Write(writing) => ("text.write", writing.args()),
            Quick::Answer(asked) => ("answer.compute", vec![pair("question", asked)]),
            Quick::System(action) => ("system.quick", vec![pair("action", action.id())]),
            Quick::Settings(page) => ("open.settings", vec![pair("page", page)]),
            Quick::Note(text) => ("note.add", vec![pair("text", text)]),
            Quick::Reminder { what, when } => {
                let mut args = vec![pair("what", what)];
                if let Some(when) = when {
                    args.push(pair("when", when));
                }
                ("reminder.add", args)
            }
        };
        StepDraft { title: self.title(), tool: tool.to_string(), args }
    }
}

/// What the computer knows that recognition needs: the installed apps by
/// name, and the names it has learned (sites with their addresses).
#[derive(Clone, Copy, Debug, Default)]
pub struct Lookup<'a> {
    pub apps: &'a [String],
    pub known: &'a [Known],
}

/// One part of a request, in the order it was said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Runs from its recipe. `text` is the person's own words for it.
    Obvious { text: String, quick: Quick },
    /// Goes to the full agent, word for word.
    Rest { text: String },
}

/* ------------------------------------------------------------------ words */

/// A clause as words: the person's spelling, and lowercase without the
/// punctuation around each word, for matching.
struct Words {
    /// The text the words came from.
    text: String,
    raw: Vec<String>,
    low: Vec<String>,
    /// Whether a comma or a semicolon followed the word.
    ends: Vec<bool>,
    /// Whether the word ended a sentence ("jazz." but not "Mr.").
    stops: Vec<bool>,
}

impl Words {
    fn of(text: &str) -> Words {
        let (mut raw, mut low, mut ends, mut stops) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for word in text.split_whitespace() {
            let core = Words::of_one(word);
            if core.is_empty() {
                continue;
            }
            raw.push(core.to_string());
            low.push(core.to_lowercase().replace('\u{2019}', "'"));
            ends.push(word.ends_with([',', ';']));
            stops.push(word.ends_with(['!', '?']) || (word.ends_with('.') && !ABBREVIATIONS.contains(&core.to_lowercase().as_str())));
        }
        Words { text: text.to_string(), raw, low, ends, stops }
    }

    fn len(&self) -> usize {
        self.low.len()
    }

    /// The words from `from` to `to`, as the person wrote them.
    fn said(&self, from: usize, to: usize) -> String {
        self.raw[from..to].join(" ")
    }

    /// The text from word `from` to the end, with its punctuation.
    fn said_whole(&self, from: usize) -> String {
        self.text.split_whitespace().filter(|word| !Words::of_one(word).is_empty()).skip(from).collect::<Vec<_>>().join(" ")
    }

    /// A word without the punctuation around it; empty when it is only punctuation.
    fn of_one(word: &str) -> &str {
        word.trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '!' | '?' | '"' | '\u{201c}' | '\u{201d}' | '(' | ')')).trim_end_matches('.')
    }

    /// How many words `phrase` takes at `at`, when it is there.
    fn has_at(&self, at: usize, phrase: &str) -> Option<usize> {
        let want: Vec<&str> = phrase.split(' ').collect();
        (at + want.len() <= self.len() && want.iter().enumerate().all(|(i, w)| self.low[at + i] == *w)).then_some(want.len())
    }

    /// The longest of `phrases` at `at`.
    fn any_at(&self, at: usize, phrases: &[&str]) -> Option<usize> {
        phrases.iter().filter_map(|p| self.has_at(at, p)).max()
    }

    /// Where the longest of `phrases` starts, when the words end with it.
    fn ends_with(&self, to: usize, phrases: &[&str]) -> Option<usize> {
        phrases
            .iter()
            .filter_map(|p| {
                let n = p.split(' ').count();
                (n <= to && self.has_at(to - n, p).is_some()).then(|| to - n)
            })
            .min()
    }
}

/// Words that start a request politely and say nothing about it.
const LEADS: &[&str] =
    &["please", "can you", "could you", "would you", "will you", "go ahead and", "just", "and", "then", "also", "now", "first", "ok", "okay", "i want you to", "i need you to", "i'd like you to"];
/// The same at the end.
const TAILS: &[&str] = &["please", "for me", "right now", "now", "thanks", "thank you", "real quick", "quickly"];

/// A clause without the polite words around it and the punctuation at its ends.
fn clean(text: &str) -> String {
    let trim = |s: &str| s.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | '!' | '?' | ';' | ':')).to_string();
    let mut s = trim(&text.replace('\u{2019}', "'"));
    loop {
        let before = s.len();
        let lower = s.to_ascii_lowercase();
        for lead in LEADS {
            if lower.starts_with(lead) && lower[lead.len()..].starts_with([' ', ',']) {
                s = trim(&s[lead.len()..]);
                break;
            }
        }
        let lower = s.to_ascii_lowercase();
        for tail in TAILS {
            if lower.ends_with(tail) && lower[..lower.len() - tail.len()].ends_with([' ', ',']) {
                s = trim(&s[..s.len() - tail.len()]);
                break;
            }
        }
        if s.len() == before {
            return s;
        }
    }
}

/// A number from 0 to 100 as digits or as words ("50", "fifty", "twenty five").
fn number(words: &[String]) -> Option<u8> {
    const UNITS: &[&str] =
        &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let parts: Vec<&str> = words.iter().flat_map(|w| w.split('-')).filter(|w| !w.is_empty()).collect();
    let unit = |w: &str| UNITS.iter().position(|u| *u == w).map(|n| n as u8);
    let ten = |w: &str| TENS.iter().position(|t| *t == w).map(|n| (n as u8 + 2) * 10);
    match parts.as_slice() {
        [digits] if digits.chars().all(|c| c.is_ascii_digit()) && digits.len() <= 3 => digits.parse::<u8>().ok().filter(|n| *n <= 100),
        ["half"] => Some(50),
        ["hundred"] | ["one", "hundred"] | ["a", "hundred"] => Some(100),
        [w] => unit(w).or_else(|| ten(w)),
        [t, u] => Some(ten(t)? + unit(u).filter(|u| (1..=9).contains(u))?),
        _ => None,
    }
}

/// "50", "50%", "50 percent", "fifty percent", "half".
fn percent(words: &[String]) -> Option<u8> {
    let mut words: Vec<String> = words.to_vec();
    if words.last().is_some_and(|w| w == "percent" || w == "%") {
        words.pop();
    } else if let Some(last) = words.last_mut()
        && let Some(n) = last.strip_suffix('%')
    {
        *last = n.to_string();
    }
    number(&words)
}

/* ----------------------------------------------------------------- volume */

/// Words that carry no meaning in a volume or playback request.
const FILLER: &[&str] = &["the", "my", "a", "please", "little", "bit", "just", "this", "that", "current"];

fn without_filler(w: &Words) -> Vec<String> {
    w.low.iter().filter(|word| !FILLER.contains(&word.as_str())).cloned().collect()
}

fn volume(w: &Words) -> Option<Volume> {
    let words = without_filler(w);
    let said = words.join(" ");
    const SET: &[&str] = &[
        "set volume to",
        "set volume at",
        "set sound to",
        "turn volume to",
        "turn volume up to",
        "turn volume down to",
        "turn it up to",
        "turn it down to",
        "change volume to",
        "raise volume to",
        "lower volume to",
        "put volume at",
        "put volume to",
        "make volume",
        "volume to",
        "volume at",
        "set volume",
    ];
    for lead in SET {
        let n = lead.split(' ').count();
        if words.len() > n && words[..n].join(" ") == *lead {
            return percent(&words[n..]).map(Volume::Set);
        }
    }
    const UP: &[&str] = &[
        "turn volume up",
        "turn up volume",
        "volume up",
        "turn it up",
        "louder",
        "make it louder",
        "raise volume",
        "increase volume",
        "turn music up",
        "turn up music",
        "turn sound up",
        "turn up sound",
    ];
    const DOWN: &[&str] = &[
        "turn volume down",
        "turn down volume",
        "volume down",
        "turn it down",
        "quieter",
        "make it quieter",
        "lower volume",
        "decrease volume",
        "turn music down",
        "turn down music",
        "turn sound down",
        "turn down sound",
    ];
    const MUTE: &[&str] = &["mute sound", "mute volume", "mute audio", "mute computer", "mute mac", "mute speakers"];
    const UNMUTE: &[&str] = &["unmute sound", "unmute volume", "unmute audio", "unmute computer", "unmute mac", "unmute speakers", "turn sound back on", "turn sound on"];
    let is = |list: &[&str]| list.contains(&said.as_str());
    if is(UP) {
        Some(Volume::Up)
    } else if is(DOWN) {
        Some(Volume::Down)
    } else if is(MUTE) {
        Some(Volume::Mute)
    } else if is(UNMUTE) {
        Some(Volume::Unmute)
    } else {
        None
    }
}

/* --------------------------------------------------------------- playback */

/// Pause, resume and skip, each only with the music named: a bare "pause"
/// or "next" could mean a video or a slide.
fn control(w: &Words) -> Option<Control> {
    let said = without_filler(w).join(" ");
    const PAUSE: &[&str] = &[
        "pause music",
        "pause song",
        "pause track",
        "pause playback",
        "pause apple music",
        "stop music",
        "stop song",
        "stop track",
        "stop playback",
        "stop playing",
        "stop playing music",
        "turn off music",
        "turn music off",
    ];
    const RESUME: &[&str] =
        &["resume music", "resume song", "resume track", "resume playback", "resume playing", "unpause music", "unpause song", "continue music", "continue song", "continue playing", "keep playing"];
    const NEXT: &[&str] =
        &["skip song", "skip track", "next song", "next track", "play next song", "play next track", "skip to next song", "skip to next track", "go to next song", "go to next track"];
    const PREVIOUS: &[&str] = &[
        "previous song",
        "previous track",
        "play previous song",
        "play previous track",
        "go back song",
        "go back one song",
        "go to previous song",
        "go to previous track",
        "go back to previous song",
        "go back to previous track",
    ];
    let is = |list: &[&str]| list.contains(&said.as_str());
    if is(PAUSE) {
        Some(Control::Pause)
    } else if is(RESUME) {
        Some(Control::Resume)
    } else if is(NEXT) {
        Some(Control::Next)
    } else if is(PREVIOUS) {
        Some(Control::Previous)
    } else {
        None
    }
}

/* ------------------------------------------------------------------ music */

/// How "play" is said.
const PLAY_VERBS: &[&str] = &["start playing", "put on", "play"];
/// Apple Music, named at the end of a request.
const IN_MUSIC: &[&str] = &[
    "on apple music",
    "in apple music",
    "with apple music",
    "using apple music",
    "from apple music",
    "on music",
    "in music",
    "in the music app",
    "on the music app",
    "with the music app",
    "using the music app",
];
/// "Play music" and nothing more: carry on with what was playing.
const JUST_MUSIC: &[&str] = &["music", "the music", "my music", "a song", "songs", "tunes", "something", "anything"];
/// Things that are played but are not music, other players, other devices,
/// rooms, and words about the library or the queue. One of them anywhere and
/// the request is not obvious.
const NOT_MUSIC: &[&str] = &[
    "video",
    "videos",
    "movie",
    "movies",
    "film",
    "show",
    "episode",
    "episodes",
    "season",
    "series",
    "podcast",
    "podcasts",
    "game",
    "games",
    "clip",
    "audiobook",
    "book",
    "voicemail",
    "voicemails",
    "recording",
    "recordings",
    "memo",
    "message",
    "messages",
    "trailer",
    "stream",
    "livestream",
    "news",
    "radio",
    "station",
    "ringtone",
    "alarm",
    "timer",
    "slideshow",
    "presentation",
    "tab",
    "window",
    "screen",
    "file",
    "link",
    "reel",
    "tv",
    "youtube",
    "netflix",
    "hulu",
    "disney",
    "twitch",
    "tiktok",
    "spotify",
    "soundcloud",
    "pandora",
    "tidal",
    "deezer",
    "sonos",
    "alexa",
    "siri",
    "homepod",
    "homepods",
    "airpods",
    "airplay",
    "bluetooth",
    "speaker",
    "speakers",
    "headphones",
    "chess",
    "wordle",
    "solitaire",
    "tetris",
    "album",
    "albums",
    "favorite",
    "favorites",
    "favourite",
    "favourites",
    "liked",
    "library",
    "recently",
    "recent",
    "latest",
    "newest",
    "queue",
    "shuffle",
    "shuffled",
    "repeat",
    "loop",
    "quietly",
    "loudly",
    "volume",
    "louder",
    "quieter",
];
/// Words that turn a request into something else when they stand in it
/// after its first word ("play jazz, actually don't"). As the first word
/// they are a title ("Don't Stop Believin'").
const TURNS: &[&str] = &[
    "don't", "dont", "not", "never", "then", "but", "also", "plus", "instead", "actually", "except", "or", "every", "nothing", "happened", "didn't", "doesn't", "won't", "wouldn't", "isn't", "wasn't",
    "can't", "couldn't",
];
/// Where music would play, or what it would play on: another room or device.
const PLACES: &[&str] =
    &["kitchen", "bedroom", "bathroom", "garage", "basement", "room", "office", "car", "house", "den", "background", "mac", "computer", "laptop", "phone", "iphone", "ipad", "watch", "desk", "yard"];
/// How Watch or Ghost is asked for at the end of a request: "in ghost mode", "using watch mode".
const MODE_LEADS: &[&str] = &["in", "using", "with", "use"];
/// What a request about music cannot start with: it points at something on screen or said before.
const POINTS_BACK: &[&str] = &["it", "this", "that", "these", "those", "them"];
/// A condition or a time starts with one of these, followed by one of `SUBJECTS`.
const CONDITIONS: &[&str] = &["when", "whenever", "if", "unless", "until", "till", "after", "before", "once", "while", "every", "as"];
const SUBJECTS: &[&str] = &[
    "i",
    "i'm",
    "i've",
    "i'll",
    "it",
    "it's",
    "we",
    "we're",
    "you",
    "you're",
    "he",
    "she",
    "they",
    "the",
    "my",
    "our",
    "this",
    "that",
    "a",
    "an",
    "dinner",
    "lunch",
    "breakfast",
    "work",
    "school",
    "class",
    "noon",
    "midnight",
    "bed",
    "soon",
];
/// The end of a request that names when: "in 10 minutes", "at 5".
const TIME_UNITS: &[&str] = &["minute", "minutes", "min", "mins", "hour", "hours", "second", "seconds", "sec", "while", "moment"];
const LATER: &[&str] = &["tomorrow", "tonight", "later", "today", "afterwards", "afterward"];
/// Who or what music is played for or to: someone else is in the request.
const OTHERS: &[&str] = &["mom", "mum", "dad", "him", "her", "them", "everyone", "everybody", "grandma", "grandpa", "us", "kids", "baby", "class", "team", "guests"];
/// "Some jazz": a little of a kind of music.
const SOME: &[&str] = &["a little bit of", "a little", "a bit of", "a few", "some", "any"];
/// A request this long is not one thing to search for.
const MAX_QUERY_WORDS: usize = 8;

/// The words end by asking for Watch or Ghost ("... in ghost mode"). The
/// wake word takes that off before Obvious mode reads the request; said
/// with a key it is still there, and the request is the full agent's.
fn asks_for_mode(low: &[String]) -> bool {
    low.len() >= 3 && low[low.len() - 1] == "mode" && MODE_LEADS.contains(&low[low.len() - 3].as_str())
}

/// A request to play music, when every word of it fits.
fn play(w: &Words) -> Option<Quick> {
    let mut from = w.any_at(0, PLAY_VERBS)?;
    let mut to = w.len();
    if w.any_at(from, &["me", "us"]).is_some() {
        from += 1;
    }
    if let Some(at) = w.ends_with(to, IN_MUSIC).filter(|at| *at >= from) {
        to = at;
    }
    let some = w.any_at(from, SOME).filter(|n| from + n <= to);
    if let Some(n) = some {
        from += n;
    }
    let low = &w.low[from..to];
    if low.is_empty() {
        return None;
    }
    if JUST_MUSIC.contains(&low.join(" ").as_str()) {
        return Some(Quick::Control(Control::Resume));
    }
    let not_music = |word: &String| NOT_MUSIC.contains(&word.as_str());
    if low.len() > MAX_QUERY_WORDS || low.iter().any(not_music) || POINTS_BACK.contains(&low[0].as_str()) || asks_for_mode(low) {
        return None;
    }
    // A sentence ends inside it: more than one thing was said.
    if w.stops[from..to - 1].iter().any(|stop| *stop) {
        return None;
    }
    let is_number = |word: Option<&String>| word.is_some_and(|n| number(std::slice::from_ref(n)).is_some());
    for i in 1..low.len() {
        let word = low[i].as_str();
        let next = low.get(i + 1);
        let after = low.get(i + 2);
        let next_is = |list: &[&str]| next.is_some_and(|n| list.contains(&n.as_str()));
        if TURNS.contains(&word) {
            return None;
        }
        // "when I get home", "after dinner": a condition. As the first word it is a title ("If I Ain't Got You").
        if CONDITIONS.contains(&word) && (next_is(SUBJECTS) || is_number(next)) {
            return None;
        }
        // "in 10 minutes", "for an hour", "at 5".
        if matches!(word, "in" | "for") && (next_is(&["a", "an"]) || is_number(next)) && after.is_some_and(|unit| TIME_UNITS.contains(&unit.as_str())) {
            return None;
        }
        if word == "at" && (is_number(next) || next_is(&["noon", "midnight"]) || next.is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))) {
            return None;
        }
        // "play jazz and write my essay", "play jazz, open Safari": two requests, not a title. `split` cuts them where it safely can.
        if (word == "and" && next.is_some_and(|n| COMMANDS.contains(&n.as_str()))) || (w.ends[from + i - 1] && COMMANDS.contains(&word)) {
            return None;
        }
        // "for Mom", "to my class", "with the kids": someone else is part of it.
        if matches!(word, "for" | "to" | "with") && (next_is(OTHERS) || next_is(&["my", "our"]) || (next_is(&["the"]) && after.is_some_and(|a| OTHERS.contains(&a.as_str())))) {
            return None;
        }
        // "in the kitchen", "on my phone": somewhere else.
        if matches!(word, "in" | "on" | "to" | "through" | "from" | "over")
            && (next_is(PLACES) || (next_is(&["the", "my", "our"]) && low[i + 2..].iter().take(2).any(|p| PLACES.contains(&p.as_str()))))
        {
            return None;
        }
    }
    if low.len() > 1 && low.last().is_some_and(|last| LATER.contains(&last.as_str()) || last == "next") {
        return None;
    }
    music(w, from, to, some.is_some())
}

/// What kind of music the words from `from` to `to` name.
fn music(w: &Words, mut from: usize, mut to: usize, some: bool) -> Option<Quick> {
    let named = |w: &Words, at: usize| at + w.any_at(at, &["called", "named"]).unwrap_or(0);
    let play = |query: String, kind: MusicKind, artist: Option<String>, label: String| (!query.trim().is_empty()).then_some(Quick::Play { query, kind, artist, label });
    // "my Summer playlist", "the playlist Summer".
    if to - from >= 2 && w.low[to - 1] == "playlist" {
        from += w.any_at(from, &["my", "the", "our"]).unwrap_or(0);
        let name = w.said(from, to - 1);
        return play(name.clone(), MusicKind::Playlist, None, format!("your {name} playlist"));
    }
    if let Some(n) = w.any_at(from, &["my playlist", "the playlist", "our playlist", "playlist"]) {
        let name = w.said(named(w, from + n).min(to), to);
        return play(name.clone(), MusicKind::Playlist, None, format!("your {name} playlist"));
    }
    // "the song Yesterday", "the song Hello by Adele". Not "the song that goes ...", which describes one.
    if let Some(n) = w.any_at(from, &["the song", "the track", "song"]) {
        from = named(w, from + n).min(to);
        if w.any_at(from, &["that", "which", "where", "from", "about", "with", "i", "we", "you", "they", "playing", "on", "in"]).is_some() {
            return None;
        }
        return song(w, from, to).or_else(|| play(w.said(from, to), MusicKind::Song, None, w.said(from, to)));
    }
    // "songs by Taylor Swift", "the artist Adele".
    if let Some(n) = w.any_at(from, &["the artist", "the band", "artist", "songs by", "music by", "something by", "anything by", "tracks by", "stuff by", "more by", "the best of"]) {
        let name = w.said(from + n, to);
        return play(name.clone(), MusicKind::Artist, None, name);
    }
    if let Some(found) = song(w, from, to) {
        return Some(found);
    }
    // "Christmas music", "Taylor Swift songs": the search decides between a genre and an artist.
    if to - from >= 2 && matches!(w.low[to - 1].as_str(), "music" | "songs" | "tunes" | "tracks" | "hits") {
        let label = w.said(from, to);
        to -= 1;
        return play(w.said(from, to), MusicKind::Genre, None, label);
    }
    let query = w.said(from, to);
    play(query.clone(), if some { MusicKind::Genre } else { MusicKind::Any }, None, query)
}

/// "Hello by Adele": a song and who it is by.
fn song(w: &Words, from: usize, to: usize) -> Option<Quick> {
    let by = (from + 1..to.saturating_sub(1)).rev().find(|i| w.low[*i] == "by")?;
    let (title, artist) = (w.said(from, by), w.said(by + 1, to));
    Some(Quick::Play { query: title, kind: MusicKind::Song, artist: Some(artist), label: w.said(from, to) })
}

/* ------------------------------------------------------------------- open */

/// How "open" is said. The second value: the phrase can only mean a page.
const OPEN_VERBS: &[(&str, bool)] = &[
    ("open up", false),
    ("open", false),
    ("launch", false),
    ("start", false),
    ("pull up", false),
    ("bring up", false),
    ("go to", true),
    ("visit", true),
    ("take me to", true),
    ("navigate to", true),
    ("browse to", true),
];
/// Endings of web addresses Obvious mode takes for one. A file name ("notes.txt") is not an address.
const DOMAIN_ENDS: &[&str] = &[
    "com", "org", "net", "edu", "gov", "io", "co", "ai", "app", "dev", "us", "uk", "ca", "de", "fr", "es", "it", "nl", "au", "in", "jp", "tv", "me", "info", "xyz", "so", "gg", "fm", "news", "blog",
    "shop", "tech",
];
/// Sites everyone means the same page by.
const SITES: &[(&str, &str, &str)] = &[
    ("youtube", "YouTube", "https://www.youtube.com"),
    ("google", "Google", "https://www.google.com"),
    ("gmail", "Gmail", "https://mail.google.com"),
    ("googlemaps", "Google Maps", "https://maps.google.com"),
    ("googledocs", "Google Docs", "https://docs.google.com"),
    ("googledrive", "Google Drive", "https://drive.google.com"),
    ("googlecalendar", "Google Calendar", "https://calendar.google.com"),
    ("wikipedia", "Wikipedia", "https://www.wikipedia.org"),
    ("github", "GitHub", "https://github.com"),
    ("reddit", "Reddit", "https://www.reddit.com"),
    ("netflix", "Netflix", "https://www.netflix.com"),
    ("amazon", "Amazon", "https://www.amazon.com"),
    ("linkedin", "LinkedIn", "https://www.linkedin.com"),
    ("facebook", "Facebook", "https://www.facebook.com"),
    ("instagram", "Instagram", "https://www.instagram.com"),
];

/// A web address as it is said or written: "github.com", "www.nytimes.com/section/world", "youtube dot com".
fn address(words: &[String]) -> Option<(String, String)> {
    let joined = words.join(" ").replace(" dot ", ".").replace(" slash ", "/");
    if joined.contains(' ') {
        return None;
    }
    let bare = joined.strip_prefix("https://").or_else(|| joined.strip_prefix("http://")).unwrap_or(&joined);
    let bare = bare.strip_prefix("www.").unwrap_or(bare).trim_end_matches('/');
    let (host, path) = bare.split_once('/').map_or((bare, ""), |(h, p)| (h, p));
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |l: &&str| !l.is_empty() && l.len() <= 63 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !l.starts_with('-') && !l.ends_with('-');
    let path_ok = path.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~' | '/' | '%'));
    if labels.len() < 2 || !labels.iter().all(label_ok) || !DOMAIN_ENDS.contains(labels.last()?) || !path_ok {
        return None;
    }
    let url = if path.is_empty() { format!("https://{host}") } else { format!("https://{host}/{path}") };
    Some((host.to_string(), url))
}

/// A request that only opens an app this computer has, or a web page.
fn open(w: &Words, look: &Lookup) -> Option<Quick> {
    let (mut from, page_only) = OPEN_VERBS.iter().filter_map(|(verb, page)| w.has_at(0, verb).map(|n| (n, *page))).max_by_key(|(n, _)| *n)?;
    let mut to = w.len();
    let mut page = page_only;
    let mut app = false;
    from += w.any_at(from, &["the", "my"]).unwrap_or(0);
    // "in Safari": the browser to open a page in.
    let mut browser = None;
    if to >= from + 3 && w.low[to - 2] == "in" {
        let said = &w.low[to - 1];
        let name = BROWSERS.iter().find(|b| b.eq_ignore_ascii_case(said))?;
        browser = Some(look.apps.iter().find(|a| a.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string()));
        page = true;
        to -= 2;
    }
    if let Some(n) = w.any_at(from, &["website", "web site", "site", "page"]) {
        from += n;
        page = true;
    }
    if let Some(at) = w.ends_with(to, &["website", "web site", "site", "homepage", "home page"]).filter(|at| *at > from) {
        to = at;
        page = true;
    } else if let Some(at) = w.ends_with(to, &["app", "application"]).filter(|at| *at > from) {
        to = at;
        app = true;
    }
    if from >= to || to - from > 4 || (page && app) {
        return None;
    }
    let target = &w.low[from..to];
    let key = squash(&target.join(" "));
    if key.is_empty() {
        return None;
    }
    if !page {
        let known_app = || look.known.iter().find(|k| k.kind == KnownKind::App && squash(&k.name) == key).map(|k| k.name.clone());
        if let Some(name) = look.apps.iter().find(|a| squash(a) == key).cloned().or_else(known_app) {
            return Some(Quick::OpenApp { name });
        }
    }
    if app {
        return None;
    }
    let web = |d: &&String| d.starts_with("https://") || d.starts_with("http://");
    if let Some(site) = look.known.iter().find(|k| k.kind == KnownKind::Site && squash(&k.name) == key && k.detail.as_ref().is_some_and(|d| web(&d))) {
        let browser = browser.or_else(|| site.app.clone());
        return Some(Quick::OpenSite { name: site.name.clone(), url: site.detail.clone()?, browser });
    }
    if let Some((name, url)) = address(target) {
        return Some(Quick::OpenSite { name, url, browser });
    }
    SITES.iter().find(|(k, _, _)| *k == key).map(|(_, name, url)| Quick::OpenSite { name: name.to_string(), url: url.to_string(), browser })
}

/* ------------------------------------------------------------- recognize */

/// The longest request read, in characters. Music, the volume and opening are never near it.
const MAX_REQUEST: usize = 300;
const MAX_SHORT: usize = 160;

/// The recipe a request is, when all of it is one obvious thing. None means
/// the full agent takes it, as before.
pub fn recognize(text: &str, look: &Lookup) -> Option<Quick> {
    let said = clean(text);
    let chars = said.chars().count();
    // A lesson opens its own window (`lesson`).
    if said.is_empty() || chars > MAX_REQUEST || crate::lesson::topic(text).is_some() {
        return None;
    }
    let w = Words::of(&said);
    if w.len() == 0 {
        return None;
    }
    let short = || {
        volume(&w)
            .map(Quick::Volume)
            .or_else(|| control(&w).map(Quick::Control))
            .or_else(|| play(&w))
            .or_else(|| system::action(&without_filler(&w)).map(Quick::System))
            .or_else(|| system::settings_page(&w).map(|page| Quick::Settings(page.into())))
            .or_else(|| open(&w, look))
            .or_else(|| compute::read(&said).map(|_| Quick::Answer(said.clone())))
    };
    (if chars <= MAX_SHORT { short() } else { None })
        .or_else(|| system::note(&w).map(Quick::Note))
        .or_else(|| system::reminder(&w).map(|(what, when)| Quick::Reminder { what, when }))
        .or_else(|| write::read(&said, look).map(Quick::Write))
}

/* ------------------------------------------------------------------ split */

/// Where one request ends and the next begins, when what follows reads like
/// a request of its own. Longest first.
const THEN: &[&str] = &[
    ", and after that ",
    ". and after that ",
    " and after that ",
    ", and then ",
    ". and then ",
    " and then ",
    ", after that ",
    ". after that ",
    " after that ",
    ", and also ",
    " and also ",
    ", then ",
    "; then ",
    ". then ",
    " then ",
    ", also ",
    ". also ",
    ". ",
    "; ",
    "! ",
    "? ",
];
/// The same for parts joined loosely. These cut only when every piece is obvious.
const AND: &[&str] = &[", and ", " and ", ", "];
/// A part that starts like this is a request of its own.
const REQUEST_STARTS: &[&str] = &["i want", "i need", "i'd like", "let's", "lets", "you can", "make sure"];
/// Short words before a full stop that do not end a sentence.
const ABBREVIATIONS: &[&str] = &["mr", "mrs", "ms", "dr", "st", "vs", "feat", "ft", "jr", "sr", "no"];
/// A part that starts like this depends on another part or on a condition.
const DEPENDS: &[&str] =
    &["but", "first", "before", "after", "once", "when", "whenever", "while", "if", "unless", "until", "except", "instead", "or", "only", "not", "don't", "dont", "never", "otherwise"];
/// Words in the part right after an obvious one that point back at it: a
/// pronoun, or the music itself ("email the playlist to Mom").
const BACK: &[&str] = &["it", "its", "them", "that", "there", "one", "song", "songs", "music", "playlist", "album", "track", "artist", "station", "tune"];

/// The same after something was written, noted or worked out.
const BACK_TEXT: &[&str] = &["note", "message", "greeting", "text", "reminder", "answer", "result", "title", "screenshot", "this"];

/// Whether what follows a separator starts a request.
fn starts_request(rest: &str) -> bool {
    let rest = clean(rest).to_ascii_lowercase();
    let first = rest.split(|c: char| !c.is_alphanumeric() && c != '\'').next().unwrap_or_default();
    COMMANDS.contains(&first) || REQUEST_STARTS.iter().any(|s| rest.starts_with(s))
}

/// The pieces of `text` between `separators`, as byte ranges. A separator
/// counts only when what follows it starts a request.
fn pieces(text: &str, separators: &[&str]) -> Vec<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < text.len() {
        if !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let cut = separators.iter().find(|sep| {
            lower[i..].starts_with(**sep) && starts_request(&text[i + sep.len()..]) && {
                // "St. Vincent", "Mr. Brightside": the stop belongs to the word.
                let before = lower[start..i].rsplit(' ').next().unwrap_or_default();
                !(sep.starts_with('.') && ABBREVIATIONS.contains(&before))
            }
        });
        match cut {
            Some(sep) if i > start => {
                out.push((start, i));
                i += sep.len();
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < text.len() {
        out.push((start, text.len()));
    }
    out
}

/// A request cut into its parts, in the order they were said: each obvious
/// part with its recipe, and what is left for the full agent, word for word.
/// None when nothing in it is obvious, or when cutting it could lose or
/// change its meaning; then the whole request goes to the full agent.
pub fn split(request: &str, look: &Lookup) -> Option<Vec<Part>> {
    let request = request.trim();
    if request.is_empty() || request.chars().count() > 2000 {
        return None;
    }
    // (start, end, recipe) for every piece, in order.
    let mut found: Vec<(usize, usize, Option<Quick>)> = Vec::new();
    for (start, end) in pieces(request, THEN) {
        let piece = &request[start..end];
        let loose = pieces(piece, AND);
        // "New note saying call Mom and buy milk" is one note, and "... and play some jazz" may be another request.
        if loose.len() > 1
            && let Some(quick @ (Quick::Write(_) | Quick::Note(_) | Quick::Reminder { .. } | Quick::Answer(_))) = recognize(piece, look)
        {
            if loose[1..].iter().any(|(s, e)| recognize(&piece[*s..*e], look).is_some()) {
                return None;
            }
            found.push((start, end, Some(quick)));
            continue;
        }
        let all: Option<Vec<Quick>> = if loose.len() > 1 { loose.iter().map(|(s, e)| recognize(&piece[*s..*e], look)).collect() } else { None };
        match all {
            Some(quicks) => found.extend(loose.iter().zip(quicks).map(|((s, e), quick)| (start + s, start + e, Some(quick)))),
            None => found.push((start, end, recognize(piece, look))),
        }
    }
    if !found.iter().any(|(_, _, quick)| quick.is_some()) {
        return None;
    }
    let mut parts: Vec<Part> = Vec::new();
    // The span of the rest being gathered: neighbours that go to the agent stay one request.
    let mut rest: Option<(usize, usize)> = None;
    let mut after_obvious = false;
    let mut after_text = false;
    let words = |text: &str| -> Vec<String> { Words::of(&clean(text)).low };
    for (start, end, quick) in found {
        match quick {
            Some(quick) => {
                if let Some((s, e)) = rest.take() {
                    parts.push(Part::Rest { text: clean_rest(&request[s..e]) });
                }
                after_text = !matches!(quick, Quick::Play { .. } | Quick::Control(_) | Quick::Volume(_));
                parts.push(Part::Obvious { text: clean_rest(&request[start..end]), quick });
                after_obvious = true;
            }
            None => {
                let low = words(&request[start..end]);
                // "But first ...", "if ...": the order or the meaning hangs on another part.
                if low.first().is_none_or(|first| DEPENDS.contains(&first.as_str())) {
                    return None;
                }
                // "... and then send it to Mom": "it" is what the obvious part made or played.
                // Only its first clause is read: "find a flight and add it to my calendar" points at the flight.
                let piece = &request[start..end];
                let first = pieces(piece, AND).first().map_or(piece, |(s, e)| &piece[*s..*e]);
                let back = |word: &String| BACK.contains(&word.as_str()) || (after_text && BACK_TEXT.contains(&word.as_str()));
                if after_obvious && words(first).iter().any(back) {
                    return None;
                }
                rest = Some(match rest {
                    Some((s, _)) => (s, end),
                    None => (start, end),
                });
                after_obvious = false;
            }
        }
    }
    if let Some((s, e)) = rest {
        parts.push(Part::Rest { text: clean_rest(&request[s..e]) });
    }
    for (i, part) in parts.iter().enumerate() {
        match part {
            // What the agent does first may move the caret, and then it is not certain where the text goes.
            Part::Obvious { quick: Quick::Write(_), .. } if parts[..i].iter().any(|earlier| matches!(earlier, Part::Rest { .. })) => return None,
            // Something opened may be where what follows is meant to happen ("open Spotify and play jazz"):
            // the agent takes all of it. Only more opening, or the volume, may follow.
            Part::Obvious { quick, .. } if !quick.standalone() => {
                let free = |later: &Part| matches!(later, Part::Obvious { quick: Quick::OpenApp { .. } | Quick::OpenSite { .. } | Quick::Volume(_), .. });
                if !parts[i + 1..].iter().all(free) {
                    return None;
                }
            }
            // One word is not a request; the cut was wrong.
            Part::Rest { text } if text.split_whitespace().count() < 2 => return None,
            _ => {}
        }
    }
    Some(parts)
}

/// A part as it is handed on: the person's words, without the joining
/// punctuation at its ends.
fn clean_rest(text: &str) -> String {
    text.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';')).trim_end_matches(['.', '!']).trim().to_string()
}

/// The recipes of a request in which every part is obvious, in order.
pub fn whole(request: &str, look: &Lookup) -> Option<Vec<Quick>> {
    split(request, look)?
        .into_iter()
        .map(|part| match part {
            Part::Obvious { quick, .. } => Some(quick),
            Part::Rest { .. } => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wake::{clean_request, find_wake};

    fn apps() -> Vec<String> {
        ["Safari", "Notes", "Music", "Visual Studio Code", "Calendar", "Google Chrome", "System Settings", "Arc"].iter().map(|a| a.to_string()).collect()
    }

    fn known() -> Vec<Known> {
        vec![
            Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com/app").app("Safari"),
            Known::new(KnownKind::Site, "CodeHS").detail("https://codehs.com"),
            Known::new(KnownKind::App, "Safari"),
        ]
    }

    fn see(text: &str) -> Option<Quick> {
        let (apps, known) = (apps(), known());
        recognize(text, &Lookup { apps: &apps, known: &known })
    }

    fn cut(text: &str) -> Option<Vec<Part>> {
        let (apps, known) = (apps(), known());
        split(text, &Lookup { apps: &apps, known: &known })
    }

    fn music(query: &str, kind: MusicKind, label: &str) -> Quick {
        Quick::Play { query: query.into(), kind, artist: None, label: label.into() }
    }

    fn song(title: &str, artist: &str) -> Quick {
        Quick::Play { query: title.into(), kind: MusicKind::Song, artist: Some(artist.into()), label: format!("{title} by {artist}") }
    }

    fn obvious(text: &str, quick: Quick) -> Part {
        Part::Obvious { text: text.into(), quick }
    }

    fn rest(text: &str) -> Part {
        Part::Rest { text: text.into() }
    }

    /// The one example in the brief, as the recognizer writes it.
    #[test]
    fn obvious_the_example_plays_christmas_music() {
        let christmas = music("Christmas", MusicKind::Genre, "Christmas music");
        assert_eq!(see("Play some Christmas music"), Some(christmas.clone()));
        assert_eq!(see("play some Christmas music."), Some(christmas.clone()));
        assert_eq!(see("Please play some Christmas music for me"), Some(christmas.clone()));
        assert_eq!(see("Can you play Christmas music on Apple Music?"), Some(christmas.clone()));
        assert_eq!(christmas.title(), "Play Christmas music in Apple Music");
        assert_eq!(christmas.line(), "Playing Christmas music in Apple Music");
        let step = christmas.step();
        assert_eq!(step.tool, "music.play");
        assert_eq!(step.args, vec![("query".to_string(), "Christmas".to_string()), ("kind".to_string(), "genre".to_string()), ("label".to_string(), "Christmas music".to_string())]);
    }

    #[test]
    fn obvious_music_by_genre_artist_song_and_playlist() {
        assert_eq!(see("play some jazz"), Some(music("jazz", MusicKind::Genre, "jazz")));
        assert_eq!(see("put on some lo-fi music"), Some(music("lo-fi", MusicKind::Genre, "lo-fi music")));
        assert_eq!(see("play Taylor Swift"), Some(music("Taylor Swift", MusicKind::Any, "Taylor Swift")));
        assert_eq!(see("play songs by Taylor Swift"), Some(music("Taylor Swift", MusicKind::Artist, "Taylor Swift")));
        assert_eq!(see("play the artist Adele"), Some(music("Adele", MusicKind::Artist, "Adele")));
        assert_eq!(see("play Taylor Swift songs"), Some(music("Taylor Swift", MusicKind::Genre, "Taylor Swift songs")));
        assert_eq!(see("play Hello by Adele"), Some(song("Hello", "Adele")));
        assert_eq!(see("play the song Hello by Adele"), Some(song("Hello", "Adele")));
        assert_eq!(see("play the song Yesterday"), Some(music("Yesterday", MusicKind::Song, "Yesterday")));
        assert_eq!(see("play my Summer playlist"), Some(music("Summer", MusicKind::Playlist, "your Summer playlist")));
        assert_eq!(see("play the playlist called Road Trip"), Some(music("Road Trip", MusicKind::Playlist, "your Road Trip playlist")));
        assert_eq!(see("start playing Abbey Road"), Some(music("Abbey Road", MusicKind::Any, "Abbey Road")));
        // Titles keep their words, the small ones too.
        assert_eq!(see("play Walking on Sunshine"), Some(music("Walking on Sunshine", MusicKind::Any, "Walking on Sunshine")));
        assert_eq!(see("play If I Ain't Got You"), Some(music("If I Ain't Got You", MusicKind::Any, "If I Ain't Got You")));
        assert_eq!(see("play Don't Stop Believin'"), Some(music("Don't Stop Believin'", MusicKind::Any, "Don't Stop Believin'")));
        assert_eq!(see("play rock and roll"), Some(music("rock and roll", MusicKind::Any, "rock and roll")));
        assert_eq!(see("play Mr. Brightside"), Some(music("Mr Brightside", MusicKind::Any, "Mr Brightside")));
        assert_eq!(see("play Welcome to the Jungle"), Some(music("Welcome to the Jungle", MusicKind::Any, "Welcome to the Jungle")));
        assert_eq!(see("play Depeche Mode"), Some(music("Depeche Mode", MusicKind::Any, "Depeche Mode")));
        assert_eq!(see("play Post Malone"), Some(music("Post Malone", MusicKind::Any, "Post Malone")));
        assert_eq!(see("play The Sound of Silence"), Some(music("The Sound of Silence", MusicKind::Any, "The Sound of Silence")));
        assert_eq!(see("play Stand by Me"), Some(song("Stand", "Me")), "the search still finds it by its words");
    }

    #[test]
    fn obvious_pause_resume_and_skip_need_the_music_named() {
        for said in ["pause the music", "Pause music", "stop the music", "stop playing", "pause this song", "turn off the music"] {
            assert_eq!(see(said), Some(Quick::Control(Control::Pause)), "{said}");
        }
        for said in ["resume the music", "keep playing", "continue playing", "play music", "play some music", "play something", "unpause the music"] {
            assert_eq!(see(said), Some(Quick::Control(Control::Resume)), "{said}");
        }
        for said in ["skip this song", "next song", "next track", "skip to the next song", "play the next song"] {
            assert_eq!(see(said), Some(Quick::Control(Control::Next)), "{said}");
        }
        for said in ["previous song", "go back a song", "play the previous track", "go back to the previous song"] {
            assert_eq!(see(said), Some(Quick::Control(Control::Previous)), "{said}");
        }
        // Alone they could mean a video, a slide or a call.
        for said in ["pause", "resume", "skip", "next", "play", "stop", "go back", "pause it", "skip this", "stop that", "pause the video", "next slide", "skip the ad"] {
            assert_eq!(see(said), None, "{said}");
        }
        assert_eq!(Quick::Control(Control::Pause).step().args, vec![("action".to_string(), "pause".to_string())]);
    }

    #[test]
    fn obvious_volume_is_a_level_a_step_or_mute() {
        assert_eq!(see("set the volume to 50"), Some(Quick::Volume(Volume::Set(50))));
        assert_eq!(see("Set the volume to 50%."), Some(Quick::Volume(Volume::Set(50))));
        assert_eq!(see("set volume to 30 percent"), Some(Quick::Volume(Volume::Set(30))));
        assert_eq!(see("turn the volume down to twenty five percent"), Some(Quick::Volume(Volume::Set(25))));
        assert_eq!(see("volume to half"), Some(Quick::Volume(Volume::Set(50))));
        assert_eq!(see("set the volume to one hundred"), Some(Quick::Volume(Volume::Set(100))));
        assert_eq!(see("set the volume to 0"), Some(Quick::Volume(Volume::Set(0))));
        for said in ["turn the volume up", "turn it up", "turn up the volume", "volume up", "louder", "make it a little louder", "turn the music up a bit"] {
            assert_eq!(see(said), Some(Quick::Volume(Volume::Up)), "{said}");
        }
        for said in ["turn the volume down", "turn it down", "lower the volume", "quieter", "turn down the music"] {
            assert_eq!(see(said), Some(Quick::Volume(Volume::Down)), "{said}");
        }
        assert_eq!(see("mute the sound"), Some(Quick::Volume(Volume::Mute)));
        assert_eq!(see("unmute the computer"), Some(Quick::Volume(Volume::Unmute)));
        // Not a level, or not the sound.
        for said in [
            "set the volume to 150",
            "set the volume to eleventy",
            "set the volume",
            "mute",
            "unmute",
            "mute me",
            "mute my microphone",
            "mute Zoom",
            "turn up the brightness",
            "turn it off",
            "set the brightness to 50",
        ] {
            assert_eq!(see(said), None, "{said}");
        }
        assert_eq!(Quick::Volume(Volume::Set(40)).step().args, vec![("level".to_string(), "40".to_string())]);
        assert_eq!(Quick::Volume(Volume::Down).step().args, vec![("change".to_string(), "down".to_string())]);
    }

    #[test]
    fn obvious_opens_only_apps_this_computer_has() {
        assert_eq!(see("open Safari"), Some(Quick::OpenApp { name: "Safari".into() }));
        assert_eq!(see("Open the Notes app"), Some(Quick::OpenApp { name: "Notes".into() }));
        assert_eq!(see("launch visual studio code"), Some(Quick::OpenApp { name: "Visual Studio Code".into() }));
        assert_eq!(see("open up Calendar please"), Some(Quick::OpenApp { name: "Calendar".into() }));
        assert_eq!(see("open Apple Music"), None, "the app is named Music");
        assert_eq!(see("open Music"), Some(Quick::OpenApp { name: "Music".into() }));
        assert_eq!(Quick::OpenApp { name: "Safari".into() }.step().tool, "open.app");
        // Not installed, not an app, or more than opening.
        for said in [
            "open Photoshop",
            "open the door",
            "open my downloads folder",
            "open the Photoshop app",
            "open report.pdf",
            "open the last email from Sam",
            "open Safari and log in to my bank",
            "start the timer",
            "open a new tab",
            "quit Safari",
            "close Notes",
            "delete Notes",
        ] {
            assert_eq!(see(said), None, "{said}");
        }
    }

    #[test]
    fn obvious_opens_web_pages_by_address_or_known_name() {
        let site = |name: &str, url: &str, browser: Option<&str>| Some(Quick::OpenSite { name: name.into(), url: url.into(), browser: browser.map(str::to_string) });
        assert_eq!(see("open github.com"), site("github.com", "https://github.com", None));
        assert_eq!(see("go to www.nytimes.com/section/world"), site("nytimes.com", "https://nytimes.com/section/world", None));
        assert_eq!(see("open youtube dot com"), site("youtube.com", "https://youtube.com", None));
        assert_eq!(see("open YouTube"), site("YouTube", "https://www.youtube.com", None));
        assert_eq!(see("go to Wikipedia"), site("Wikipedia", "https://www.wikipedia.org", None));
        assert_eq!(see("open the website example.org"), site("example.org", "https://example.org", None));
        assert_eq!(see("open github.com in Arc"), site("github.com", "https://github.com", Some("Arc")));
        // A site this computer knows opens where the person uses it.
        assert_eq!(see("open DeltaMath"), site("DeltaMath", "https://www.deltamath.com/app", Some("Safari")));
        assert_eq!(see("open delta math in chrome"), site("DeltaMath", "https://www.deltamath.com/app", Some("Chrome")));
        assert_eq!(Quick::OpenSite { name: "x".into(), url: "https://example.org".into(), browser: None }.step().tool, "open.url");
        assert_eq!(Quick::OpenSite { name: "x".into(), url: "https://example.org".into(), browser: Some("Arc".into()) }.step().tool, "browser.open_tab");
        // A file name is not an address, and a page is not an app.
        for said in [
            "open notes.txt",
            "open budget.xlsx",
            "go to the store",
            "go to Safari",
            "visit grandma",
            "open the Safari website",
            "open github.com in the kitchen",
            "go to github.com and star the repo",
            "open javascript:alert(1)",
            "open file:///etc/passwd",
        ] {
            assert_eq!(see(said), None, "{said}");
        }
    }

    /// Requests that sound close to a recipe and are not one.
    #[test]
    fn obvious_lookalikes_go_to_the_full_agent() {
        for said in [
            "send Christmas music to Mom",
            "share this song with Sam",
            "buy the Christmas album",
            "delete my Christmas playlist",
            "post this song on Instagram",
            "email the playlist to Dad",
            "text Mom the song",
            "add this song to my playlist",
            "download some Christmas music",
            "make a Christmas playlist",
            "find some Christmas music",
            "what Christmas music is popular",
            "play the video",
            "play the next episode",
            "play the latest episode of my podcast",
            "play Christmas music on Spotify",
            "play jazz on YouTube",
            "play jazz in the kitchen",
            "play jazz on my phone",
            "play jazz on the HomePod",
            "play the news",
            "play a game",
            "play it",
            "play that again",
            "play this",
            "play the new Taylor Swift album",
            "play my favorites",
            "play jazz next",
            "play jazz for Mom",
            "play Happy Birthday for the kids",
            "play jazz in ghost mode",
            "play some jazz using watch mode",
            "play jazz in the background",
            "play jazz quietly",
            "change my default music app",
            "set an alarm",
        ] {
            assert_eq!(see(said), None, "{said}");
            assert_eq!(cut(said), None, "{said}");
        }
    }

    #[test]
    fn obvious_negations_and_conditions_are_not_obvious() {
        for said in [
            "don't play music",
            "Don't play any Christmas music",
            "do not play music",
            "never play Christmas music",
            "please don't pause the music",
            "do not open Safari",
            "don't turn the volume up",
            "play jazz, actually don't",
            "play some jazz but not too loud",
            "play jazz or blues",
            "play some music when I get home",
            "play jazz after dinner",
            "play jazz in 10 minutes",
            "play jazz at 5",
            "play jazz for an hour",
            "play jazz tomorrow",
            "play jazz every morning",
            "play jazz until I say stop",
            "if it rains play some jazz",
            "when the meeting ends, play music",
            "play jazz if the kitchen is quiet",
            "stop me from playing music",
            "I said play some music and nothing happened",
            "play music and nothing happened",
            "play the song that goes la la la",
            "play the song from the movie",
            "should I play some music",
            "why did you pause the music",
        ] {
            assert_eq!(see(said), None, "{said}");
            assert_eq!(cut(said), None, "{said}");
        }
    }

    /// The wake word's command list is English, so Obvious mode is too:
    /// other languages go to the full agent, which reads them.
    #[test]
    fn obvious_other_languages_are_left_to_the_full_agent() {
        for said in ["spiele Weihnachtsmusik", "pon música de Navidad", "joue de la musique de Noël", "öffne Safari", "abre Safari", "mets la musique en pause", "Lautstärke auf 50"] {
            assert_eq!(see(said), None, "{said}");
            assert_eq!(cut(said), None, "{said}");
        }
    }

    /// The brief's compound request: the music at once, the rest to the agent, in the order said.
    #[test]
    fn obvious_compound_request_keeps_its_order_and_its_words() {
        let christmas = music("Christmas", MusicKind::Genre, "Christmas music");
        assert_eq!(
            cut("Play some Christmas music, and then write a short poem about snow in my Notes document."),
            Some(vec![obvious("Play some Christmas music", christmas.clone()), rest("write a short poem about snow in my Notes document")])
        );
        // The rest first when it was said first.
        assert_eq!(cut("Summarize my unread email and then play some Christmas music"), Some(vec![rest("Summarize my unread email"), obvious("play some Christmas music", christmas.clone())]));
        // The rest stays one request, with its own joining words.
        assert_eq!(
            cut("play some Christmas music, then find the cheapest flight to Denver and add it to my calendar"),
            Some(vec![obvious("play some Christmas music", christmas.clone()), rest("find the cheapest flight to Denver and add it to my calendar")])
        );
        // Obvious parts on both sides of the rest.
        assert_eq!(
            cut("Play some Christmas music. Then reply to Sam's email. After that set the volume to 30."),
            Some(vec![obvious("Play some Christmas music", christmas.clone()), rest("reply to Sam's email"), obvious("set the volume to 30", Quick::Volume(Volume::Set(30)))])
        );
        assert_eq!(
            cut("play some Christmas music and then I need you to book a table for two"),
            Some(vec![obvious("play some Christmas music", christmas), rest("I need you to book a table for two")])
        );
    }

    #[test]
    fn obvious_compound_request_of_only_obvious_parts() {
        let jazz = music("jazz", MusicKind::Genre, "jazz");
        assert_eq!(cut("play some jazz and turn it up"), Some(vec![obvious("play some jazz", jazz.clone()), obvious("turn it up", Quick::Volume(Volume::Up))]));
        assert_eq!(
            cut("Play some jazz, open Notes, and set the volume to 40 percent."),
            Some(vec![
                obvious("Play some jazz", jazz.clone()),
                obvious("open Notes", Quick::OpenApp { name: "Notes".into() }),
                obvious("set the volume to 40 percent", Quick::Volume(Volume::Set(40)))
            ])
        );
        assert_eq!(cut("open Safari and open Notes").map(|parts| parts.len()), Some(2));
        assert_eq!(
            cut("pause the music and then open Safari"),
            Some(vec![obvious("pause the music", Quick::Control(Control::Pause)), obvious("open Safari", Quick::OpenApp { name: "Safari".into() })])
        );
        let (apps, known) = (apps(), known());
        let look = Lookup { apps: &apps, known: &known };
        assert_eq!(whole("play some jazz and turn it up", &look), Some(vec![jazz.clone(), Quick::Volume(Volume::Up)]));
        assert_eq!(whole("play some jazz", &look), Some(vec![jazz]));
        assert_eq!(whole("play some jazz and then write my essay", &look), None, "a part is left for the agent");
        assert_eq!(whole("write my essay", &look), None);
    }

    /// Nothing is lost and nothing is done twice: every word of the request
    /// is in exactly one part, in order, and only joining words fall away.
    #[test]
    fn obvious_compound_request_loses_and_repeats_nothing() {
        let joins = ["and", "then", "after", "that", "also"];
        for said in [
            "Play some Christmas music, and then write a short poem about snow in my Notes document.",
            "Summarize my unread email and then play some Christmas music",
            "play some Christmas music, then find the cheapest flight to Denver and add it to my calendar",
            "Play some Christmas music. Then reply to Sam's email. After that set the volume to 30.",
            "turn the volume down, also draft a reply to the landlord about the broken heater",
        ] {
            let parts = cut(said).unwrap_or_else(|| panic!("{said}"));
            let words = |text: &str| -> Vec<String> { text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(str::to_lowercase).collect() };
            let from_parts: Vec<String> = parts
                .iter()
                .flat_map(|p| match p {
                    Part::Obvious { text, .. } | Part::Rest { text } => words(text),
                })
                .collect();
            // The request's words, in order, with the joining words between parts skipped.
            let mut i = 0;
            for word in words(said) {
                if from_parts.get(i) == Some(&word) {
                    i += 1;
                } else {
                    assert!(joins.contains(&word.as_str()), "{said}: \"{word}\" was lost");
                }
            }
            assert_eq!(i, from_parts.len(), "{said}: a part holds words the request did not, or holds them twice");
            // The agent's part never holds the obvious part's words.
            for part in &parts {
                if let Part::Rest { text } = part {
                    assert!(!text.to_lowercase().contains("christmas music") && !text.to_lowercase().contains("volume"), "{said}: the rest repeats an obvious part: {text}");
                }
            }
        }
    }

    /// When cutting could change the meaning, the whole request goes to the agent.
    #[test]
    fn obvious_compound_request_is_left_whole_when_unsure() {
        for said in [
            // The rest points back at the obvious part.
            "play some Christmas music and then send it to Mom",
            "play Hello by Adele, then add that to my playlist",
            "play some jazz and then tell me who wrote it",
            "play some Christmas music and then email the playlist to Mom",
            "play some jazz, then make a playlist of what is playing",
            // Something opened is where the rest happens, obvious or not.
            "open Music and play some jazz",
            "open Notes, play some jazz, and set the volume to 40",
            "open Safari and then search for running shoes",
            "open Notes, then write down my shopping list",
            "open github.com and then star the flowship repo",
            "open DeltaMath and do the assignment",
            // Joined loosely with something that is not obvious: it may be one title, or two requests.
            "play some Christmas music and write my essay",
            "play Come and Get It",
            "play Hit and Run",
            "play Now and Then by The Beatles",
            // The order or the meaning hangs on another part.
            "write my essay but first play some jazz",
            "play some jazz. If Sam calls, pause the music",
            "play some jazz and then, unless it is late, call Mom",
            "before you play some jazz, close my tabs",
        ] {
            let parts = cut(said);
            let obvious = parts.iter().flatten().filter(|p| matches!(p, Part::Obvious { .. })).count();
            assert!(parts.is_none() || obvious == 0, "{said}: {parts:?}");
        }
        // One title, whatever its words.
        assert_eq!(cut("play St. Elmo's Fire").map(|p| p.len()), Some(1));
        assert_eq!(cut("play Earth, Wind and Fire").map(|p| p.len()), Some(1));
    }

    /// What the wake word hands over, after `clean_request` fixed the
    /// recognizer's spellings: "in safar" is Safari, "delta math" is DeltaMath.
    #[test]
    fn obvious_after_the_wake_word_and_clean_request() {
        let (apps, known) = (apps(), known());
        let mut names = known.clone();
        names.extend(apps.iter().map(|a| Known::new(KnownKind::App, a)));
        let look = Lookup { apps: &apps, known: &known };
        let through = |said: &str| {
            let wake = find_wake(said, "Hey Flow").unwrap_or_else(|| panic!("no wake word in {said}"));
            let (request, code) = clean_request(&wake.request, &names, None);
            assert!(!code, "{said}");
            (split(&request, &look), wake.mode)
        };
        let christmas = music("Christmas", MusicKind::Genre, "Christmas music");
        assert_eq!(through("Hey Flow, play some Christmas music.").0, Some(vec![obvious("Play some Christmas music", christmas.clone())]));
        // The recognizer's spellings of the wake word.
        assert_eq!(through("Hay flow play some Christmas music").0, Some(vec![obvious("Play some Christmas music", christmas.clone())]));
        assert_eq!(through("Heyflow, play some Christmas music").0, Some(vec![obvious("Play some Christmas music", christmas.clone())]));
        // "In ghost mode" is taken by the wake word before Obvious mode reads the request.
        let (parts, mode) = through("Hey Flow, in ghost mode play some Christmas music and then tidy my Downloads folder");
        assert_eq!(parts, Some(vec![obvious("Play some Christmas music", christmas), rest("tidy my Downloads folder")]));
        assert_eq!(mode, Some(crate::wake::SaidMode::Ghost));
        // App and site names as the recognizer heard them.
        assert_eq!(clean_request("open github.com in safar", &names, None).0, "open github.com in Safari");
        assert_eq!(
            through("Hey Flow, open github.com in safar").0,
            Some(vec![obvious("Open github.com in Safari", Quick::OpenSite { name: "github.com".into(), url: "https://github.com".into(), browser: Some("Safari".into()) })])
        );
        assert_eq!(
            through("Hey Flow, open delta math").0,
            Some(vec![obvious("Open delta math", Quick::OpenSite { name: "DeltaMath".into(), url: "https://www.deltamath.com/app".into(), browser: Some("Safari".into()) })])
        );
        // Talking about the wake word, or a request that only looks obvious, starts nothing here.
        assert!(find_wake("I said hey Flow and nothing happened", "Hey Flow").is_none());
        assert_eq!(through("Hey Flow, send Christmas music to Mom").0, None);
        assert_eq!(through("Hey Flow, don't play any music").0, None);
    }

    /// Every recipe is a catalog step whose risk the catalog sets, and Auto
    /// mode runs it; Manual still asks first, and no model is offered the tools.
    #[test]
    fn obvious_steps_follow_the_permission_modes() {
        use crate::agent::{Risk, planner_tools, validate};
        use crate::permissions::{CustomRules, PermissionMode, Verdict, decide};
        let quicks = [
            music("jazz", MusicKind::Genre, "jazz"),
            Quick::Control(Control::Pause),
            Quick::Volume(Volume::Set(40)),
            Quick::OpenApp { name: "Safari".into() },
            Quick::OpenSite { name: "github.com".into(), url: "https://github.com".into(), browser: None },
            see("write a warm greeting to Ashlee").unwrap(),
            see("what is 15 percent of 80").unwrap(),
            see("turn on dark mode").unwrap(),
            see("new note saying milk and eggs").unwrap(),
            see("remind me to call Dad at 5").unwrap(),
            see("open the sound settings").unwrap(),
        ];
        let drafts: Vec<StepDraft> = quicks.iter().map(Quick::step).collect();
        let valid = validate(&drafts, false).expect("every recipe is in the catalog");
        let rules = CustomRules::default();
        for step in &valid {
            assert!(matches!(step.risk, Risk::Read | Risk::Change), "{}", step.tool);
            assert!(matches!(decide(step, PermissionMode::Auto, &rules), Verdict::Run(_)), "{} runs in Auto", step.tool);
            assert!(decide(step, PermissionMode::Manual, &rules).pauses(), "{} waits in Manual", step.tool);
        }
        // The music and volume recipes are macOS only.
        assert!(validate(&drafts[..3], true).is_err());
        assert!(validate(&drafts[3..5], true).is_ok());
        for tool in TOOLS {
            assert!(crate::agent::tool(tool).is_some(), "{tool}");
            assert!(planner_tools().all(|t| t.name != *tool), "{tool} is not offered to a model");
        }
    }

    #[test]
    fn obvious_long_or_empty_requests_are_not_obvious() {
        assert_eq!(see(""), None);
        assert_eq!(see("   "), None);
        assert_eq!(cut(""), None);
        assert_eq!(see("play one two three four five six seven eight nine ten"), None);
        assert_eq!(cut(&"play some jazz and then ".repeat(200)), None);
    }
}
