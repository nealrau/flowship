//! The spoken form: a reply as it is shown, turned into the words a voice
//! should say. "It's 72\u{b0}F, up 5%" becomes "It's seventy two degrees
//! Fahrenheit, up five percent". Pure and deterministic; nothing is looked up
//! outside this crate.
//!
//! The text is taken word by word. Each word (or run of words that belong
//! together, such as "Dec 18, 2026") goes to the first rule that knows it, and
//! plain words pass through. Every result remembers which shown words it came
//! from, so the caption can follow the voice.

use super::numbers::{Number, cardinal, digits, fraction, label, ordinal, year};
use super::{math, tables};
use std::collections::HashMap;
use std::sync::LazyLock;

/// Which shown words (UTF-16 range) one stretch of the spoken text came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub shown: [usize; 2],
    pub said: [usize; 2],
}

/// What a voice is given for a shown text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub spans: Vec<Span>,
}

impl Said {
    /// The shown range for a range of the spoken text (the Mac voice reports its words that way).
    pub fn shown(&self, said: [usize; 2]) -> Option<[usize; 2]> {
        self.spans.iter().find(|s| said[0] < s.said[1]).map(|s| s.shown)
    }
}

/// The spoken form for any voice.
pub fn say(shown: &str) -> Said {
    spoken(shown, false)
}

/// The spoken form for the Phonon voices, with the measured respellings of `lexicon.tsv`.
pub fn say_for_model(shown: &str) -> Said {
    spoken(shown, true)
}

/// The spoken form of one sentence, with a short pause before its key term when it teaches one.
pub fn say_in_tone(shown: &str, tone: super::Tone, model: bool) -> Said {
    let term = (tone == super::Tone::Teaching).then(|| super::key_term(shown)).flatten().map(|at| shown[..at].encode_utf16().count());
    build(shown, model, term)
}

/// The respellings that are turned on.
static LEXICON: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    include_str!("lexicon.tsv")
        .lines()
        .filter_map(|line| {
            let mut cells = line.split('\t');
            (cells.next() == Some("on")).then(|| Some((cells.next()?, cells.next()?))).flatten()
        })
        .collect()
});

/// One shown word: what stands before it, the word, and the punctuation after it.
#[derive(Clone, Copy, Debug)]
struct Word<'a> {
    open: &'a str,
    core: &'a str,
    close: &'a str,
    shown: [usize; 2],
}

const OPENING: [char; 8] = ['(', '[', '{', '"', '\'', '\u{201c}', '\u{2018}', '\u{ab}'];
const CLOSING: [char; 14] = ['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '\u{201d}', '\u{2019}', '\u{2026}'];

/// The shown text as words.
fn words(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut unit = 0;
    let mut start: Option<(usize, usize)> = None;
    let mut close_at = |start: &mut Option<(usize, usize)>, end: usize, unit: usize| {
        if let Some((from, first)) = start.take() {
            out.push(split(&text[from..end], [first, unit]));
        }
    };
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            close_at(&mut start, i, unit);
        } else {
            start.get_or_insert((i, unit));
        }
        unit += c.len_utf16();
    }
    close_at(&mut start, text.len(), unit);
    out
}

fn split(word: &str, shown: [usize; 2]) -> Word<'_> {
    let decade = word.starts_with(['\'', '\u{2019}', '\u{2018}']) && word[word.chars().next().map_or(0, char::len_utf8)..].starts_with(|c: char| c.is_ascii_digit());
    let mut inner = if decade { word } else { word.trim_start_matches(OPENING) };
    // "(OH)2" and "{x}" keep their bracket when it closes inside the word.
    let lead = &word[..word.len() - inner.len()];
    if lead.ends_with('(') && inner.contains(')') && !inner.ends_with([')', '.', ',', ';', ':', '!', '?']) {
        inner = &word[lead.len() - 1..];
    }
    let open = &word[..word.len() - inner.len()];
    let mut end = inner.len();
    while let Some(c) = inner[..end].chars().next_back().filter(|c| CLOSING.contains(c)) {
        let rest = &inner[..end - c.len_utf8()];
        // "f(x)" and 5'10" keep theirs.
        let opens = match c {
            ')' => rest.matches('(').count() > rest.matches(')').count(),
            ']' => rest.matches('[').count() > rest.matches(']').count(),
            '}' => rest.matches('{').count() > rest.matches('}').count(),
            '"' | '\u{201d}' => open.is_empty() && rest.contains(['\'', '\u{2019}']) && rest.ends_with(|c: char| c.is_ascii_digit()),
            '\'' => open.is_empty() && rest.len() <= 2 && !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()),
            _ => false,
        };
        if opens {
            break;
        }
        end = rest.len();
    }
    Word { open, core: &inner[..end], close: &inner[end..], shown }
}

/// What a rule made of the words from its first one on.
struct Hit {
    said: String,
    /// How many words it took.
    used: usize,
    /// The period after the last word belongs to it, and the sentence goes on.
    ate_stop: bool,
}

impl Hit {
    fn of(said: impl Into<String>, used: usize) -> Option<Hit> {
        Some(Hit { said: said.into(), used, ate_stop: false })
    }
}

/// The words of one text, for rules that look at their neighbours.
struct Text<'a> {
    words: Vec<Word<'a>>,
    model: bool,
}

type Rule = fn(&Text, usize) -> Option<Hit>;

/// In order: the first rule that knows a word has it.
const RULES: &[Rule] = &[list_number, phone, date, time, money, height, fixed, chemical, shortcut, address, measure, formula, symbol, abbreviation, roman, variable, heteronym, identifier, capitals];

fn spoken(shown: &str, model: bool) -> Said {
    build(shown, model, None)
}

/// `term` is where the key term starts, in UTF-16 units of the shown text.
fn build(shown: &str, model: bool, term: Option<usize>) -> Said {
    let text = Text { words: words(shown), model };
    let mut out = Said::default();
    let mut unit = 0;
    let mut i = 0;
    while i < text.words.len() {
        let word = text.words[i];
        let hit = RULES.iter().find_map(|rule| rule(&text, i)).unwrap_or_else(|| Hit { said: word.core.to_string(), used: 1, ate_stop: false });
        let last = text.words[(i + hit.used - 1).min(text.words.len() - 1)];
        let mut said = hit.said.trim().to_string();
        if said == "," {
            pause(&mut out, &mut unit, ",");
            said.clear();
        }
        if model && !said.is_empty() {
            said = respell(&said);
        }
        // A bracket that opens here is a breath, and so is the moment before a key term.
        if word.open.contains(['(', '[', '{']) || term == Some(word.shown[0]) {
            pause(&mut out, &mut unit, ",");
        }
        let close = if hit.ate_stop { last.close.strip_prefix('.').unwrap_or(last.close) } else { last.close };
        if !said.is_empty() {
            if !out.text.is_empty() {
                out.text.push(' ');
                unit += 1;
            }
            let from = unit;
            out.text.push_str(&said);
            unit += said.encode_utf16().count();
            out.spans.push(Span { shown: [word.shown[0], last.shown[1]], said: [from, unit] });
        }
        pause(&mut out, &mut unit, stop_for(close));
        i += hit.used.max(1);
    }
    out
}

/// The mark that stands for the punctuation after a word.
fn stop_for(close: &str) -> &'static str {
    if close.contains('?') {
        "?"
    } else if close.contains('!') {
        "!"
    } else if close.contains("..") || close.contains('\u{2026}') {
        ","
    } else if close.contains('.') {
        "."
    } else if close.contains(';') {
        ";"
    } else if close.contains(':') {
        ":"
    } else if close.contains([',', ')', ']', '}']) {
        ","
    } else {
        ""
    }
}

/// Adds a mark to the end of what is said so far, unless one is there.
fn pause(out: &mut Said, unit: &mut usize, mark: &str) {
    if mark.is_empty() || out.text.is_empty() {
        return;
    }
    if out.text.ends_with([',', ';', ':']) && mark != "," {
        // A stronger mark takes the place of a weaker one.
        out.text.pop();
        *unit -= 1;
    } else if out.text.ends_with(['.', ',', ';', ':', '!', '?']) {
        return;
    }
    out.text.push_str(mark);
    *unit += 1;
    if let Some(span) = out.spans.last_mut() {
        span.said[1] = *unit;
    }
}

/// Puts the respellings that are on into a stretch of spoken text, keeping a
/// capital and what hangs on the word ("'s", a comma).
fn respell(said: &str) -> String {
    if LEXICON.is_empty() {
        return said.to_string();
    }
    said.split(' ')
        .map(|word| {
            let core = word.trim_end_matches([',', '.', '!', '?', ';', ':']);
            let (stem, tail) = core.strip_suffix("'s").map_or((core, ""), |s| (s, "'s"));
            match LEXICON.get(stem.to_lowercase().as_str()) {
                Some(new) => format!("{new}{tail}{}", &word[core.len()..]),
                None => word.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl<'a> Text<'a> {
    fn core(&self, i: usize) -> &'a str {
        self.words.get(i).map_or("", |w| w.core)
    }

    /// The word before `i`, when no punctuation stands between.
    fn before(&self, i: usize) -> &'a str {
        match i.checked_sub(1).and_then(|p| self.words.get(p)) {
            Some(w) if w.close.is_empty() => w.core,
            _ => "",
        }
    }

    /// The word after `i`, when no punctuation stands between.
    fn after(&self, i: usize) -> &'a str {
        if self.words.get(i).is_some_and(|w| w.close.is_empty()) { self.core(i + 1) } else { "" }
    }

    /// True where nothing follows in the sentence.
    fn ends(&self, i: usize) -> bool {
        i + 1 >= self.words.len() || self.words[i].close.contains(['.', '!', '?'])
    }

    /// True when an operator stands beside word `i`, so a letter there is a variable.
    fn beside_operator(&self, i: usize) -> bool {
        let sign = |w: &str| math::operator(w).is_some() && !matches!(w, "-" | "\u{2013}" | "/" | ">") || w == "^";
        sign(self.before(i)) || sign(self.after(i))
    }
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_alphabetic)
}

fn capitalized(text: &str) -> bool {
    text.starts_with(char::is_uppercase)
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn one_of(text: &str, list: &[&str]) -> bool {
    list.iter().any(|w| w.eq_ignore_ascii_case(text))
}

/// Letters by name: "API" as "A P I".
fn spell(text: &str) -> String {
    text.chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => cardinal(u64::from(d)),
            None => c.to_uppercase().to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/* ------------------------------------------------------- numbers in lines */

/// "1." or "2)" that opens a line of a list.
fn list_number(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    if i > 0 || t.words.len() < 2 || w.core.len() > 2 || !all_digits(w.core) || !matches!(w.close, "." | ")") {
        return None;
    }
    Some(Hit { said: format!("{},", cardinal(w.core.parse().ok()?)), used: 1, ate_stop: true })
}

/// Phone numbers, digit by digit with a breath between the groups.
fn phone(t: &Text, i: usize) -> Option<Hit> {
    // Join up to four words of figures, "+", "-", "(" and ")": "+1 (555) 123-4567".
    let mut joined = String::new();
    let mut best = None;
    for (k, w) in t.words.iter().enumerate().skip(i).take(5) {
        let figures = w.core.trim_start_matches('+');
        if figures.is_empty() || !figures.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'(' | b')' | b'.')) || (k > i && w.core.starts_with('+')) {
            break;
        }
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(w.core);
        let groups: Vec<&str> = joined.split(|c: char| !c.is_ascii_digit()).filter(|g| !g.is_empty()).collect();
        let lengths: Vec<usize> = groups.iter().map(|g| g.len()).collect();
        let plus = joined.starts_with('+');
        let real = match lengths.as_slice() {
            [3, 3, 4] | [1, 3, 3, 4] => true,
            [3, 4] => joined.contains('-'),
            [first, rest @ ..] if plus => *first <= 3 && (2..=5).contains(&rest.len()) && rest.iter().sum::<usize>() >= 7,
            [n] => plus && *n >= 9,
            _ => false,
        };
        if real {
            let say = |g: &&str| if matches!(*g, "800" | "888") { if *g == "800" { "eight hundred".into() } else { digits(g) } } else { digits(g) };
            best = Hit::of(format!("{}{}", if plus { "plus " } else { "" }, groups.iter().map(say).collect::<Vec<_>>().join(", ")), k - i + 1);
        }
        if !w.close.trim_matches(')').is_empty() {
            break;
        }
    }
    best
}

/// The day of a month, "18" or "18th".
fn month_day(text: &str) -> Option<u64> {
    let n: u64 = text.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok()?;
    let ending = text.trim_start_matches(|c: char| c.is_ascii_digit());
    ((1..=31).contains(&n) && matches!(ending, "" | "st" | "nd" | "rd" | "th")).then_some(n)
}

fn is_year(text: &str) -> Option<u64> {
    let n: u64 = (text.len() == 4 && all_digits(text)).then(|| text.parse().ok()).flatten()?;
    (1000..=2999).contains(&n).then_some(n)
}

fn date(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    // 2026-12-18 and 12/18/2026.
    let cells: Vec<&str> = w.core.split(['-', '/']).collect();
    if let [a, b, c] = cells.as_slice()
        && cells.iter().all(|p| all_digits(p))
    {
        let written = if a.len() == 4 {
            Some((*a, *b, *c))
        } else if w.core.contains('/') && matches!(c.len(), 2 | 4) {
            Some((*c, *a, *b))
        } else {
            None
        };
        if let Some((y, m, d)) = written {
            let (m, d): (usize, u64) = (m.parse().ok()?, month_day(d)?);
            let y: u64 = y.parse().ok()?;
            let y = if y < 100 { 2000 + y } else { y };
            let name = tables::MONTHS.get(m.checked_sub(1)?)?;
            return Hit::of(format!("{name} {}, {}", ordinal(d), year(y)), 1);
        }
    }
    // "on 12/18".
    if let [a, b] = cells.as_slice()
        && w.core.contains('/')
        && one_of(t.before(i), &["on", "by", "until", "till", "before", "after", "due", "since", "through", "from"])
        && all_digits(a)
        && let Some(d) = month_day(b)
        && let Some(name) = a.parse::<usize>().ok().and_then(|m| tables::MONTHS.get(m.checked_sub(1)?))
    {
        return Hit::of(format!("{name} {}", ordinal(d)), 1);
    }
    // "18 December 2026".
    if let Some(d) = month_day(w.core)
        && w.close.is_empty()
        && let Some(m) = tables::month(t.core(i + 1))
        && (t.core(i + 1).len() > 3 || t.core(i + 2).len() == 4)
        && t.core(i + 1) != "May"
    {
        let the = if t.before(i).eq_ignore_ascii_case("the") { "" } else { "the " };
        let mut said = format!("{the}{} of {}", ordinal(d), tables::MONTHS[m]);
        let mut used = 2;
        if let Some(y) = is_year(t.after(i + 1)) {
            said.push_str(&format!(", {}", year(y)));
            used = 3;
        }
        return Hit::of(said, used);
    }
    // "Dec 18, 2026", "December 18", "Dec. 18-20", "March 2026".
    let m = tables::month(w.core)?;
    if !matches!(w.close, "" | ".") {
        return None;
    }
    let name = tables::MONTHS[m];
    let next = t.core(i + 1);
    if let Some(y) = is_year(next) {
        return Hit::of(format!("{name} {}", year(y)), 2);
    }
    if let Some((a, b)) = next.split_once(['-', '\u{2013}'])
        && let (Some(a), Some(b)) = (month_day(a), month_day(b))
    {
        return Hit::of(format!("{name} {} to {}", ordinal(a), ordinal(b)), 2);
    }
    if let Some(d) = month_day(next) {
        let mut said = format!("{name} {}", ordinal(d));
        if matches!(t.words[i + 1].close, "" | ",")
            && let Some(y) = is_year(t.core(i + 2))
        {
            said.push_str(&format!(", {}", year(y)));
            return Hit::of(said, 3);
        }
        return Hit::of(said, 2);
    }
    // "Dec." by itself, never "May" or "Mar".
    (w.close == "." && w.core.len() <= 4 && w.core != "May").then(|| Hit { said: name.into(), used: 1, ate_stop: !t.ends_sentence(i) })
}

impl Text<'_> {
    /// Whether the period after word `i` ends the sentence too: the text ends there, or a capital follows.
    fn ends_sentence(&self, i: usize) -> bool {
        self.words.get(i + 1).is_none_or(|next| capitalized(next.core))
    }
}

/// "am", "PM", "p.m." after a time.
fn half_of_day(w: Option<&Word>) -> Option<(&'static str, bool)> {
    let w = w?;
    let dotted = w.close.starts_with('.');
    Some(match w.core {
        "am" | "AM" => ("A M", false),
        "pm" | "PM" => ("P M", false),
        "a.m" | "A.M" if dotted => ("A M", true),
        "p.m" | "P.M" if dotted => ("P M", true),
        _ => return None,
    })
}

/// "3:05" as "three oh five", "3:00" as "three o'clock" ("three" before AM or PM).
fn clock(text: &str, half: bool) -> Option<String> {
    let (h, m) = text.split_once(':')?;
    if !all_digits(h) || h.len() > 2 || m.len() != 2 || !all_digits(m) {
        return None;
    }
    let (hour, minute): (u64, u64) = (h.parse().ok()?, m.parse().ok()?);
    if hour > 24 || minute > 59 {
        return None;
    }
    Some(match minute {
        0 if half => cardinal(hour),
        0 if (1..=12).contains(&hour) => format!("{} o'clock", cardinal(hour)),
        0 => format!("{} hundred", if hour == 0 { "zero".into() } else { cardinal(hour) }),
        1..=9 => format!("{} oh {}", cardinal(hour), cardinal(minute)),
        _ => format!("{} {}", cardinal(hour), cardinal(minute)),
    })
}

fn time(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    if !w.core.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // "3:30pm", "9am", "9-5pm".
    let lower = w.core.to_ascii_lowercase();
    let (body, glued) = match (lower.strip_suffix("am"), lower.strip_suffix("pm")) {
        (Some(b), _) => (b.to_string(), Some("A M")),
        (_, Some(b)) => (b.to_string(), Some("P M")),
        _ => (lower.clone(), None),
    };
    let next = if w.close.is_empty() { half_of_day(t.words.get(i + 1)) } else { None };
    let half = glued.or(next.map(|(h, _)| h));
    let one = |text: &str| clock(text, half.is_some()).or_else(|| (half.is_some() && all_digits(text) && text.len() <= 2).then(|| cardinal(text.parse().unwrap_or(0))));
    let said = match body.split_once(['-', '\u{2013}']) {
        Some((a, b)) if body.contains(':') || half.is_some() => format!("{} to {}", one(a)?, one(b)?),
        _ => match body.split(':').collect::<Vec<_>>().as_slice() {
            // "1:23:45".
            [a, b, c] if [a, b, c].iter().all(|p| all_digits(p) && p.len() <= 2) => [a, b, c].iter().map(|p| cardinal(p.parse().unwrap_or(0))).collect::<Vec<_>>().join(", "),
            // "16:9", "3:1".
            [a, b] if all_digits(a) && all_digits(b) && (b.len() == 1 || a.len() > 2) => format!("{} to {}", cardinal(a.parse().ok()?), cardinal(b.parse().ok()?)),
            _ => one(&body)?,
        },
    };
    match (glued, next) {
        (Some(h), _) => Hit::of(format!("{said} {h}"), 1),
        (None, Some((h, dotted))) => Some(Hit { said: format!("{said} {h}"), used: 2, ate_stop: dotted && !t.ends_sentence(i + 1) }),
        (None, None) => Hit::of(said, 1),
    }
}

/* ------------------------------------------------------------- amounts */

/// "M", "million", "k": what multiplies an amount.
fn scale(text: &str) -> Option<&'static str> {
    Some(match text {
        "k" | "K" | "thousand" => "thousand",
        "M" | "m" | "mn" | "million" => "million",
        "B" | "b" | "bn" | "billion" => "billion",
        "T" | "tn" | "trillion" => "trillion",
        _ => return None,
    })
}

fn money(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    let unsigned = w.core.strip_prefix(['-', '\u{2212}']).unwrap_or(w.core);
    let minus = if unsigned.len() < w.core.len() { "negative " } else { "" };
    let currencies = [
        ("US$", "dollar", "dollars", "cent"),
        ("$", "dollar", "dollars", "cent"),
        ("\u{20ac}", "euro", "euros", "cent"),
        ("\u{a3}", "pound", "pounds", "pence"),
        ("\u{a5}", "yen", "yen", ""),
        ("\u{20b9}", "rupee", "rupees", "paisa"),
    ];
    if let Some(n) = unsigned.strip_suffix('\u{a2}').and_then(Number::parse) {
        return Hit::of(format!("{minus}{} {}", n.size(), if n.is_one() { "cent" } else { "cents" }), 1);
    }
    let (sign, one, many, small) = currencies.into_iter().find(|(s, ..)| unsigned.starts_with(s))?;
    let (amount, per) = unsigned[sign.len()..].split_once('/').map_or((&unsigned[sign.len()..], None), |(a, p)| (a, Some(p)));
    let per = match per {
        Some(p) if is_word(p) => format!(" per {}", tables::unit(p, true).unwrap_or_else(|| if p == "mo" { "month".into() } else { p.to_string() })),
        Some(_) => return None,
        None => String::new(),
    };
    // "$10-20", "$10-$20".
    if let Some((a, b)) = amount.split_once(['-', '\u{2013}'])
        && let (Some(a), Some(b)) = (Number::parse(a), Number::parse(b.strip_prefix(sign).unwrap_or(b)))
    {
        return Hit::of(format!("{} to {} {many}{per}", a.size(), b.size()), 1);
    }
    let (n, rest) = Number::prefix(amount)?;
    let next = if w.close.is_empty() && rest.is_empty() { t.core(i + 1) } else { "" };
    if let Some(scaled) = scale(rest).or_else(|| if next.len() > 3 { scale(next) } else { None }) {
        return Hit::of(format!("{minus}{} {scaled} {many}{per}", n.size()), if rest.is_empty() { 2 } else { 1 });
    }
    if !rest.is_empty() {
        return None;
    }
    let cents = n.decimals.as_deref().filter(|d| d.len() == 2 && !small.is_empty()).and_then(|d| d.parse::<u64>().ok());
    let said = match (cents, n.whole.parse::<u64>().unwrap_or(0)) {
        (Some(c), 0) if c > 0 => cents_words(c, small),
        (Some(0), whole) => format!("{} {}", cardinal(whole), if whole == 1 { one } else { many }),
        (Some(c), whole) => format!("{} {} and {}", cardinal(whole), if whole == 1 { one } else { many }, cents_words(c, small)),
        (None, _) => format!("{} {}", n.size(), if n.is_one() { one } else { many }),
    };
    Hit::of(format!("{minus}{said}{per}"), 1)
}

fn cents_words(n: u64, name: &str) -> String {
    let name = match name {
        "cent" if n != 1 => "cents",
        "pence" if n == 1 => "penny",
        other => other,
    };
    format!("{} {name}", cardinal(n))
}

/// 5'10" as "five foot ten".
fn height(t: &Text, i: usize) -> Option<Hit> {
    let core = t.core(i);
    let (feet, rest) = core.split_once(['\'', '\u{2019}', '\u{2032}'])?;
    let inches = rest.trim_end_matches(['"', '\u{201d}', '\u{2033}']);
    if !all_digits(feet) || feet.len() > 3 || (!inches.is_empty() && !all_digits(inches)) {
        return None;
    }
    let feet: u64 = feet.parse().ok()?;
    match inches.parse::<u64>() {
        Ok(inches) => Hit::of(format!("{} foot {}", cardinal(feet), cardinal(inches)), 1),
        Err(_) => Hit::of(format!("{} {}", cardinal(feet), if feet == 1 { "foot" } else { "feet" }), 1),
    }
}

/// A unit's name after `n`, one before a noun that follows "a" ("a 16 GB Mac").
fn measured(t: &Text, i: usize, last: usize, n: &Number, unit: &str) -> Option<String> {
    let adjective = one_of(t.before(i), &["a", "an", "the", "this", "that"]) && is_word(t.after(last)) && !one_of(t.after(last), &["of", "in", "is", "was", "and", "or", "to", "for", "on", "at"]);
    let one = n.is_one() || adjective;
    if matches!(unit, "in" | "inch") {
        return Some(if one { "inch" } else { "inches" }.into());
    }
    tables::unit(unit, one)
}

fn degrees(text: &str) -> Option<&'static str> {
    Some(match text {
        "\u{b0}" => "",
        "\u{b0}C" | "\u{2103}" => " Celsius",
        "\u{b0}F" | "\u{2109}" => " Fahrenheit",
        "\u{b0}K" => " kelvin",
        _ => return None,
    })
}

/// Everything that starts with a figure: percentages, units, ranges, years, versions, plain numbers.
fn measure(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    let core = w.core;
    // Shortened decades: "'90s".
    if let Some(d) = core.strip_prefix(['\'', '\u{2019}', '\u{2018}']).and_then(|r| r.strip_suffix('s'))
        && d.len() == 2
        && all_digits(d)
    {
        return Hit::of(plural(&cardinal(d.parse().ok()?)), 1);
    }
    let about = core.strip_prefix('~');
    let more = core.strip_prefix('#');
    let body = about.or(more).unwrap_or(core);
    if let Some(n) = more {
        return all_digits(n).then(|| Hit::of(format!("number {}", if n.len() > 4 { digits(n) } else { cardinal(n.parse().unwrap_or(0)) }), 1)).flatten();
    }
    let lead = if about.is_some() { "about " } else { "" };

    // Addresses and versions: "192.168.1.1", "2.1.3", "v0.3.1".
    let version = body.strip_prefix(['v', 'V']).filter(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    let pieces: Vec<&str> = version.unwrap_or(body).split('.').collect();
    if pieces.iter().all(|p| all_digits(p)) && (version.is_some() || pieces.len() > 2) {
        let word = if version.is_some() { "version " } else { "" };
        let each = |p: &&str| if pieces.len() == 4 && p.len() > 2 { digits(p) } else { cardinal(p.parse().unwrap_or(0)) };
        return Hit::of(format!("{word}{}", pieces.iter().map(each).collect::<Vec<_>>().join(if pieces.len() == 4 { " dot " } else { " point " })), 1);
    }

    // Ranges: "10-20%", "5-10km", "2019-2023".
    if let Some(split) = body.char_indices().skip(1).find(|(_, c)| matches!(c, '-' | '\u{2013}'))
        && let (a, b) = (&body[..split.0], &body[split.0 + split.1.len_utf8()..])
        && let (Some(a), Some((b, rest))) = (Number::parse(a), Number::prefix(b))
        && !b.negative
    {
        if let (Some(from), Some(to), "") = (is_year(&a.whole), is_year(&b.whole), rest) {
            return Hit::of(format!("{lead}{} to {}", year(from), year(to)), 1);
        }
        let (end, used) = suffix(t, i, &b, rest)?;
        return Hit::of(format!("{lead}{} to {}{end}", a.words(), b.size()), used);
    }
    // Sizes: "1920x1080".
    if let Some((a, b)) = body.split_once(['x', '\u{d7}'])
        && all_digits(a)
        && all_digits(b)
    {
        let side = |n: &str| if n.len() == 4 { label(n) } else { cardinal(n.parse().unwrap_or(0)) };
        return Hit::of(format!("{lead}{} by {}", side(a), side(b)), 1);
    }
    // Fractions: "3/4", "1 1/2", "2\u{bd}".
    if let Some((a, b)) = body.split_once('/')
        && let (Ok(a), Ok(b)) = (a.parse::<u64>(), b.parse::<u64>())
        && b > 0
    {
        let said = if a == b && a > 9 { format!("{} {}", cardinal(a), cardinal(b)) } else { fraction(a, b) };
        return Hit::of(format!("{lead}{said}"), 1);
    }
    let glyphs = [('\u{bd}', 1, 2), ('\u{bc}', 1, 4), ('\u{be}', 3, 4), ('\u{2153}', 1, 3), ('\u{2154}', 2, 3), ('\u{215b}', 1, 8)];
    if let Some((c, top, bottom)) = glyphs.into_iter().find(|(c, ..)| body.ends_with(*c)) {
        let whole = &body[..body.len() - c.len_utf8()];
        return match whole {
            "" => Hit::of(format!("{lead}{}", fraction(top, bottom)), 1),
            w => Hit::of(format!("{lead}{} and {}", Number::parse(w)?.words(), fraction(top, bottom)), 1),
        };
    }

    let (n, rest) = Number::prefix(body.strip_prefix('+').filter(|r| r.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(body))?;
    // "1 1/2".
    if rest.is_empty()
        && w.close.is_empty()
        && let Some((a, b)) = t.core(i + 1).split_once('/')
        && let (Ok(a), Ok(b)) = (a.parse::<u64>(), b.parse::<u64>())
        && a < b
        && b <= 16
    {
        return Hit::of(format!("{lead}{} and {}", n.words(), fraction(a, b)), 2);
    }
    // Ordinals and decades: "21st", "1990s".
    if let Some(whole) = n.int() {
        if matches!(rest, "st" | "nd" | "rd" | "th") {
            return Hit::of(format!("{lead}{}", ordinal(whole)), 1);
        }
        // "RTX 4090s".
        if rest == "s" && n.whole.len() >= 3 && t.before(i).len() >= 2 && t.before(i).chars().all(char::is_uppercase) {
            return Hit::of(plural(&label(&n.whole)), 1);
        }
        if matches!(rest, "s" | "'s") && whole % 10 == 0 && whole >= 20 && (n.whole.len() == 2 || is_year(&n.whole).is_some()) {
            return Hit::of(plural(&if n.whole.len() == 4 { year(whole) } else { cardinal(whole) }), 1);
        }
        if rest.is_empty()
            && !n.grouped
            && !n.negative
            && let Some(said) = plain_number(t, i, &n.whole, whole)
        {
            return Hit::of(format!("{lead}{said}"), 1);
        }
    }
    // "Python 3.12" is a version; "3.12" alone is a decimal.
    if let (Some(d), "") = (&n.decimals, rest)
        && tables::VERSIONED.contains(&t.before(i))
    {
        return Hit::of(format!("{} point {}", cardinal(n.whole.parse().unwrap_or(0)), cardinal(d.parse().ok()?)), 1);
    }
    let (end, used) = suffix(t, i, &n, rest)?;
    let words = if end.contains("degree") && n.negative { format!("minus {}", n.size()) } else { n.words() };
    Hit::of(format!("{lead}{words}{end}"), used)
}

fn plural(words: &str) -> String {
    words.strip_suffix('y').map_or_else(|| format!("{words}s"), |stem| format!("{stem}ies"))
}

/// What follows a number, with how many words were used: a percent sign, a unit, degrees, a scale.
/// None when what hangs on the number is not one of these ("4K", "3D").
fn suffix(t: &Text, i: usize, n: &Number, rest: &str) -> Option<(String, usize)> {
    let one = n.is_one();
    if rest.is_empty() {
        if !t.words[i].close.is_empty() {
            return Some((String::new(), 1));
        }
        let next = t.core(i + 1);
        if let Some(scale) = degrees(next) {
            return Some((format!(" degree{}{scale}", if one { "" } else { "s" }), 2));
        }
        if next == "%" {
            return Some((" percent".into(), 2));
        }
        // A single letter or a short word is a unit only where it cannot be something else.
        let known = match next {
            "in" => t.ends(i + 1) && !t.words[i + 1].close.is_empty(),
            "m" | "g" | "s" | "h" | "L" | "W" | "V" | "J" | "N" | "pt" | "min" | "ha" | "mi" => !t.beside_operator(i),
            _ => true,
        };
        if known && let Some(unit) = measured(t, i, i + 1, n, next) {
            return Some((format!(" {unit}"), 2));
        }
        return Some((String::new(), 1));
    }
    if rest == "%" {
        return Some((" percent".into(), 1));
    }
    if let Some(scale) = degrees(rest) {
        // "72\u{b0} F".
        if rest == "\u{b0}" && t.words[i].close.is_empty() && matches!(t.core(i + 1), "F" | "C") {
            return Some((format!(" degrees {}", if t.core(i + 1) == "F" { "Fahrenheit" } else { "Celsius" }), 2));
        }
        return Some((format!(" degree{}{scale}", if one { "" } else { "s" }), 1));
    }
    if rest == "+" {
        return Some((" plus".into(), 1));
    }
    if rest == "x" {
        return one_of(t.after(i), &["faster", "slower", "more", "less", "as", "the", "better", "larger", "smaller", "bigger", "cheaper"]).then(|| (" times".into(), 1));
    }
    let unit = rest.strip_prefix('-').unwrap_or(rest);
    if let Some(said) = measured(t, i, i, n, unit).map(|u| if rest.starts_with('-') { tables::unit(unit, true).unwrap_or(u) } else { u }) {
        return Some((format!(" {said}"), 1));
    }
    match rest {
        "k" | "M" | "B" | "bn" | "T" => scale(rest).map(|s| (format!(" {s}"), 1)),
        _ => None,
    }
}

/// A whole number with nothing on it: a year, a code or an amount, by what stands around it.
fn plain_number(t: &Text, i: usize, text: &str, n: u64) -> Option<String> {
    let before = t.before(i);
    if one_of(before, &["code", "pin", "id", "extension", "zip"]) && text.len() >= 3 {
        return Some(digits(text));
    }
    if one_of(before, &["port", "room", "flight", "route", "highway", "error", "status"]) && text.len() >= 3 {
        return Some(label(text));
    }
    // A name with a model number: "RTX 4090", "Windows 11".
    if text.len() == 4 && before.len() >= 2 && before.chars().all(|c| c.is_ascii_uppercase()) && !tables::STRESSED.contains(&before) {
        return Some(label(text));
    }
    let y = is_year(text)?;
    let after = t.after(i);
    // "2000 words" and "1500 of them" are amounts.
    let counted = (is_word(after) && !capitalized(after) && (after.ends_with('s') && !one_of(after, &["was", "is", "has", "as"]) || after == "of"))
        || tables::unit(after, false).is_some()
        || t.beside_operator(i);
    let dated = one_of(before, &["in", "since", "by", "from", "until", "of", "year", "during", "before", "after", "early", "late", "mid", "circa", "to", "and", "around"]);
    (!counted && (dated || (1900..=2099).contains(&y))).then(|| year(n))
}

/* ------------------------------------------------------------ formulas */

/// What state a substance is in.
const STATES: [(&str, &str); 4] = [("(aq)", "aqueous"), ("(s)", "solid"), ("(l)", "liquid"), ("(g)", "gas")];

fn chemical(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    if !w.core.contains(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    // "NaCl(aq)", with no space.
    for (mark, state) in STATES {
        if let Some((said, _)) = w.core.strip_suffix(mark).and_then(math::formula) {
            return Hit::of(format!("{said}, {state}"), 1);
        }
    }
    let (said, charged) = math::formula(w.core)?;
    // "SO4 2-": the charge stands on its own.
    if !charged
        && w.close.is_empty()
        && t.core(i + 1).ends_with(['+', '-', '\u{2212}'])
        && t.core(i + 1).len() >= 2
        && let Some(charge) = math::charge(t.core(i + 1))
    {
        return Hit::of(format!("{said}, {charge}"), 2);
    }
    // "(aq)", "(s)": what state it is in.
    let state = match t.words.get(i + 1) {
        Some(next) if w.close.is_empty() && next.open == "(" && next.close.starts_with(')') => STATES.iter().find(|(m, _)| m[1..m.len() - 1] == *next.core).map_or("", |(_, s)| *s),
        _ => "",
    };
    if state.is_empty() { Hit::of(said, 1) } else { Hit::of(format!("{said}, {state}"), 2) }
}

fn formula(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    let alone = w.core.chars().count() == 1 && w.core.chars().all(char::is_alphanumeric);
    let said = if !alone && w.core.len() > 1 { math::expression(w.core, t.beside_operator(i) && !is_word(w.core) || product_of_variables(t, i)) } else { None };
    said.or_else(|| w.core.chars().next().filter(|_| w.core.chars().count() == 1).and_then(tables::greek).map(str::to_string)).and_then(|s| Hit::of(s, 1))
}

/// "mx" beside an operator: two variables, not a word.
fn product_of_variables(t: &Text, i: usize) -> bool {
    let core = t.core(i);
    core.len() == 2
        && is_word(core)
        && core.chars().all(|c| c.is_ascii_lowercase())
        && t.beside_operator(i)
        && !one_of(core, &["is", "to", "of", "in", "on", "at", "by", "as", "or", "if", "it", "we", "he", "be", "do", "go", "no", "so", "up", "us", "an", "am", "my", "me"])
}

/// A sign on its own between words.
fn symbol(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    if w.core.is_empty() {
        // Brackets or quotes with nothing in them.
        return Hit::of("", 1);
    }
    if w.core.chars().any(char::is_alphanumeric) {
        return None;
    }
    let (before, after) = (t.before(i), t.after(i));
    let amount = |x: &str| Number::prefix(x.trim_start_matches('$')).is_some() || (x.chars().count() == 1 && x.chars().all(char::is_alphabetic)) || math::expression(x, false).is_some();
    let menu = capitalized(before) && capitalized(after) && before.len() > 1 && after.len() > 1;
    let said = match w.core {
        "&" | "&&" => "and",
        "||" => "or",
        "@" => "at",
        "%" => "percent",
        "\u{2192}" | "->" | "=>" | "\u{279c}" if math::formula(before).is_some() || math::formula(after).is_some() => "yields",
        "\u{2192}" | "->" | "=>" | "\u{279c}" => return Hit::of(if before.is_empty() || after.is_empty() { "" } else { "then" }, 1),
        ">" | "\u{203a}" | "\u{bb}" if menu => "then",
        "x" | "\u{d7}" if amount(before) && amount(after) => "times",
        "+" if tables::modifier(before).is_some() => "",
        "-" | "\u{2212}" | "\u{2013}" | "/" | "<" | ">" if !(amount(before) && amount(after)) => return dash(w.core, i),
        "\u{a7}" => "section",
        "\u{b0}" => "degrees",
        "\u{221e}" => "infinity",
        other => match math::operator(other) {
            Some(name) => name,
            // A rule, a bullet, a face: nothing to say.
            None => return dash(other, i),
        },
    };
    Hit::of(said, 1)
}

/// A dash between words is a breath; anything else left over is silent.
fn dash(text: &str, i: usize) -> Option<Hit> {
    let breath = i > 0 && text.chars().all(|c| matches!(c, '-' | '\u{2212}' | '\u{2013}' | '\u{2014}'));
    Hit::of(if breath { "," } else { "" }, 1)
}

/// A single letter that is a variable, so the voice says its name and not the article.
fn variable(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    let letter = w.core.chars().next().filter(|c| c.is_ascii_lowercase() && w.core.len() == 1)?;
    if letter == 'x' && Number::prefix(t.before(i)).is_some() && Number::prefix(t.after(i)).is_some() {
        return Hit::of("times", 1);
    }
    if letter != 'a' {
        return Hit::of(letter.to_ascii_uppercase().to_string(), 1);
    }
    // The article always has a word after it, and never one of these.
    let named = t.beside_operator(i) || !w.close.is_empty() || i + 1 >= t.words.len() || one_of(t.after(i), &["is", "equals", "and", "or", "plus", "minus", "times", "squared", "cubed", "sub"]);
    named.then(|| Hit::of("A", 1)).flatten()
}

/* --------------------------------------------------- keys and addresses */

/// "Cmd+Shift+4", "\u{2318}S", "Ctrl-C".
fn shortcut(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    let signs: Vec<char> = w.core.chars().take_while(|c| matches!(c, '\u{2318}' | '\u{21e7}' | '\u{2325}' | '\u{2303}')).collect();
    if !signs.is_empty() {
        let rest: String = w.core.chars().skip(signs.len()).collect();
        let mut said: Vec<String> = signs.iter().filter_map(|c| tables::modifier(&c.to_string())).map(str::to_string).collect();
        if !rest.is_empty() {
            said.push(tables::key(rest.trim_start_matches('+'))?);
        }
        return Hit::of(said.join(" "), 1);
    }
    // A key that is also punctuation was taken for the end of the sentence: "Cmd+,".
    let whole = if w.core.ends_with(['+', '-']) && w.close.len() == 1 { format!("{}{}", w.core, w.close) } else { w.core.to_string() };
    let cut = if whole.contains('+') { '+' } else { '-' };
    let pieces: Vec<&str> = whole.split(cut).collect();
    if pieces.len() < 2 || tables::modifier(pieces[0]).is_none() {
        return None;
    }
    let said: Option<Vec<String>> = pieces.iter().map(|p| tables::modifier(p).map(str::to_string).or_else(|| tables::key(p))).collect();
    let said = said?;
    if cut == '-' && pieces[1..].iter().all(|p| tables::modifier(p).is_some()) {
        return None;
    }
    Some(Hit { said: said.join(" "), used: 1, ate_stop: whole.len() > w.core.len() && w.close == "." })
}

/// Emails, sites, files, paths, flags and handles.
fn address(t: &Text, i: usize) -> Option<Hit> {
    let core = t.core(i);
    if core.len() > 200 || !core.contains(['@', '.', '/', '-', '#', '\\']) {
        return None;
    }
    let named = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '\''));
    if let Some((user, site)) = core.split_once('@') {
        if user.is_empty() && named(site) {
            return Hit::of(format!("at {}", name(site)), 1);
        }
        let site = host(site).or_else(|| named(site).then(|| name(site)))?;
        return named(user).then(|| Hit::of(format!("{} at {site}", address_name(user)), 1)).flatten();
    }
    if let Some(tag) = core.strip_prefix('#') {
        return (named(tag) && tag.starts_with(char::is_alphabetic)).then(|| Hit::of(format!("hashtag {}", name(tag)), 1)).flatten();
    }
    if let Some(flag) = core.strip_prefix("--").filter(|f| f.starts_with(char::is_alphabetic)) {
        return Hit::of(format!("dash dash {}", name(flag)), 1);
    }
    if let Some(flag) = core.strip_prefix('-').filter(|f| f.len() == 1 && f.starts_with(char::is_alphabetic)) {
        return Hit::of(format!("dash {}", flag.to_uppercase()), 1);
    }
    // A whole address is its site: nobody wants the rest read out.
    if let Some(rest) = core.strip_prefix("https://").or_else(|| core.strip_prefix("http://")) {
        return host(rest.split(['/', '?', '#']).next()?).and_then(|s| Hit::of(s, 1));
    }
    // "voices.ts:46".
    if let Some((file, line)) = core.rsplit_once(':')
        && all_digits(line)
        && host(core).is_none()
        && let Some(said) = if file.contains('/') { path(file) } else { file_ending(file) }
    {
        return Hit::of(format!("{said}, line {}", cardinal(line.parse().ok()?)), 1);
    }
    // A site, with what comes after its first slash when that is one short word.
    let (first, rest) = core.split_once('/').map_or((core, ""), |(a, b)| (a, b));
    if !first.is_empty()
        && file_ending(first).is_none()
        && let Some(site) = host(first)
    {
        let page = rest.trim_matches('/');
        let page = if !page.is_empty() && page.len() <= 24 && named(page) { format!(" slash {}", name(page)) } else { String::new() };
        return Hit::of(format!("{site}{page}"), 1);
    }
    if core.contains(['/', '\\']) {
        return path(core).and_then(|p| Hit::of(p, 1));
    }
    let file = file_ending(core)?;
    Hit::of(file, 1)
}

/// "notes.txt" as "notes dot T X T"; None when it has no known ending.
fn file_ending(text: &str) -> Option<String> {
    let (stem, ending) = text.rsplit_once('.')?;
    let (_, said) = tables::FILE_ENDINGS.iter().find(|(e, _)| e.eq_ignore_ascii_case(ending))?;
    let good = stem.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '(' | ')')) && (stem.is_empty() || stem.contains(char::is_alphabetic));
    // "e.g" and "a.c" are not files.
    (good && (ending.len() > 1 || stem.len() > 2)).then(|| format!("{} dot {said}", name(stem.trim_start_matches('.'))).trim_start().to_string())
}

/// "apps.apple.com" as "apps dot apple dot com".
fn host(text: &str) -> Option<String> {
    let (site, port) = text.split_once(':').map_or((text, None), |(s, p)| (s, Some(p)));
    let port = match port {
        Some(p) if all_digits(p) => format!(", port {}", label(p)),
        Some(_) => return None,
        None => String::new(),
    };
    if site == "localhost" {
        return Some(format!("local host{port}"));
    }
    let labels: Vec<&str> = site.strip_prefix("www.").unwrap_or(site).split('.').collect();
    let (ending, names) = labels.split_last()?;
    let (_, said) = tables::SITE_ENDINGS.iter().find(|(e, _)| *e == ending.to_ascii_lowercase())?;
    if names.is_empty() || !names.iter().all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return None;
    }
    let mut out: Vec<String> = names.iter().map(|n| if tables::SITE_ENDINGS.iter().any(|(e, _)| e == n) && names.len() > 1 { (*n).to_string() } else { name(n) }).collect();
    out.push((*said).into());
    Some(format!("{}{port}", out.join(" dot ")))
}

/// The part of an email before the "@", with every mark said: it has to be typed as heard.
fn address_name(text: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let end = |run: &mut String, out: &mut String| {
        if !run.is_empty() {
            out.push_str(&format!("{} ", name(run)));
            run.clear();
        }
    };
    for c in text.chars() {
        let mark = match c {
            '.' => "dot ",
            '_' => "underscore ",
            '-' => "dash ",
            '+' => "plus ",
            _ => {
                run.push(c);
                continue;
            }
        };
        end(&mut run, &mut out);
        out.push_str(mark);
    }
    end(&mut run, &mut out);
    out.trim_end().to_string()
}

/// A path: every folder of a short one, the file and its folder of a long one.
fn path(text: &str) -> Option<String> {
    let rooted = text.starts_with(['/', '~', '.']) || text.get(1..3).is_some_and(|c| c == ":\\");
    let parts: Vec<&str> = text.split(['/', '\\']).filter(|p| !p.is_empty() && !matches!(*p, "." | ".." | "~")).collect();
    let readable = parts.iter().all(|p| p.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '(' | ')')));
    let (last, folders) = parts.split_last()?;
    // "dy/dx" is math.
    let slope = parts.len() == 2 && parts.iter().all(|p| p.len() == 2 && p.starts_with('d'));
    if !readable || slope || !text.contains(char::is_alphabetic) {
        return None;
    }
    if !rooted && file_ending(last).is_none() && folders.len() < 2 {
        // "input/output", "TCP/IP": two words, not a path.
        let capitals = parts.iter().all(|p| p.chars().all(char::is_uppercase));
        let said = parts.iter().map(|p| plain(p)).collect::<Vec<_>>().join(if capitals { " " } else { " slash " });
        return (parts.len() == 2 && parts.iter().all(|p| is_word(p))).then_some(said);
    }
    let one = |p: &str| file_ending(p).unwrap_or_else(|| name(p.trim_end_matches(':')));
    Some(match folders {
        [] if text.starts_with('/') => format!("slash {}", one(last)),
        [] => one(last),
        f if f.len() <= 2 => f.iter().chain([last]).map(|p| one(p)).collect::<Vec<_>>().join(" slash "),
        f => format!("{} in {}", one(last), one(f[f.len() - 1])),
    })
}

/* --------------------------------------------------------------- words */

/// Words with one fixed reading that is not how they look.
fn fixed(t: &Text, i: usize) -> Option<Hit> {
    let core = t.core(i);
    // "vs." and "etc." carry their own period.
    if matches!(core, "vs" | "etc") && t.words[i].close.starts_with('.') {
        return None;
    }
    let (_, said) = tables::WORDS.iter().find(|(w, _)| *w == core)?;
    Hit::of(*said, 1)
}

fn abbreviation(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    // "@name's" and the like aside, only a period right after the word makes it short for something.
    if !w.close.starts_with('.') || w.close.starts_with("..") {
        return tables::day(w.core).filter(|d| *d != w.core).and_then(|d| Hit::of(d, 1));
    }
    let written = format!("{}.", w.core);
    let next = t.core(i + 1);
    let eat = |said: &str, may_end: bool| Some(Hit { said: said.into(), used: 1, ate_stop: w.close.len() > 1 || !(may_end && t.ends_sentence(i)) });
    if let Some((_, said)) = tables::BEFORE_NUMBERS.iter().find(|(a, _)| *a == written)
        && next.starts_with(|c: char| c.is_ascii_digit())
    {
        return eat(said, false);
    }
    match w.core {
        // A title before a name, a street after one.
        "Dr" => return if capitalized(t.before(i)) && !capitalized(next) { eat("Drive", true) } else { eat("Doctor", false) },
        "St" => return if capitalized(next) && !capitalized(t.before(i)) { eat("Saint", false) } else { eat("Street", true) },
        _ => {}
    }
    if let Some((_, said, may_end)) = tables::ABBREVIATIONS.iter().find(|(a, ..)| *a == written) {
        return eat(said, *may_end);
    }
    if let Some(d) = tables::day(&written).filter(|d| *d != w.core) {
        return eat(d, true);
    }
    // An initial: "J. K. Rowling".
    (w.core.len() == 1 && capitalized(w.core) && capitalized(next) && w.core != "I").then(|| Hit { said: w.core.into(), used: 1, ate_stop: true })
}

/// Whether the period at the end of `text` belongs to a short form ("Dr.", "e.g.", "J.") and the
/// sentence goes on with `next`.
pub(super) fn goes_on(text: &str, next: &str) -> bool {
    let Some(word) = text.split_whitespace().next_back() else { return false };
    let word = word.trim_start_matches(OPENING);
    if !word.ends_with('.') {
        return false;
    }
    let small = next.starts_with(|c: char| c.is_lowercase() || c.is_ascii_digit());
    if let Some((_, _, may_end)) = tables::ABBREVIATIONS.iter().find(|(a, ..)| *a == word) {
        return !may_end || small;
    }
    let figure = next.starts_with(|c: char| c.is_ascii_digit()) && tables::BEFORE_NUMBERS.iter().any(|(a, _)| *a == word);
    let initial = word.len() == 2 && word.starts_with(|c: char| c.is_ascii_uppercase()) && word != "I." && next.starts_with(char::is_uppercase);
    figure || initial || matches!(word, "Dr." | "St.") || (small && tables::month(word).is_some() && word.len() < 6)
}

/// The value of a Roman numeral written the usual way.
fn numeral(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 8 {
        return None;
    }
    let value = |c: char| {
        Some(match c {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            _ => return None,
        })
    };
    let values: Vec<u64> = text.chars().map(value).collect::<Option<_>>()?;
    let total = values.iter().enumerate().fold(0i64, |sum, (i, v)| if values.get(i + 1).is_some_and(|next| next > v) { sum - *v as i64 } else { sum + *v as i64 });
    let total = u64::try_from(total).ok().filter(|n| (1..=99).contains(n))?;
    // Written back the same way, or it is not a numeral ("IIX").
    let mut back = String::new();
    let mut rest = total;
    for (v, s) in [(90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while rest >= v {
            back.push_str(s);
            rest -= v;
        }
    }
    (back == text).then_some(total)
}

fn roman(t: &Text, i: usize) -> Option<Hit> {
    let w = t.words[i];
    // "iron(III)".
    if let Some((metal, rest)) = w.core.split_once('(')
        && let Some(n) = rest.strip_suffix(')').and_then(numeral)
        && is_word(metal)
    {
        return Hit::of(format!("{} {}", plain(metal), cardinal(n)), 1);
    }
    let n = numeral(w.core)?;
    let before = t.before(i);
    let single = w.core.len() == 1;
    if tables::RULERS.contains(&before) && (!single || w.core != "I" || t.after(i).is_empty() || one_of(t.after(i), &["was", "ruled", "became", "of"])) {
        return Hit::of(format!("the {}", ordinal(n)), 1);
    }
    let counted = tables::NUMBERED.contains(&before) || (!single && capitalized(before) && before.len() > 2 && !before.chars().all(char::is_uppercase));
    counted.then(|| Hit::of(cardinal(n), 1)).flatten()
}

/// Words written the same and said two ways, where the words around them settle it. Only the Phonon
/// voices are respelled; the Mac voice works these out itself.
fn heteronym(t: &Text, i: usize) -> Option<Hit> {
    let core = t.core(i);
    if !t.model || !(4..=5).contains(&core.len()) {
        return None;
    }
    let (before, after) = (t.before(i), t.after(i));
    let said = match core {
        // "have read", "was read", "already read".
        "read" if one_of(before, &["have", "has", "had", "was", "were", "been", "already", "I've", "you've", "we've", "they've", "he's", "she's"]) => "red",
        // The metal.
        "lead" | "Lead" if one_of(after, &["pipe", "pipes", "paint", "poisoning", "acid", "nitrate", "sulfate", "iodide", "atoms"]) || one_of(before, &["molten"]) => "led",
        _ => return None,
    };
    Hit::of(said, 1)
}

/// Names from code, capitals with figures, and anything else with a seam in it.
fn identifier(t: &Text, i: usize) -> Option<Hit> {
    let core = t.core(i);
    let code = core.trim_end_matches("()");
    let seams = core.contains(['_', '-', '.', ':', '/', '<', '>', '=', '\\', '$', '{', '(', '+', '&', '*', '|', '~', '^', '%', '\u{2013}', '\u{2014}', '\u{2192}'])
        || code.contains(|c: char| c.is_ascii_digit())
        || hump(code);
    if !seams || is_word(core) && !hump(core) {
        return None;
    }
    // "well-known" stays one word; "USB-C" and "x-axis" do not.
    if core.split('-').all(|p| is_word(p) && !hump(p) && plain(p) == p) {
        return None;
    }
    // A commit or another long code in hexadecimal: its first seven, one by one.
    let hex = (7..=64).contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        && code.contains(|c: char| c.is_ascii_digit())
        && code.contains(|c: char| c.is_ascii_lowercase());
    if hex {
        return Hit::of(spell(&code[..7]), 1);
    }
    let said = name(code);
    (said != core).then(|| Hit::of(said, 1)).flatten()
}

/// True for camelCase: a capital after a small letter, where the name starts small or has several.
fn hump(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let humps = chars.windows(2).filter(|w| w[0].is_lowercase() && w[1].is_uppercase()).count();
    let small_start = chars.first().is_some_and(|c| c.is_lowercase()) && chars.get(1).is_some_and(|c| c.is_lowercase());
    // "ChatGPT" and "OpenAI" end in letters to spell.
    let tail = chars.iter().rev().take_while(|c| c.is_uppercase()).count();
    humps >= 1 && !text.starts_with("Mc") && !text.starts_with("Mac") && (small_start || humps >= 2 || tail >= 2)
}

/// A name with seams in words: "fetch_user2" as "fetch user two", "GPT-4" as "G P T four".
fn name(text: &str) -> String {
    if let Some((_, said)) = tables::WORDS.iter().find(|(w, _)| *w == text) {
        return (*said).into();
    }
    let dotted = text.contains(char::is_alphabetic);
    let mut out: Vec<String> = Vec::new();
    let mut run = String::new();
    let chars: Vec<char> = text.chars().collect();
    let end = |run: &mut String, out: &mut Vec<String>| {
        if !run.is_empty() {
            out.push(if all_digits(run) { label(run) } else { plain(run) });
            run.clear();
        }
    };
    for (k, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric() {
            let last = run.chars().next_back();
            let seam = match last {
                Some(p) if p.is_ascii_digit() != c.is_ascii_digit() => true,
                // "fetchUser" and "HTMLParser".
                Some(p) if p.is_lowercase() && c.is_uppercase() => run.chars().count() > 1,
                Some(p) if p.is_uppercase() && c.is_uppercase() => chars.get(k + 1).is_some_and(|n| n.is_lowercase()) && !chars[k + 1..].iter().all(|n| *n == 's'),
                _ => false,
            };
            if seam {
                end(&mut run, &mut out);
            }
            run.push(c);
            continue;
        }
        if c == '\'' || c == '\u{2019}' {
            run.push(c);
            continue;
        }
        end(&mut run, &mut out);
        let said = match c {
            '.' if dotted => "dot",
            '.' => "point",
            '+' => "plus",
            '&' => "and",
            '=' => "equals",
            '%' => "percent",
            '/' => "slash",
            '\u{2014}' => ",",
            _ => continue,
        };
        out.push(said.into());
    }
    end(&mut run, &mut out);
    out.join(" ").replace(" , ", ", ")
}

/// One run of letters: spelled when it is an acronym, as it is otherwise.
fn plain(text: &str) -> String {
    if let Some((_, said)) = tables::WORDS.iter().find(|(w, _)| *w == text) {
        return (*said).into();
    }
    if tables::LOWER_SPELLED.contains(&text) {
        return acronym(&text.to_uppercase().replace("IS", "Is")).unwrap_or_else(|| text.to_string());
    }
    if text.len() == 1 { text.to_uppercase() } else { acronym(text).unwrap_or_else(|| text.to_string()) }
}

/// Capitals: spelled, said as a word, or stressed.
fn capitals(t: &Text, i: usize) -> Option<Hit> {
    let core = t.core(i);
    if tables::LOWER_SPELLED.contains(&core) {
        return Hit::of(plain(core), 1);
    }
    // A shouted sentence is words, not acronyms.
    let loud =
        |k: Option<usize>| k.and_then(|k| t.words.get(k)).is_some_and(|w| (w.core.len() > 3 || tables::STRESSED.contains(&w.core)) && w.core.len() > 1 && w.core.chars().all(|c| c.is_uppercase()));
    if core.len() > 1 && core.chars().all(char::is_uppercase) && (tables::STRESSED.contains(&core) || (core.len() > 3 && vowels(core) && (loud(i.checked_sub(1)) || loud(Some(i + 1))))) {
        return Hit::of(core.to_lowercase(), 1);
    }
    acronym(core).and_then(|s| Hit::of(s, 1))
}

fn vowels(text: &str) -> bool {
    text.chars().any(|c| "AEIOUY".contains(c))
}

/// "API" as "A P I", "PDFs" as "PDFs" (the voices know those), "NASA" as it is. None for an ordinary word.
fn acronym(text: &str) -> Option<String> {
    let base = text.strip_suffix("'s").or_else(|| text.strip_suffix("\u{2019}s"));
    let (stem, tail) = match base {
        Some(b) => (b, "'s"),
        None => (text, ""),
    };
    let plural = stem.len() > 2 && stem.ends_with('s');
    let letters = if plural { &stem[..stem.len() - 1] } else { stem };
    if letters.len() < 2 || letters.len() > 12 || !letters.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    if tables::SAID_ACRONYMS.contains(&letters) {
        return Some(text.to_string());
    }
    // "WARNING" is a word in capitals.
    if letters.len() >= 5 && vowels(letters) {
        return Some(text.to_lowercase());
    }
    // Every voice said "APIs" right, and stumbled on "A P I's".
    Some(if plural || !tail.is_empty() || letters.len() > 8 { text.to_string() } else { spell(letters) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(cases: &[(&str, &str)]) {
        for (shown, said) in cases {
            assert_eq!(say(shown).text, *said, "{shown}");
        }
    }

    #[test]
    fn plain_prose_is_left_alone() {
        for text in [
            "The capital of France is Paris.",
            "I opened Safari, then searched for flights.",
            "Is that a good idea?",
            "Don't worry, it's fine!",
            "He said a well-known thing.",
            "The ion is S O four, two minus.",
        ] {
            assert_eq!(say(text).text, text);
            assert_eq!(say_for_model(text).text, text);
        }
        assert_eq!(say("").text, "");
    }

    #[test]
    fn numbers_dates_and_times() {
        check(&[
            ("I found 1,234 files.", "I found one thousand two hundred thirty four files."),
            ("It grew 3.5% to 10-20 users.", "It grew three point five percent to ten to twenty users."),
            ("The 21st of them.", "The twenty first of them."),
            ("It opened in 1999.", "It opened in nineteen ninety nine."),
            ("It has 2000 words.", "It has two thousand words."),
            ("From 2019-2023 and the 1990s.", "From twenty nineteen to twenty twenty three and the nineteen nineties."),
            ("Due Dec 18, 2026.", "Due December eighteenth, twenty twenty six."),
            ("On 2026-12-18 at 3:05 PM.", "On December eighteenth, twenty twenty six at three oh five P M."),
            ("Meet at 3:30pm or 4:00.", "Meet at three thirty P M or four o'clock."),
            ("Call 555-123-4567 now.", "Call five five five, one two three, four five six seven now."),
            ("Add 1 1/2 cups and 3/4 more.", "Add one and one half cups and three quarters more."),
            ("It was -5 today.", "It was negative five today."),
        ]);
    }

    #[test]
    fn money_units_and_temperatures() {
        check(&[
            ("It costs $5.99.", "It costs five dollars and ninety nine cents."),
            ("They raised $1.5M, then $2 billion.", "They raised one point five million dollars, then two billion dollars."),
            ("It is $10/month.", "It is ten dollars per month."),
            ("Run 5 km at 10 km/h.", "Run five kilometers at ten kilometers per hour."),
            ("A 16 GB Mac.", "A sixteen gigabyte Mac."),
            ("It's 72\u{b0}F, not -5 \u{b0}C.", "It's seventy two degrees Fahrenheit, not minus five degrees Celsius."),
            ("Gravity is 9.8 m/s^2.", "Gravity is nine point eight meters per second squared."),
        ]);
    }

    #[test]
    fn math_and_chemistry() {
        check(&[
            ("Solve x^2 + 3x = 10.", "Solve X squared plus three X equals ten."),
            ("y = mx + b", "Y equals M X plus B"),
            ("If x <= 5, stop.", "If X is less than or equal to five, stop."),
            ("The value of a is 3.", "The value of A is three."),
            ("Balance SO4 2- with Ca2+.", "Balance S O four, two minus with C A two plus."),
            ("H2O and NO3- mix.", "H two O and N O three minus mix."),
            ("The angle \u{3b8} is small.", "The angle theta is small."),
        ]);
    }

    #[test]
    fn code_files_and_addresses() {
        check(&[
            ("I changed fetchProfile and user_name.", "I changed fetch Profile and user name."),
            ("Open notes.txt in ~/Documents/work.", "Open notes dot T X T in Documents slash work."),
            ("Write to neal@example.com today.", "Write to neal at example dot com today."),
            ("See apps.apple.com.", "See apps dot apple dot com."),
            ("Press Cmd+Shift+4, then \u{2318}S.", "Press command shift four, then command S."),
            ("Version 2.1.3 of Python 3.12.", "Version two point one point three of Python three point twelve."),
            ("Pass --verbose to it.", "Pass dash dash verbose to it."),
            ("Use GPT-4 or an MP3.", "Use G P T four or an M P three."),
        ]);
    }

    #[test]
    fn short_forms_and_capitals() {
        check(&[
            ("Dr. Smith lives on Oak St. now.", "Doctor Smith lives on Oak Street now."),
            ("Use a tool, e.g. Safari vs. Chrome.", "Use a tool, for example, Safari versus Chrome."),
            ("Send the API, HTML and JPEG.", "Send the A P I, H T M L and jay peg."),
            ("NASA uses SQL.", "NASA uses sequel."),
            ("Do NOT stop.", "Do not stop."),
            ("Henry VIII and World War II.", "Henry the eighth and World War two."),
            ("See Fig. 3 on p. 12.", "See figure three on page twelve."),
            ("It ended at 5 p.m. Then we left.", "It ended at five P M. Then we left."),
        ]);
    }

    #[test]
    fn symbols_and_leftovers() {
        check(&[
            ("Salt & pepper.", "Salt and pepper."),
            ("Open Settings > General.", "Open Settings then General."),
            ("Wait \u{2014} not yet.", "Wait, not yet."),
            ("The file (old one) is gone.", "The file, old one, is gone."),
            ("1. Open Safari", "one, Open Safari"),
        ]);
    }

    #[test]
    fn the_caption_follows_the_spoken_words() {
        let said = say("It is 72\u{b0}F now.");
        assert_eq!(said.text, "It is seventy two degrees Fahrenheit now.");
        // "seventy two degrees Fahrenheit" all belong to "72\u{b0}F".
        assert_eq!(said.spans[2], Span { shown: [6, 10], said: [6, 36] });
        assert_eq!(said.shown([14, 17]), Some([6, 10]));
        assert_eq!(said.shown([37, 40]), Some([11, 15]));
        assert_eq!(said.shown([99, 100]), None);
    }

    #[test]
    fn only_measured_respellings_are_used() {
        let states: Vec<&str> = include_str!("lexicon.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').next()).collect();
        assert!(states.iter().all(|s| matches!(*s, "on" | "off" | "try")));
        assert_eq!(states.iter().filter(|s| **s == "on").count(), LEXICON.len());
        assert_eq!(say_for_model("A polyatomic ion.").text, "A polyatomic ion.", "one that did not help enough is not used");
        assert_eq!(say_for_model("The cosine's sign, and the Cation.").text, "The co sine's sign, and the cat ion.");
        assert_eq!(say("The cosine.").text, "The cosine.", "the Mac voice knows these words");
    }

    #[test]
    fn a_key_term_gets_a_pause_before_it() {
        let line = "It is called the hypotenuse.";
        assert_eq!(say_in_tone(line, super::super::Tone::Teaching, false).text, "It is called, the hypotenuse.");
        assert_eq!(say_in_tone(line, super::super::Tone::Plain, false).text, line);
    }

    /// How long a sentence takes, on the hard list: `cargo test --release -p flowship-core say_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn say_speed() {
        let list = include_str!("../../../../apps/desktop/src-tauri/examples/voice_roundtrip.tsv");
        let lines: Vec<&str> = list.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').next()).collect();
        let _ = say_for_model("The first reads the lexicon.");
        let mut times: Vec<f64> = (0..20)
            .flat_map(|_| lines.iter())
            .map(|line| {
                let started = std::time::Instant::now();
                let _ = std::hint::black_box(say_for_model(std::hint::black_box(line)));
                started.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{} sentences: median {:.0} microseconds, 99th percentile {:.0}, slowest {:.0}", times.len(), times[times.len() / 2], times[times.len() * 99 / 100], times[times.len() - 1]);
    }

    /// Nothing written may stop the voice: odd input comes out as something, without a panic.
    #[test]
    fn odd_text_is_survived() {
        for text in [
            "((((",
            "))))",
            "'",
            "\"",
            "--",
            "...",
            "\u{1F600}",
            "a\u{301}",
            "$",
            "#",
            "@",
            "/",
            "\\",
            "1/0",
            "99999999999999999999",
            "x^",
            "^2",
            "sqrt",
            "sqrt(",
            "()",
            "-",
            "'9",
            "5'",
            "\u{b2}",
            "\u{221a}",
            "$-",
            "1:",
            ":1",
            "~",
            "C:\\",
            "e.g",
            "v",
            "v.",
            "2+",
            "+",
            "||",
            "\u{e9}\u{e9}/\u{e9}",
            "\u{201c}\u{201d}",
        ] {
            let _ = say(text);
            let _ = say_for_model(&format!("before {text} after"));
        }
    }
}
