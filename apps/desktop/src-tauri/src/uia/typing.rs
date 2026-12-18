//! How Flow types, as pure logic the platforms share:
//!
//! - `math_keys` turns math written in LaTeX into the keys a person presses in
//!   a web math editor (MathQuill and the editors built like it: DeltaMath,
//!   Desmos, IXL, many homework sites). "/" opens a fraction, "^" an exponent,
//!   "√" a square root, and the Right arrow (`MOVE_RIGHT` in the text) leaves
//!   each one.
//! - `pauses` is the wait after each key: as short as apps take reliably, or,
//!   when the person asked for a human pace, the rhythm of a person typing: a
//!   little uneven, a beat after a word, longer after a sentence.
//! - `pick_option` finds the option a person means by its words, in a menu or
//!   a dropdown.

/// In text to type: press the Right arrow here instead of typing a character.
/// A character from the Private Use Area, which no text Flow is given holds.
pub const MOVE_RIGHT: char = '\u{E000}';

/// Typing longer than this goes out at once (a paste, the field's own
/// insert, or keys in quick chunks) instead of key by key (Agent speed): a
/// short word still gets real keys, so a page that reacts to each key (a
/// search box, an answer checker) sees them.
pub const KEY_BY_KEY_LIMIT: usize = 12;

/// Text Flow types key by key: math for an editor always (only real keys
/// build it); other text when it is short and on one line. A line break typed
/// as a key would be the Return key, which sends a message in a chat app, so
/// such text is inserted whole instead, as is anything longer than
/// `KEY_BY_KEY_LIMIT`. Where the text may go at all (a password field, a
/// terminal, a field holding someone else's words) is decided before this.
pub fn key_by_key(text: &str) -> bool {
    has_moves(text) || (typed_len(text) <= KEY_BY_KEY_LIMIT && !text.contains(['\n', '\r', '\t']))
}

/// The whole of a typed text never takes longer than this.
const MAX_TOTAL_MS: u32 = 7_000;

/// The text holds a Right arrow to press.
pub fn has_moves(text: &str) -> bool {
    text.contains(MOVE_RIGHT)
}

/// The text as a person would read it, with the arrows shown as "→".
#[cfg(test)]
pub fn shown(text: &str) -> String {
    text.replace(MOVE_RIGHT, "→")
}

/// Characters a person types, arrows not counted.
pub fn typed_len(text: &str) -> usize {
    text.chars().filter(|c| *c != MOVE_RIGHT).count()
}

/// The wait after a key at full speed: enough for a web math editor to take each one in turn.
const QUICK_MS: u32 = 8;

/// The person asked for a human pace, for the task that runs now.
static HUMAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets how Flow types from now on: at a person's rhythm, or as fast as apps take it.
pub fn set_human(on: bool) {
    HUMAN.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Milliseconds to wait after each character of `text` at the pace set now.
pub fn pauses(text: &str) -> Vec<u32> {
    if HUMAN.load(std::sync::atomic::Ordering::Relaxed) { human_pauses(text) } else { vec![QUICK_MS; text.chars().count()] }
}

/// Milliseconds to wait after each character of `text`, as a person types:
/// about 30 ms a key, uneven, a beat after a space, longer after the end of a
/// sentence or a line. The same text always gets the same rhythm. A long text
/// is sped up so the whole never takes more than seven seconds.
fn human_pauses(text: &str) -> Vec<u32> {
    let mut seed: u32 = 0x9E37_79B9;
    let mut out: Vec<u32> = text
        .chars()
        .map(|c| {
            // xorshift: an even spread without a random number crate.
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let jitter = seed % 29; // 0..=28
            let base = 18 + jitter;
            base + match c {
                ' ' => 22,
                '.' | '!' | '?' | ';' | ':' => 70,
                ',' => 35,
                '\n' => 120,
                MOVE_RIGHT => 30,
                _ => 0,
            }
        })
        .collect();
    let total: u32 = out.iter().sum();
    if total > MAX_TOTAL_MS {
        for pause in &mut out {
            *pause = (*pause * MAX_TOTAL_MS / total).max(2);
        }
    }
    out
}

/* ------------------------------------------------------------ options */

fn norm(text: &str) -> String {
    text.replace("...", "\u{2026}").to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The option `want` names among `options`: the same words (case and spacing
/// aside), else the only one that starts with them, else the only one that
/// holds them. Two or more that fit equally well name none: Flow never
/// guesses between them.
pub fn pick_option<S: AsRef<str>>(options: &[S], want: &str) -> Option<usize> {
    let want = norm(want);
    if want.is_empty() {
        return None;
    }
    let names: Vec<String> = options.iter().map(|o| norm(o.as_ref())).collect();
    if let Some(i) = names.iter().position(|n| *n == want) {
        return Some(i);
    }
    let only = |fits: &dyn Fn(&str) -> bool| {
        let found: Vec<usize> = names.iter().enumerate().filter(|(_, n)| !n.is_empty() && fits(n)).map(|(i, _)| i).collect();
        (found.len() == 1).then(|| found[0])
    };
    only(&|n| n.starts_with(&want)).or_else(|| only(&|n| n.contains(&want)))
}

/// The options to name back when none fits, a few at most.
pub fn some_options<S: AsRef<str>>(options: &[S], at_most: usize) -> String {
    let names: Vec<&str> = options.iter().map(|o| o.as_ref().trim()).filter(|o| !o.is_empty()).collect();
    let mut said = names.iter().take(at_most).copied().collect::<Vec<_>>().join(" | ");
    if names.len() > at_most {
        said.push_str(&format!(" (and {} more)", names.len() - at_most));
    }
    said
}

/* --------------------------------------------------------------- math */

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Char(char),
    Cmd(String),
    Group(Vec<Tok>),
    /// `[...]`, only after `\sqrt`.
    Optional(Vec<Tok>),
}

fn parse(chars: &[char], at: &mut usize, until: Option<char>) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    while *at < chars.len() {
        let c = chars[*at];
        *at += 1;
        match c {
            '{' => out.push(Tok::Group(parse(chars, at, Some('}'))?)),
            '}' | ']' if until == Some(c) => return Ok(out),
            '}' => return Err("The math has a \"}\" with no \"{\" before it.".into()),
            '\\' => {
                let start = *at;
                while *at < chars.len() && chars[*at].is_ascii_alphabetic() {
                    *at += 1;
                }
                if *at == start {
                    // A one-character command: \{ \} \% \, \; \! "\ ".
                    let Some(&one) = chars.get(*at) else { return Err("The math ends with a lone \"\\\".".into()) };
                    *at += 1;
                    out.push(Tok::Cmd(one.to_string()));
                } else {
                    let name: String = chars[start..*at].iter().collect();
                    out.push(Tok::Cmd(name.clone()));
                    if matches!(name.as_str(), "sqrt") && chars.get(*at) == Some(&'[') {
                        *at += 1;
                        out.push(Tok::Optional(parse(chars, at, Some(']'))?));
                    }
                }
            }
            _ => out.push(Tok::Char(c)),
        }
    }
    match until {
        Some('}') => Err("The math has a \"{\" that is never closed.".into()),
        Some(_) => Err("The math has a \"[\" that is never closed.".into()),
        None => Ok(out),
    }
}

/// What came last, which decides what "/" would take as its numerator.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    /// Nothing yet, an operator, or an opening bracket: "/" takes nothing.
    Open,
    /// A digit.
    Digit,
    /// A letter, a closing bracket, or a finished fraction, power or root.
    Thing,
}

struct Math {
    out: String,
    last: Last,
}

/// Symbols math editors take as a character of their own.
fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "cdot" => "*",
        "times" => "×",
        "div" => "÷",
        "pm" => "±",
        "mp" => "∓",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "ne" | "neq" => "≠",
        "approx" => "≈",
        "infty" => "∞",
        "degree" | "circ" => "°",
        "pi" => "π",
        "theta" => "θ",
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "Delta" => "Δ",
        "lambda" => "λ",
        "mu" => "μ",
        "sigma" => "σ",
        "Sigma" => "Σ",
        "phi" => "φ",
        "omega" => "ω",
        "%" => "%",
        "{" => "{",
        "}" => "}",
        "$" => "$",
        "#" => "#",
        "&" => "&",
        "_" => "_",
        "|" | "vert" | "mid" => "|",
        _ => return None,
    })
}

/// Function names a math editor turns into an operator as their letters are typed.
const FUNCTIONS: &[&str] = &["sin", "cos", "tan", "sec", "csc", "cot", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "log", "ln", "exp", "min", "max", "lim", "det", "gcd"];

impl Math {
    fn char(&mut self, c: char) {
        self.out.push(c);
        self.last = match c {
            '0'..='9' | '.' => Last::Digit,
            c if c.is_alphanumeric() => Last::Thing,
            ')' | ']' | '|' | '!' | '%' | '°' => Last::Thing,
            _ => Last::Open,
        };
    }

    fn text(&mut self, text: &str) {
        for c in text.chars() {
            self.char(c);
        }
    }

    /// Typed into a box (numerator, exponent, root) the editor opened; then Right leaves it.
    fn boxed(&mut self, inside: &Tok) -> Result<(), String> {
        self.last = Last::Open;
        match inside {
            Tok::Group(toks) | Tok::Optional(toks) => self.all(toks)?,
            one => self.all(std::slice::from_ref(one))?,
        }
        self.out.push(MOVE_RIGHT);
        Ok(())
    }

    fn fraction(&mut self, top: &Tok, bottom: &Tok) -> Result<(), String> {
        match self.last {
            Last::Digit => {
                return Err(
                    "A fraction right after a number reads as a mixed number, which math editors take differently. Write it as an improper fraction, or as a sum such as 2+\\frac{1}{3}.".into()
                );
            }
            // Something before it would become the numerator: a times sign keeps it apart (x·½ is x½).
            Last::Thing => self.out.push('*'),
            Last::Open => {}
        }
        self.out.push('/');
        // "/" with nothing before it opens an empty fraction with the caret in the numerator;
        // Right leaves the numerator for the denominator, and the denominator for after the fraction.
        self.boxed(top)?;
        self.boxed(bottom)?;
        self.last = Last::Thing;
        Ok(())
    }

    fn all(&mut self, toks: &[Tok]) -> Result<(), String> {
        let mut i = 0;
        let next = |i: &mut usize, what: &str| -> Result<Tok, String> {
            *i += 1;
            toks.get(*i).cloned().ok_or_else(|| format!("{what} needs something after it."))
        };
        while i < toks.len() {
            match &toks[i] {
                Tok::Char(c) if c.is_whitespace() => {}
                Tok::Char('^') | Tok::Char('_') => {
                    let mark = if toks[i] == Tok::Char('^') { '^' } else { '_' };
                    let inside = next(&mut i, if mark == '^' { "\"^\"" } else { "\"_\"" })?;
                    self.out.push(mark);
                    self.boxed(&inside)?;
                    self.last = Last::Thing;
                }
                Tok::Char('/') => {
                    // A plain "a/b": the editor takes what came before as the numerator;
                    // the denominator is the next group, or the next run of digits and letters.
                    self.out.push('/');
                    self.last = Last::Open;
                    match toks.get(i + 1) {
                        Some(Tok::Group(inner)) => {
                            i += 1;
                            self.all(inner)?;
                        }
                        _ => {
                            while let Some(Tok::Char(c)) = toks.get(i + 1)
                                && (c.is_alphanumeric() || *c == '.')
                            {
                                i += 1;
                                self.char(*c);
                            }
                        }
                    }
                    self.out.push(MOVE_RIGHT);
                    self.last = Last::Thing;
                }
                Tok::Char(c) => self.char(*c),
                Tok::Group(inner) => self.all(inner)?,
                Tok::Optional(inner) => self.all(inner)?,
                Tok::Cmd(name) => match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let top = next(&mut i, "\\frac")?;
                        let bottom = next(&mut i, "\\frac")?;
                        self.fraction(&top, &bottom)?;
                    }
                    "sqrt" => {
                        if let Some(Tok::Optional(index)) = toks.get(i + 1) {
                            let index = Tok::Group(index.clone());
                            i += 1;
                            let inside = next(&mut i, "\\sqrt")?;
                            // An nth root: its index first, then Right to the radicand.
                            self.out.push_str("\\nthroot ");
                            self.boxed(&index)?;
                            self.boxed(&inside)?;
                        } else {
                            let inside = next(&mut i, "\\sqrt")?;
                            self.out.push('√');
                            self.boxed(&inside)?;
                        }
                        self.last = Last::Thing;
                    }
                    "left" | "right" | "big" | "Big" | "bigl" | "bigr" | "displaystyle" | "mathrm" | "operatorname" => {}
                    "text" | "textrm" | "mbox" => {
                        let inside = next(&mut i, "\\text")?;
                        self.all(std::slice::from_ref(&inside))?;
                    }
                    "," | ";" | ":" | "!" | " " | "quad" | "qquad" => {}
                    "lt" => self.char('<'),
                    "gt" => self.char('>'),
                    f if FUNCTIONS.contains(&f) => self.text(f),
                    other => match symbol(other) {
                        Some(s) => self.text(s),
                        None => return Err(format!("Flow does not know how to type \\{other} into a math editor. Write it another way (for example with ^, \\frac, \\sqrt, or the symbol itself).")),
                    },
                },
            }
            i += 1;
        }
        Ok(())
    }
}

/// The keys for math written in LaTeX (\frac{3}{4}, x^{2}, \sqrt{16},
/// \le, \pi; a plain 3/4 too), as text with `MOVE_RIGHT` where the Right
/// arrow leaves a fraction, an exponent or a root.
pub fn math_keys(latex: &str) -> Result<String, String> {
    let chars: Vec<char> = latex.trim().trim_start_matches('$').trim_end_matches('$').chars().collect();
    let mut at = 0;
    let toks = parse(&chars, &mut at, None)?;
    let mut math = Math { out: String::new(), last: Last::Open };
    math.all(&toks)?;
    if math.out.is_empty() {
        return Err("There is no math to type.".into());
    }
    Ok(math.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(latex: &str) -> String {
        shown(&math_keys(latex).unwrap())
    }

    #[test]
    fn math_fractions_powers_and_roots_become_editor_keys() {
        assert_eq!(keys("\\frac{3}{4}"), "/3→4→");
        assert_eq!(keys("x+\\frac{x+1}{2}=5"), "x+/x+1→2→=5");
        assert_eq!(keys("x^{2}+3x"), "x^2→+3x");
        assert_eq!(keys("2^3"), "2^3→");
        assert_eq!(keys("x^{10}"), "x^10→");
        assert_eq!(keys("\\sqrt{16}+1"), "√16→+1");
        assert_eq!(keys("\\sqrt[3]{27}"), "\\nthroot 3→27→");
        assert_eq!(keys("a_{1}"), "a_1→");
        assert_eq!(keys("\\frac{\\sqrt{2}}{x^{2}}"), "/√2→→x^2→→");
        assert_eq!(keys("$3/4$"), "3/4→", "a plain fraction keeps its numerator");
        assert_eq!(keys("(x+1)/2"), "(x+1)/2→");
    }

    #[test]
    fn math_symbols_and_functions_are_typed_as_people_type_them() {
        assert_eq!(keys("x \\le 5"), "x≤5");
        assert_eq!(keys("2\\pi r"), "2πr");
        assert_eq!(keys("3 \\cdot 4"), "3*4");
        assert_eq!(keys("\\sin(x)"), "sin(x)");
        assert_eq!(keys("\\left(x+1\\right)"), "(x+1)");
        assert_eq!(keys("90^\\circ"), "90^°→");
        assert_eq!(keys("x\\frac{1}{2}"), "x*/1→2→", "a letter before a fraction is kept out of it");
    }

    #[test]
    fn math_that_cannot_be_typed_says_why() {
        assert!(math_keys("2\\frac{1}{3}").unwrap_err().contains("mixed number"));
        assert!(math_keys("\\frac{1}{2").unwrap_err().contains("never closed"));
        assert!(math_keys("x}").is_err());
        assert!(math_keys("\\weird{x}").unwrap_err().contains("\\weird"));
        assert!(math_keys("  ").is_err());
        assert!(math_keys("x^").is_err());
    }

    #[test]
    fn skydive_speed_only_short_text_is_typed_key_by_key() {
        assert!(key_by_key("hello"));
        assert!(key_by_key("twelve chars"), "exactly the limit");
        assert!(!key_by_key("thirteen char"), "one more goes out at once");
        assert!(!key_by_key("Dear Ada, thanks for the notes."));
        assert!(!key_by_key("hi\nthere"), "a line break is never the Return key");
        assert!(!key_by_key("a\tb"));
        let math = math_keys("\\frac{3}{4} + \\frac{100}{200} + x^{2}").unwrap();
        assert!(typed_len(&math) > KEY_BY_KEY_LIMIT && key_by_key(&math), "math is always real keys, however long");
    }

    #[test]
    fn typing_rhythm_is_uneven_steady_and_capped() {
        let one = human_pauses("Hello there. How are you?");
        assert_eq!(one, human_pauses("Hello there. How are you?"), "the same text, the same rhythm");
        assert_eq!(one.len(), 25);
        assert!(one.iter().all(|&p| (18..=200).contains(&p)));
        assert!(one.windows(2).any(|w| w[0] != w[1]), "not a metronome");
        // A beat after the end of a sentence.
        assert!(one[11] > one[10]);
        let long = "word ".repeat(400);
        let total: u32 = human_pauses(&long).iter().sum();
        assert!(total <= MAX_TOTAL_MS + 2 * 2000, "{total}");
        assert!(human_pauses(&long).iter().all(|&p| p >= 2));
        assert!(human_pauses("").is_empty());
        // Unless a human pace was asked for, nothing waits longer than the keys need.
        assert_eq!(pauses("ab c"), vec![QUICK_MS; 4]);
    }

    #[test]
    fn options_are_found_by_their_words_and_never_guessed() {
        let sizes = ["Small", "Medium", "Large", "Extra Large"];
        assert_eq!(pick_option(&sizes, "large"), Some(2), "the same words win over a longer name");
        assert_eq!(pick_option(&sizes, " medium "), Some(1));
        assert_eq!(pick_option(&sizes, "Extra"), Some(3), "the only one starting with it");
        assert_eq!(pick_option(&sizes, "med"), Some(1));
        assert_eq!(pick_option(&sizes, "Huge"), None);
        assert_eq!(pick_option(&["Blue", "Light Blue", "Dark Blue"], "blue"), Some(0));
        assert_eq!(pick_option(&["Light Blue", "Dark Blue"], "blue"), None, "two fit: no guess");
        assert_eq!(pick_option(&["Show More..."], "show more…"), Some(0));
        assert_eq!(pick_option(&["", "1.5"], ""), None);
        assert_eq!(some_options(&["A", "", "B", "C"], 2), "A | B (and 1 more)");
    }
}
