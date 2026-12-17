//! Flow's tools for visual controls (the interaction course): `zoom` (a close
//! picture with a grid labelled in the window picture's pixels), `locate`
//! (staff lines and pitches, a graph's axes and scale, a piano's keys, measured
//! from the pixels by `uia::locate` and given as exact points), and
//! `set_slider` (a slider to an exact value: its value set directly, else its
//! keys with the step measured, checked each time). Also the small pure parts
//! the screen loop uses around them: key repeats ("down*3"), held modifiers,
//! and where the picture changed after a pointer action.

use crate::code::tools::ToolSpec;
use crate::uia::locate::{self, Clef, Gray, Pitch, Word};
use crate::uia::perceive::View;
use serde_json::{Value, json};
use std::fmt::Write as _;

/// The guidance for visual controls in the screen task's prompt: one line each.
pub const PROMPT: &str = "Visual controls:
- Choose by role, not by guess: click selects a row or list item and presses a button; choose_option for any dropdown; set_slider for a slider or a value you drag to.
- Multiple choice and checkboxes: select, then check in the change that the right ones show as selected and no others.
- A graph: call locate with what \"graph\" first; it reads the axes and their numbers and gives the exact pixel of each point you name. Never estimate a point from the picture.
- A music staff: call locate with what \"staff\" and the notes (\"C4\", \"F#4\", \"Bb3\"); it finds the lines and computes each note's height. Choose a sharp or flat from the page's own control before placing that note, then read back what locate says is written.
- A piano or other drawn keyboard: locate with what \"piano\" and the notes, then click_at each point in order.
- Drags: drag from the item to the target, then check that it moved; if it did not, the page may need slower steps or the keyboard.
- Small or crowded places: zoom shows a close picture with a grid labelled in window picture pixels; read the point off the grid.
- Keys: press_keys takes combos such as shift+down and repeats such as down*5; for a list that only takes keys, move with the arrows and check the selection.
- Homework: solve every problem from first to last, check each answer where the page lets you, and only then hand the work in; handing in (Submit, Turn in) is one step Flow asks the user about unless they said to.";

fn spec(name: &'static str, description: &'static str, schema: Value) -> ToolSpec {
    ToolSpec { name, description, schema }
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let id = json!({ "type": "string", "description": "An element id from your latest reading (the canvas, picture or area)." });
    vec![
        spec(
            "zoom",
            "See part of the window up close at full resolution, with a grid labelled in window picture pixels (the coordinates of click_at and drag). Give the area as x, y, width, height in window picture pixels, or an element id.",
            json!({ "type": "object", "properties": {
                "x": { "type": "number" }, "y": { "type": "number" }, "width": { "type": "number" }, "height": { "type": "number" },
                "id": id
            } }),
        ),
        spec(
            "locate",
            "Measure a drawing and get exact points in window picture pixels, for click_at and drag: a music staff (its lines, the notes written on it, and where each note you name goes, ledger lines included), a graph (its axes and scale from the numbers beside them, and where each point you name is), or a piano keyboard (where to press each note). Give the drawing's id, or an area, or neither for the whole window.",
            json!({ "type": "object", "properties": {
                "what": { "type": "string", "enum": ["staff", "graph", "piano"] },
                "id": id,
                "area": { "type": "array", "items": { "type": "number" }, "description": "[x, y, width, height] in window picture pixels." },
                "notes": { "type": "array", "items": { "type": "string" }, "description": "For staff and piano: notes such as \"C4\", \"F#4\", \"Bb3\"." },
                "clef": { "type": "string", "enum": ["treble", "bass", "alto", "tenor"], "description": "For staff: the clef, when the picture shows it and it is not treble (or treble over bass for two staves)." },
                "staff": { "type": "integer", "minimum": 1, "description": "For staff: which staff from the top, when there are several." },
                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "For graph: points as [x, y] in the graph's own units, such as [[3, -2]]." },
                "first_c": { "type": "string", "description": "For piano: the leftmost C, such as \"C3\", when no key is labelled." }
            }, "required": ["what"] }),
        ),
        spec(
            "set_slider",
            "Set a slider (or any control that takes a number by steps) to an exact value by id: Flow sets it directly when it can, else focuses it and presses arrow keys with the step measured, and checks the value it ends at.",
            json!({ "type": "object", "properties": { "id": { "type": "string" }, "value": { "type": "number" } }, "required": ["id", "value"] }),
        ),
    ]
}

/* ----------------------------------------------------------------- keys */

/// "down*3 return" as "down down down return": a key with *N is pressed N times (1 to 50).
pub fn expand_repeats(keys: &str) -> Result<String, String> {
    let mut out = Vec::new();
    for part in keys.split_whitespace() {
        match part.rsplit_once('*') {
            Some((key, n)) if !key.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => {
                let n: usize = n.parse().map_err(|_| format!("\"{part}\": the count after * is a number from 1 to 50."))?;
                if !(1..=50).contains(&n) {
                    return Err(format!("\"{part}\": the count after * is a number from 1 to 50."));
                }
                out.extend(std::iter::repeat_n(key, n));
            }
            _ => out.push(part),
        }
    }
    Ok(out.join(" "))
}

/// Modifier names ("shift", "cmd", "option", "ctrl") as event flags, for a click with keys held.
pub fn modifier_flags(names: &[String]) -> Result<u64, String> {
    use crate::uia::keys_flags as f;
    let mut flags = 0;
    for name in names {
        flags |= match name.trim().to_lowercase().as_str() {
            "cmd" | "command" | "meta" => f::COMMAND,
            "shift" => f::SHIFT,
            "option" | "opt" | "alt" => f::OPTION,
            "ctrl" | "control" => f::CONTROL,
            other => return Err(format!("\"{other}\" is not a modifier; use shift, cmd, option, or ctrl.")),
        };
    }
    Ok(flags)
}

/* --------------------------------------------------------------- slider */

/// The first number in a control's value: "37", "2.75 beats per second", "50%".
pub fn number_in(text: &str) -> Option<f64> {
    let t = text.replace('\u{2212}', "-");
    let start = t.find(|c: char| c.is_ascii_digit() || c == '-' || c == '.')?;
    let rest = &t[start..];
    let end = rest.char_indices().skip(1).find(|(_, c)| !(c.is_ascii_digit() || *c == '.')).map_or(rest.len(), |(i, _)| i);
    rest[..end].parse().ok()
}

/// A number as a person writes it: 37, 2.75, -3.
pub fn number_text(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{v:.0}") } else { format!("{}", (v * 1e6).round() / 1e6) }
}

/// Close enough to call a slider's value the one asked for.
pub fn same_value(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6_f64.max(b.abs() * 1e-9)
}

/// The arrow presses that take a slider from `now` to `target` once a press moves it by `step`:
/// the key (right raises, left lowers) and how many times.
pub fn slider_presses(now: f64, target: f64, step: f64) -> (&'static str, u32) {
    if step <= 0.0 || same_value(now, target) {
        return ("right", 0);
    }
    let n = ((target - now).abs() / step).round();
    (if target > now { "right" } else { "left" }, n.min(500.0) as u32)
}

/* ------------------------------------------------------- picture changes */

/// Where two frames of the live view differ, from their 64-bit difference hashes (`LiveView`:
/// 9x8 grey, one bit a pair of neighbours): an area of the picture `size` as [x, y, w, h], or None
/// when they look alike.
pub fn changed_area(before: u64, after: u64, size: (u32, u32)) -> Option<[f64; 4]> {
    let diff = before ^ after;
    if diff.count_ones() == 0 {
        return None;
    }
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, 0.0f64, 0.0f64);
    for i in 0..64u32 {
        if diff & (1u64 << (63 - i)) != 0 {
            let (row, col) = (f64::from(i / 8), f64::from(i % 8));
            x0 = x0.min(col * w / 9.0);
            x1 = x1.max((col + 2.0) * w / 9.0);
            y0 = y0.min(row * h / 8.0);
            y1 = y1.max((row + 1.0) * h / 8.0);
        }
    }
    Some([x0.round(), y0.round(), (x1 - x0).round(), (y1 - y0).round()])
}

/// The line the model reads after a pointer action whose effect the text did not show.
pub fn picture_line(before: Option<u64>, after: Option<u64>, size: (u32, u32)) -> Option<String> {
    let (a, b) = (before?, after?);
    Some(match changed_area(a, b, size) {
        Some(r) => format!("The window picture changed around x {} to {}, y {} to {}.", r[0], r[0] + r[2], r[1], r[1] + r[3]),
        None => "The window picture did not change either.".to_string(),
    })
}

/* ----------------------------------------------------------------- zoom */

/// A grid step in picture pixels that draws about eight lines across `span` pixels.
pub fn grid_step(span: f64) -> f64 {
    let want = span / 8.0;
    [2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0].into_iter().find(|s| *s >= want).unwrap_or(500.0)
}

/// An area of the window picture as screen points, clipped to the picture.
pub fn area_points(view: &View, x: f64, y: f64, w: f64, h: f64) -> Option<[f64; 4]> {
    let (pw, ph) = (f64::from(view.size.0), f64::from(view.size.1));
    let (x0, y0) = (x.clamp(0.0, pw), y.clamp(0.0, ph));
    let (x1, y1) = ((x + w).clamp(0.0, pw), (y + h).clamp(0.0, ph));
    if x1 - x0 < 2.0 || y1 - y0 < 2.0 {
        return None;
    }
    let (sx, sy) = view.to_screen(x0, y0)?;
    Some([sx, sy, (x1 - x0) / view.scale, (y1 - y0) / view.scale])
}

/* --------------------------------------------------------------- locate */

/// What came back from the engine for locate: the grey picture, the area it shows (screen points),
/// and the words in it with boxes in the grey picture's pixels.
pub struct Capture {
    pub gray: Gray,
    pub area: [f64; 4],
    pub words: Vec<Word>,
}

impl Capture {
    pub fn parse(result: &Value) -> Option<Capture> {
        let g = result.get("gray")?;
        let (w, h) = (g.get("width")?.as_u64()? as usize, g.get("height")?.as_u64()? as usize);
        let bytes = flowship_core::update::base64_decode(g.get("data")?.as_str()?)?;
        let gray = Gray::new(w, h, bytes)?;
        let f: Vec<f64> = result.get("frame")?.as_array()?.iter().filter_map(Value::as_f64).collect();
        let area: [f64; 4] = f.try_into().ok()?;
        if area[2] <= 0.0 || area[3] <= 0.0 {
            return None;
        }
        let (kx, ky) = (w as f64 / area[2], h as f64 / area[3]);
        let words = result
            .get("ocr")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|o| {
                let text = o.get("text")?.as_str()?.to_string();
                let b: Vec<f64> = o.get("frame")?.as_array()?.iter().filter_map(Value::as_f64).collect();
                let [x, y, bw, bh]: [f64; 4] = b.try_into().ok()?;
                Some(Word { text, frame: [(x - area[0]) * kx, (y - area[1]) * ky, bw * kx, bh * ky] })
            })
            .collect();
        Some(Capture { gray, area, words })
    }

    /// A pixel of the grey picture as a window picture pixel.
    pub fn to_picture(&self, view: &View, x: f64, y: f64) -> (f64, f64) {
        let (kx, ky) = (self.gray.w as f64 / self.area[2], self.gray.h as f64 / self.area[3]);
        view.to_picture(self.area[0] + x / kx, self.area[1] + y / ky)
    }

    /// A length across in the grey picture as window picture pixels.
    fn across(&self, view: &View, d: f64) -> f64 {
        d * self.area[2] / self.gray.w as f64 * view.scale
    }
}

fn pt((x, y): (f64, f64)) -> String {
    format!("{x:.1}, {y:.1}")
}

/// locate's answer, for the model: every place in window picture pixels.
pub fn report(what: &str, cap: &Capture, view: &View, input: &Value) -> String {
    match what {
        "staff" => staff_report(cap, view, input),
        "graph" => graph_report(cap, view, input),
        "piano" => piano_report(cap, view, input),
        other => format!("locate finds a staff, a graph, or a piano, not \"{other}\"."),
    }
}

fn notes_of(input: &Value) -> Result<Vec<Pitch>, String> {
    input
        .get("notes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|n| Pitch::parse(n).ok_or_else(|| format!("\"{n}\" is not a note Flow can read; write it like C4, F#4 or Bb3.")))
        .collect()
}

fn staff_report(cap: &Capture, view: &View, input: &Value) -> String {
    let staves = locate::staves(&cap.gray);
    if staves.is_empty() {
        return "Flow found no staff (five evenly spaced lines) here. Pass the drawing's id or an area that holds the whole staff, or zoom to look.".into();
    }
    let notes = match notes_of(input) {
        Ok(n) => n,
        Err(e) => return e,
    };
    let guessed = locate::likely_clefs(&staves);
    let asked_clef = input.get("clef").and_then(Value::as_str).and_then(Clef::parse);
    let only = input.get("staff").and_then(Value::as_u64).map(|n| n as usize);
    if let Some(n) = only.filter(|n| *n == 0 || *n > staves.len()) {
        return format!("There are {} staves here, so there is no staff {n}.", staves.len());
    }
    let mut out = String::new();
    let _ = writeln!(out, "Found {} staff{} (window picture pixels):", staves.len(), if staves.len() == 1 { "" } else { "s" });
    for (i, staff) in staves.iter().enumerate() {
        if only.is_some_and(|n| n != i + 1) {
            continue;
        }
        let clef = if only.is_some() || staves.len() == 1 { asked_clef.unwrap_or(guessed[i]) } else { guessed[i] };
        let said = if asked_clef.is_some() && (only.is_some() || staves.len() == 1) { "as you said" } else { "assumed; pass clef if the picture shows another" };
        let lines: Vec<String> = staff.lines.iter().map(|y| format!("{:.1}", cap.to_picture(view, 0.0, *y).1)).collect();
        let (left, _) = cap.to_picture(view, staff.left as f64, staff.top());
        let (right, _) = cap.to_picture(view, staff.right as f64, staff.top());
        let _ =
            writeln!(out, "Staff {} ({} clef, {said}): lines at y {}; {:.1} px between lines; from x {left:.0} to {right:.0}.", i + 1, clef.word(), lines.join(", "), cap.across(view, staff.space));
        let marks = locate::marks(&cap.gray, staff);
        let written: Vec<String> = marks
            .iter()
            .map(|m| match m.head {
                Some((x, y)) => format!("{} at x {:.0}", locate::pitch_at(staff, clef, y).name(), cap.to_picture(view, x, y).0),
                None => format!("a mark at x {:.0}", cap.to_picture(view, (m.from + m.to) as f64 / 2.0, staff.top()).0),
            })
            .collect();
        let _ = writeln!(
            out,
            "  Written now, left to right: {}. (A clef, sharp, flat or bar line is a mark without a note name; a note's sharp or flat is not shown in its name.)",
            if written.is_empty() { "nothing".into() } else { written.join(", ") }
        );
        if let Some(last) = marks.last() {
            let x = cap.to_picture(view, last.to as f64 + staff.space * 2.5, staff.top()).0;
            let _ = writeln!(out, "  The next free place is to the right of x {:.0}, about x {x:.0}.", cap.to_picture(view, last.to as f64, staff.top()).0);
        }
        for p in &notes {
            let (y, ledger) = locate::staff_y(staff, clef, *p);
            let py = cap.to_picture(view, 0.0, y).1;
            let where_ = match ledger {
                0 => String::new(),
                n if n > 0 => format!(", {n} ledger line{} above", if n == 1 { "" } else { "s" }),
                n => format!(", {} ledger line{} below", -n, if n == -1 { "" } else { "s" }),
            };
            let acc = match p.accidental {
                0 => String::new(),
                n if n > 0 => "; choose the sharp first".into(),
                _ => "; choose the flat first".into(),
            };
            let _ = writeln!(out, "  {}: y {py:.1}{where_}{acc}.", p.name());
        }
    }
    out.trim_end().to_string()
}

fn graph_report(cap: &Capture, view: &View, input: &Value) -> String {
    let Some(graph) = locate::graph(&cap.gray, &cap.words) else {
        return "Flow found no graph axes (two long dark lines that cross) here. Pass the drawing's id or an area that holds the whole graph, or zoom to look.".into();
    };
    let origin = cap.to_picture(view, graph.y_axis, graph.x_axis);
    let unit_x = cap.across(view, graph.x.per_unit);
    let unit_y = cap.across(view, -graph.y.per_unit);
    let from = |n: usize| if n == 0 { "assumed one unit a grid line: no numbers were read; check the axis labels".to_string() } else { format!("from {n} numbers on the axis") };
    let (x_lo, y_hi) = graph.value(graph.area[0], graph.area[1]);
    let (x_hi, y_lo) = graph.value(graph.area[2], graph.area[3]);
    let mut out = String::new();
    let _ = writeln!(out, "Graph (window picture pixels): (0, 0) is at {}.", pt(origin));
    let _ = writeln!(out, "x: {unit_x:.2} px a unit to the right ({}); the axis shows about {x_lo:.1} to {x_hi:.1}.", from(graph.x.numbers));
    let _ = writeln!(out, "y: {unit_y:.2} px a unit up ({}); the axis shows about {y_lo:.1} to {y_hi:.1}.", from(graph.y.numbers));
    let points: Vec<(f64, f64)> = input.get("points").and_then(Value::as_array).into_iter().flatten().filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?))).collect();
    for (x, y) in points {
        let (px, py) = graph.point(x, y);
        let at = cap.to_picture(view, px, py);
        let outside = px < graph.area[0] - 1.0 || px > graph.area[2] + 1.0 || py < graph.area[1] - 1.0 || py > graph.area[3] + 1.0;
        let _ = writeln!(out, "({}, {}) is at {}{}.", number_text(x), number_text(y), pt(at), if outside { ", outside the drawn axes" } else { "" });
    }
    out.trim_end().to_string()
}

fn piano_report(cap: &Capture, view: &View, input: &Value) -> String {
    let first_c = input.get("first_c").and_then(Value::as_str).and_then(Pitch::parse).filter(|p| p.letter == 0).map(|p| p.octave);
    let Some((keys, assumed)) = locate::piano(&cap.gray, &cap.words, first_c) else {
        return "Flow found no piano keyboard (a row of black keys over white keys) here. Pass the drawing's id or an area that holds the keyboard, or zoom to look.".into();
    };
    let notes = match notes_of(input) {
        Ok(n) => n,
        Err(e) => return e,
    };
    let whites = keys.iter().filter(|k| !k.black).count();
    let span = format!("{} to {}", keys.first().map_or("", |k| k.name.as_str()), keys.last().map_or("", |k| k.name.as_str()));
    let mut out = format!(
        "Piano: {whites} white and {} black keys, {span}{} (window picture pixels).\n",
        keys.len() - whites,
        if assumed { "; no key is labelled, so the leftmost C is taken as C4: pass first_c if the page says otherwise" } else { "" }
    );
    if notes.is_empty() {
        let all: Vec<String> = keys.iter().map(|k| format!("{} {:.0},{:.0}", k.name, cap.to_picture(view, k.at.0, k.at.1).0, cap.to_picture(view, k.at.0, k.at.1).1)).collect();
        let _ = writeln!(out, "Keys: {}.", all.join("; "));
    }
    for p in notes {
        match locate::key_for(&keys, p) {
            Some(k) => {
                let _ = writeln!(out, "{}: press at {}.", p.name(), pt(cap.to_picture(view, k.at.0, k.at.1)));
            }
            None => {
                let _ = writeln!(out, "{}: not on this keyboard ({span}).", p.name());
            }
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_key_repeats_expand_and_stay_bounded() {
        assert_eq!(expand_repeats("down*3 return").unwrap(), "down down down return");
        assert_eq!(expand_repeats("shift+down*2").unwrap(), "shift+down shift+down");
        assert_eq!(expand_repeats("cmd+k").unwrap(), "cmd+k");
        assert_eq!(expand_repeats("*").unwrap(), "*", "the asterisk key itself");
        assert_eq!(expand_repeats("shift+*").unwrap(), "shift+*");
        assert!(expand_repeats("right*0").is_err());
        assert!(expand_repeats("right*51").is_err());
        assert_eq!(modifier_flags(&["shift".into(), "cmd".into()]).unwrap(), crate::uia::keys_flags::SHIFT | crate::uia::keys_flags::COMMAND);
        assert!(modifier_flags(&["hyper".into()]).is_err());
    }

    #[test]
    fn course_slider_math_reaches_exact_values() {
        assert_eq!(number_in("2.75 beats per second"), Some(2.75));
        assert_eq!(number_in("50%"), Some(50.0));
        assert_eq!(number_in("\u{2212}3"), Some(-3.0));
        assert_eq!(number_in("Volume"), None);
        assert_eq!(slider_presses(50.0, 37.0, 1.0), ("left", 13));
        assert_eq!(slider_presses(1.0, 2.75, 0.25), ("right", 7));
        assert_eq!(slider_presses(2.75, 2.75, 0.25).1, 0);
        assert_eq!(slider_presses(0.0, 0.3, 0.1), ("right", 3), "rounding, not truncating");
        assert!(same_value(0.1 + 0.2, 0.3));
    }

    #[test]
    fn course_picture_changes_are_placed_from_the_hashes() {
        assert_eq!(changed_area(7, 7, (900, 800)), None);
        // The first bit (row 0, pair 0) is the top-left cell, two ninths wide.
        let top_left = changed_area(0, 1u64 << 63, (900, 800)).unwrap();
        assert_eq!(top_left, [0.0, 0.0, 200.0, 100.0]);
        // The last bit (row 7, pair 7) is the bottom-right.
        let bottom_right = changed_area(0, 1, (900, 800)).unwrap();
        assert_eq!(bottom_right, [700.0, 700.0, 200.0, 100.0]);
        assert_eq!(picture_line(Some(1), Some(1), (900, 800)).as_deref(), Some("The window picture did not change either."));
        assert_eq!(picture_line(None, Some(1), (900, 800)), None, "no frame before: nothing to say");
    }

    #[test]
    fn course_zoom_areas_and_grid_steps() {
        let view = View::of_window([100.0, 50.0, 2048.0, 1280.0], 1024);
        assert_eq!(view.scale, 0.5);
        assert_eq!(area_points(&view, 100.0, 40.0, 200.0, 100.0), Some([300.0, 130.0, 400.0, 200.0]));
        assert_eq!(area_points(&view, 1000.0, 0.0, 100.0, 50.0), Some([2100.0, 50.0, 48.0, 100.0]), "clipped to the picture");
        assert_eq!(area_points(&view, 2000.0, 0.0, 10.0, 10.0), None);
        assert_eq!(grid_step(200.0), 25.0);
        assert_eq!(grid_step(40.0), 5.0);
    }

    /// locate end to end on a picture drawn in code: a staff captured at twice the window picture's
    /// size, and the answer in window picture pixels.
    #[test]
    fn course_locate_reports_staff_points_in_window_picture_pixels() {
        use crate::uia::locate::draw::*;
        let mut g = Gray::blank(800, 300);
        for i in 0..5 {
            hline(&mut g, 100.0 + f64::from(i) * 16.0, 20.0, 780.0, 2.0, 20);
        }
        // Middle C: one space below the bottom line, on its ledger line.
        ellipse(&mut g, 200.0, 180.0, 10.0, 7.0, 10);
        hline(&mut g, 180.0, 184.0, 216.0, 2.0, 20);
        soften(&mut g);
        let g = g.measure();
        // The capture shows screen points 50..450 x 20..170 (2 pixels a point); the window picture is 1:1 with points.
        let view = View::of_window([0.0, 0.0, 1000.0, 600.0], 1024);
        let cap = Capture { gray: g, area: [50.0, 20.0, 400.0, 150.0], words: Vec::new() };
        let text = report("staff", &cap, &view, &json!({ "notes": ["E4", "F#4", "C4"] }));
        assert!(text.contains("treble clef"), "{text}");
        assert!(text.contains("Written now, left to right: C4 at x 150"), "middle C read back at x 50 + 200/2: {text}");
        // Two grey pixels a point: the bottom line (grey rows 163 and 164) is at 20 + 163.5 / 2.
        assert!(text.contains("E4: y 101.8."), "the bottom line: {text}");
        assert!(text.contains("F#4: y 97.8; choose the sharp first."), "{text}");
        assert!(text.contains("C4: y 109.8, 1 ledger line below."), "{text}");
        let bass = report("staff", &cap, &view, &json!({ "notes": ["G2"], "clef": "bass" }));
        assert!(bass.contains("bass clef, as you said") && bass.contains("G2: y 101.8."), "{bass}");
        assert!(report("staff", &Capture { gray: Gray::blank(50, 50), area: [0.0, 0.0, 50.0, 50.0], words: Vec::new() }, &view, &json!({})).starts_with("Flow found no staff"));
    }

    #[test]
    fn course_locate_capture_reads_the_engines_answer() {
        // Eight white pixels, in base64.
        let data = "//////////8=";
        let result = json!({ "frame": [10.0, 20.0, 2.0, 1.0], "gray": { "width": 4, "height": 2, "data": data }, "ocr": [{ "text": "3", "frame": [11.0, 20.5, 0.5, 0.5] }] });
        let cap = Capture::parse(&result).expect("parsed");
        assert_eq!((cap.gray.w, cap.gray.h), (4, 2));
        assert_eq!(cap.words[0].frame, [2.0, 1.0, 1.0, 1.0], "a word's box in the grey picture's pixels");
        assert!(Capture::parse(&json!({ "frame": [0, 0, 1, 1] })).is_none());
    }
}
