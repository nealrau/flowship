//! Scheduled sessions (docs/schedule.md): when a request should run, where,
//! and whether now is a good moment, from the words and plain facts. No model,
//! no clock and no time zone here: times are the wall clock of the person's
//! Mac (`Wall`), and the app turns them into moments.
//!
//! - `parse`: "every weekday at 9 summarize the news" is a rule and a request.
//!   Only words that plainly say when, at the start or the end, count. "Remind
//!   me" and anything with two times in it are left to Flow.
//! - `next`: the next time a rule is due after a given time.
//! - `place`: what needs this Mac (its files, its apps, its screen) and what
//!   can run in the cloud.
//! - `may_run`: power, network and what the person is doing.

/// A moment on the wall clock, to the minute. Ordered by time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wall {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days(y: i32, m: u8, d: u8) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil(z: i64) -> (i32, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((yoe + era * 400 + i64::from(m <= 2)) as i32, m as u8, (doy - (153 * mp + 2) / 5 + 1) as u8)
}

impl Wall {
    /// 0 Sunday to 6 Saturday, as cron counts.
    pub fn weekday(self) -> u8 {
        (days(self.year, self.month, self.day) + 4).rem_euclid(7) as u8
    }

    /// Minutes since 1970-01-01 00:00 on this wall clock.
    pub fn minutes(self) -> i64 {
        days(self.year, self.month, self.day) * 1440 + i64::from(self.hour) * 60 + i64::from(self.minute)
    }

    pub fn from_minutes(total: i64) -> Wall {
        let (year, month, day) = civil(total.div_euclid(1440));
        let m = total.rem_euclid(1440);
        Wall { year, month, day, hour: (m / 60) as u8, minute: (m % 60) as u8 }
    }

    pub fn plus_minutes(self, n: i64) -> Wall {
        Wall::from_minutes(self.minutes() + n)
    }

    fn at(self, t: Clock) -> Wall {
        Wall { hour: t.hour, minute: t.minute, ..self }
    }

    fn plus_days(self, n: i64) -> Wall {
        self.plus_minutes(n * 1440)
    }
}

/// A time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub hour: u8,
    pub minute: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    Once {
        at: Wall,
    },
    /// On these weekdays (0 Sunday to 6 Saturday), each at `at`.
    Weekly {
        days: Vec<u8>,
        at: Clock,
    },
}

const DAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

impl When {
    /// The first time it is due after `now`; None when it never is again.
    pub fn next(&self, now: Wall) -> Option<Wall> {
        match self {
            When::Once { at } => (*at > now).then_some(*at),
            When::Weekly { days, at } => (0..=7).map(|n| now.plus_days(n).at(*at)).find(|t| *t > now && days.contains(&t.weekday())),
        }
    }

    /// The same rule as a cron expression (minute hour day month weekday). A one-time rule names its date; it is taken away after it ran.
    pub fn cron(&self) -> String {
        match self {
            When::Once { at } => format!("{} {} {} {} *", at.minute, at.hour, at.day, at.month),
            When::Weekly { days, at } => {
                let mut days = days.clone();
                days.sort_unstable();
                let list = if days.len() == 7 { "*".to_string() } else { days.iter().map(u8::to_string).collect::<Vec<_>>().join(",") };
                format!("{} {} * * {list}", at.minute, at.hour)
            }
        }
    }

    /// "Weekdays at 9:00 AM", "Tomorrow at 3:30 PM".
    pub fn words(&self, now: Wall) -> String {
        let clock = |h: u8, m: u8| format!("{}:{m:02} {}", if h.is_multiple_of(12) { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
        match self {
            When::Once { at } => {
                let away = days(at.year, at.month, at.day) - days(now.year, now.month, now.day);
                let day = match away {
                    0 => "Today".to_string(),
                    1 => "Tomorrow".to_string(),
                    2..=6 => name(at.weekday()),
                    _ => format!("{}-{:02}-{:02}", at.year, at.month, at.day),
                };
                format!("{day} at {}", clock(at.hour, at.minute))
            }
            When::Weekly { days, at } => {
                let mut sorted = days.clone();
                sorted.sort_unstable();
                let which = match sorted.as_slice() {
                    [0, 1, 2, 3, 4, 5, 6] => "Every day".to_string(),
                    [1, 2, 3, 4, 5] => "Weekdays".to_string(),
                    [0, 6] => "Weekends".to_string(),
                    list => format!("Every {}", list.iter().map(|d| name(*d)).collect::<Vec<_>>().join(", ")),
                };
                format!("{which} at {}", clock(at.hour, at.minute))
            }
        }
    }
}

fn name(day: u8) -> String {
    crate::token::capitalize(DAYS[usize::from(day % 7)])
}

/* ------------------------------------------------------------- the words */

/// Words of one request, lowercased without their punctuation, with where each is in the text.
struct Words<'a> {
    list: Vec<(&'a str, String, usize, usize)>,
}

impl<'a> Words<'a> {
    fn of(text: &'a str) -> Words<'a> {
        let mut list = Vec::new();
        let mut from = None;
        for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
            match (c.is_whitespace(), from) {
                (false, None) => from = Some(i),
                (true, Some(start)) => {
                    let raw = &text[start..i];
                    list.push((raw, raw.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase(), start, i));
                    from = None;
                }
                _ => {}
            }
        }
        Words { list }
    }

    fn get(&self, i: usize) -> &str {
        self.list.get(i).map_or("", |w| w.1.as_str())
    }
}

fn number(w: &str) -> Option<i64> {
    const SMALL: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    w.parse().ok().or_else(|| SMALL.iter().position(|s| *s == w).map(|n| n as i64)).or(match w {
        "a" | "an" => Some(1),
        "fifteen" => Some(15),
        "twenty" => Some(20),
        "thirty" => Some(30),
        "forty-five" => Some(45),
        _ => None,
    })
}

/// A time of day starting at word `i`: the hour as said, its minutes, AM or PM when said, and the words it took.
fn clock(w: &Words, i: usize) -> Option<(Clock, bool, usize)> {
    match w.get(i) {
        "noon" | "midday" => return Some((Clock { hour: 12, minute: 0 }, true, 1)),
        "midnight" => return Some((Clock { hour: 0, minute: 0 }, true, 1)),
        _ => {}
    }
    let raw = w.get(i).replace('.', "");
    let (digits, glued) = raw.strip_suffix("am").map(|d| (d, Some(false))).or_else(|| raw.strip_suffix("pm").map(|d| (d, Some(true)))).unwrap_or((raw.as_str(), None));
    let (hour, minute) = match digits.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        Some(_) => return None,
        None => (number(digits)?, 0),
    };
    let mut took = 1;
    let mut minute = minute;
    if minute == 0 && !digits.contains(':') && glued.is_none() && matches!(w.get(i + 1), "thirty" | "fifteen" | "forty-five") {
        minute = number(w.get(i + 1))?;
        took = 2;
    }
    let half = glued.or_else(|| match w.get(i + took).replace('.', "").as_str() {
        "am" => Some(false),
        "pm" => Some(true),
        _ => None,
    });
    if half.is_some() && glued.is_none() {
        took += 1;
    }
    let part = [("in the morning", false), ("in the afternoon", true), ("in the evening", true), ("at night", true)]
        .iter()
        .find(|(words, _)| words.split(' ').enumerate().all(|(k, x)| w.get(i + took + k) == x));
    let half = half.or(part.map(|(_, pm)| *pm));
    if let Some((words, _)) = part {
        took += words.split(' ').count();
    }
    if w.get(i + took) == "oclock" || w.get(i + took) == "o'clock" {
        took += 1;
    }
    if !(0..60).contains(&minute) {
        return None;
    }
    let hour = match half {
        Some(pm) if (1..=12).contains(&hour) => hour % 12 + if pm { 12 } else { 0 },
        None if (0..24).contains(&hour) => hour,
        _ => return None,
    };
    Some((Clock { hour: hour as u8, minute: minute as u8 }, half.is_some() || hour > 12 || hour == 0, took))
}

/// An hour said without AM or PM, read the way people mean it: 1 to 6 is the afternoon, 7 to 12 as said.
fn usual(t: Clock, sure: bool) -> Clock {
    if !sure && (1..=6).contains(&t.hour) { Clock { hour: t.hour + 12, ..t } } else { t }
}

fn weekday(w: &str) -> Option<u8> {
    let w = w.strip_suffix('s').filter(|s| DAYS.contains(s)).unwrap_or(w);
    DAYS.iter().position(|d| *d == w).map(|d| d as u8)
}

/// The days a repeating rule names, starting at word `i` ("every monday and friday", "weekdays", "daily"), and the words it took.
fn repeating(w: &Words, i: usize) -> Option<(Vec<u8>, usize)> {
    match w.get(i) {
        "daily" => return Some(((0..7).collect(), 1)),
        "weekdays" => return Some(((1..6).collect(), 1)),
        "weekends" => return Some((vec![0, 6], 1)),
        "on" if w.get(i + 1) == "weekdays" => return Some(((1..6).collect(), 2)),
        "on" if w.get(i + 1) == "weekends" => return Some((vec![0, 6], 2)),
        "every" | "each" => {}
        _ => return None,
    }
    Some(match w.get(i + 1) {
        "day" => ((0..7).collect(), 2),
        "weekday" => ((1..6).collect(), 2),
        "weekend" => (vec![0, 6], 2),
        // "every morning at 8": the part of the day is read with the time.
        "morning" | "evening" | "night" | "afternoon" => ((0..7).collect(), 2),
        first => {
            let mut days = vec![weekday(first)?];
            let mut took = 2;
            while let Some(day) = weekday(w.get(i + took)).or_else(|| (w.get(i + took) == "and").then(|| weekday(w.get(i + took + 1))).flatten()) {
                took += if w.get(i + took) == "and" { 2 } else { 1 };
                days.push(day);
            }
            days.sort_unstable();
            days.dedup();
            (days, took)
        }
    })
}

/// A rule starting at word `i`, and the words it took.
fn rule(w: &Words, i: usize, now: Wall) -> Option<(When, usize)> {
    // "in 20 minutes", "in two hours", "in an hour", "in half an hour".
    if w.get(i) == "in" {
        if w.get(i + 1) == "half" && w.get(i + 2) == "an" && w.get(i + 3) == "hour" {
            return Some((When::Once { at: now.plus_minutes(30) }, 4));
        }
        let n = number(w.get(i + 1)).filter(|n| (1..=1000).contains(n))?;
        let unit = match w.get(i + 2) {
            "minute" | "minutes" | "min" | "mins" => 1,
            "hour" | "hours" => 60,
            "day" | "days" => 1440,
            _ => return None,
        };
        return Some((When::Once { at: now.plus_minutes(n * unit) }, 3));
    }
    if let Some((days, took)) = repeating(w, i) {
        let part = w.get(i + took - 1).to_string();
        let mut took = took;
        if w.get(i + took) == "at" {
            took += 1;
        }
        let at = match clock(w, i + took) {
            Some((t, sure, n)) => {
                took += n;
                match part.as_str() {
                    "evening" | "night" | "afternoon" if !sure && t.hour < 12 => Clock { hour: t.hour + 12, ..t },
                    "morning" => t,
                    _ => usual(t, sure),
                }
            }
            None if w.get(i + took - 1) == "at" => return None,
            None => Clock {
                hour: match part.as_str() {
                    "afternoon" => 14,
                    "evening" => 18,
                    "night" => 21,
                    _ => 9,
                },
                minute: 0,
            },
        };
        return Some((When::Weekly { days, at }, took));
    }
    // "tomorrow at 3", "tonight at 11", "on Friday at noon", "at 5pm", "tomorrow morning".
    let mut took = 0;
    let mut day = None;
    let mut part = "";
    match w.get(i) {
        "today" => (day, took) = (Some(0), 1),
        "tomorrow" => (day, took) = (Some(1), 1),
        "tonight" => (day, took, part) = (Some(0), 1, "night"),
        "on" | "this" | "next" if weekday(w.get(i + 1)).is_some() => {
            let target = weekday(w.get(i + 1))?;
            let away = (i64::from(target) - i64::from(now.weekday())).rem_euclid(7);
            (day, took) = (Some(if away == 0 { 7 } else { away }), 2);
        }
        _ => {}
    }
    if day.is_some() && matches!(w.get(i + took), "morning" | "afternoon" | "evening" | "night") {
        part = match w.get(i + took) {
            "morning" => "morning",
            "afternoon" => "afternoon",
            "evening" => "evening",
            _ => "night",
        };
        took += 1;
    }
    let said_at = w.get(i + took) == "at";
    if said_at {
        took += 1;
    }
    let time = if said_at || day.is_some() { clock(w, i + took) } else { None };
    let at = match time {
        Some((t, sure, n)) => {
            took += n;
            match part {
                "afternoon" | "evening" | "night" if !sure && t.hour < 12 => Clock { hour: t.hour + 12, ..t },
                "morning" => t,
                _ => usual(t, sure),
            }
        }
        None if said_at || day.is_none() || part.is_empty() && day.is_some() => return None,
        None => Clock {
            hour: match part {
                "morning" => 9,
                "afternoon" => 14,
                "evening" => 18,
                _ => 21,
            },
            minute: 0,
        },
    };
    let mut when = now.plus_days(day.unwrap_or(0)).at(at);
    if day.is_none() && when <= now {
        when = when.plus_days(1);
    }
    (when > now).then_some((When::Once { at: when }, took))
}

/// A request that says when it should run, and the rest of it: None when it does not, or not plainly.
pub fn parse(request: &str, now: Wall) -> Option<(When, String)> {
    let text = request.trim().trim_end_matches(['.', '!', '?']);
    let w = Words::of(text);
    let n = w.list.len();
    if n < 3 {
        return None;
    }
    let mut start = 0;
    while start < n && matches!(w.get(start), "hey" | "flow" | "please" | "ok" | "okay" | "can" | "could" | "you" | "schedule") {
        start += 1;
    }
    // At the start: "every weekday at 9, summarize the news". Else at the very end: "summarize the news every weekday at 9".
    let found =
        rule(&w, start, now).map(|(when, took)| (when, start, took)).or_else(|| (start + 1..n).find_map(|i| rule(&w, i, now).filter(|(_, took)| i + took == n).map(|(when, took)| (when, i, took))));
    let (when, at, took) = found?;
    let rest = if at == start { text[w.list.get(at + took)?.2..].to_string() } else { text[w.list[start].2..w.list[at - 1].3].to_string() };
    let rest = rest.trim_matches(|c: char| c.is_whitespace() || c == ',').trim();
    let rest = rest.strip_prefix("to ").unwrap_or(rest).trim();
    // "... for tomorrow at noon": the word that led to the time goes with it.
    let rest = [" for", " on", " by", " starting"].iter().find_map(|w| rest.strip_suffix(w)).unwrap_or(rest).trim();
    let left = Words::of(rest);
    // A reminder belongs to Reminders, and a second time in the rest means the words were not plain.
    let first = left.get(0);
    if left.list.len() < 2
        || matches!(first, "remind" | "wake" | "alarm" | "meet" | "i" | "we" | "my" | "is" | "was" | "what" | "if" | "when")
        || (0..left.list.len()).any(|i| rule(&left, i, now).is_some())
    {
        return None;
    }
    Some((when, crate::token::capitalize(rest)))
}

/* --------------------------------------------------------------- where */

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Flow decides from the request (`place`).
    #[default]
    Auto,
    Mac,
    Cloud,
}

/// Words that mean the work is on this Mac: its files, its apps, its accounts, its screen.
const HERE: &[&str] = &[
    "upload",
    "this",
    "these",
    "that",
    "my",
    "our",
    "file",
    "files",
    "folder",
    "desktop",
    "downloads",
    "documents",
    "photo",
    "photos",
    "video",
    "videos",
    "screenshot",
    "open",
    "close",
    "play",
    "click",
    "type",
    "app",
    "window",
    "tab",
    "safari",
    "chrome",
    "finder",
    "notes",
    "mail",
    "email",
    "emails",
    "inbox",
    "calendar",
    "message",
    "messages",
    "text",
    "send",
    "post",
    "reply",
    "slack",
    "discord",
    "music",
    "volume",
    "homework",
    "back",
    "backup",
    "copy",
    "move",
    "rename",
    "print",
    "download",
    "save",
    "log",
    "sign",
    "submit",
    "order",
    "buy",
    "pay",
    "book",
];

/// Where a request can run: in the cloud only when nothing in it needs this Mac.
pub fn place(request: &str) -> Place {
    let w = Words::of(request);
    if w.list.iter().any(|(_, word, _, _)| HERE.contains(&word.as_str())) { Place::Mac } else { Place::Cloud }
}

/* --------------------------------------------------------- is now good? */

/// What the Mac is like when a session is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub on_power: bool,
    /// 0 to 100; None on a Mac with no battery.
    pub battery: Option<u8>,
    pub lid_closed: bool,
    pub online: bool,
    /// The system is hot enough to slow itself down.
    pub hot: bool,
    /// Flow works on something else, or the Mac is in a controlled session.
    pub busy: bool,
}

/// On battery, a session starts only above this.
pub const START_BATTERY: u8 = 30;
/// On battery, a running session stops at this.
pub const STOP_BATTERY: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Battery,
    Hot,
    Network,
    Busy,
}

impl Wait {
    pub fn words(self) -> &'static str {
        match self {
            Wait::Battery => "Waiting for more battery",
            Wait::Hot => "Waiting for the Mac to cool down",
            Wait::Network => "Waiting for the internet",
            Wait::Busy => "Waiting for Flow to finish something else",
        }
    }
}

/// Whether a due session may start now, or what it waits for.
pub fn may_run(m: &Moment) -> Result<(), Wait> {
    if !m.on_power && m.battery.is_some_and(|b| b < START_BATTERY) {
        Err(Wait::Battery)
    } else if m.hot {
        Err(Wait::Hot)
    } else if !m.online {
        Err(Wait::Network)
    } else if m.busy {
        Err(Wait::Busy)
    } else {
        Ok(())
    }
}

/// Whether a running session must stop: the battery is low, or the Mac is hot with its lid closed.
pub fn must_stop(m: &Moment) -> Option<Wait> {
    if !m.on_power && m.battery.is_some_and(|b| b <= STOP_BATTERY) { Some(Wait::Battery) } else { (m.hot && m.lid_closed).then_some(Wait::Hot) }
}

/// How long after its time a session that could not start still runs, in minutes; later it waits for its next time.
pub const LATE: i64 = 6 * 60;

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday, 18 December 2026, 08:30.
    const NOW: Wall = Wall { year: 2026, month: 12, day: 18, hour: 8, minute: 30 };

    fn wall(day: u8, hour: u8, minute: u8) -> Wall {
        Wall { day, hour, minute, ..NOW }
    }

    #[test]
    fn dates_count_right() {
        assert_eq!(NOW.weekday(), 5);
        assert_eq!(Wall { year: 1970, month: 1, day: 1, hour: 0, minute: 0 }.weekday(), 4);
        assert_eq!(Wall { year: 2028, month: 2, day: 28, hour: 23, minute: 30 }.plus_minutes(60), Wall { year: 2028, month: 2, day: 29, hour: 0, minute: 30 });
        assert_eq!(wall(31, 9, 0).plus_days(1), Wall { year: 2027, month: 1, day: 1, hour: 9, minute: 0 });
        for n in (-800_000..800_000).step_by(37) {
            let (y, m, d) = civil(n);
            assert_eq!(days(y, m, d), n);
        }
    }

    #[test]
    fn requests_that_say_when() {
        let weekly = |days: &[u8], hour, minute| When::Weekly { days: days.to_vec(), at: Clock { hour, minute } };
        let once = |at| When::Once { at };
        for (said, when, rest) in [
            ("Every weekday at 9 summarize the tech news", weekly(&[1, 2, 3, 4, 5], 9, 0), "Summarize the tech news"),
            ("every morning at 7:30, write me a short poem", weekly(&[0, 1, 2, 3, 4, 5, 6], 7, 30), "Write me a short poem"),
            ("Upload this video tomorrow at 3", once(wall(19, 15, 0)), "Upload this video"),
            ("upload this video to YouTube tonight at 11", once(wall(18, 23, 0)), "Upload this video to YouTube"),
            ("in 20 minutes upload this video", once(wall(18, 8, 50)), "Upload this video"),
            ("back up my notes every Monday and Thursday at 6pm", weekly(&[1, 4], 18, 0), "Back up my notes"),
            ("Hey Flow, schedule research on solar panels for tomorrow at noon", once(wall(19, 12, 0)), "Research on solar panels"),
            ("at 5 pm export the report", once(wall(18, 17, 0)), "Export the report"),
            ("at 8 am export the report", once(wall(19, 8, 0)), "Export the report"),
            ("check the weather daily at 7 am", weekly(&[0, 1, 2, 3, 4, 5, 6], 7, 0), "Check the weather"),
            ("on Friday at 10 summarize the week", once(wall(25, 10, 0)), "Summarize the week"),
            ("tomorrow morning find three dinner recipes", once(wall(19, 9, 0)), "Find three dinner recipes"),
        ] {
            assert_eq!(parse(said, NOW), Some((when, rest.to_string())), "{said}");
        }
    }

    #[test]
    fn requests_that_do_not() {
        for said in [
            "Summarize the news",
            "what is on my calendar tomorrow at 3",
            "remind me to call Dad at 5",
            "write an email saying I'm free tomorrow at 3 or on Friday at 10",
            "move my meeting to tomorrow",
            "play some jazz",
            "in 1999 what happened",
            "open Safari",
            "every day is a new day",
            "meet me at 5",
            "at 25 summarize the news",
            "",
        ] {
            assert_eq!(parse(said, NOW), None, "{said}");
        }
    }

    #[test]
    fn the_next_time() {
        let weekdays = When::Weekly { days: vec![1, 2, 3, 4, 5], at: Clock { hour: 8, minute: 30 } };
        assert_eq!(weekdays.next(NOW), Some(wall(21, 8, 30)), "due this very minute counts as past: Monday is next");
        assert_eq!(weekdays.next(wall(18, 8, 29)), Some(NOW));
        assert_eq!(When::Weekly { days: vec![5], at: Clock { hour: 8, minute: 0 } }.next(NOW), Some(wall(25, 8, 0)));
        assert_eq!(When::Once { at: wall(18, 8, 0) }.next(NOW), None);
        assert_eq!(weekdays.cron(), "30 8 * * 1,2,3,4,5");
        assert_eq!(When::Once { at: wall(19, 15, 5) }.cron(), "5 15 19 12 *");
        assert_eq!(weekdays.words(NOW), "Weekdays at 8:30 AM");
        assert_eq!(When::Once { at: wall(19, 15, 5) }.words(NOW), "Tomorrow at 3:05 PM");
        assert_eq!(When::Once { at: wall(18, 0, 5) }.words(NOW), "Today at 12:05 AM");
    }

    #[test]
    fn what_needs_this_mac_stays_on_it() {
        for mac in ["Upload this video", "Back up my notes", "Summarize my unread emails", "Open Safari and check the tab", "Send Ashlee the file"] {
            assert_eq!(place(mac), Place::Mac, "{mac}");
        }
        for cloud in ["Summarize the tech news", "Research solar panels and compare three", "Write a short poem about snow"] {
            assert_eq!(place(cloud), Place::Cloud, "{cloud}");
        }
    }

    #[test]
    fn a_session_waits_for_power_heat_network_and_flow() {
        let good = Moment { on_power: false, battery: Some(80), lid_closed: true, online: true, hot: false, busy: false };
        assert_eq!(may_run(&good), Ok(()));
        assert_eq!(may_run(&Moment { battery: Some(29), ..good }), Err(Wait::Battery));
        assert_eq!(may_run(&Moment { battery: Some(5), on_power: true, ..good }), Ok(()), "on power any charge will do");
        assert_eq!(may_run(&Moment { battery: None, ..good }), Ok(()));
        assert_eq!(may_run(&Moment { online: false, ..good }), Err(Wait::Network));
        assert_eq!(may_run(&Moment { hot: true, ..good }), Err(Wait::Hot));
        assert_eq!(may_run(&Moment { busy: true, ..good }), Err(Wait::Busy));
        assert_eq!(must_stop(&Moment { battery: Some(20), ..good }), Some(Wait::Battery));
        assert_eq!(must_stop(&Moment { battery: Some(25), ..good }), None, "it goes on between the two levels");
        assert_eq!(must_stop(&Moment { hot: true, ..good }), Some(Wait::Hot));
        assert_eq!(must_stop(&Moment { hot: true, lid_closed: false, ..good }), None);
    }
}
