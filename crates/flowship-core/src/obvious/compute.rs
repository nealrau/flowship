//! Obvious mode's answers with one certain result, worked out here and never
//! by a model: arithmetic, percentages, tips, splitting a bill, units,
//! dates, the time in another city, and how a word is spelled.
//!
//! `read` takes a request only when every word of it fits. What needs the
//! clock is worked out when the step runs (`Question::answer`), so a request
//! that waited for an OK is still right.

use super::system::{Date, Now, WEEKDAYS, day_word, month};

/// A question with one certain answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Known from the words alone.
    Fixed(String),
    /// How a word is spelled. The app takes it only for a word it knows.
    Spelled(String),
    TimeHere,
    TimeIn {
        city: &'static str,
        zone: &'static str,
    },
    /// The day and the date this many days from now.
    Day(i64),
    Until(Day),
    Since(Day),
    /// What weekday a date falls on; the second value: the last one, not the next ("what day was").
    Weekday(Day, bool),
    Between(Day, Day),
}

/// A day as it is said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    /// Days from today.
    Offset(i64),
    /// A month and a day, with the year when it was said.
    On { month: u32, day: u32, year: Option<i64> },
    /// 0 is Monday.
    Weekday(i64),
}

/* ---------------------------------------------------------------- numbers */

const UNITS: &[&str] =
    &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

fn unit_word(w: &str) -> Option<u32> {
    UNITS.iter().position(|u| *u == w).map(|n| n as u32)
}

fn ten_word(w: &str) -> Option<u32> {
    TENS.iter().position(|t| *t == w).map(|n| (n as u32 + 2) * 10)
}

/// "1,200", "64.50", "3" (no sign and nothing else in it).
fn digits(w: &str) -> Option<f64> {
    let grouped = w.contains(',');
    if grouped {
        let whole = w.split('.').next()?;
        let mut parts = whole.split(',');
        let head = parts.next()?;
        if head.is_empty() || head.len() > 3 || !parts.all(|p| p.len() == 3) {
            return None;
        }
    }
    let plain = w.replace(',', "");
    let ok = plain.chars().all(|c| c.is_ascii_digit() || c == '.') && plain.chars().any(|c| c.is_ascii_digit()) && plain.matches('.').count() <= 1 && plain.len() <= 15;
    if ok { plain.parse().ok() } else { None }
}

/// A number at `at`, as digits or words, and how many words it takes.
pub(super) fn number(words: &[String], at: usize) -> Option<(f64, usize)> {
    let first = words.get(at)?.as_str();
    if let Some(n) = digits(first) {
        let scale = match words.get(at + 1).map(String::as_str) {
            Some("hundred") => 1e2,
            Some("thousand") => 1e3,
            Some("million") => 1e6,
            Some("billion") => 1e9,
            _ => return Some((n, 1)),
        };
        return Some((n * scale, 2));
    }
    let (mut total, mut group, mut i, mut last) = (0.0f64, 0.0f64, at, 0u32);
    // What the last word allows next: after "twenty" a unit, after "five" only a scale.
    while let Some(w) = words.get(i).map(String::as_str) {
        if let Some(n) = unit_word(w) {
            let fits = match last {
                0 => true,
                10..=99 if last.is_multiple_of(10) && last >= 20 => (1..=9).contains(&n),
                100 => n > 0,
                _ => false,
            };
            if !fits {
                break;
            }
            group += f64::from(n);
            last = if n == 0 { 1 } else { n };
        } else if let Some(n) = ten_word(w) {
            if last != 0 && last != 100 {
                break;
            }
            group += f64::from(n);
            last = n;
        } else if w == "hundred" && i > at && group > 0.0 && group < 100.0 {
            group *= 100.0;
            last = 100;
        } else if let Some(scale) = [("thousand", 1e3), ("million", 1e6), ("billion", 1e9)].iter().find(|(name, _)| *name == w).map(|(_, n)| *n)
            && i > at
            && group > 0.0
        {
            total += group * scale;
            group = 0.0;
            last = 100;
        } else if w == "and" && last == 100 && words.get(i + 1).is_some_and(|next| unit_word(next).is_some() || ten_word(next).is_some()) {
            // "One hundred and twenty".
        } else {
            break;
        }
        i += 1;
    }
    if i == at {
        return None;
    }
    let mut n = total + group;
    // "Three point one four".
    if words.get(i).is_some_and(|w| w == "point") {
        let (mut place, mut j) = (0.1, i + 1);
        while let Some(digit) = words.get(j).and_then(|w| unit_word(w)).filter(|d| *d <= 9) {
            n += f64::from(digit) * place;
            place /= 10.0;
            j += 1;
        }
        if j == i + 1 {
            return None;
        }
        i = j;
    }
    Some((n, i - at))
}

/// A number as a person writes it: "1,234", "0.3", at most four decimals.
pub(super) fn shown(n: f64) -> String {
    let rounded = if n.abs() >= 0.01 || n == 0.0 { format!("{n:.4}") } else { format!("{n:.8}") };
    let trimmed = if rounded.contains('.') { rounded.trim_end_matches('0').trim_end_matches('.') } else { &rounded };
    grouped(if trimmed == "-0" { "0" } else { trimmed })
}

fn money(n: f64) -> String {
    format!("${}", grouped(&format!("{n:.2}")))
}

fn grouped(n: &str) -> String {
    let (sign, n) = n.strip_prefix('-').map_or(("", n), |rest| ("-", rest));
    let (whole, part) = n.split_once('.').map_or((n, None), |(w, p)| (w, Some(p)));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    match part {
        Some(part) => format!("{sign}{out}.{part}"),
        None => format!("{sign}{out}"),
    }
}

/// Whether `shown` dropped some of the number.
fn inexact(n: f64) -> bool {
    shown(n).replace(',', "").parse::<f64>().is_ok_and(|s| (s - n).abs() > n.abs().max(1.0) * 1e-10)
}

/* ------------------------------------------------------------------ words */

/// The request as small words: signs stand alone, "$64.50" is "64.50" with
/// the money noted, "15%" is "15 percent".
struct Asked {
    words: Vec<String>,
    money: bool,
}

fn asked(text: &str) -> Asked {
    let lower = text.to_lowercase().replace('\u{2019}', "'");
    let chars: Vec<char> = lower.trim().trim_end_matches(['?', '.', '!', ' ']).chars().collect();
    let mut out = String::new();
    let mut money = false;
    for (i, &c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i + 1).copied();
        let by_number = before.is_some_and(|b| b.is_ascii_digit() || b == ')' || b == ' ') && after.is_some_and(|a| a.is_ascii_digit() || a == '(' || a == ' ');
        match c {
            '$' => money = true,
            '%' => out.push_str(" percent "),
            '+' | '*' | '/' | '=' | '(' | ')' | '^' | '\u{00d7}' | '\u{00f7}' => out.push_str(&format!(" {c} ")),
            '-' if by_number => out.push_str(" - "),
            // "Twenty-five".
            '-' => out.push(' '),
            ',' if before.is_some_and(|b| b.is_ascii_digit()) && after.is_some_and(|a| a.is_ascii_digit()) => out.push(c),
            ',' | '?' | '!' | '"' | '\u{201c}' | '\u{201d}' | ':' | ';' => out.push(' '),
            _ => out.push(c),
        }
    }
    let mut words: Vec<String> = out.split_whitespace().map(str::to_string).collect();
    let before = words.len();
    words.retain(|w| !matches!(w.as_str(), "dollars" | "dollar" | "bucks"));
    Asked { money: money || words.len() < before, words }
}

/// How many words `phrase` takes at `at`.
fn has(words: &[String], at: usize, phrase: &str) -> Option<usize> {
    let want: Vec<&str> = phrase.split(' ').collect();
    words.get(at..at + want.len()).is_some_and(|got| got.iter().zip(&want).all(|(a, b)| a == b)).then_some(want.len())
}

fn any(words: &[String], at: usize, phrases: &[&str]) -> Option<usize> {
    phrases.iter().filter_map(|p| has(words, at, p)).max()
}

/// The words after the longest of `leads`, when they start with one.
fn after<'a>(words: &'a [String], leads: &[&str]) -> Option<&'a [String]> {
    any(words, 0, leads).map(|n| &words[n..])
}

/// The words before the longest of `tails`.
fn before<'a>(words: &'a [String], tails: &[&str]) -> &'a [String] {
    let cut = tails.iter().map(|t| t.split(' ').count()).zip(tails).filter(|(n, t)| *n < words.len() && has(words, words.len() - n, t).is_some()).map(|(n, _)| n).max().unwrap_or(0);
    &words[..words.len() - cut]
}

const WHAT: &[&str] = &["what's", "whats", "what is", "what are", "how much is", "how much are", "calculate", "compute", "work out", "figure out", "tell me what", "tell me"];

/// The question a request asks, when all of it fits.
pub fn read(text: &str) -> Option<Question> {
    if text.chars().count() > 120 {
        return None;
    }
    let Asked { words, money } = asked(text);
    if words.len() < 2 {
        return None;
    }
    let rest = after(&words, WHAT).unwrap_or(&words);
    spelled(&words)
        .or_else(|| clock(&words, rest))
        .or_else(|| dates(&words, rest))
        .or_else(|| percent(rest, money).map(Question::Fixed))
        .or_else(|| split_bill(rest).map(Question::Fixed))
        .or_else(|| units(&words, rest, money).map(Question::Fixed))
        .or_else(|| sum(rest, money).map(Question::Fixed))
}

impl Question {
    /// The IANA name of the zone whose clock the answer needs, when it is not this computer's.
    pub fn zone(&self) -> Option<&'static str> {
        match self {
            Question::TimeIn { zone, .. } => Some(zone),
            _ => None,
        }
    }

    /// The answer in one short sentence. `here` is this computer's clock and
    /// `there` the clock in `zone`. None when it has none (a date that does
    /// not exist).
    pub fn answer(&self, here: &Now, there: Option<&Now>) -> Option<String> {
        let today = here.date;
        Some(match self {
            Question::Fixed(text) => text.clone(),
            Question::Spelled(word) => format!("{word}: {}", word.chars().map(String::from).collect::<Vec<_>>().join(" ")),
            Question::TimeHere => format!("It's {}.", here.clock()),
            Question::TimeIn { city, .. } => {
                let there = there?;
                let day = match there.date.days() - today.days() {
                    0 => String::new(),
                    1 => " tomorrow".into(),
                    -1 => " yesterday".into(),
                    _ => return None,
                };
                format!("It's {}{day} in {city}.", there.clock())
            }
            Question::Day(0) => format!("Today is {}.", today.full()),
            Question::Day(n) => match *n {
                1 => format!("Tomorrow is {}.", today.plus(1).full()),
                -1 => format!("Yesterday was {}.", today.plus(-1).full()),
                n if n > 0 => format!("{} from today is {}.", days(n), today.plus(n).full()),
                n => format!("{} ago was {}.", days(-n), today.plus(n).full()),
            },
            Question::Until(day) => {
                let date = day.next(today)?;
                match date.days() - today.days() {
                    0 => "That's today.".into(),
                    n if n > 0 => format!("{} until {}.", days(n), date.full()),
                    n => format!("{} was {} ago.", date.full(), days(-n)),
                }
            }
            Question::Since(day) => {
                let date = day.last(today)?;
                match today.days() - date.days() {
                    0 => "That's today.".into(),
                    n if n > 0 => format!("{} since {}.", days(n), date.full()),
                    _ => return None,
                }
            }
            Question::Weekday(day, past) => {
                let date = if *past { day.last(today)? } else { day.next(today)? };
                let verb = if date.days() < today.days() { "was" } else { "is" };
                format!("{} {verb} a {}.", date.plain(), WEEKDAYS[date.weekday() as usize])
            }
            Question::Between(a, b) => {
                let from = a.next(today)?;
                // The second date is the first one after it.
                let to = match b {
                    Day::On { year: None, .. } => b.next(from)?,
                    _ => b.next(today)?,
                };
                format!("{} from {} to {}.", days((to.days() - from.days()).abs()), from.plain(), to.plain())
            }
        })
    }
}

fn days(n: i64) -> String {
    if n == 1 { "1 day".into() } else { format!("{} days", grouped(&n.to_string())) }
}

/* --------------------------------------------------------------- spelling */

fn spelled(words: &[String]) -> Option<Question> {
    const LEADS: &[&str] = &["how do you spell", "how do i spell", "how to spell", "spell", "spell out", "spell the word", "how do you spell the word", "can you spell"];
    let word = match after(words, LEADS) {
        Some([word]) => word,
        _ => match words {
            [how, is, word, spelled] if how == "how" && is == "is" && matches!(spelled.as_str(), "spelled" | "spelt") => word,
            _ => return None,
        },
    };
    // "Spell check", "spell it out": not a word to spell.
    let points = ["it", "this", "that", "check", "checker", "my", "your", "out", "them", "these", "correctly", "something"].contains(&word.as_str());
    (!points && (2..=24).contains(&word.chars().count()) && word.chars().all(char::is_alphabetic)).then(|| Question::Spelled(word.clone()))
}

/* --------------------------------------------------------------- the time */

/// Cities people ask the time of, with their IANA zones. A name two big
/// cities share in different zones is left out.
const CITIES: &[(&str, &str)] = &[
    ("Abu Dhabi", "Asia/Dubai"),
    ("Amsterdam", "Europe/Amsterdam"),
    ("Anchorage", "America/Anchorage"),
    ("Athens", "Europe/Athens"),
    ("Atlanta", "America/New_York"),
    ("Auckland", "Pacific/Auckland"),
    ("Austin", "America/Chicago"),
    ("Bangalore", "Asia/Kolkata"),
    ("Bangkok", "Asia/Bangkok"),
    ("Barcelona", "Europe/Madrid"),
    ("Beijing", "Asia/Shanghai"),
    ("Berlin", "Europe/Berlin"),
    ("Bogota", "America/Bogota"),
    ("Boston", "America/New_York"),
    ("Brisbane", "Australia/Brisbane"),
    ("Brussels", "Europe/Brussels"),
    ("Budapest", "Europe/Budapest"),
    ("Buenos Aires", "America/Argentina/Buenos_Aires"),
    ("Cairo", "Africa/Cairo"),
    ("Cape Town", "Africa/Johannesburg"),
    ("Chicago", "America/Chicago"),
    ("Copenhagen", "Europe/Copenhagen"),
    ("Dallas", "America/Chicago"),
    ("Delhi", "Asia/Kolkata"),
    ("Denver", "America/Denver"),
    ("Detroit", "America/Detroit"),
    ("Dubai", "Asia/Dubai"),
    ("Dublin", "Europe/Dublin"),
    ("Edinburgh", "Europe/London"),
    ("Frankfurt", "Europe/Berlin"),
    ("Geneva", "Europe/Zurich"),
    ("Hanoi", "Asia/Ho_Chi_Minh"),
    ("Helsinki", "Europe/Helsinki"),
    ("Hong Kong", "Asia/Hong_Kong"),
    ("Honolulu", "Pacific/Honolulu"),
    ("Houston", "America/Chicago"),
    ("Istanbul", "Europe/Istanbul"),
    ("Jakarta", "Asia/Jakarta"),
    ("Jerusalem", "Asia/Jerusalem"),
    ("Johannesburg", "Africa/Johannesburg"),
    ("Karachi", "Asia/Karachi"),
    ("Kathmandu", "Asia/Kathmandu"),
    ("Kuala Lumpur", "Asia/Kuala_Lumpur"),
    ("Kyoto", "Asia/Tokyo"),
    ("Lagos", "Africa/Lagos"),
    ("Las Vegas", "America/Los_Angeles"),
    ("Lima", "America/Lima"),
    ("Lisbon", "Europe/Lisbon"),
    ("London", "Europe/London"),
    ("Los Angeles", "America/Los_Angeles"),
    ("LA", "America/Los_Angeles"),
    ("Madrid", "Europe/Madrid"),
    ("Manila", "Asia/Manila"),
    ("Melbourne", "Australia/Melbourne"),
    ("Mexico City", "America/Mexico_City"),
    ("Miami", "America/New_York"),
    ("Milan", "Europe/Rome"),
    ("Minneapolis", "America/Chicago"),
    ("Montreal", "America/Toronto"),
    ("Moscow", "Europe/Moscow"),
    ("Mumbai", "Asia/Kolkata"),
    ("Munich", "Europe/Berlin"),
    ("Nairobi", "Africa/Nairobi"),
    ("New Delhi", "Asia/Kolkata"),
    ("New Orleans", "America/Chicago"),
    ("New York", "America/New_York"),
    ("New York City", "America/New_York"),
    ("Osaka", "Asia/Tokyo"),
    ("Oslo", "Europe/Oslo"),
    ("Paris", "Europe/Paris"),
    ("Perth", "Australia/Perth"),
    ("Philadelphia", "America/New_York"),
    ("Phoenix", "America/Phoenix"),
    ("Prague", "Europe/Prague"),
    ("Reykjavik", "Atlantic/Reykjavik"),
    ("Rio de Janeiro", "America/Sao_Paulo"),
    ("Riyadh", "Asia/Riyadh"),
    ("Rome", "Europe/Rome"),
    ("San Diego", "America/Los_Angeles"),
    ("San Francisco", "America/Los_Angeles"),
    ("Sao Paulo", "America/Sao_Paulo"),
    ("Seattle", "America/Los_Angeles"),
    ("Seoul", "Asia/Seoul"),
    ("Shanghai", "Asia/Shanghai"),
    ("Singapore", "Asia/Singapore"),
    ("Stockholm", "Europe/Stockholm"),
    ("Sydney", "Australia/Sydney"),
    ("Taipei", "Asia/Taipei"),
    ("Tel Aviv", "Asia/Jerusalem"),
    ("Tokyo", "Asia/Tokyo"),
    ("Toronto", "America/Toronto"),
    ("Vancouver", "America/Vancouver"),
    ("Vienna", "Europe/Vienna"),
    ("Warsaw", "Europe/Warsaw"),
    ("Washington DC", "America/New_York"),
    ("Zurich", "Europe/Zurich"),
    // Countries with one time zone.
    ("England", "Europe/London"),
    ("France", "Europe/Paris"),
    ("Germany", "Europe/Berlin"),
    ("Hawaii", "Pacific/Honolulu"),
    ("India", "Asia/Kolkata"),
    ("Ireland", "Europe/Dublin"),
    ("Italy", "Europe/Rome"),
    ("Japan", "Asia/Tokyo"),
    ("Korea", "Asia/Seoul"),
    ("South Korea", "Asia/Seoul"),
];

fn clock(words: &[String], rest: &[String]) -> Option<Question> {
    const NOW: &[&str] = &["now", "right now", "currently", "at the moment"];
    let asks = after(words, &["what time is it", "what time it is", "tell me what time it is", "tell me the time"])
        .or_else(|| after(rest, &["the time", "the current time", "the local time", "current time", "time"]))?;
    let asks = before(asks, NOW);
    if asks.is_empty() || any(asks, 0, NOW) == Some(asks.len()) {
        // "Time" alone says too little.
        return (words.len() > 1).then_some(Question::TimeHere);
    }
    let place = asks.strip_prefix(&["in".to_string()][..])?.join(" ");
    CITIES.iter().find(|(city, _)| city.eq_ignore_ascii_case(&place)).map(|(city, zone)| Question::TimeIn { city, zone })
}

/* ------------------------------------------------------------------ dates */

/// Days everyone means the same date by.
const HOLIDAYS: &[(&str, u32, u32)] = &[
    ("christmas", 12, 25),
    ("christmas day", 12, 25),
    ("christmas eve", 12, 24),
    ("new year's eve", 12, 31),
    ("new year's day", 1, 1),
    ("new year's", 1, 1),
    ("new years", 1, 1),
    ("the new year", 1, 1),
    ("valentine's day", 2, 14),
    ("valentines day", 2, 14),
    ("st patrick's day", 3, 17),
    ("april fools day", 4, 1),
    ("april fools' day", 4, 1),
    ("independence day", 7, 4),
    ("halloween", 10, 31),
];

impl Day {
    /// The next day this names, today included; the day itself when its year was said.
    pub fn next(self, today: Date) -> Option<Date> {
        match self {
            Day::Offset(n) => Some(today.plus(n)),
            Day::Weekday(want) => Some(today.plus((want - today.weekday()).rem_euclid(7))),
            Day::On { month, day, year: Some(year) } => Date::new(year, month, day),
            Day::On { month, day, year: None } => (today.year..=today.year + 8).filter_map(|y| Date::new(y, month, day)).find(|d| d.days() >= today.days()),
        }
    }

    /// The last day this names, today included.
    pub fn last(self, today: Date) -> Option<Date> {
        match self {
            Day::Weekday(want) => Some(today.plus(-(today.weekday() - want).rem_euclid(7))),
            Day::On { month, day, year: None } => (today.year - 8..=today.year).rev().filter_map(|y| Date::new(y, month, day)).find(|d| d.days() <= today.days()),
            other => other.next(today),
        }
    }
}

/// The words as one day: "march 3", "the 3rd of march 2027", "christmas", "friday", "tomorrow".
pub(super) fn day(words: &[String]) -> Option<Day> {
    let said = words.join(" ").replace('.', "");
    if let Some((_, month, day)) = HOLIDAYS.iter().find(|(name, _, _)| *name == said) {
        return Some(Day::On { month: *month, day: *day, year: None });
    }
    match said.as_str() {
        "today" => return Some(Day::Offset(0)),
        "tomorrow" => return Some(Day::Offset(1)),
        "yesterday" => return Some(Day::Offset(-1)),
        _ => {}
    }
    if let [word] = words {
        return WEEKDAYS.iter().position(|d| d.eq_ignore_ascii_case(word)).map(|n| Day::Weekday(n as i64));
    }
    let words = words.strip_prefix(&["the".to_string()][..]).unwrap_or(words);
    let (mut words, mut year) = (words, None);
    if let Some((last, rest)) = words.split_last()
        && rest.len() >= 2
        && last.len() == 4
        && let Ok(y) = last.parse::<i64>()
        && (1900..=2200).contains(&y)
    {
        (words, year) = (rest, Some(y));
    }
    let (named, dayed) = match words {
        [m, d @ ..] if month(m).is_some() => (month(m)?, d),
        [d @ .., of, m] if of == "of" => (month(m)?, d),
        _ => return None,
    };
    let day = day_word(dayed)?;
    // The day exists in some year (February 29 does, February 30 does not).
    Date::new(year.unwrap_or(2024), named, day)?;
    Some(Day::On { month: named, day, year })
}

/// "45 days", "3 weeks", "a week", as days.
fn span(words: &[String]) -> Option<i64> {
    let (n, used) = if words.first().is_some_and(|w| w == "a" || w == "one") { (1.0, 1) } else { number(words, 0)? };
    let per = match words.get(used..)? {
        [unit] if matches!(unit.as_str(), "day" | "days") => 1,
        [unit] if matches!(unit.as_str(), "week" | "weeks") => 7,
        _ => return None,
    };
    (n.fract() == 0.0 && (1.0..=40_000.0).contains(&n)).then_some(n as i64 * per)
}

fn dates(words: &[String], rest: &[String]) -> Option<Question> {
    if let Some(to) = after(
        words,
        &[
            "how many days until",
            "how many days till",
            "how many days are there until",
            "how many days is it until",
            "how many more days until",
            "how long until",
            "how long till",
            "how many days to",
            "days until",
        ],
    ) {
        return day(before(to, &["this year"])).filter(|d| *d != Day::Offset(-1)).map(Question::Until);
    }
    if let Some(from) = after(words, &["how many days since", "how many days has it been since", "how long since", "how long has it been since"]) {
        return day(from).filter(|d| *d != Day::Offset(1)).map(Question::Since);
    }
    if let Some(between) = after(words, &["how many days between", "how many days are between", "how many days are there between", "how many days from"]) {
        let cut = between.iter().position(|w| w == "and" || w == "to" || w == "until")?;
        return Some(Question::Between(day(&between[..cut])?, day(&between[cut + 1..])?));
    }
    const TODAY: &[&str] = &["the date", "today's date", "the date today", "today", "the day today", "the day"];
    if any(rest, 0, TODAY) == Some(rest.len()) && rest.len() < words.len() {
        return Some(Question::Day(0));
    }
    // "What day is it", "what day is tomorrow", "what's the date in 45 days", "what's 3 weeks from today".
    const ASK_DAY: &[&str] = &["what day is it", "what day is", "what date is it", "what date is", "what day of the week is it", "what day of the week is", "what day will it be", "what day will"];
    let offset = |said: &[String]| -> Option<i64> {
        if let Some(n) = said.strip_prefix(&["in".to_string()][..]).and_then(span) {
            return Some(n);
        }
        let ahead = before(said, &["from now", "from today"]);
        if ahead.len() < said.len() {
            return span(ahead);
        }
        let ago = before(said, &["ago"]);
        if ago.len() < said.len() { span(ago).map(|n| -n) } else { None }
    };
    if let Some(said) = after(words, ASK_DAY) {
        if said.is_empty() {
            return Some(Question::Day(0));
        }
        if let Some(n) = offset(said) {
            return Some(Question::Day(n));
        }
        let said = before(said, &["this year", "on", "fall on", "be"]);
        return match day(said)? {
            Day::Offset(n) => Some(Question::Day(n)),
            Day::Weekday(_) => None,
            on => Some(Question::Weekday(on, false)),
        };
    }
    if let Some(said) = after(words, &["what day was", "what day of the week was", "what day was it on"]) {
        return match day(said)? {
            Day::Offset(n) if n <= 0 => Some(Question::Day(n)),
            on @ Day::On { .. } => Some(Question::Weekday(on, true)),
            _ => None,
        };
    }
    if let Some(said) = after(words, &["what day does", "what day of the week does"]) {
        let said = before(said, &["fall on", "fall on this year", "fall", "land on"]);
        return day(said).filter(|d| matches!(d, Day::On { .. })).map(|d| Question::Weekday(d, false));
    }
    if rest.len() < words.len() {
        let said = after(rest, &["the date", "the day"]).unwrap_or(rest);
        return offset(said).map(Question::Day);
    }
    None
}

/* ------------------------------------------------------------ percentages */

fn amount(words: &[String]) -> Option<f64> {
    number(words, 0).filter(|(_, n)| *n == words.len()).map(|(n, _)| n)
}

fn percent(rest: &[String], money_said: bool) -> Option<String> {
    let show = |n: f64| if money_said { money(n) } else { shown(n) };
    // "Twelve is what percent of 80", "what percent of 80 is 12".
    if let Some(at) = rest.windows(4).position(|w| w[0] == "is" && w[1] == "what" && matches!(w[2].as_str(), "percent" | "percentage") && w[3] == "of") {
        return share(amount(&rest[..at])?, amount(&rest[at + 4..])?, &show);
    }
    if let Some(of) = after(rest, &["what percent of", "what percentage of", "percent of"])
        && let Some(is) = of.iter().position(|w| w == "is")
    {
        return share(amount(&of[is + 1..])?, amount(&of[..is])?, &show);
    }
    let rest = after(rest, &["a", "the"]).unwrap_or(rest);
    // "Tip 20 percent on 64.50".
    let (tip_first, rest) = match after(rest, &["tip", "tip of"]) {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let (p, n) = number(rest, 0)?;
    let rest = after(&rest[n..], &["percent"])?;
    if !(0.0..=1000.0).contains(&p) {
        return None;
    }
    let tip = after(rest, &["tip on", "tip for", "gratuity on"]).or_else(|| if tip_first { after(rest, &["on", "for"]) } else { None });
    if let Some(on) = tip {
        let on = amount(after(on, &["a", "the"]).unwrap_or(on))?;
        let tip = (on * p).round() / 100.0;
        // "An 18% tip", "an 8% tip", "an 11% tip".
        let an = if matches!(p.trunc() as i64, 8 | 11 | 18 | 80..=89) { "An" } else { "A" };
        return Some(format!("{an} {}% tip on {} is {}, so {} in all.", shown(p), money(on), money(tip), money(on + tip)));
    }
    if let Some(of) = after(rest, &["of"]) {
        let of = amount(of)?;
        return Some(format!("{}% of {} is {}.", shown(p), show(of), show(of * p / 100.0)));
    }
    let off = amount(after(rest, &["off", "off of"])?)?;
    Some(format!("{}% off {} is {}.", shown(p), show(off), show(off * (1.0 - p / 100.0))))
}

fn share(part: f64, whole: f64, show: &dyn Fn(f64) -> String) -> Option<String> {
    if whole == 0.0 {
        return None;
    }
    let p = part / whole * 100.0;
    Some(format!("{} is {}{}% of {}.", show(part), if inexact(p) { "about " } else { "" }, shown(p), show(whole)))
}

/// "Split 84 four ways", "split $84 between 3 people with a 20 percent tip".
fn split_bill(rest: &[String]) -> Option<String> {
    let rest = after(rest, &["split", "divide"])?;
    let rest = after(rest, &["a bill of", "the bill of"]).unwrap_or(rest);
    let (total, n) = number(rest, 0)?;
    let rest = &rest[n..];
    let (between, rest) = match after(rest, &["between", "among", "by", "with"]) {
        Some(rest) => (true, rest),
        None => (false, after(rest, &["bill"]).unwrap_or(rest)),
    };
    let (people, n) = number(rest, 0)?;
    let rest = &rest[n..];
    let rest = after(rest, &["ways", "way", "people", "of us", "friends"]).or_else(|| if between { Some(rest) } else { None })?;
    if people.fract() != 0.0 || !(2.0..=100.0).contains(&people) {
        return None;
    }
    if rest.is_empty() {
        return Some(format!("{} each for {} people.", money(total / people), shown(people)));
    }
    let rest = after(rest, &["with a", "with", "plus a", "plus", "and a", "including a"])?;
    let (p, n) = number(rest, 0)?;
    (has(rest, n, "percent tip") == Some(rest.len() - n) && (0.0..=100.0).contains(&p)).then(|| {
        let all = total * (1.0 + p / 100.0);
        format!("{} each for {} people, with a {}% tip ({} in all).", money(all / people), shown(people), shown(p), money(all))
    })
}

/* ------------------------------------------------------------------ units */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Length,
    Mass,
    Volume,
    Speed,
    Time,
    Data,
    Area,
}

struct Unit {
    kind: Kind,
    one: &'static str,
    many: &'static str,
    also: &'static [&'static str],
    /// In the kind's base unit: meter, gram, liter, meter per second, second, byte, square meter.
    is: f64,
}

const fn unit(kind: Kind, one: &'static str, many: &'static str, also: &'static [&'static str], is: f64) -> Unit {
    Unit { kind, one, many, also, is }
}

/// US measures where the name is shared (gallon, cup).
const MEASURES: &[Unit] = &[
    unit(Kind::Length, "millimeter", "millimeters", &["mm", "millimetre", "millimetres"], 0.001),
    unit(Kind::Length, "centimeter", "centimeters", &["cm", "centimetre", "centimetres"], 0.01),
    unit(Kind::Length, "meter", "meters", &["m", "metre", "metres"], 1.0),
    unit(Kind::Length, "kilometer", "kilometers", &["km", "kilometre", "kilometres", "kms"], 1000.0),
    unit(Kind::Length, "inch", "inches", &["in"], 0.0254),
    unit(Kind::Length, "foot", "feet", &["ft"], 0.3048),
    unit(Kind::Length, "yard", "yards", &["yd", "yds"], 0.9144),
    unit(Kind::Length, "mile", "miles", &["mi"], 1609.344),
    unit(Kind::Mass, "milligram", "milligrams", &["mg"], 0.001),
    unit(Kind::Mass, "gram", "grams", &["g"], 1.0),
    unit(Kind::Mass, "kilogram", "kilograms", &["kg", "kilo", "kilos", "kgs"], 1000.0),
    unit(Kind::Mass, "ounce", "ounces", &["oz"], 28.349_523_125),
    unit(Kind::Mass, "pound", "pounds", &["lb", "lbs"], 453.592_37),
    unit(Kind::Volume, "milliliter", "milliliters", &["ml", "millilitre", "millilitres"], 0.001),
    unit(Kind::Volume, "liter", "liters", &["l", "litre", "litres"], 1.0),
    unit(Kind::Volume, "teaspoon", "teaspoons", &["tsp"], 0.004_928_921_593_75),
    unit(Kind::Volume, "tablespoon", "tablespoons", &["tbsp"], 0.014_786_764_781_25),
    unit(Kind::Volume, "fluid ounce", "fluid ounces", &["fl oz"], 0.029_573_529_562_5),
    unit(Kind::Volume, "cup", "cups", &[], 0.236_588_236_5),
    unit(Kind::Volume, "pint", "pints", &[], 0.473_176_473),
    unit(Kind::Volume, "quart", "quarts", &[], 0.946_352_946),
    unit(Kind::Volume, "gallon", "gallons", &[], 3.785_411_784),
    unit(Kind::Speed, "mile per hour", "miles per hour", &["mph"], 0.447_04),
    unit(Kind::Speed, "kilometer per hour", "kilometers per hour", &["kph", "kmh", "km/h"], 1000.0 / 3600.0),
    unit(Kind::Time, "second", "seconds", &["sec", "secs"], 1.0),
    unit(Kind::Time, "minute", "minutes", &["min", "mins"], 60.0),
    unit(Kind::Time, "hour", "hours", &["hr", "hrs"], 3600.0),
    unit(Kind::Time, "day", "days", &[], 86_400.0),
    unit(Kind::Time, "week", "weeks", &[], 604_800.0),
    unit(Kind::Data, "kilobyte", "kilobytes", &["kb"], 1e3),
    unit(Kind::Data, "megabyte", "megabytes", &["mb", "megs"], 1e6),
    unit(Kind::Data, "gigabyte", "gigabytes", &["gb", "gigs"], 1e9),
    unit(Kind::Data, "terabyte", "terabytes", &["tb"], 1e12),
    unit(Kind::Area, "square foot", "square feet", &["sq ft"], 0.092_903_04),
    unit(Kind::Area, "square meter", "square meters", &["square metres", "sq m"], 1.0),
    unit(Kind::Area, "acre", "acres", &[], 4_046.856_422_4),
    unit(Kind::Area, "hectare", "hectares", &[], 10_000.0),
];

/// The longest unit at `at`, and how many words it takes.
fn unit_at(words: &[String], at: usize) -> Option<(&'static Unit, usize)> {
    MEASURES.iter().flat_map(|u| [u.one, u.many].into_iter().chain(u.also.iter().copied()).filter_map(move |name| has(words, at, name).map(|n| (u, n)))).max_by_key(|(_, n)| *n)
}

fn measure(words: &[String]) -> Option<&'static Unit> {
    unit_at(words, 0).filter(|(_, n)| *n == words.len()).map(|(u, _)| u)
}

/// "Fahrenheit" or "Celsius".
fn degrees(words: &[String]) -> Option<bool> {
    let words = after(words, &["degrees", "degree"]).unwrap_or(words);
    match words {
        [w] if matches!(w.as_str(), "fahrenheit" | "f") => Some(true),
        [w] if matches!(w.as_str(), "celsius" | "centigrade" | "c") => Some(false),
        _ => None,
    }
}

fn units(words: &[String], rest: &[String], money_said: bool) -> Option<String> {
    if money_said {
        return None;
    }
    // "How many cups are in a gallon", "how many feet is 3 meters".
    if let Some(many) = after(words, &["how many"]) {
        let (to, n) = unit_at(many, 0)?;
        let from = after(&many[n..], &["are there in", "are in", "is in", "in", "is", "are", "make", "makes"])?;
        return convert(from, to);
    }
    let rest = after(rest, &["convert", "change"]).unwrap_or(rest);
    let cut = rest.iter().enumerate().skip(1).filter(|(i, w)| matches!(w.as_str(), "to" | "in" | "into") && *i + 1 < rest.len()).map(|(i, _)| i).last()?;
    let (from, to) = (&rest[..cut], &rest[cut + 1..]);
    if let Some(to_f) = degrees(to) {
        let minus = after(from, &["minus", "negative", "-"]);
        let from = minus.unwrap_or(from);
        let (n, used) = number(from, 0)?;
        let n = if minus.is_some() { -n } else { n };
        let from_f = degrees(&from[used..])?;
        if from_f == to_f {
            return None;
        }
        let result = if to_f { n * 9.0 / 5.0 + 32.0 } else { (n - 32.0) * 5.0 / 9.0 };
        let name = |f: bool| if f { "Fahrenheit" } else { "Celsius" };
        return Some(format!("{} degrees {} is {} degrees {}.", shown(n), name(from_f), shown((result * 10.0).round() / 10.0), name(to_f)));
    }
    convert(from, measure(to)?)
}

fn convert(from: &[String], to: &'static Unit) -> Option<String> {
    let (n, used) = match from.first()?.as_str() {
        "a" | "an" => (1.0, 1),
        "half" if from.get(1).is_some_and(|w| w == "a" || w == "an") => (0.5, 2),
        _ => number(from, 0)?,
    };
    let rest = &from[used..];
    let (mut unit, width) = unit_at(rest, 0)?;
    let mut to = to;
    let mut base = n;
    let mut named = format!("{} {}", shown(n), if n == 1.0 { unit.one } else { unit.many });
    let left = &rest[width..];
    if !left.is_empty() {
        // "5 foot 10", "5 feet 10 inches".
        let (inches, used) = number(left, 0)?;
        if unit.one != "foot" || !(left.len() == used || measure(&left[used..]).is_some_and(|u| u.one == "inch")) || inches >= 12.0 {
            return None;
        }
        named = format!("{} {} {} {}", shown(n), if n == 1.0 { "foot" } else { "feet" }, shown(inches), if inches == 1.0 { "inch" } else { "inches" });
        base += inches / 12.0;
    }
    // "Ounces" next to cups are fluid ounces.
    let fluid = || MEASURES.iter().find(|u| u.one == "fluid ounce");
    if unit.one == "ounce" && to.kind == Kind::Volume {
        unit = fluid()?;
        named = named.replace("ounce", "fluid ounce");
    } else if to.one == "ounce" && unit.kind == Kind::Volume {
        to = fluid()?;
    }
    if unit.kind != to.kind || unit.one == to.one {
        return None;
    }
    let result = base * unit.is / to.is;
    let rounded = if result.abs() >= 1.0 { (result * 100.0).round() / 100.0 } else { result };
    let rough = if (rounded - result).abs() > result.abs() * 1e-9 || inexact(rounded) { "about " } else { "" };
    let us = if [unit.one, to.one].iter().any(|u| ["fluid ounce", "cup", "pint", "quart", "gallon"].contains(u)) { " (US measures)" } else { "" };
    Some(format!("{named} is {rough}{} {}{us}.", shown(rounded), if rounded == 1.0 { to.one } else { to.many }))
}

/* ------------------------------------------------------------- arithmetic */

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Plus,
    Minus,
    Times,
    Over,
    Power,
    Root,
    Squared,
    Cubed,
    Open,
    Close,
}

/// Phrases for each sign, longest first where one starts another.
const SIGNS: &[(&str, Tok)] = &[
    ("multiplied by", Tok::Times),
    ("divided by", Tok::Over),
    ("to the power of", Tok::Power),
    ("the square root of", Tok::Root),
    ("square root of", Tok::Root),
    ("plus", Tok::Plus),
    ("+", Tok::Plus),
    ("minus", Tok::Minus),
    ("-", Tok::Minus),
    ("times", Tok::Times),
    ("*", Tok::Times),
    ("x", Tok::Times),
    ("\u{00d7}", Tok::Times),
    ("/", Tok::Over),
    ("\u{00f7}", Tok::Over),
    ("^", Tok::Power),
    ("squared", Tok::Squared),
    ("cubed", Tok::Cubed),
    ("(", Tok::Open),
    (")", Tok::Close),
];

fn sum(rest: &[String], money_said: bool) -> Option<String> {
    let rest = before(rest, &["equal", "equals", "="]);
    let mut toks = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if let Some((tok, n)) = SIGNS.iter().find_map(|(sign, tok)| has(rest, i, sign).map(|n| (*tok, n))) {
            toks.push(tok);
            i += n;
        } else {
            let (n, used) = number(rest, i)?;
            toks.push(Tok::Num(n));
            i += used;
        }
    }
    if toks.len() < 2 || toks.len() > 40 {
        return None;
    }
    let mut at = 0;
    let value = added(&toks, &mut at)?;
    if at != toks.len() || !value.is_finite() || value.abs() >= 1e15 {
        return None;
    }
    let mut text = String::new();
    for tok in &toks {
        match tok {
            Tok::Num(n) => text.push_str(&shown(*n)),
            Tok::Plus => text.push_str(" + "),
            Tok::Minus => text.push_str(" - "),
            Tok::Times => text.push_str(" \u{00d7} "),
            Tok::Over => text.push_str(" \u{00f7} "),
            Tok::Power => text.push('^'),
            Tok::Root => text.push('\u{221a}'),
            Tok::Squared => text.push('\u{00b2}'),
            Tok::Cubed => text.push('\u{00b3}'),
            Tok::Open => text.push('('),
            Tok::Close => text.push(')'),
        }
    }
    let value = if value.abs() < 1e-12 { 0.0 } else { value };
    let result = if money_said { money(value) } else { shown(value) };
    Some(format!("{} {} {result}", text.trim(), if !money_said && inexact(value) { "\u{2248}" } else { "=" }))
}

fn added(toks: &[Tok], at: &mut usize) -> Option<f64> {
    let mut value = multiplied(toks, at)?;
    while let Some(sign @ (Tok::Plus | Tok::Minus)) = toks.get(*at).copied() {
        *at += 1;
        let next = multiplied(toks, at)?;
        value = if sign == Tok::Plus { value + next } else { value - next };
    }
    Some(value)
}

fn multiplied(toks: &[Tok], at: &mut usize) -> Option<f64> {
    let mut value = raised(toks, at)?;
    while let Some(sign @ (Tok::Times | Tok::Over)) = toks.get(*at).copied() {
        *at += 1;
        let next = raised(toks, at)?;
        if sign == Tok::Over && next == 0.0 {
            return None;
        }
        value = if sign == Tok::Times { value * next } else { value / next };
    }
    Some(value)
}

fn raised(toks: &[Tok], at: &mut usize) -> Option<f64> {
    let negative = toks.get(*at) == Some(&Tok::Minus);
    if negative {
        *at += 1;
    }
    let mut value = single(toks, at)?;
    loop {
        match toks.get(*at) {
            Some(Tok::Squared) => value *= value,
            Some(Tok::Cubed) => value = value * value * value,
            Some(Tok::Power) => {
                *at += 1;
                let power = raised(toks, at)?;
                value = value.powf(power);
                continue;
            }
            _ => break,
        }
        *at += 1;
    }
    Some(if negative { -value } else { value })
}

fn single(toks: &[Tok], at: &mut usize) -> Option<f64> {
    let tok = toks.get(*at).copied()?;
    *at += 1;
    match tok {
        Tok::Num(n) => Some(n),
        Tok::Root => single(toks, at).filter(|n| *n >= 0.0).map(f64::sqrt),
        Tok::Open => {
            let value = added(toks, at)?;
            (toks.get(*at) == Some(&Tok::Close)).then(|| *at += 1)?;
            Some(value)
        }
        _ => None,
    }
}
