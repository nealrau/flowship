//! Numbers as a person says them: cardinals, ordinals, decimals, years,
//! fractions and digits one by one. American English, with no "and" and no
//! hyphens ("one hundred twenty three"), which every voice reads the same way.

const ONES: [&str; 20] =
    ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const SCALES: [(u64, &str); 5] = [(1_000_000_000_000_000, "quadrillion"), (1_000_000_000_000, "trillion"), (1_000_000_000, "billion"), (1_000_000, "million"), (1_000, "thousand")];

/// 1,204 as "one thousand two hundred four".
pub fn cardinal(n: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut rest = n;
    for (size, name) in SCALES {
        if rest >= size {
            parts.push(format!("{} {name}", cardinal(rest / size)));
            rest %= size;
        }
    }
    if rest >= 100 {
        parts.push(format!("{} hundred", ONES[(rest / 100) as usize]));
        rest %= 100;
    }
    if rest >= 20 {
        parts.push(TENS[(rest / 10) as usize].to_string());
        rest %= 10;
        if rest > 0 {
            parts.push(ONES[rest as usize].to_string());
        }
    } else if rest > 0 || n == 0 {
        parts.push(ONES[rest as usize].to_string());
    }
    parts.join(" ")
}

/// 21 as "twenty first".
pub fn ordinal(n: u64) -> String {
    let words = cardinal(n);
    let (head, last) = words.rsplit_once(' ').map_or(("", words.as_str()), |(h, l)| (h, l));
    let last = match last {
        "one" => "first".to_string(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        w if w.ends_with('y') => format!("{}ieth", &w[..w.len() - 1]),
        w => format!("{w}th"),
    };
    if head.is_empty() { last } else { format!("{head} {last}") }
}

/// Every digit by its name: "007" as "zero zero seven".
pub fn digits(text: &str) -> String {
    text.chars().filter_map(|c| c.to_digit(10)).map(|d| ONES[d as usize]).collect::<Vec<_>>().join(" ")
}

/// 1999 as "nineteen ninety nine", 2005 as "two thousand five", 1905 as "nineteen oh five".
pub fn year(n: u64) -> String {
    let (high, low) = (n / 100, n % 100);
    if !(1000..=2999).contains(&n) || (2000..2010).contains(&n) || (low == 0 && high % 10 == 0) {
        return cardinal(n);
    }
    match low {
        0 => format!("{} hundred", cardinal(high)),
        1..=9 => format!("{} oh {}", cardinal(high), cardinal(low)),
        _ => format!("{} {}", cardinal(high), cardinal(low)),
    }
}

/// A number in a name or a code, the way people say it: "256" as "two fifty
/// six", "4090" as "forty ninety", "1080" as "ten eighty", "12" as "twelve",
/// longer ones digit by digit.
pub fn label(text: &str) -> String {
    let n: u64 = text.parse().unwrap_or(0);
    match text.len() {
        _ if text.starts_with('0') => digits(text),
        1 | 2 => cardinal(n),
        3 if n.is_multiple_of(100) => cardinal(n),
        3 if n % 100 < 10 => format!("{} oh {}", ONES[(n / 100) as usize], ONES[(n % 10) as usize]),
        3 => format!("{} {}", ONES[(n / 100) as usize], cardinal(n % 100)),
        4 if n.is_multiple_of(1000) => cardinal(n),
        4 if n.is_multiple_of(100) => format!("{} hundred", cardinal(n / 100)),
        4 if n % 100 < 10 => format!("{} oh {}", cardinal(n / 100), cardinal(n % 100)),
        4 => format!("{} {}", cardinal(n / 100), cardinal(n % 100)),
        _ => digits(text),
    }
}

/// 3/4 as "three quarters", 2/3 as "two thirds", 7/32 as "seven over thirty two".
pub fn fraction(top: u64, bottom: u64) -> String {
    let part = match bottom {
        2 => if top == 1 { "half" } else { "halves" }.to_string(),
        4 => if top == 1 { "quarter" } else { "quarters" }.to_string(),
        3 | 5..=20 | 100 | 1000 => format!("{}{}", ordinal(bottom), if top == 1 { "" } else { "s" }),
        _ => return format!("{} over {}", cardinal(top), cardinal(bottom)),
    };
    format!("{} {part}", cardinal(top))
}

/// A written number: an optional sign, digits (with or without commas between
/// thousands) and an optional decimal part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Number {
    pub negative: bool,
    /// The digits before the point, commas gone. Empty for ".5".
    pub whole: String,
    pub decimals: Option<String>,
    /// It was written with commas, so it is an amount and never a year or a code.
    pub grouped: bool,
}

impl Number {
    /// The number `text` is, all of it.
    pub fn parse(text: &str) -> Option<Number> {
        let (number, rest) = Number::prefix(text)?;
        rest.is_empty().then_some(number)
    }

    /// The number `text` starts with, and what follows it.
    pub fn prefix(text: &str) -> Option<(Number, &str)> {
        let unsigned = text.strip_prefix(['-', '\u{2212}']);
        let negative = unsigned.is_some();
        let body = unsigned.unwrap_or(text);
        let run = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
        let mut whole = body[..run(body)].to_string();
        let mut at = whole.len();
        let mut grouped = false;
        if (1..=3).contains(&at) {
            while body[at..].starts_with(',') && run(&body[at + 1..]) == 3 {
                whole.push_str(&body[at + 1..at + 4]);
                at += 4;
                grouped = true;
            }
        }
        let mut decimals = None;
        if body[at..].starts_with('.') && run(&body[at + 1..]) > 0 {
            let n = run(&body[at + 1..]);
            decimals = Some(body[at + 1..at + 1 + n].to_string());
            at += 1 + n;
        }
        if whole.is_empty() && decimals.is_none() {
            return None;
        }
        Some((Number { negative, whole, decimals, grouped }, &body[at..]))
    }

    /// The whole number it is, when it has no decimals.
    pub fn int(&self) -> Option<u64> {
        if self.decimals.is_some() || self.whole.len() > 15 { None } else { self.whole.parse().ok() }
    }

    /// True for exactly 1, which takes a unit in the singular.
    pub fn is_one(&self) -> bool {
        self.int() == Some(1)
    }

    /// In words, without its sign.
    pub fn size(&self) -> String {
        let whole = match self.whole.as_str() {
            "" => "",
            // A leading zero or a very long run is a code.
            w if (w.len() > 1 && w.starts_with('0')) || w.len() > 15 => &digits(w),
            w => &cardinal(w.parse().unwrap_or(0)),
        };
        match &self.decimals {
            Some(d) => format!("{whole} point {}", digits(d)).trim_start().to_string(),
            None => whole.to_string(),
        }
    }

    /// In words, with "negative" before one below zero.
    pub fn words(&self) -> String {
        if self.negative { format!("negative {}", self.size()) } else { self.size() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_orders() {
        assert_eq!(cardinal(0), "zero");
        assert_eq!(cardinal(123), "one hundred twenty three");
        assert_eq!(cardinal(1_204_000), "one million two hundred four thousand");
        assert_eq!(ordinal(1), "first");
        assert_eq!(ordinal(20), "twentieth");
        assert_eq!(ordinal(112), "one hundred twelfth");
        assert_eq!(ordinal(1000), "one thousandth");
    }

    #[test]
    fn years_labels_and_fractions() {
        for (n, said) in [(1999, "nineteen ninety nine"), (2005, "two thousand five"), (2026, "twenty twenty six"), (1905, "nineteen oh five"), (1900, "nineteen hundred"), (2000, "two thousand")] {
            assert_eq!(year(n), said);
        }
        for (n, said) in [("256", "two fifty six"), ("4090", "forty ninety"), ("007", "zero zero seven"), ("802", "eight oh two"), ("500", "five hundred"), ("48213", "four eight two one three")] {
            assert_eq!(label(n), said);
        }
        assert_eq!(fraction(1, 2), "one half");
        assert_eq!(fraction(3, 4), "three quarters");
        assert_eq!(fraction(5, 8), "five eighths");
        assert_eq!(fraction(7, 32), "seven over thirty two");
    }

    #[test]
    fn written_numbers() {
        let said = |t: &str| Number::parse(t).map(|n| n.words());
        assert_eq!(said("1,234.50").as_deref(), Some("one thousand two hundred thirty four point five zero"));
        assert_eq!(said("-5").as_deref(), Some("negative five"));
        assert_eq!(said(".5").as_deref(), Some("point five"));
        assert_eq!(said("3.14").as_deref(), Some("three point one four"));
        assert_eq!(said("1,23"), None);
        assert_eq!(said("12a"), None);
        assert_eq!(Number::prefix("5km").map(|(n, r)| (n.int(), r)), Some((Some(5), "km")));
        assert_eq!(Number::prefix("3."), Some((Number { negative: false, whole: "3".into(), decimals: None, grouped: false }, ".")));
    }
}
