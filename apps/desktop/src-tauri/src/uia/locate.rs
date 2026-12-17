//! Finding what a picture of a window shows, by measuring its pixels: the lines
//! of a music staff and where each pitch sits on it, a graph's axes and the
//! scale its numbers give, and a piano's keys. Flow's `locate` tool turns a
//! request like "E4 on the treble staff" or "the point (3, -2)" into an exact
//! point by computation instead of a guess from a picture.
//!
//! Everything here works on a grey picture (`Gray`, one byte a pixel, from the
//! engine's `screen.look` with `gray`) in its own pixels; the caller maps
//! those to the window picture the pointer tools use. Nothing here reads the
//! screen, so it is tested on pictures drawn in code.

/// A grey picture: `w` by `h`, rows top to bottom, 0 black and 255 white.
#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
    /// The paper's brightness (the most common value), set by `measure`.
    paper: u8,
}

impl Gray {
    pub fn new(w: usize, h: usize, px: Vec<u8>) -> Option<Gray> {
        (w > 0 && h > 0 && px.len() == w * h).then(|| Gray { w, h, px, paper: 255 }.measure())
    }

    #[cfg(test)]
    pub fn blank(w: usize, h: usize) -> Gray {
        Gray { w, h, px: vec![255; w * h], paper: 255 }
    }

    /// Reads the paper's brightness again (after the pixels changed).
    pub fn measure(mut self) -> Gray {
        let mut counts = [0usize; 256];
        for &p in self.px.iter().step_by(3) {
            counts[p as usize] += 1;
        }
        self.paper = (0..256).max_by_key(|&v| counts[v]).unwrap_or(255) as u8;
        self
    }

    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }

    /// Ink: clearly darker than the paper (staff lines, axes, keys' outlines, note heads).
    fn dark(&self, x: usize, y: usize) -> bool {
        self.paper.saturating_sub(self.at(x, y)) >= DARK
    }

    /// Faint ink: a graph's grid lines too.
    fn faint(&self, x: usize, y: usize) -> bool {
        self.paper.saturating_sub(self.at(x, y)) >= FAINT
    }

    /// The longest run of pixels on row `y` that `ink` says are ink, as (start, end) inclusive.
    fn row_run(&self, y: usize, ink: impl Fn(usize, usize) -> bool) -> (usize, usize) {
        let (mut best, mut start, mut len, mut best_len) = ((0, 0), 0, 0, 0);
        for x in 0..self.w {
            if ink(x, y) {
                if len == 0 {
                    start = x;
                }
                len += 1;
                if len > best_len {
                    best_len = len;
                    best = (start, x);
                }
            } else {
                len = 0;
            }
        }
        if best_len == 0 { (0, 0) } else { best }
    }

    fn col_run(&self, x: usize, ink: impl Fn(usize, usize) -> bool) -> (usize, usize) {
        let (mut best, mut start, mut len, mut best_len) = ((0, 0), 0, 0, 0);
        for y in 0..self.h {
            if ink(x, y) {
                if len == 0 {
                    start = y;
                }
                len += 1;
                if len > best_len {
                    best_len = len;
                    best = (start, y);
                }
            } else {
                len = 0;
            }
        }
        if best_len == 0 { (0, 0) } else { best }
    }
}

/// This much darker than the paper is ink.
const DARK: u8 = 90;
/// This much darker than the paper is faint ink (a grid line).
const FAINT: u8 = 18;

fn len(run: (usize, usize)) -> usize {
    if run == (0, 0) { 0 } else { run.1 - run.0 + 1 }
}

/// Neighbouring rows (or columns) that are each a line, merged into one line at their middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// The middle, in pixels across the line.
    pub at: f64,
    /// Where it starts and ends along its length.
    pub from: usize,
    pub to: usize,
    /// How thick it is.
    pub thick: usize,
}

fn merge(rows: &[(usize, (usize, usize))]) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut group: Vec<(usize, (usize, usize))> = Vec::new();
    let flush = |group: &mut Vec<(usize, (usize, usize))>, out: &mut Vec<Line>| {
        if group.is_empty() {
            return;
        }
        let at = group.iter().map(|(y, _)| *y as f64).sum::<f64>() / group.len() as f64;
        let from = group.iter().map(|(_, r)| r.0).min().unwrap_or(0);
        let to = group.iter().map(|(_, r)| r.1).max().unwrap_or(0);
        out.push(Line { at, from, to, thick: group.len() });
        group.clear();
    };
    for &(y, run) in rows {
        if group.last().is_some_and(|(last, _)| y != last + 1) {
            flush(&mut group, &mut out);
        }
        group.push((y, run));
    }
    flush(&mut group, &mut out);
    out
}

/* ------------------------------------------------------------------ staff */

/// One staff: five lines, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Staff {
    pub lines: [f64; 5],
    /// The distance between two lines.
    pub space: f64,
    pub left: usize,
    pub right: usize,
}

impl Staff {
    pub fn top(&self) -> f64 {
        self.lines[0]
    }
    pub fn bottom(&self) -> f64 {
        self.lines[4]
    }
}

/// Every staff in the picture, top to bottom: five long, evenly spaced horizontal lines.
pub fn staves(g: &Gray) -> Vec<Staff> {
    let min_len = (g.w / 4).max(40);
    let rows: Vec<(usize, (usize, usize))> = (0..g.h).map(|y| (y, g.row_run(y, |x, y| g.dark(x, y)))).filter(|(_, r)| len(*r) >= min_len).collect();
    let lines: Vec<Line> = merge(&rows).into_iter().filter(|l| l.thick <= 6).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 5 <= lines.len() {
        let five = &lines[i..i + 5];
        let gaps: Vec<f64> = five.windows(2).map(|w| w[1].at - w[0].at).collect();
        let mean = gaps.iter().sum::<f64>() / 4.0;
        let even = gaps.iter().all(|g| (g - mean).abs() <= mean * 0.2);
        let left = five.iter().map(|l| l.from).max().unwrap_or(0);
        let right = five.iter().map(|l| l.to).min().unwrap_or(0);
        if even && mean >= 4.0 && right > left + min_len / 2 {
            out.push(Staff { lines: [five[0].at, five[1].at, five[2].at, five[3].at, five[4].at], space: mean, left, right });
            i += 5;
        } else {
            i += 1;
        }
    }
    out
}

/// A clef: which pitch the bottom line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clef {
    Treble,
    Bass,
    Alto,
    Tenor,
}

impl Clef {
    pub fn parse(s: &str) -> Option<Clef> {
        match s.trim().to_lowercase().as_str() {
            "treble" | "g" | "violin" => Some(Clef::Treble),
            "bass" | "f" => Some(Clef::Bass),
            "alto" | "c" | "viola" => Some(Clef::Alto),
            "tenor" => Some(Clef::Tenor),
            _ => None,
        }
    }

    /// The bottom line's step (letter + 7 x octave, C0 = 0): E4, G2, F3, D3.
    fn bottom(self) -> i32 {
        match self {
            Clef::Treble => 2 + 7 * 4,
            Clef::Bass => 4 + 7 * 2,
            Clef::Alto => 3 + 7 * 3,
            Clef::Tenor => 1 + 7 * 3,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Clef::Treble => "treble",
            Clef::Bass => "bass",
            Clef::Alto => "alto",
            Clef::Tenor => "tenor",
        }
    }
}

/// The clefs a set of staves most likely has when the caller does not say: two staves close
/// together are a grand staff (treble above bass); a lone staff is treble.
pub fn likely_clefs(staves: &[Staff]) -> Vec<Clef> {
    let mut out = vec![Clef::Treble; staves.len()];
    let mut i = 0;
    while i + 1 < staves.len() {
        let (a, b) = (&staves[i], &staves[i + 1]);
        let gap = b.top() - a.bottom();
        if gap <= a.space * 8.0 && (a.space - b.space).abs() <= a.space * 0.15 {
            out[i + 1] = Clef::Bass;
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

/// A pitch: a letter (C = 0 to B = 6), sharps (+) or flats (-), and an octave (C4 is middle C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pitch {
    pub letter: u8,
    pub accidental: i8,
    pub octave: i32,
}

impl Pitch {
    /// "C4", "F#4", "Bb3", "Eb5", "C##4", "Dbb3", "Fn4" (natural), and the sharp, flat and natural signs.
    pub fn parse(s: &str) -> Option<Pitch> {
        let mut chars = s.trim().chars().peekable();
        let letter = match chars.next()?.to_ascii_uppercase() {
            'C' => 0,
            'D' => 1,
            'E' => 2,
            'F' => 3,
            'G' => 4,
            'A' => 5,
            'B' => 6,
            _ => return None,
        };
        let mut accidental = 0i8;
        while let Some(&c) = chars.peek() {
            match c {
                '#' | '\u{266F}' => accidental += 1,
                'b' | '\u{266D}' => accidental -= 1,
                'n' | '\u{266E}' => {}
                _ => break,
            }
            chars.next();
        }
        let rest: String = chars.collect();
        let octave: i32 = rest.trim().parse().ok()?;
        (-1..=9).contains(&octave).then_some(Pitch { letter, accidental, octave })
    }

    /// The staff step: letter + 7 x octave.
    pub fn step(self) -> i32 {
        i32::from(self.letter) + 7 * self.octave
    }

    pub fn name(self) -> String {
        let letter = ["C", "D", "E", "F", "G", "A", "B"][self.letter as usize];
        let acc = match self.accidental {
            0 => String::new(),
            n if n > 0 => "#".repeat(n as usize),
            n => "b".repeat((-n) as usize),
        };
        format!("{letter}{acc}{}", self.octave)
    }

    /// The pitch with no accidental at a staff step.
    pub fn at_step(step: i32) -> Pitch {
        Pitch { letter: step.rem_euclid(7) as u8, accidental: 0, octave: step.div_euclid(7) }
    }

    /// The MIDI number (C4 = 60).
    pub fn midi(self) -> i32 {
        const SEMIS: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
        12 * (self.octave + 1) + SEMIS[self.letter as usize] + i32::from(self.accidental)
    }
}

/// Where a pitch sits on a staff: its height in pixels and how many ledger lines it needs
/// (above the staff when positive, below when negative).
pub fn staff_y(staff: &Staff, clef: Clef, pitch: Pitch) -> (f64, i32) {
    let from_bottom = pitch.step() - clef.bottom();
    let y = staff.bottom() - f64::from(from_bottom) * staff.space / 2.0;
    let ledger = if from_bottom >= 10 {
        (from_bottom - 8) / 2
    } else if from_bottom <= -2 {
        -((-from_bottom) / 2)
    } else {
        0
    };
    (y, ledger)
}

/// The pitch (with no accidental) whose place on the staff is nearest height `y`.
pub fn pitch_at(staff: &Staff, clef: Clef, y: f64) -> Pitch {
    let steps = ((staff.bottom() - y) / (staff.space / 2.0)).round() as i32;
    Pitch::at_step(clef.bottom() + steps)
}

/// Something written on a staff: a note head, a clef, an accidental, a bar line.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub from: usize,
    pub to: usize,
    /// The middle of the widest part, when the mark is shaped like a note head.
    pub head: Option<(f64, f64)>,
}

/// The marks on a staff, left to right: columns with ink off the staff lines.
pub fn marks(g: &Gray, staff: &Staff) -> Vec<Mark> {
    let s = staff.space;
    let top = (staff.top() - 4.5 * s).max(0.0) as usize;
    let bottom = ((staff.bottom() + 4.5 * s) as usize).min(g.h.saturating_sub(1));
    let on_line = |y: usize| staff.lines.iter().any(|l| (y as f64 - l).abs() <= 1.2);
    // A ledger line is short and thin: a row of a mark that is ink over most of the mark's width
    // but only one or two rows tall does not make a note head.
    let ink_in = |x: usize| (top..=bottom).filter(|&y| !on_line(y) && g.dark(x, y)).count();
    let min_ink = (s * 0.5).max(2.0) as usize;
    let mut cols: Vec<(usize, usize)> = Vec::new();
    let mut start: Option<usize> = None;
    for x in staff.left..=staff.right.min(g.w - 1) {
        let inked = ink_in(x) >= min_ink;
        match (inked, start) {
            (true, None) => start = Some(x),
            (false, Some(st)) => {
                cols.push((st, x - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(st) = start {
        cols.push((st, staff.right.min(g.w - 1)));
    }
    cols.into_iter()
        .map(|(from, to)| {
            let width = to - from + 1;
            // The note head: the rows where the mark is widest (a stem is one or two pixels).
            let rows: Vec<(usize, usize)> = (top..=bottom).map(|y| (y, (from..=to).filter(|&x| g.dark(x, y)).count())).collect();
            let widest = rows.iter().map(|r| r.1).max().unwrap_or(0);
            let head_rows: Vec<usize> = rows.iter().filter(|r| !on_line(r.0) && r.1 as f64 >= widest as f64 * 0.7 && r.1 as f64 >= s * 0.8).map(|r| r.0).collect();
            let looks_like_head = (width as f64) >= s * 0.9 && (width as f64) <= s * 2.4 && head_rows.len() as f64 >= s * 0.4 && (head_rows.len() as f64) <= s * 1.6;
            let head = looks_like_head.then(|| {
                let y = head_rows.iter().sum::<usize>() as f64 / head_rows.len() as f64;
                // The head's middle across: the columns inked on the head's middle row.
                let mid = y.round() as usize;
                let xs: Vec<usize> = (from..=to).filter(|&x| g.dark(x, mid)).collect();
                let x = if xs.is_empty() { (from + to) as f64 / 2.0 } else { xs.iter().sum::<usize>() as f64 / xs.len() as f64 };
                (x, y)
            });
            Mark { from, to, head }
        })
        .collect()
}

/* ------------------------------------------------------------------ graph */

/// A number read from the picture, with its box in the picture's pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    /// x, y, width, height.
    pub frame: [f64; 4],
}

impl Word {
    fn centre(&self) -> (f64, f64) {
        (self.frame[0] + self.frame[2] / 2.0, self.frame[1] + self.frame[3] / 2.0)
    }

    /// The number the word is, without its sign (text recognition often drops a small minus).
    fn magnitude(&self) -> Option<f64> {
        let t = self.text.trim().replace(['\u{2212}', '\u{2013}'], "-").replace(',', ".");
        let t = t.trim_start_matches('-').trim_start_matches('+');
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        t.parse().ok()
    }
}

/// One axis' scale: pixel = origin + value x per_unit (per_unit is negative for a y axis, which runs up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub origin: f64,
    pub per_unit: f64,
    /// How many numbers on the axis it rests on (0: assumed one unit per grid line).
    pub numbers: usize,
}

impl Scale {
    pub fn pixel(&self, value: f64) -> f64 {
        self.origin + value * self.per_unit
    }
    pub fn value(&self, pixel: f64) -> f64 {
        (pixel - self.origin) / self.per_unit
    }
}

/// A graph: where its axes are, its grid, and the scale of each axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    /// The x axis' height and the y axis' place across, in pixels.
    pub x_axis: f64,
    pub y_axis: f64,
    /// The area the axes span: left, top, right, bottom.
    pub area: [f64; 4],
    /// Grid lines across (x places) and down (y places).
    pub grid_x: Vec<f64>,
    pub grid_y: Vec<f64>,
    pub x: Scale,
    pub y: Scale,
}

impl Graph {
    pub fn point(&self, x: f64, y: f64) -> (f64, f64) {
        (self.x.pixel(x), self.y.pixel(y))
    }
    pub fn value(&self, px: f64, py: f64) -> (f64, f64) {
        (self.x.value(px), self.y.value(py))
    }
}

/// Long dark lines across (rows) or down (columns), at least `min_len` long.
fn long_lines(g: &Gray, across: bool, min_len: usize, ink: impl Fn(usize, usize) -> bool + Copy) -> Vec<Line> {
    let n = if across { g.h } else { g.w };
    let runs: Vec<(usize, (usize, usize))> = (0..n).map(|i| (i, if across { g.row_run(i, ink) } else { g.col_run(i, ink) })).filter(|(_, r)| len(*r) >= min_len).collect();
    merge(&runs)
}

/// The spacing that most gaps between grid lines share, if they are regular.
fn regular_gap(lines: &[f64]) -> Option<f64> {
    if lines.len() < 3 {
        return None;
    }
    let mut gaps: Vec<f64> = lines.windows(2).map(|w| w[1] - w[0]).filter(|g| *g >= 4.0).collect();
    gaps.sort_by(f64::total_cmp);
    let median = *gaps.get(gaps.len() / 2)?;
    let close = gaps.iter().filter(|g| (*g - median).abs() <= median * 0.15).count();
    (close * 2 >= gaps.len()).then_some(median)
}

/// The graph in the picture: its axes (the long dark lines that cross), its grid, and each axis'
/// scale from the numbers beside it (`words`, from text recognition), or one unit a grid line.
pub fn graph(g: &Gray, words: &[Word]) -> Option<Graph> {
    let dark = |x: usize, y: usize| g.dark(x, y);
    let across = long_lines(g, true, (g.w / 3).max(40), dark);
    let down = long_lines(g, false, (g.h / 3).max(40), dark);
    if across.is_empty() || down.is_empty() {
        return None;
    }
    let numbers: Vec<(&Word, f64)> = words.iter().filter_map(|w| w.magnitude().map(|m| (w, m))).collect();
    // Of the long lines, the axis is the one the numbers sit beside; else the most central one.
    let pick = |lines: &[Line], is_x: bool| -> Line {
        let mid = if is_x { g.h as f64 / 2.0 } else { g.w as f64 / 2.0 };
        let near = |l: &Line| {
            numbers
                .iter()
                .filter(|(w, _)| {
                    let (cx, cy) = w.centre();
                    if is_x { cy > l.at && cy - l.at <= w.frame[3] * 2.5 + 6.0 } else { cx < l.at && l.at - cx <= w.frame[2] / 2.0 + w.frame[3] * 2.5 + 6.0 }
                })
                .count()
        };
        let longest = lines.iter().map(|l| l.to - l.from).max().unwrap_or(0);
        let candidates: Vec<&Line> = lines.iter().filter(|l| (l.to - l.from) * 2 >= longest).collect();
        **candidates.iter().max_by(|a, b| near(a).cmp(&near(b)).then_with(|| (mid - b.at).abs().total_cmp(&(mid - a.at).abs()))).expect("at least one line")
    };
    let x_line = pick(&across, true);
    let y_line = pick(&down, false);
    let area = [x_line.from as f64, y_line.from as f64, x_line.to as f64, y_line.to as f64];
    // Grid lines: faint lines across the area, the axes among them.
    let faint = |x: usize, y: usize| g.faint(x, y);
    let span_w = x_line.to - x_line.from;
    let span_h = y_line.to - y_line.from;
    let grid_y: Vec<f64> = long_lines(g, true, span_w * 7 / 10, faint).into_iter().map(|l| l.at).filter(|y| *y >= area[1] - 2.0 && *y <= area[3] + 2.0).collect();
    let grid_x: Vec<f64> = long_lines(g, false, span_h * 7 / 10, faint).into_iter().map(|l| l.at).filter(|x| *x >= area[0] - 2.0 && *x <= area[2] + 2.0).collect();

    // Each axis' scale: zero at the other axis; a unit from the numbers beside the axis, signed by
    // their side of zero (a dropped minus sign does not matter), else one unit a grid line.
    let x_numbers: Vec<(f64, f64)> = numbers
        .iter()
        .filter(|(w, m)| {
            let (_, cy) = w.centre();
            *m != 0.0 && cy > x_line.at && cy - x_line.at <= w.frame[3] * 2.5 + 6.0
        })
        .map(|(w, m)| {
            let cx = w.centre().0;
            // A label's middle can sit a little off its tick when a minus sign is drawn beside it.
            let signed = if cx < y_line.at { -m } else { *m };
            (signed, cx)
        })
        .collect();
    let y_numbers: Vec<(f64, f64)> = numbers
        .iter()
        .filter(|(w, m)| {
            let (cx, _) = w.centre();
            *m != 0.0 && cx < y_line.at && y_line.at - cx <= w.frame[2] / 2.0 + w.frame[3] * 2.5 + 6.0
        })
        .map(|(w, m)| {
            let cy = w.centre().1;
            (if cy > x_line.at { -m } else { *m }, cy)
        })
        .collect();
    let snap = |px: f64, grid: &[f64]| grid.iter().copied().filter(|g| (g - px).abs() <= 6.0).min_by(|a, b| (a - px).abs().total_cmp(&(b - px).abs())).unwrap_or(px);
    let scale = |zero: f64, found: &[(f64, f64)], grid: &[f64], sign: f64| -> Scale {
        let mut per: Vec<f64> = found.iter().map(|(v, px)| (snap(*px, grid) - zero) / v).filter(|p| p.is_finite() && p.abs() >= 1.0).collect();
        per.sort_by(f64::total_cmp);
        if let Some(m) = per.get(per.len() / 2) {
            return Scale { origin: zero, per_unit: *m, numbers: per.len() };
        }
        let gap = regular_gap(grid).unwrap_or(0.0);
        Scale { origin: zero, per_unit: sign * gap, numbers: 0 }
    };
    let x = scale(y_line.at, &x_numbers, &grid_x, 1.0);
    let y = scale(x_line.at, &y_numbers, &grid_y, -1.0);
    if x.per_unit == 0.0 || y.per_unit == 0.0 {
        return None;
    }
    Some(Graph { x_axis: x_line.at, y_axis: y_line.at, area, grid_x, grid_y, x, y })
}

/* ------------------------------------------------------------------ piano */

/// One piano key: its name, whether it is black, and where to press it (pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub name: String,
    pub black: bool,
    pub at: (f64, f64),
}

/// A piano's black keys, left to right, as (left, right, top, bottom): along the row that crosses
/// the most dark shapes between 4 pixels and an eighth of the picture wide, each shape followed
/// up and down while it stays dark.
fn black_keys(g: &Gray) -> Vec<(usize, usize, usize, usize)> {
    let black = |x: usize, y: usize| g.paper.saturating_sub(g.at(x, y)) >= 165;
    let runs_on = |y: usize| -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut x = 0;
        while x < g.w {
            if black(x, y) {
                let start = x;
                while x < g.w && black(x, y) {
                    x += 1;
                }
                if x - start >= 4 && x - start <= (g.w / 8).max(5) {
                    out.push((start, x - 1));
                }
            } else {
                x += 1;
            }
        }
        out
    };
    let Some(row) = (0..g.h).max_by_key(|&y| (runs_on(y).len(), std::cmp::Reverse(y))) else { return Vec::new() };
    let mut keys: Vec<(usize, usize, usize, usize)> = runs_on(row)
        .into_iter()
        .map(|(a, b)| {
            // A row still crosses the key while most of its width is dark (a line through it is not).
            let across = |y: usize| (a..=b).filter(|&x| black(x, y)).count() * 10 >= (b - a + 1) * 7;
            let mut top = row;
            while top > 0 && across(top - 1) {
                top -= 1;
            }
            let mut bottom = row;
            while bottom + 1 < g.h && across(bottom + 1) {
                bottom += 1;
            }
            (a, b, top, bottom)
        })
        .filter(|k| k.3 - k.2 + 1 >= (k.1 - k.0 + 1) * 2)
        .collect();
    // They share a height: drop shapes much shorter than the tallest (a letter, a mark).
    let tallest = keys.iter().map(|k| k.3 - k.2).max().unwrap_or(0);
    keys.retain(|k| (k.3 - k.2) * 10 >= tallest * 7);
    keys
}

/// A piano's keys, named from the pattern of black keys (a group of two starts after C) and the
/// octave of a key that is labelled ("C4" on a key in `words`), else from `first_c` (the
/// leftmost C's octave, 4 when unknown). None when no keyboard shows.
pub fn piano(g: &Gray, words: &[Word], first_c: Option<i32>) -> Option<(Vec<Key>, bool)> {
    let blacks = black_keys(g);
    if blacks.len() < 2 {
        return None;
    }
    let black_bottom = blacks.iter().map(|b| b.3).max()?;
    let black_top = blacks.iter().map(|b| b.2).min()?;
    // White keys: below the black keys, the thin dark lines between bright keys.
    let probe = (black_bottom + 6).min(g.h - 1);
    let mut bounds: Vec<f64> = Vec::new();
    let mut x = 0;
    while x < g.w {
        if g.dark(x, probe) {
            let start = x;
            while x < g.w && g.dark(x, probe) {
                x += 1;
            }
            if x - start <= 4 {
                bounds.push((start + x - 1) as f64 / 2.0);
            }
        } else {
            x += 1;
        }
    }
    if bounds.len() < 3 {
        return None;
    }
    // The white keys' bottom: down the middle of the first white key until the paper or a line.
    let mid_x = ((bounds[0] + bounds[1]) / 2.0) as usize;
    let mut white_bottom = probe;
    while white_bottom + 1 < g.h && !g.dark(mid_x, white_bottom + 1) {
        white_bottom += 1;
    }
    let whites: Vec<(f64, f64)> = bounds.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| b - a >= 6.0).collect();
    let white_w = whites.iter().map(|(a, b)| b - a).sum::<f64>() / whites.len() as f64;
    // Black keys in groups: neighbours closer than one and a half white keys share a group.
    let centres: Vec<f64> = blacks.iter().map(|b| (b.0 + b.1) as f64 / 2.0).collect();
    let mut groups: Vec<Vec<usize>> = vec![vec![0]];
    for i in 1..centres.len() {
        if centres[i] - centres[i - 1] <= white_w * 1.5 {
            groups.last_mut()?.push(i);
        } else {
            groups.push(vec![i]);
        }
    }
    // A full group of two: its first black key is C sharp, on the line between C and D.
    // A group of two that is not the first (the first may be a group of three cut short by the
    // keyboard's edge), else the first.
    let two = groups.iter().enumerate().filter(|(_, gr)| gr.len() == 2).min_by_key(|(gi, _)| usize::from(*gi == 0))?.1;
    let c_sharp = centres[two[0]];
    let c_index = whites.iter().position(|(a, b)| (b - c_sharp).abs() <= white_w * 0.45 && *a < c_sharp)?;
    // The octave: a key labelled with a C and a number, else the caller's, else 4.
    let label_octave = words.iter().find_map(|w| {
        let t = w.text.trim();
        let p = Pitch::parse(t)?;
        if p.letter != 0 || p.accidental != 0 {
            return None;
        }
        let (cx, _) = w.centre();
        let key = whites.iter().position(|(a, b)| cx >= *a && cx <= *b)?;
        let offset = key as i32 - c_index as i32;
        (offset.rem_euclid(7) == 0).then(|| p.octave - offset.div_euclid(7))
    });
    let assumed = label_octave.is_none() && first_c.is_none();
    // `first_c` names the leftmost C; the octave below is that of the C at `c_index`.
    let leftmost_c = c_index % 7;
    let c_octave = label_octave.unwrap_or_else(|| first_c.unwrap_or(4) + ((c_index - leftmost_c) / 7) as i32);
    // The leftmost C may be past the first white key: the octave named is that of the C at `c_index`.
    let first_c_whites = c_index as i32;
    let mut keys = Vec::new();
    let white_y = black_bottom as f64 + (white_bottom.max(black_bottom + 4) - black_bottom) as f64 * 0.6;
    for (i, (a, b)) in whites.iter().enumerate() {
        let step = i as i32 - first_c_whites + 7 * c_octave;
        let p = Pitch::at_step(step);
        keys.push(Key { name: p.name(), black: false, at: ((a + b) / 2.0, white_y) });
    }
    let black_y = black_top as f64 + (black_bottom - black_top) as f64 * 0.6;
    for c in &centres {
        // A black key is the sharp of the white key to its left.
        let Some(left) = whites.iter().rposition(|(a, _)| *a < *c - white_w * 0.1) else { continue };
        let step = left as i32 - first_c_whites + 7 * c_octave;
        let mut p = Pitch::at_step(step);
        p.accidental = 1;
        keys.push(Key { name: p.name(), black: true, at: (*c, black_y) });
    }
    keys.sort_by(|a, b| a.at.0.total_cmp(&b.at.0));
    Some((keys, assumed))
}

/// The key for a pitch: by its name, or the black key that sounds the same (Db4 is C#4).
pub fn key_for(keys: &[Key], pitch: Pitch) -> Option<&Key> {
    keys.iter().find(|k| Pitch::parse(&k.name).is_some_and(|p| p.midi() == pitch.midi()))
}

#[cfg(test)]
pub(crate) mod draw {
    //! Pictures drawn in code for the tests: staves with notes, a graph with numbers, a piano.
    use super::Gray;

    pub fn rect(g: &mut Gray, x0: f64, y0: f64, w: f64, h: f64, v: u8) {
        let (x1, y1) = ((x0 + w).round() as usize, (y0 + h).round() as usize);
        for y in (y0.round().max(0.0) as usize)..y1.min(g.h) {
            for x in (x0.round().max(0.0) as usize)..x1.min(g.w) {
                g.px[y * g.w + x] = v;
            }
        }
    }

    pub fn hline(g: &mut Gray, y: f64, x0: f64, x1: f64, thick: f64, v: u8) {
        rect(g, x0, y - thick / 2.0, x1 - x0, thick, v);
    }

    pub fn vline(g: &mut Gray, x: f64, y0: f64, y1: f64, thick: f64, v: u8) {
        rect(g, x - thick / 2.0, y0, thick, y1 - y0, v);
    }

    /// A filled ellipse (a note head).
    pub fn ellipse(g: &mut Gray, cx: f64, cy: f64, rx: f64, ry: f64, v: u8) {
        for y in ((cy - ry).floor().max(0.0) as usize)..=((cy + ry).ceil() as usize).min(g.h - 1) {
            for x in ((cx - rx).floor().max(0.0) as usize)..=((cx + rx).ceil() as usize).min(g.w - 1) {
                let (dx, dy) = ((x as f64 + 0.5 - cx) / rx, (y as f64 + 0.5 - cy) / ry);
                if dx * dx + dy * dy <= 1.0 {
                    g.px[y * g.w + x] = v;
                }
            }
        }
    }

    /// Blurs once (a 3x3 box), as a scaled screen capture softens edges.
    pub fn soften(g: &mut Gray) {
        let src = g.px.clone();
        for y in 1..g.h - 1 {
            for x in 1..g.w - 1 {
                let mut sum = 0u32;
                for dy in 0..3 {
                    for dx in 0..3 {
                        sum += u32::from(src[(y + dy - 1) * g.w + x + dx - 1]);
                    }
                }
                g.px[y * g.w + x] = (sum / 9) as u8;
            }
        }
        g.paper = 255;
        *g = std::mem::replace(g, Gray::blank(1, 1)).measure();
    }
}

#[cfg(test)]
mod tests {
    use super::draw::*;
    use super::*;

    /// A treble staff at `top` with `space` between lines, from x 20 to 580, notes as (step from the bottom line, x).
    fn staff_picture(g: &mut Gray, top: f64, space: f64, notes: &[(i32, f64)]) {
        for i in 0..5 {
            hline(g, top + f64::from(i) * space, 20.0, 580.0, 2.0, 20);
        }
        let bottom = top + 4.0 * space;
        for &(steps, x) in notes {
            let y = bottom - f64::from(steps) * space / 2.0;
            ellipse(g, x, y, space * 0.65, space * 0.45, 10);
            vline(g, x + space * 0.6, y - 3.5 * space, y, 2.0, 10);
            // Ledger lines for notes off the staff, as engravers draw them.
            let mut s = -2;
            while s >= steps {
                hline(g, bottom - f64::from(s) * space / 2.0, x - space, x + space, 2.0, 20);
                s -= 2;
            }
        }
    }

    #[test]
    fn locate_staff_finds_five_lines_and_the_grand_staff() {
        let mut g = Gray::blank(600, 420);
        staff_picture(&mut g, 60.0, 12.0, &[(0, 120.0), (-2, 170.0)]);
        staff_picture(&mut g, 200.0, 12.0, &[]);
        staff_picture(&mut g, 340.0, 9.0, &[]);
        soften(&mut g);
        let found = staves(&g);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!((found[0].top() - 60.0).abs() < 1.0 && (found[0].space - 12.0).abs() < 0.3, "{:?}", found[0]);
        assert!((found[2].space - 9.0).abs() < 0.3);
        // Two staves close together are a grand staff; the third, far below, is treble.
        assert_eq!(likely_clefs(&found), vec![Clef::Treble, Clef::Bass, Clef::Treble]);
    }

    #[test]
    fn locate_pitches_map_to_lines_spaces_and_ledger_lines() {
        let staff = Staff { lines: [100.0, 110.0, 120.0, 130.0, 140.0], space: 10.0, left: 0, right: 500 };
        let p = |s: &str| Pitch::parse(s).unwrap();
        // Treble: E4 on the bottom line, F4 in the first space, middle C on one ledger line below, A5 one above.
        assert_eq!(staff_y(&staff, Clef::Treble, p("E4")), (140.0, 0));
        assert_eq!(staff_y(&staff, Clef::Treble, p("F4")), (135.0, 0));
        assert_eq!(staff_y(&staff, Clef::Treble, p("C4")), (150.0, -1));
        assert_eq!(staff_y(&staff, Clef::Treble, p("F5")), (100.0, 0));
        assert_eq!(staff_y(&staff, Clef::Treble, p("A5")), (90.0, 1));
        assert_eq!(staff_y(&staff, Clef::Treble, p("C6")).1, 2);
        assert_eq!(staff_y(&staff, Clef::Treble, p("A3")), (160.0, -2), "on the second ledger line");
        assert_eq!(staff_y(&staff, Clef::Treble, p("B3")), (155.0, -1), "under the first");
        // Accidentals sit where their letter does.
        assert_eq!(staff_y(&staff, Clef::Treble, p("F#4")), staff_y(&staff, Clef::Treble, p("F4")));
        assert_eq!(staff_y(&staff, Clef::Treble, p("Bb4")).0, 120.0, "B on the middle line");
        // Bass: G2 on the bottom line, A3 on the top line, middle C one ledger above, E2 one below.
        assert_eq!(staff_y(&staff, Clef::Bass, p("G2")), (140.0, 0));
        assert_eq!(staff_y(&staff, Clef::Bass, p("A3")), (100.0, 0));
        assert_eq!(staff_y(&staff, Clef::Bass, p("C4")), (90.0, 1));
        assert_eq!(staff_y(&staff, Clef::Bass, p("E2")), (150.0, -1));
        assert_eq!(staff_y(&staff, Clef::Bass, p("D3")).0, 120.0, "the middle line");
        // Alto: middle C on the middle line.
        assert_eq!(staff_y(&staff, Clef::Alto, p("C4")).0, 120.0);
        // And back: a height reads as the nearest line or space.
        assert_eq!(pitch_at(&staff, Clef::Treble, 151.5).name(), "C4");
        assert_eq!(pitch_at(&staff, Clef::Bass, 119.0).name(), "D3");
    }

    #[test]
    fn locate_pitch_names_parse_every_spelling() {
        let p = Pitch::parse("F#4").unwrap();
        assert_eq!((p.letter, p.accidental, p.octave, p.midi()), (3, 1, 4, 66));
        assert_eq!(Pitch::parse("Bb3").unwrap().midi(), 58);
        assert_eq!(Pitch::parse("b3").unwrap().name(), "B3", "a lower-case letter is the note, not a flat");
        assert_eq!(Pitch::parse("C##4").unwrap().midi(), 62);
        assert_eq!(Pitch::parse("Ebb5").unwrap().name(), "Ebb5");
        assert_eq!(Pitch::parse("F\u{266F}4").unwrap().name(), "F#4");
        assert_eq!(Pitch::parse("E\u{266D}4").unwrap().name(), "Eb4");
        assert_eq!(Pitch::parse("Cn4").unwrap().name(), "C4");
        assert_eq!(Pitch::parse("C 4").unwrap().midi(), 60);
        assert_eq!(Pitch::parse("H4"), None);
        assert_eq!(Pitch::parse("C"), None, "an octave is needed");
        assert_eq!(Pitch::at_step(28).name(), "C4");
    }

    #[test]
    fn locate_staff_reads_the_notes_written_on_it() {
        let mut g = Gray::blank(600, 260);
        // Middle C (a ledger line below), E4, G4, C5 on a treble staff with 12 px spaces.
        staff_picture(&mut g, 80.0, 12.0, &[(-2, 120.0), (0, 200.0), (2, 280.0), (5, 360.0)]);
        soften(&mut g);
        let staff = &staves(&g)[0];
        let read: Vec<String> = marks(&g, staff).iter().filter_map(|m| m.head).map(|(_, y)| pitch_at(staff, Clef::Treble, y).name()).collect();
        assert_eq!(read, vec!["C4", "E4", "G4", "C5"]);
        let xs: Vec<f64> = marks(&g, staff).iter().filter_map(|m| m.head).map(|(x, _)| x).collect();
        assert!((xs[0] - 120.0).abs() < 2.0, "{xs:?}");
    }

    /// A graph from -6 to 6 on both axes, `unit` pixels a unit, with numbers every `every` units.
    fn graph_picture(unit: f64, y_unit: f64, every: i32) -> (Gray, Vec<Word>) {
        let (cx, cy) = (300.0, 250.0);
        let mut g = Gray::blank(600, 500);
        for i in -6..=6 {
            vline(&mut g, cx + f64::from(i) * unit, cy - 6.0 * y_unit, cy + 6.0 * y_unit, 2.0, 216);
            hline(&mut g, cy + f64::from(i) * y_unit, cx - 6.0 * unit, cx + 6.0 * unit, 2.0, 216);
        }
        hline(&mut g, cy, cx - 6.0 * unit - 8.0, cx + 6.0 * unit + 8.0, 3.0, 34);
        vline(&mut g, cx, cy - 6.0 * y_unit - 8.0, cy + 6.0 * y_unit + 8.0, 3.0, 34);
        // A frame round the plot, as many sites draw: long dark lines that are not axes.
        hline(&mut g, 10.0, 10.0, 590.0, 2.0, 60);
        hline(&mut g, 490.0, 10.0, 590.0, 2.0, 60);
        let mut words = Vec::new();
        for i in (-6..=6).filter(|i| *i != 0 && i % every == 0) {
            // Text recognition dropped the minus sign on every negative number.
            let text = i.abs().to_string();
            words.push(Word { text: text.clone(), frame: [cx + f64::from(i) * unit - 4.0, cy + 6.0, 8.0, 12.0] });
            words.push(Word { text, frame: [cx - 20.0, cy - f64::from(i) * y_unit - 6.0, 10.0, 12.0] });
        }
        words.push(Word { text: "x".into(), frame: [cx + 6.0 * unit + 10.0, cy - 6.0, 8.0, 12.0] });
        soften(&mut g);
        (g, words)
    }

    #[test]
    fn locate_graph_reads_the_axes_and_their_scale() {
        let (g, words) = graph_picture(30.0, 30.0, 2);
        let graph = graph(&g, &words).expect("a graph");
        assert!((graph.y_axis - 300.0).abs() < 1.0 && (graph.x_axis - 250.0).abs() < 1.0, "{graph:?}");
        assert!(graph.x.numbers >= 4 && graph.y.numbers >= 4);
        let (px, py) = graph.point(3.0, -2.0);
        assert!((px - 390.0).abs() < 1.0 && (py - 310.0).abs() < 1.0, "(3, -2) at {px}, {py}");
        let (vx, vy) = graph.value(240.0, 190.0);
        assert!((vx + 2.0).abs() < 0.05 && (vy - 2.0).abs() < 0.05, "{vx}, {vy}");
    }

    #[test]
    fn locate_graph_uses_the_numbers_when_a_grid_line_is_not_one_unit() {
        // y: 20 px a grid line, but the numbers say each line is 2 units.
        let (g, mut words) = graph_picture(30.0, 20.0, 1);
        for w in words.iter_mut().filter(|w| w.frame[0] < 290.0) {
            let v: i32 = w.text.parse().unwrap();
            w.text = (v * 2).to_string();
        }
        let graph = graph(&g, &words).unwrap();
        assert!((graph.y.per_unit + 10.0).abs() < 0.2, "{:?}", graph.y);
        let (_, py) = graph.point(0.0, 5.0);
        assert!((py - 200.0).abs() < 1.0, "y = 5 at {py}");
        // Without numbers, one unit a grid line, and it says so.
        let bare = super::graph(&g, &[]).unwrap();
        assert_eq!(bare.y.numbers, 0);
        assert!((bare.y.per_unit + 20.0).abs() < 0.5);
    }

    pub(super) fn piano_picture(labels: bool) -> (Gray, Vec<Word>) {
        // Two octaves and a C, from C3: 15 white keys 30 px wide, black keys 18 px wide.
        let mut g = Gray::blank(520, 220);
        let (left, top, ww, wh) = (25.0, 40.0, 30.0, 150.0);
        for i in 0..=15 {
            vline(&mut g, left + f64::from(i) * ww, top, top + wh, 2.0, 40);
        }
        hline(&mut g, top, left, left + 15.0 * ww, 2.0, 40);
        hline(&mut g, top + wh, left, left + 15.0 * ww, 2.0, 40);
        for i in 0..14 {
            // No black key after E (2) or B (6).
            if matches!(i % 7, 2 | 6) {
                continue;
            }
            rect(&mut g, left + f64::from(i + 1) * ww - 9.0, top, 18.0, wh * 0.6, 25);
        }
        let mut words = Vec::new();
        if labels {
            for (i, name) in [(0, "C3"), (7, "C4"), (14, "C5")] {
                words.push(Word { text: name.into(), frame: [left + f64::from(i) * ww + 6.0, top + wh - 24.0, 18.0, 12.0] });
            }
        }
        (g, words)
    }

    #[test]
    fn locate_piano_names_every_key_and_where_to_press_it() {
        let (g, words) = piano_picture(true);
        let (keys, assumed) = piano(&g, &words, None).expect("a piano");
        assert!(!assumed, "the labels give the octave");
        assert_eq!(keys.iter().filter(|k| !k.black).count(), 15);
        assert_eq!(keys.iter().filter(|k| k.black).count(), 10);
        let c4 = key_for(&keys, Pitch::parse("C4").unwrap()).unwrap();
        assert!((c4.at.0 - (25.0 + 7.5 * 30.0)).abs() < 1.5 && c4.at.1 > 40.0 + 90.0, "a white key is pressed below the black keys: {c4:?}");
        let fs4 = key_for(&keys, Pitch::parse("F#4").unwrap()).unwrap();
        assert!(fs4.black && (fs4.at.0 - (25.0 + 11.0 * 30.0)).abs() < 1.5, "{fs4:?}");
        // A flat finds the same black key.
        assert_eq!(key_for(&keys, Pitch::parse("Gb4").unwrap()), Some(fs4));
        assert_eq!(key_for(&keys, Pitch::parse("C5").unwrap()).map(|k| k.black), Some(false));
        assert!(key_for(&keys, Pitch::parse("D5").unwrap()).is_none(), "past the last key");
        // Without labels: the octave given, or 4 and it says it assumed.
        let (g, _) = piano_picture(false);
        let (keys, assumed) = piano(&g, &[], None).unwrap();
        assert!(assumed);
        assert_eq!(keys[0].name, "C4");
        let (keys, _) = piano(&g, &[], Some(3)).unwrap();
        assert_eq!(keys[0].name, "C3");
    }
}

/// The course's own pages, rendered by a browser at twice their size (as a Retina capture is) and
/// kept as grey pictures (`tests/fixtures/course`, written from the canvases of staff.html,
/// graph.html and piano.html with every task's answer on them). Text recognition does not run in
/// tests, so the graph's and the piano's labels are given where the pages draw them.
#[cfg(all(test, target_os = "macos"))]
mod rendered {
    use super::*;
    use std::io::Read as _;

    fn load(name: &str, bytes: &[u8]) -> Gray {
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        // P5: "P5\n<w> <h>\n255\n" then one byte a pixel.
        let mut fields = Vec::new();
        let mut at = 0;
        while fields.len() < 4 {
            let start = at;
            while !raw[at].is_ascii_whitespace() {
                at += 1;
            }
            fields.push(String::from_utf8_lossy(&raw[start..at]).to_string());
            at += 1;
        }
        let (w, h): (usize, usize) = (fields[1].parse().unwrap(), fields[2].parse().unwrap());
        Gray::new(w, h, raw[at..at + w * h].to_vec()).unwrap()
    }

    fn heads(g: &Gray, clef: Clef) -> Vec<String> {
        let staff = &staves(g)[0];
        marks(g, staff).iter().filter_map(|m| m.head).map(|(_, y)| pitch_at(staff, clef, y).name()).collect()
    }

    #[test]
    fn locate_reads_the_rendered_course_staves() {
        let a = load("staff-a", include_bytes!("../../tests/fixtures/course/staff-a.pgm.gz"));
        let found = staves(&a);
        assert_eq!(found.len(), 1, "{found:?}");
        // 12 CSS pixels between lines, drawn at 2x.
        assert!((found[0].space - 24.0).abs() < 0.6, "{:?}", found[0]);
        // The page's own C4: 45 + 48 + 12 CSS pixels down, at 2x.
        let (y, ledger) = staff_y(&found[0], Clef::Treble, Pitch::parse("C4").unwrap());
        assert!((y - 210.0).abs() <= 1.5 && ledger == -1, "{y} {ledger}");
        let read = heads(&a, Clef::Treble);
        let scale: Vec<String> = ["C4", "D4", "E4", "F4", "G4", "A4", "B4", "C5"].iter().map(|s| s.to_string()).collect();
        assert!(read.ends_with(&scale), "the scale written on the page reads back: {read:?}");
        let c = load("staff-c", include_bytes!("../../tests/fixtures/course/staff-c.pgm.gz"));
        let read = heads(&c, Clef::Bass);
        assert!(read.ends_with(&["G2".to_string(), "B2".into(), "D3".into(), "B3".into()]), "the bass notes read back (the flat is its own mark): {read:?}");
    }

    #[test]
    fn locate_reads_the_rendered_course_graph() {
        let g = load("graph-2", include_bytes!("../../tests/fixtures/course/graph-2.pgm.gz"));
        // graph.html, graph 2: 26 px padding, x -5..5 over 360 px, y -10..10 over 360 px (labels every 2), at 2x.
        let px = |x: f64| (26.0 + (x + 5.0) * 36.0) * 2.0;
        let py = |y: f64| (26.0 + (10.0 - y) * 18.0) * 2.0;
        let mut words = Vec::new();
        for x in (-5i32..=5).filter(|v| *v != 0) {
            // Vision often drops the small minus sign: the side of the axis gives it back.
            words.push(Word { text: x.abs().to_string(), frame: [px(f64::from(x)) - 8.0, py(0.0) + 10.0, 16.0, 24.0] });
        }
        for y in (-10i32..=10).step_by(2).filter(|v| *v != 0) {
            words.push(Word { text: y.abs().to_string(), frame: [px(0.0) - 40.0, py(f64::from(y)) - 12.0, 28.0, 24.0] });
        }
        let graph = graph(&g, &words).expect("the graph");
        assert!((graph.y_axis - px(0.0)).abs() <= 2.0 && (graph.x_axis - py(0.0)).abs() <= 2.0, "{graph:?}");
        assert!((graph.x.per_unit - 72.0).abs() < 1.0 && (graph.y.per_unit + 36.0).abs() < 1.0, "x {:?} y {:?}", graph.x, graph.y);
        // y = 2x + 1 through (0, 1) and (2, 5): the page's own snapping takes 0.35 units, 12.6 px across y.
        for (x, y) in [(0.0, 1.0), (2.0, 5.0), (-3.0, -5.0)] {
            let (gx, gy) = graph.point(x, y);
            assert!((gx - px(x)).abs() <= 2.0 && (gy - py(y)).abs() <= 2.0, "({x}, {y}) at {gx}, {gy}, want {}, {}", px(x), py(y));
        }
    }

    #[test]
    fn locate_reads_the_rendered_course_piano() {
        let g = load("piano", include_bytes!("../../tests/fixtures/course/piano.pgm.gz"));
        // piano.html: white keys 50 CSS px from x 10, the C labels 12 px above the keys' bottom, at 2x.
        let words: Vec<Word> =
            [(0.0, "C3"), (7.0, "C4"), (14.0, "C5")].iter().map(|(i, t)| Word { text: t.to_string(), frame: [(10.0 + 50.0 * i + 15.0) * 2.0, (6.0 + 200.0 - 24.0) * 2.0, 40.0, 26.0] }).collect();
        let (keys, assumed) = piano(&g, &words, None).expect("the piano");
        assert!(!assumed);
        assert_eq!(keys.iter().filter(|k| !k.black).count(), 15);
        assert_eq!(keys.iter().filter(|k| k.black).count(), 10);
        for (name, x, black) in
            [("C4", 10.0 + 50.0 * 7.5, false), ("E4", 10.0 + 50.0 * 9.5, false), ("C5", 10.0 + 50.0 * 14.5, false), ("F#4", 10.0 + 50.0 * 11.0, true), ("Bb3", 10.0 + 50.0 * 6.0, true)]
        {
            let k = key_for(&keys, Pitch::parse(name).unwrap()).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(k.black, black, "{name}");
            assert!((k.at.0 - x * 2.0).abs() <= 3.0, "{name} at {}, want {}", k.at.0, x * 2.0);
            // Pressed where only that key is: a white key below the black keys, a black key on itself.
            let (top, black_bottom) = (6.0 * 2.0, (6.0 + 124.0) * 2.0);
            assert!(if black { k.at.1 > top && k.at.1 < black_bottom } else { k.at.1 > black_bottom }, "{name}: {:?}", k.at);
        }
    }
}
