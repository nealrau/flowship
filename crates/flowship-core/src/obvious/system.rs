//! Obvious mode's small jobs on the Mac: dark mode, a screenshot, locking
//! the screen, a page of System Settings, a note in Notes and a reminder in
//! Reminders. Reads the words only; `agent/quick.rs` in the app does them.
//! The dates a reminder and the computed answers need are here too.

use super::compute::{Day, day, number};
use super::{COMMANDS, Words};

/* ------------------------------------------------------------------ dates */

pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A calendar day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

impl Date {
    /// None for a day that does not exist (February 30).
    pub fn new(year: i64, month: u32, day: u32) -> Option<Date> {
        let date = Date { year, month, day };
        ((1..=12).contains(&month) && (1..=31).contains(&day) && Date::from_days(date.days()) == date).then_some(date)
    }

    /// Days since 1970-01-01 (Howard Hinnant's civil calendar).
    pub fn days(self) -> i64 {
        let y = self.year - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let of_era = y.rem_euclid(400);
        let of_year = (153 * ((i64::from(self.month) + 9) % 12) + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    pub fn from_days(days: i64) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let of_era = z.rem_euclid(146_097);
        let y = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * y + y / 4 - y / 100);
        let m = (5 * of_year + 2) / 153;
        let month = if m < 10 { m + 3 } else { m - 9 };
        Date { year: y + era * 400 + i64::from(month <= 2), month: month as u32, day: (of_year - (153 * m + 2) / 5 + 1) as u32 }
    }

    pub fn plus(self, days: i64) -> Date {
        Date::from_days(self.days() + days)
    }

    /// 0 is Monday.
    pub fn weekday(self) -> i64 {
        (self.days() + 3).rem_euclid(7)
    }

    /// "March 3, 2027".
    pub fn plain(self) -> String {
        format!("{} {}, {}", MONTHS[self.month as usize - 1], self.day, self.year)
    }

    /// "Wednesday, March 3, 2027".
    pub fn full(self) -> String {
        format!("{}, {}", WEEKDAYS[self.weekday() as usize], self.plain())
    }
}

/// A clock's reading: the day and the time there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
}

impl Now {
    /// From "2026-12-18 08:40", as `date "+%Y-%m-%d %H:%M"` prints it.
    pub fn parse(text: &str) -> Option<Now> {
        let (date, time) = text.trim().split_once(' ')?;
        let mut d = date.split('-');
        let (year, month, day) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
        let mut t = time.split(':');
        let (hour, minute) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
        (hour < 24 && minute < 60).then_some(Now { date: Date::new(year, month, day)?, hour, minute })
    }

    pub fn clock(self) -> String {
        clock(self.hour, self.minute)
    }
}

/// "8:40 AM".
fn clock(hour: u32, minute: u32) -> String {
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{}:{minute:02} {half}", if hour.is_multiple_of(12) { 12 } else { hour % 12 })
}

/// A month by name, 1 to 12. "May" and "March" are only asked for next to a day.
pub(super) fn month(word: &str) -> Option<u32> {
    let word = word.trim_end_matches('.');
    MONTHS.iter().position(|m| m.eq_ignore_ascii_case(word) || (word.len() >= 3 && word.len() <= 4 && m.to_lowercase().starts_with(word))).map(|n| n as u32 + 1)
}

/// A day of the month: "3", "3rd", "third", "twenty first".
pub(super) fn day_word(words: &[String]) -> Option<u32> {
    const ORDINALS: &[&str] = &[
        "first",
        "second",
        "third",
        "fourth",
        "fifth",
        "sixth",
        "seventh",
        "eighth",
        "ninth",
        "tenth",
        "eleventh",
        "twelfth",
        "thirteenth",
        "fourteenth",
        "fifteenth",
        "sixteenth",
        "seventeenth",
        "eighteenth",
        "nineteenth",
        "twentieth",
    ];
    let ordinal = |w: &str| ORDINALS.iter().position(|o| *o == w).map(|n| n as u32 + 1);
    let day = match words {
        [the, rest @ ..] if the == "the" => return day_word(rest),
        [w] if w == "thirtieth" => 30,
        [w] if ordinal(w).is_some() => ordinal(w)?,
        [w] if ["st", "nd", "rd", "th"].iter().any(|e| w.ends_with(e)) && w.starts_with(|c: char| c.is_ascii_digit()) => w[..w.len() - 2].parse().ok()?,
        [tens, w] if (tens == "twenty" || tens == "thirty") && ordinal(w).is_some_and(|n| n <= 9) => (if tens == "twenty" { 20 } else { 30 }) + ordinal(w)?,
        _ => number(words, 0).filter(|(n, used)| *used == words.len() && n.fract() == 0.0 && *n >= 1.0).map(|(n, _)| n as u32)?,
    };
    (1..=31).contains(&day).then_some(day)
}

/* ----------------------------------------------------------- when it is due */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// Minutes from now.
    In(i64),
    /// A day, a time, or both. The time: hour, minute, and whether AM or PM is certain.
    At(Option<Day>, Option<(u32, u32, bool)>),
}

/// When a reminder is due. Without a time it is for the whole day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    pub date: Date,
    pub time: Option<(u32, u32)>,
}

impl Due {
    /// "today at 5:00 PM", "tomorrow", "Friday, March 5, 2027 at 9:00 AM".
    pub fn said(self, now: &Now) -> String {
        let day = match self.date.days() - now.date.days() {
            0 => "today".to_string(),
            1 => "tomorrow".to_string(),
            _ => self.date.full(),
        };
        match self.time {
            Some((h, m)) => format!("{day} at {}", clock(h, m)),
            None => day,
        }
    }
}

/// "5", "5:30", "5 pm", "five thirty", "17:00", "noon".
fn time(words: &[String]) -> Option<(u32, u32, bool)> {
    match words {
        [w] if w == "noon" => return Some((12, 0, true)),
        [w] if w == "midnight" => return None,
        _ => {}
    }
    // "5pm", "5 p.m.", "5:30 pm", "5 o'clock".
    let joined =
        words.join(" ").replace('.', "").replace("o'clock", "").replace(" in the morning", " am").replace(" in the afternoon", " pm").replace(" in the evening", " pm").replace(" at night", " pm");
    let joined = joined.trim();
    let half = ["am", "pm"].into_iter().find(|h| joined.ends_with(h));
    let clock = half.and_then(|h| joined.strip_suffix(h)).unwrap_or(joined).trim();
    let (hour, minute) = if let Some((h, m)) = clock.split_once(':') {
        (h.parse::<u32>().ok()?, (m.len() == 2).then(|| m.parse::<u32>().ok()).flatten()?)
    } else {
        let parts: Vec<String> = clock.split_whitespace().map(str::to_string).collect();
        let (hour, used) = number(&parts, 0)?;
        let minute = if used == parts.len() { 0.0 } else { number(&parts, used).filter(|(m, n)| used + n == parts.len() && *m >= 10.0).map(|(m, _)| m)? };
        if hour.fract() != 0.0 || minute.fract() != 0.0 || hour < 0.0 {
            return None;
        }
        (hour as u32, minute as u32)
    };
    if minute > 59 || hour > 23 {
        return None;
    }
    match half {
        Some(half) if (1..=12).contains(&hour) => Some((hour % 12 + if half == "pm" { 12 } else { 0 }, minute, true)),
        Some(_) => None,
        // "13:00" and "0:30" say which half of the day they mean.
        None => Some((hour, minute, hour == 0 || hour > 12)),
    }
}

fn when(words: &[String]) -> Option<When> {
    if words.is_empty() || words.len() > 9 {
        return None;
    }
    if words[0] == "in" {
        let rest = &words[1..];
        let (n, used) = match rest.first()?.as_str() {
            "a" | "an" | "one" => (1.0, 1),
            "half" if rest.get(1).is_some_and(|w| w == "an") => (0.5, 2),
            _ => number(rest, 0)?,
        };
        let minutes = match rest.get(used..)? {
            [u] if matches!(u.as_str(), "minute" | "minutes" | "min" | "mins") => n,
            [u] if matches!(u.as_str(), "hour" | "hours") => n * 60.0,
            [u] if matches!(u.as_str(), "day" | "days") && n.fract() == 0.0 => return Some(When::At(Some(Day::Offset(n as i64)), None)),
            [u] if matches!(u.as_str(), "week" | "weeks") && n.fract() == 0.0 => return Some(When::At(Some(Day::Offset(n as i64 * 7)), None)),
            _ => return None,
        };
        return (minutes >= 1.0 && minutes <= 60.0 * 24.0 * 30.0 && minutes.fract() == 0.0).then_some(When::In(minutes as i64));
    }
    if words[0] == "at" {
        // "At 5", "at 5 tomorrow", "at 5 pm on friday".
        if let Some(time) = time(&words[1..]) {
            return Some(When::At(None, Some(time)));
        }
        return (2..words.len()).find_map(|cut| {
            let on = words[cut..].strip_prefix(&["on".to_string()][..]).unwrap_or(&words[cut..]);
            Some(When::At(Some(day(on)?), Some(time(&words[1..cut])?)))
        });
    }
    let on = words[0] == "on";
    let words = if on { &words[1..] } else { words };
    let cut = words.iter().position(|w| w == "at").unwrap_or(words.len());
    let day = day(&words[..cut])?;
    // "Friday" alone may be part of what to do ("ask about Friday"); "on Friday" and "tomorrow" are when.
    if !on && !matches!(day, Day::Offset(_)) || day == Day::Offset(-1) {
        return None;
    }
    let time = if cut < words.len() { Some(time(&words[cut + 1..])?) } else { None };
    Some(When::At(Some(day), time))
}

/// When `said` ("tomorrow at 5", "in 20 minutes") is, by this clock. Without
/// AM or PM: the next such time in waking hours (7 AM to 10 PM), or, on
/// another day, 7 to 11 in the morning and 12 to 6 in the afternoon. None
/// when it names no time, or one that has passed.
pub fn due(said: &str, now: &Now) -> Option<Due> {
    let words: Vec<String> = Words::of(said).low;
    let at_minute = |date: Date, minutes: i64| {
        let date = date.plus(minutes.div_euclid(1440));
        let of_day = minutes.rem_euclid(1440) as u32;
        Due { date, time: Some((of_day / 60, of_day % 60)) }
    };
    let passed = i64::from(now.hour * 60 + now.minute);
    match when(&words)? {
        When::In(minutes) => Some(at_minute(now.date, passed + minutes)),
        When::At(None, Some((h, m, sure))) => {
            let of_day = i64::from(h * 60 + m);
            if sure {
                return Some(at_minute(now.date, if of_day > passed { of_day } else { of_day + 1440 }));
            }
            let waking = |t: &i64| (7 * 60..=22 * 60).contains(&t.rem_euclid(1440));
            let morning = i64::from(h % 12 * 60 + m);
            [morning, morning + 720, morning + 1440, morning + 2160].into_iter().filter(|t| *t > passed).find(waking).map(|t| at_minute(now.date, t))
        }
        When::At(Some(on), time) => {
            let mut date = on.next(now.date)?;
            if matches!(on, Day::Weekday(_)) && date == now.date {
                date = date.plus(7);
            }
            let time = time.map(|(h, m, sure)| if sure || h >= 7 { (h, m) } else { (h + 12, m) });
            let later = date.days() > now.date.days() || time.is_none_or(|(h, m)| i64::from(h * 60 + m) > passed);
            (later && date.days() >= now.date.days()).then_some(Due { date, time })
        }
        When::At(None, None) => None,
    }
}

/* -------------------------------------------------------------- the actions */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    DarkMode(bool),
    Screenshot,
    Lock,
}

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Action::DarkMode(true) => "dark-on",
            Action::DarkMode(false) => "dark-off",
            Action::Screenshot => "screenshot",
            Action::Lock => "lock",
        }
    }

    pub fn parse(id: &str) -> Option<Action> {
        [Action::DarkMode(true), Action::DarkMode(false), Action::Screenshot, Action::Lock].into_iter().find(|a| a.id() == id)
    }
}

/// Dark mode, a screenshot, the lock. `words` are without "the", "my" and the like.
pub(super) fn action(words: &[String]) -> Option<Action> {
    const DARK: &[&str] =
        &["turn on dark mode", "turn dark mode on", "switch to dark mode", "enable dark mode", "dark mode on", "dark mode", "use dark mode", "go to dark mode", "turn off light mode"];
    const LIGHT: &[&str] = &[
        "turn off dark mode",
        "turn dark mode off",
        "switch to light mode",
        "enable light mode",
        "disable dark mode",
        "dark mode off",
        "light mode",
        "use light mode",
        "turn on light mode",
        "turn light mode on",
        "light mode on",
        "go to light mode",
    ];
    const SHOT: &[&str] = &[
        "take screenshot",
        "take screen shot",
        "screenshot",
        "grab screenshot",
        "take screenshot of screen",
        "take screen shot of screen",
        "take screenshot of whole screen",
        "take screenshot of entire screen",
        "screenshot screen",
        "capture screen",
        "take picture of screen",
    ];
    const LOCK: &[&str] = &["lock screen", "lock mac", "lock computer", "lock laptop", "lock up mac"];
    let said = words.join(" ");
    let is = |list: &[&str]| list.contains(&said.as_str());
    if is(DARK) {
        Some(Action::DarkMode(true))
    } else if is(LIGHT) {
        Some(Action::DarkMode(false))
    } else if is(SHOT) {
        Some(Action::Screenshot)
    } else if is(LOCK) {
        Some(Action::Lock)
    } else {
        None
    }
}

/// Pages of System Settings by what people call them, and the name the app
/// opens them by (`open.settings`).
pub const PAGES: &[(&str, &str)] = &[
    ("wifi", "wifi"),
    ("wi-fi", "wifi"),
    ("wireless", "wifi"),
    ("bluetooth", "bluetooth"),
    ("network", "network"),
    ("internet", "network"),
    ("display", "display"),
    ("displays", "display"),
    ("monitor", "display"),
    ("sound", "sound"),
    ("audio", "sound"),
    ("notification", "notification"),
    ("notifications", "notification"),
    ("focus", "focus"),
    ("do not disturb", "focus"),
    ("battery", "battery"),
    ("keyboard", "keyboard"),
    ("mouse", "mouse"),
    ("trackpad", "trackpad"),
    ("privacy", "privacy"),
    ("security", "privacy"),
    ("privacy and security", "privacy"),
    ("accessibility", "accessibility"),
    ("appearance", "appearance"),
    ("wallpaper", "wallpaper"),
    ("dock", "dock"),
    ("software update", "software update"),
    ("date and time", "date"),
    ("language and region", "language"),
    ("language", "language"),
    ("printer", "printer"),
    ("printers", "printer"),
    ("storage", "storage"),
];

/// "Open the Bluetooth settings", "open settings for wifi".
pub(super) fn settings_page(w: &Words) -> Option<&'static str> {
    let verb = w.any_at(0, &["open", "open up", "show me", "go to", "take me to", "pull up", "bring up", "show"])?;
    let from = verb + w.any_at(verb, &["the", "my"]).unwrap_or(0);
    let end = w.len();
    let named = match w.any_at(from, &["settings for", "system settings for", "settings to"]) {
        Some(n) => {
            let at = from + n;
            at + w.any_at(at, &["the", "my"]).unwrap_or(0)..end
        }
        None => from..w.ends_with(end, &["settings", "setting", "preferences", "settings page"]).filter(|at| *at > from)?,
    };
    let said = w.low[named].join(" ");
    PAGES.iter().find(|(name, _)| *name == said).map(|(_, page)| *page)
}

/* ---------------------------------------------------- notes and reminders */

/// The longest note or reminder, in words.
const MAX_WORDS: usize = 60;
/// Words in a reminder that hang it on something other than a time.
const HANGS: &[&str] = &["when", "whenever", "if", "unless", "until", "till", "every", "daily", "weekly", "monthly", "once", "after", "before", "while", "each"];
/// A time that was not understood: no reminder is made at a guess.
const VAGUE: &[&str] = &["tomorrow", "tonight", "later", "weekend", "morning", "evening", "afternoon", "noon", "midnight", "soon", "pm", "am", "o'clock", "minutes", "hour", "hours", "weeks"];

/// "New note saying milk and eggs": what the note says.
pub(super) fn note(w: &Words) -> Option<String> {
    const LEADS: &[&str] = &[
        "new note",
        "make a note",
        "make a new note",
        "create a note",
        "create a new note",
        "start a new note",
        "take a note",
        "add a note",
        "add a new note",
        "new note in notes",
        "make a note in notes",
        "create a note in notes",
        "create a new note in notes",
        "make a new note in notes",
        "add a note in notes",
    ];
    let n = w.any_at(0, LEADS)?;
    let n = n + w.any_at(n, &["saying", "that says", "that reads", "which says", "with", "with the text", "to say"])?;
    let words = &w.low[n.min(w.len())..];
    // "With my shopping list" is something to look for.
    let points = matches!(words.first().map(String::as_str), Some("this" | "that" | "it" | "these" | "those" | "my" | "the" | "what" | "all" | "everything"));
    (!words.is_empty() && words.len() <= MAX_WORDS && !points).then(|| w.said_whole(n))
}

/// "Remind me to call Dad at 5": what to do, and when as it was said.
pub(super) fn reminder(w: &Words) -> Option<(String, Option<String>)> {
    let n = w.any_at(0, &["remind me", "set a reminder", "add a reminder", "create a reminder", "make a reminder", "new reminder", "set me a reminder"])?;
    let end = w.len();
    let to = |at: usize| w.any_at(at, &["to", "that i need to", "that i have to", "about"]);
    let about = |at: usize| w.low.get(at).is_some_and(|word| word == "about");
    let fits = |from: usize, to: usize| from < to && when(&w.low[from..to]).is_some();
    let (from, to, time) = if let Some(used) = to(n) {
        let from = n + used;
        // The time at the end: the longest that reads as one.
        match (from + 1..end).find(|at| fits(*at, end)) {
            Some(at) => (from, at, Some((at, end))),
            None => (from, end, None),
        }
    } else {
        // "Remind me tomorrow at 9 to call Dad", "set a reminder for 5 to ...".
        let at = n + w.any_at(n, &["for"]).filter(|_| fits(n + 1, n + 2) || w.low.get(n + 1).is_some()).unwrap_or(0);
        let cut = (at + 1..end).filter(|cut| to(*cut).is_some()).find(|cut| fits(at, *cut))?;
        (cut + to(cut)?, end, Some((at, cut)))
    };
    let words = &w.low[from..to];
    let points = matches!(words.first().map(String::as_str), Some("this" | "that" | "it" | "these" | "those"));
    let hour = words.windows(2).any(|pair| pair[0] == "at" && number(&pair[1..], 0).is_some());
    let second = words.windows(2).any(|pair| pair[0] == "then" && COMMANDS.contains(&pair[1].as_str()));
    if words.is_empty()
        || words.len() > MAX_WORDS
        || points
        || hour
        || second
        || (about(n) && words.len() < 2)
        || words.iter().any(|word| HANGS.contains(&word.as_str()) || VAGUE.contains(&word.as_str()))
    {
        return None;
    }
    Some((w.said(from, to), time.map(|(a, b)| w.said(a, b))))
}
