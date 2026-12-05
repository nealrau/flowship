//! Keys and shortcuts as macOS virtual key codes and modifier flags, for
//! events posted to one process. "cmd+shift+t", "Command-Option-Esc",
//! "return", "cmd++" (the plus key), and "cmd+-" all parse. Letters, digits,
//! and punctuation use their ANSI (US) key positions, which is where
//! shortcuts live on most layouts.

/// `CGEventFlags` bits.
pub const COMMAND: u64 = 0x0010_0000;
pub const SHIFT: u64 = 0x0002_0000;
pub const OPTION: u64 = 0x0008_0000;
pub const CONTROL: u64 = 0x0004_0000;
pub const FUNCTION: u64 = 0x0080_0000;

/// One key press with modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub code: u16,
    pub flags: u64,
}

const TAB: u16 = 48;
const ESCAPE: u16 = 53;
const LEFT: u16 = 123;
const RIGHT: u16 = 124;
const DOWN: u16 = 125;
const UP: u16 = 126;

impl Chord {
    /// Tab, Escape, and the arrows only move focus, so they are allowed even
    /// when a password field has the keyboard.
    pub fn moves_focus(&self) -> bool {
        let plain = self.flags & !SHIFT == 0;
        plain && matches!(self.code, TAB | ESCAPE | LEFT | RIGHT | DOWN | UP)
    }
    /// Tab and Shift+Tab: the keys whose job is to move the keyboard focus to
    /// another field.
    pub fn leaves_field(&self) -> bool {
        self.code == TAB && self.flags & !SHIFT == 0
    }
}

/// Several shortcuts separated by spaces.
pub fn parse_all(keys: &str) -> Result<Vec<Chord>, String> {
    let chords: Vec<Chord> = keys.split_whitespace().map(parse).collect::<Result<_, _>>()?;
    if chords.is_empty() {
        return Err("Name a key or shortcut, such as return or cmd+s.".into());
    }
    Ok(chords)
}

/// One shortcut. Parts are joined by "+", or by "-" when there is no "+".
pub fn parse(shortcut: &str) -> Result<Chord, String> {
    let text = shortcut.trim();
    let parts: Vec<&str> = if text.contains('+') { split_keeping_last(text, '+') } else { split_keeping_last(text, '-') };
    let Some((key, modifiers)) = parts.split_last() else {
        return Err(format!("\"{shortcut}\" is not a key."));
    };
    let mut flags = 0;
    for m in modifiers {
        flags |= match m.trim().to_lowercase().as_str() {
            "cmd" | "command" | "\u{2318}" | "meta" | "super" => COMMAND,
            "shift" | "\u{21e7}" => SHIFT,
            "option" | "opt" | "alt" | "\u{2325}" => OPTION,
            "ctrl" | "control" | "\u{2303}" => CONTROL,
            "fn" | "function" => FUNCTION,
            other => return Err(format!("\"{other}\" in \"{shortcut}\" is not a modifier; use cmd, shift, option, ctrl, or fn.")),
        };
    }
    let (code, extra) = key_code(key).ok_or_else(|| format!("\"{key}\" in \"{shortcut}\" is not a key Flow knows."))?;
    Ok(Chord { code, flags: flags | extra })
}

/// Splits on `sep`, treating a trailing separator as the key itself ("cmd++", "cmd+-").
fn split_keeping_last(text: &str, sep: char) -> Vec<&str> {
    if text.len() > 1
        && let Some(head) = text.strip_suffix(sep)
        && head.ends_with(sep)
    {
        let mut parts: Vec<&str> = head.trim_end_matches(sep).split(sep).collect();
        parts.push(&text[text.len() - sep.len_utf8()..]);
        return parts;
    }
    text.split(sep).collect()
}

/// The key code for a key name or character, and flags it needs ("+" is shift and "=").
fn key_code(key: &str) -> Option<(u16, u64)> {
    let key = key.trim();
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return char_code(c.to_ascii_lowercase());
    }
    let lower = key.to_lowercase().replace([' ', '-'], "_");
    let named = match lower.as_str() {
        "return" | "enter" => Some(36),
        "keypad_enter" => Some(76),
        "tab" => Some(TAB),
        "space" | "spacebar" => Some(49),
        "delete" | "backspace" => Some(51),
        "forward_delete" | "fwd_delete" | "del" => Some(117),
        "escape" | "esc" => Some(ESCAPE),
        "left" | "arrow_left" | "left_arrow" => Some(LEFT),
        "right" | "arrow_right" | "right_arrow" => Some(RIGHT),
        "down" | "arrow_down" | "down_arrow" => Some(DOWN),
        "up" | "arrow_up" | "up_arrow" => Some(UP),
        "home" => Some(115),
        "end" => Some(119),
        "page_up" | "pageup" | "pgup" => Some(116),
        "page_down" | "pagedown" | "pgdn" => Some(121),
        "f1" => Some(122),
        "f2" => Some(120),
        "f3" => Some(99),
        "f4" => Some(118),
        "f5" => Some(96),
        "f6" => Some(97),
        "f7" => Some(98),
        "f8" => Some(100),
        "f9" => Some(101),
        "f10" => Some(109),
        "f11" => Some(103),
        "f12" => Some(111),
        "f13" => Some(105),
        "f14" => Some(107),
        "f15" => Some(113),
        "plus" => return Some((24, SHIFT)),
        "minus" => Some(27),
        "comma" => Some(43),
        "period" => Some(47),
        "slash" => Some(44),
        _ => None,
    };
    named.map(|code| (code, 0))
}

/// Letters, digits, and punctuation at their ANSI positions.
fn char_code(c: char) -> Option<(u16, u64)> {
    let code = match c {
        'a' => 0,
        's' => 1,
        'd' => 2,
        'f' => 3,
        'h' => 4,
        'g' => 5,
        'z' => 6,
        'x' => 7,
        'c' => 8,
        'v' => 9,
        'b' => 11,
        'q' => 12,
        'w' => 13,
        'e' => 14,
        'r' => 15,
        'y' => 16,
        't' => 17,
        '1' => 18,
        '2' => 19,
        '3' => 20,
        '4' => 21,
        '6' => 22,
        '5' => 23,
        '=' => 24,
        '9' => 25,
        '7' => 26,
        '-' => 27,
        '8' => 28,
        '0' => 29,
        ']' => 30,
        'o' => 31,
        'u' => 32,
        '[' => 33,
        'i' => 34,
        'p' => 35,
        'l' => 37,
        'j' => 38,
        '\'' => 39,
        'k' => 40,
        ';' => 41,
        '\\' => 42,
        ',' => 43,
        '/' => 44,
        'n' => 45,
        'm' => 46,
        '.' => 47,
        '`' => 50,
        '+' => return Some((24, SHIFT)),
        _ => return None,
    };
    Some((code, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse_to_codes_and_flags() {
        assert_eq!(parse("cmd+s"), Ok(Chord { code: 1, flags: COMMAND }));
        assert_eq!(parse("cmd+shift+t"), Ok(Chord { code: 17, flags: COMMAND | SHIFT }));
        assert_eq!(parse("Command-Option-Esc"), Ok(Chord { code: 53, flags: COMMAND | OPTION }));
        assert_eq!(parse("return"), Ok(Chord { code: 36, flags: 0 }));
        assert_eq!(parse("ctrl+a"), Ok(Chord { code: 0, flags: CONTROL }));
        assert_eq!(parse("cmd++"), Ok(Chord { code: 24, flags: COMMAND | SHIFT }));
        assert_eq!(parse("cmd+-"), Ok(Chord { code: 27, flags: COMMAND }));
        assert_eq!(parse("page down"), Ok(Chord { code: 121, flags: 0 }));
        assert_eq!(parse("F5"), Ok(Chord { code: 96, flags: 0 }));
        assert!(parse("cmd+hyper").is_err());
        assert!(parse("meta+").is_err());
        assert!(parse("wiggle").is_err());
        assert_eq!(parse_all("cmd+a delete").unwrap().len(), 2);
        assert!(parse_all("  ").is_err());
    }

    #[test]
    fn only_focus_keys_count_as_moving_focus() {
        assert!(parse("tab").unwrap().moves_focus());
        assert!(parse("shift+tab").unwrap().moves_focus());
        assert!(parse("escape").unwrap().moves_focus());
        assert!(parse("down").unwrap().moves_focus());
        assert!(!parse("a").unwrap().moves_focus());
        assert!(!parse("return").unwrap().moves_focus());
        assert!(!parse("cmd+v").unwrap().moves_focus());
        assert!(!parse("cmd+tab").unwrap().moves_focus());
    }
}
