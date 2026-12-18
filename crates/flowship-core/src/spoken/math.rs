//! Formulas as a person reads them out: expressions ("x^2 + 3x = 10" as "X
//! squared plus three X equals ten") and chemistry ("SO4 2-" as "S O four,
//! two minus"). Variables come out as capital letters, because the voices say
//! a lone "a" as the article.

use super::numbers::{Number, cardinal, fraction, ordinal};
use super::tables;

/// What an operator is called between two things.
pub fn operator(text: &str) -> Option<&'static str> {
    Some(match text {
        "+" => "plus",
        "-" | "\u{2212}" | "\u{2013}" => "minus",
        "*" | "\u{d7}" | "\u{b7}" | "\u{22c5}" => "times",
        "/" => "over",
        "\u{f7}" => "divided by",
        "=" | "==" | "===" => "equals",
        "<" => "is less than",
        ">" => "is greater than",
        "<=" | "\u{2264}" => "is less than or equal to",
        ">=" | "\u{2265}" => "is greater than or equal to",
        "!=" | "!==" | "\u{2260}" => "is not equal to",
        "\u{2248}" | "~=" => "is about",
        "\u{b1}" | "+/-" => "plus or minus",
        "\u{2208}" => "is in",
        "\u{221d}" => "is proportional to",
        _ => return None,
    })
}

/// A superscript digit or sign as the plain character.
pub fn superscript(c: char) -> Option<char> {
    Some(match c {
        '\u{b9}' => '1',
        '\u{b2}' => '2',
        '\u{b3}' => '3',
        '\u{2070}' => '0',
        '\u{2074}'..='\u{2079}' => char::from(b'4' + (c as u32 - 0x2074) as u8),
        '\u{207a}' => '+',
        '\u{207b}' => '-',
        '\u{207f}' => 'n',
        _ => return None,
    })
}

/// A subscript digit as the plain character.
pub fn subscript(c: char) -> Option<char> {
    matches!(c, '\u{2080}'..='\u{2089}').then(|| char::from(b'0' + (c as u32 - 0x2080) as u8))
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Number(Number),
    /// A variable or a Greek letter, as said.
    Name(String),
    Function(&'static str),
    Operator(&'static str),
    Open,
    Close,
    Bar,
    Root,
    Power,
    Under,
    Comma,
    Prime,
    Factorial,
    Percent,
}

/// Splits an expression into its parts. None when something in it is not math.
fn parts(text: &str) -> Option<Vec<Part>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Part> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let rest: String = chars[i..].iter().collect();
            let (number, after) = Number::prefix(&rest)?;
            i += rest.chars().count() - after.chars().count();
            out.push(Part::Number(number));
            continue;
        }
        if c.is_ascii_alphabetic() {
            let end = (i..chars.len()).find(|j| !chars[*j].is_ascii_alphabetic()).unwrap_or(chars.len());
            let run: String = chars[i..end].iter().collect();
            match tables::function(&run) {
                Some(name) if name == "the square root" => out.push(Part::Root),
                Some(name) => out.push(Part::Function(name)),
                // "mx" is a product of variables; anything longer is a word.
                None if run.len() <= 2 => out.extend(run.chars().map(|c| Part::Name(c.to_ascii_uppercase().to_string()))),
                None => return None,
            }
            i = end;
            continue;
        }
        if superscript(c).is_some() {
            out.push(Part::Power);
            let end = (i..chars.len()).find(|j| superscript(chars[*j]).is_none()).unwrap_or(chars.len());
            let raised: String = chars[i..end].iter().filter_map(|c| superscript(*c)).collect();
            match Number::parse(&raised) {
                Some(n) => out.push(Part::Number(n)),
                None => out.extend(parts(&raised)?),
            }
            i = end;
            continue;
        }
        if let Some(digit) = subscript(c) {
            out.push(Part::Under);
            out.push(Part::Number(Number::parse(&digit.to_string())?));
            i += 1;
            continue;
        }
        let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
        if two.chars().count() == 2
            && let Some(name) = operator(&two)
        {
            out.push(Part::Operator(name));
            i += 2;
            continue;
        }
        out.push(match c {
            '(' | '[' | '{' => Part::Open,
            ')' | ']' | '}' => Part::Close,
            '|' => Part::Bar,
            '\u{221a}' => Part::Root,
            '^' => Part::Power,
            '_' => Part::Under,
            ',' => Part::Comma,
            '\'' | '\u{2019}' | '\u{2032}' => Part::Prime,
            '!' => Part::Factorial,
            '%' => Part::Percent,
            '\u{221e}' => Part::Name("infinity".into()),
            '\u{2211}' => Part::Function("the sum"),
            '\u{222b}' => Part::Function("the integral"),
            '\u{2202}' => Part::Name("partial".into()),
            _ => match (tables::greek(c), operator(&c.to_string())) {
                (Some(name), _) => Part::Name(name.into()),
                (None, Some(name)) => Part::Operator(name),
                (None, None) => return None,
            },
        });
        i += 1;
    }
    Some(out)
}

/// An expression written with no spaces, in words; None when `text` is not
/// clearly math (a range, a date, a file name and a hyphenated word are not).
/// With `beside` (it stands next to an operator), a lone number, letter or
/// product counts too.
pub fn expression(text: &str, beside: bool) -> Option<String> {
    if text.len() > 120 {
        return None;
    }
    // "dy/dx" is one name.
    if let [b'd', a, b'/', b'd', b] = text.as_bytes()
        && a.is_ascii_lowercase()
        && b.is_ascii_lowercase()
    {
        return Some(format!("D {} D {}", char::from(a.to_ascii_uppercase()), char::from(b.to_ascii_uppercase())));
    }
    let parts = parts(text)?;
    let variable = |p: &Part| matches!(p, Part::Name(_));
    let names = parts.iter().filter(|p| variable(p)).count();
    let letters = text.chars().filter(char::is_ascii_alphabetic).count();
    let minus = |p: &Part| *p == Part::Operator("minus");
    let strong = parts.iter().any(|p| match p {
        Part::Operator(name) => !matches!(*name, "minus" | "over" | "plus"),
        Part::Root | Part::Power => true,
        _ => false,
    }) || text.chars().any(|c| tables::greek(c).is_some() || subscript(c).is_some() || matches!(c, '\u{221e}' | '\u{2211}' | '\u{222b}'));
    // "3x", "2ab": a number times variables, all lowercase ("3D" and "5K" are names).
    let product = matches!(parts.first(), Some(Part::Number(_))) && names > 0 && names <= 2 && parts.len() == names + 1 && !text.chars().any(|c| c.is_ascii_uppercase());
    // "x+1", "2-x", "a/b", "n-1": single letters and numbers joined by plus, minus or a slash.
    let joined = parts.len() >= 3 && names > 0 && letters == names && parts.iter().any(|p| matches!(p, Part::Operator(_))) && {
        let lone = parts.windows(2).all(|w| !(variable(&w[0]) && variable(&w[1])));
        lone && !text.chars().any(|c| c.is_ascii_uppercase())
    };
    let sum = parts.len() >= 3 && names == 0 && parts.contains(&Part::Operator("plus")) && parts.iter().all(|p| matches!(p, Part::Number(_) | Part::Operator(_)));
    let call = matches!(parts.as_slice(), [Part::Function(_), Part::Open, .., Part::Close])
        || (matches!(parts.as_slice(), [Part::Name(_), Part::Open, _, .., Part::Close]) && letters <= 3)
        || matches!(parts.as_slice(), [Part::Name(_), Part::Prime, Part::Open, _, .., Part::Close]);
    let absolute = matches!(parts.as_slice(), [Part::Bar, _, .., Part::Bar]);
    let alone = beside && !parts.is_empty() && !parts.iter().all(minus);
    (strong || product || joined || sum || call || absolute || alone).then(|| {
        let said = read(&parts);
        // "it is >5": the "is" has been said.
        match parts.as_slice() {
            [Part::Operator(_), _, ..] => said.strip_prefix("is ").map(str::to_string).unwrap_or(said),
            _ => said,
        }
    })
}

/// Where the group that opens at `open` closes.
fn closing(parts: &[Part], open: usize) -> usize {
    let mut depth = 0;
    for (i, p) in parts.iter().enumerate().skip(open) {
        match p {
            Part::Open => depth += 1,
            Part::Close => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    parts.len()
}

/// What follows a root, a power or a function: a group in brackets, or one thing with its sign.
fn argument(parts: &[Part], at: usize) -> (String, usize) {
    match parts.get(at) {
        Some(Part::Open) => {
            let end = closing(parts, at);
            (read(&parts[at + 1..end]), (end + 1).min(parts.len()))
        }
        Some(Part::Operator("minus")) if at + 1 < parts.len() => (read(&parts[at..at + 2]), at + 2),
        Some(_) => (read(&parts[at..=at]), at + 1),
        None => (String::new(), at),
    }
}

fn read(parts: &[Part]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    // True where a sign belongs to what follows it, not between two things.
    let mut fresh = true;
    let mut bar_open = false;
    while i < parts.len() {
        let mut opens = false;
        match &parts[i] {
            Part::Number(n) => {
                // "3/4" on its own is a fraction; longer chains are read across.
                if let (Some(top), Some(Part::Operator("over")), Some(Part::Number(b))) = (n.int(), parts.get(i + 1), parts.get(i + 2))
                    && let Some(bottom) = b.int()
                    && bottom > 0
                    && !matches!(parts.get(i + 3), Some(Part::Operator("over") | Part::Name(_) | Part::Power))
                {
                    out.push(fraction(top, bottom));
                    i += 3;
                    fresh = false;
                    continue;
                }
                out.push(n.words());
            }
            Part::Name(name) => {
                out.push(name.clone());
                // "f(x)" is a function of x.
                let prime = usize::from(parts.get(i + 1) == Some(&Part::Prime));
                if parts.get(i + 1 + prime) == Some(&Part::Open) && matches!(name.as_str(), "F" | "G" | "H" | "P") {
                    let (inside, next) = argument(parts, i + 1 + prime);
                    out.push(format!("{}of {inside}", if prime == 1 { "prime " } else { "" }));
                    i = next;
                    fresh = false;
                    continue;
                }
            }
            Part::Function(name) => {
                let of = matches!(*name, "the limit" | "the max" | "the min" | "the absolute value" | "the sum" | "the integral" | "the exponential");
                out.push((*name).into());
                // "log_2(8)" and "sin^2(x)": what is under or over the name comes first.
                i += 1;
                match parts.get(i) {
                    Some(Part::Under) => {
                        let (base, next) = argument(parts, i + 1);
                        out.push(format!("base {base}"));
                        i = next;
                    }
                    Some(Part::Power) => {
                        let (said, next) = power(parts, i + 1);
                        out.push(said);
                        i = next;
                    }
                    _ => {}
                }
                if i < parts.len() {
                    let (inside, next) = argument(parts, i);
                    out.push(if of || parts.get(i) == Some(&Part::Open) { format!("of {inside}") } else { inside });
                    i = next;
                }
                fresh = false;
                continue;
            }
            Part::Root => {
                let (inside, next) = argument(parts, i + 1);
                out.push(format!("the square root of {inside}").trim_end().to_string());
                i = next;
                fresh = false;
                continue;
            }
            Part::Power => {
                let (said, next) = power(parts, i + 1);
                out.push(said);
                i = next;
                fresh = false;
                continue;
            }
            Part::Under => {
                let (below, next) = argument(parts, i + 1);
                out.push(format!("sub {below}"));
                i = next;
                fresh = false;
                continue;
            }
            Part::Operator("minus") if fresh => {
                out.push("negative".into());
                opens = true;
            }
            Part::Operator(name) => {
                out.push((*name).into());
                opens = true;
            }
            Part::Open => {
                let end = closing(parts, i);
                if i > 0 && !fresh {
                    out.push("times".into());
                }
                // A group of one thing needs no words around it.
                let inside = read(&parts[i + 1..end]);
                let one = end.saturating_sub(i) <= 3;
                let last = end + 1 >= parts.len();
                out.push(if one { inside } else { format!("the quantity {inside}{}", if last { "" } else { "," }) });
                i = (end + 1).min(parts.len());
                fresh = false;
                continue;
            }
            Part::Bar => {
                bar_open = !bar_open;
                if bar_open {
                    out.push("the absolute value of".into());
                    opens = true;
                }
            }
            Part::Comma => {
                if let Some(last) = out.last_mut() {
                    last.push(',');
                }
                opens = true;
            }
            Part::Prime => out.push("prime".into()),
            Part::Factorial => out.push("factorial".into()),
            Part::Percent => out.push("percent".into()),
            Part::Close => {}
        }
        fresh = opens;
        i += 1;
    }
    out.retain(|w| !w.is_empty());
    out.join(" ")
}

/// The power that starts at `at`: "squared", "cubed", "to the fourth", "to the negative two".
fn power(parts: &[Part], at: usize) -> (String, usize) {
    if let Some(Part::Number(n)) = parts.get(at)
        && !n.negative
    {
        return match n.int() {
            Some(2) => ("squared".into(), at + 1),
            Some(3) => ("cubed".into(), at + 1),
            Some(k) => (format!("to the {}", ordinal(k)), at + 1),
            None => (format!("to the {}", n.words()), at + 1),
        };
    }
    let (said, next) = argument(parts, at);
    (format!("to the {said}"), next)
}

/* ------------------------------------------------------------ chemistry */

/// A charge written on its own, after a formula: "2-", "3+", "-".
pub fn charge(text: &str) -> Option<String> {
    let sign = match text.chars().last()? {
        '+' => "plus",
        '-' | '\u{2212}' => "minus",
        _ => return None,
    };
    let digits = text.trim_end_matches(['+', '-', '\u{2212}']);
    match digits {
        "" => Some(sign.into()),
        d if d.len() == 1 => d.parse().ok().map(|n| format!("{} {sign}", cardinal(n))),
        _ => None,
    }
}

/// A chemical formula in letters and numbers, and whether it carries its
/// charge already. None when `text` is not one.
pub fn formula(text: &str) -> Option<(String, bool)> {
    if !text.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '(') || text.len() > 60 {
        return None;
    }
    // Small raised and lowered figures as plain ones, with "^" before a raised charge.
    let mut plain = String::new();
    let mut raised = false;
    for c in text.chars() {
        if let Some(s) = superscript(c) {
            if !raised && !plain.ends_with('^') {
                plain.push('^');
            }
            raised = true;
            plain.push(s);
        } else {
            plain.push(subscript(c).unwrap_or(if c == '\u{2212}' { '-' } else { c }));
        }
    }
    let lowered = text.chars().any(|c| subscript(c).is_some());
    let mut signed: Option<String> = None;
    if let Some((base, over)) = plain.clone().split_once('^') {
        signed = Some(charge(over.trim_matches(['{', '}']))?);
        plain = base.to_string();
    } else if plain.ends_with(['+', '-']) {
        let sign = plain.pop()?;
        let figures = plain.chars().rev().take_while(char::is_ascii_digit).count();
        let atoms = plain.chars().filter(char::is_ascii_uppercase).count();
        // "Ca2+" carries two; "NO3-" has three oxygens and carries one; "SO42-" has four and carries two.
        let split = figures == 2 || (figures == 1 && atoms == 1);
        let amount = if split { plain.pop() } else { None };
        signed = Some(charge(&amount.into_iter().chain([sign]).collect::<String>())?);
        if figures == 0 && !tables::PLAIN_IONS.contains(&plain.as_str()) {
            return None;
        }
    }

    let chars: Vec<char> = plain.chars().collect();
    let mut said: Vec<String> = Vec::new();
    let (mut atoms, mut figures, mut i) = (0, 0, 0);
    let mut kinds: Vec<String> = Vec::new();
    let count = |at: usize| chars[at..].iter().take_while(|c| c.is_ascii_digit()).count();
    if chars.first().is_some_and(char::is_ascii_digit) {
        // "2H2O": how many of it.
        let n = count(0);
        said.push(cardinal(chars[..n].iter().collect::<String>().parse().ok()?));
        i = n;
    }
    while i < chars.len() {
        match chars[i] {
            '(' | ')' => i += 1,
            '\u{b7}' => {
                said.push("dot".into());
                i += 1;
            }
            c if c.is_ascii_digit() => {
                let n = count(i);
                let figure: u64 = chars[i..i + n].iter().collect::<String>().parse().ok()?;
                if figure > 99 {
                    return None;
                }
                said.push(cardinal(figure));
                figures += 1;
                i += n;
            }
            c if c.is_ascii_uppercase() => {
                let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
                let symbol = if two.len() == 2 && two.ends_with(|c: char| c.is_ascii_lowercase()) { two } else { c.to_string() };
                if !tables::ELEMENTS.contains(&symbol.as_str()) {
                    return None;
                }
                i += symbol.len();
                atoms += 1;
                said.extend(symbol.chars().map(|c| c.to_ascii_uppercase().to_string()));
                kinds.push(symbol);
            }
            _ => return None,
        }
    }
    let twins = ["H2", "N2", "O2", "O3", "F2", "Cl2", "Br2", "I2"].contains(&plain.as_str());
    let real = signed.is_some() || lowered || twins || (atoms >= 2 && figures > 0) || tables::PLAIN_FORMULAS.contains(&plain.as_str());
    if !real || kinds.is_empty() {
        return None;
    }
    let mut out = said.join(" ");
    let carries = signed.is_some();
    if let Some(signed) = signed {
        // A pause keeps the count of atoms apart from the charge.
        out.push_str(if figures > 0 && signed.contains(' ') { ", " } else { " " });
        out.push_str(&signed);
    }
    Some((out, carries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_are_read_out() {
        for (written, said) in [
            ("x^2", "X squared"),
            ("x\u{b2}+3x=10", "X squared plus three X equals ten"),
            ("sqrt(16)", "the square root of sixteen"),
            ("\u{221a}2", "the square root of two"),
            ("10^-3", "ten to the negative three"),
            ("f(x)", "F of X"),
            ("2(x+3)", "two times the quantity X plus three"),
            ("a/b", "A over B"),
            ("x<=5", "X is less than or equal to five"),
            ("\u{3c0}", "pi"),
            ("3x", "three X"),
            ("n!=0", "N is not equal to zero"),
            ("x\u{2081}", "X sub one"),
            ("|x|", "the absolute value of X"),
        ] {
            assert_eq!(expression(written, false).as_deref(), Some(said), "{written}");
        }
    }

    #[test]
    fn ranges_names_and_words_are_not_math() {
        for text in ["10-20", "3/4", "well-known", "5K", "3D", "notes.txt", "foo=bar", "hello", "x", "5"] {
            assert_eq!(expression(text, false), None, "{text}");
        }
        assert_eq!(expression("mx", true).as_deref(), Some("M X"));
        assert_eq!(expression("-5", true).as_deref(), Some("negative five"));
    }

    #[test]
    fn chemistry_is_spelled_with_its_charge() {
        let said = |t: &str| formula(t).map(|(s, _)| s);
        for (written, heard) in [
            ("H2O", "H two O"),
            ("CO2", "C O two"),
            ("NO3-", "N O three minus"),
            ("NH4+", "N H four plus"),
            ("Ca2+", "C A two plus"),
            ("SO42-", "S O four, two minus"),
            ("SO\u{2084}\u{b2}\u{207b}", "S O four, two minus"),
            ("PO4^3-", "P O four, three minus"),
            ("Ca(OH)2", "C A O H two"),
            ("NaCl", "N A C L"),
            ("2H2O", "two H two O"),
        ] {
            assert_eq!(said(written).as_deref(), Some(heard), "{written}");
        }
        for text in ["A+", "C++", "GPT-4", "B12", "MP3", "Hello", "Co", "No-", "H264"] {
            assert_eq!(said(text), None, "{text}");
        }
        assert_eq!(charge("2-").as_deref(), Some("two minus"));
        assert_eq!(charge("20-"), None);
    }
}
