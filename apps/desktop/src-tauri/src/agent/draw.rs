//! Flow draws on the screen (owner: "Let Flow draw on the screen"): arrows,
//! circles and boxes around things, highlights, underlines, freehand lines,
//! short notes and numbered step markers, on the click-through overlay
//! (overlay.rs, components/agent-drawings.tsx). It points at things; it never
//! acts, and nothing it draws takes a click.
//!
//! Coordinates: the model gives screen points, origin at the main display's
//! top-left (the space of `look`'s frame and of every element's frame), or
//! pixels of the last picture `look` gave it (`space: "picture"`), or an
//! element id from its latest reading. Everything becomes screen points,
//! then points on the overlay, which covers the main display.
//!
//! Limits, so Flow can show but never cover the screen: at most
//! `MAX_SHAPES` drawings at once and `MAX_PER_CALL` per call, notes of at
//! most `NOTE_CHARS` characters, no shape that frames more than
//! `MAX_AREA_SHARE` of the screen, nothing off the main display, and no
//! filled shapes but a highlight, which the page fills at `FILL_ALPHA` so
//! what is under it stays readable. The page chooses colors and opacity;
//! the model cannot.
//!
//! Drawings stay while the task runs and its answer shows, then fade
//! `LINGER` after the answer card closes (`ANSWER_SHOWN` after the task
//! ends, as machine.ts `RESULT_MS`). Esc anywhere (a passive watch that
//! takes no key from the app in front), the notch's Clear, and the model's
//! `clear_drawings` take them away sooner. In Ghost mode Flow draws only
//! when the person asked a question that needs pointing.
//!
//! `flowship --draw-demo` draws a sample set and clears it after a few
//! seconds, so it can be checked on screen.

use super::types::{Mode, Rect};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Drawings on screen at once.
pub const MAX_SHAPES: usize = 24;
/// Drawings one `draw` call may add.
pub const MAX_PER_CALL: usize = 12;
/// The longest note.
pub const NOTE_CHARS: usize = 80;
/// Points in one freehand line.
pub const MAX_PATH_POINTS: usize = 64;
/// The largest share of the main display one shape may frame.
pub const MAX_AREA_SHARE: f64 = 0.4;
/// The highlight's fill opacity, on the page: low enough that text under it stays readable.
pub const FILL_ALPHA: f64 = 0.18;
/// The shortest arrow, in points.
const MIN_ARROW: f64 = 12.0;
/// Space between a circle and the box it goes around.
const CIRCLE_PAD: f64 = 6.0;
/// How long the answer card shows after a task ends (machine.ts `RESULT_MS`).
pub const ANSWER_SHOWN: Duration = Duration::from_millis(4000);
/// How long drawings stay after the answer card closes.
pub const LINGER: Duration = Duration::from_secs(8);
/// The fade itself, before they are gone.
pub const FADE: Duration = Duration::from_millis(600);
/// How long `--draw-demo` keeps its drawings up.
const DEMO_SECONDS: u64 = 6;

/// The event the overlay page draws from.
pub const EVENT: &str = "agent-drawings";

/* ------------------------------------------------------------------ shapes */

/// A point, in screen points on the way in and overlay points on the way out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

/// One drawing, as the page draws it (overlay points).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Shape {
    Arrow {
        from: Pt,
        to: Pt,
    },
    /// An ellipse around the box.
    Circle {
        rect: Rect,
    },
    Box {
        rect: Rect,
    },
    /// A box filled with highlighter yellow at `FILL_ALPHA`.
    Highlight {
        rect: Rect,
    },
    Underline {
        from: Pt,
        to: Pt,
    },
    Path {
        points: Vec<Pt>,
    },
    /// A short note in the pixel font, its top-left at `at`.
    Note {
        at: Pt,
        text: String,
    },
    /// A numbered step marker centred at `at`.
    Number {
        at: Pt,
        n: u32,
    },
}

impl Shape {
    fn word(&self) -> &'static str {
        match self {
            Shape::Arrow { .. } => "arrow",
            Shape::Circle { .. } => "circle",
            Shape::Box { .. } => "box",
            Shape::Highlight { .. } => "highlight",
            Shape::Underline { .. } => "underline",
            Shape::Path { .. } => "line",
            Shape::Note { .. } => "note",
            Shape::Number { .. } => "number",
        }
    }

    /// The same shape moved by (dx, dy): screen points to overlay points.
    fn moved(self, dx: f64, dy: f64) -> Shape {
        let p = |p: Pt| Pt { x: p.x + dx, y: p.y + dy };
        let r = |r: Rect| Rect { x: r.x + dx, y: r.y + dy, ..r };
        match self {
            Shape::Arrow { from, to } => Shape::Arrow { from: p(from), to: p(to) },
            Shape::Circle { rect } => Shape::Circle { rect: r(rect) },
            Shape::Box { rect } => Shape::Box { rect: r(rect) },
            Shape::Highlight { rect } => Shape::Highlight { rect: r(rect) },
            Shape::Underline { from, to } => Shape::Underline { from: p(from), to: p(to) },
            Shape::Path { points } => Shape::Path { points: points.into_iter().map(p).collect() },
            Shape::Note { at, text } => Shape::Note { at: p(at), text },
            Shape::Number { at, n } => Shape::Number { at: p(at), n },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Drawing {
    pub id: String,
    #[serde(flatten)]
    pub shape: Shape,
}

/// What the overlay page gets (`DrawingsSnapshot` in bridge/areas/abilities.ts).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub drawings: Vec<Drawing>,
    /// The drawings are on their way out: the page fades them.
    pub fading: bool,
    pub seq: u64,
    /// The highlight's fill opacity (`FILL_ALPHA`), so the page never fills more than that.
    pub fill_alpha: f64,
}

/* ----------------------------------------------------------- coordinates */

/// The last picture `look` gave the model: the area it shows (screen points) and its size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub frame: [f64; 4],
    pub width: f64,
    pub height: f64,
}

/// The space the model's coordinates are in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Space {
    /// Screen points, origin at the main display's top-left.
    Screen,
    /// Pixels of the last picture.
    Picture(Picture),
}

impl Space {
    /// A point in this space as screen points.
    pub fn to_screen(self, p: Pt) -> Pt {
        match self {
            Space::Screen => p,
            Space::Picture(pic) => Pt { x: pic.frame[0] + p.x * pic.frame[2] / pic.width, y: pic.frame[1] + p.y * pic.frame[3] / pic.height },
        }
    }

    /// A box in this space as screen points.
    pub fn rect_to_screen(self, r: Rect) -> Rect {
        let a = self.to_screen(Pt { x: r.x, y: r.y });
        let b = self.to_screen(Pt { x: r.x + r.width, y: r.y + r.height });
        Rect { x: a.x.min(b.x), y: a.y.min(b.y), width: (b.x - a.x).abs(), height: (b.y - a.y).abs() }
    }
}

/// A screen point as a point on the overlay, which covers the main display (`screen`).
pub fn to_overlay(p: Pt, screen: Rect) -> Pt {
    Pt { x: p.x - screen.x, y: p.y - screen.y }
}

fn finite(p: Pt) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn clamp_pt(p: Pt, s: Rect) -> Pt {
    Pt { x: p.x.clamp(s.x, s.x + s.width), y: p.y.clamp(s.y, s.y + s.height) }
}

fn on_screen(p: Pt, s: Rect) -> bool {
    p.x >= s.x && p.x <= s.x + s.width && p.y >= s.y && p.y <= s.y + s.height
}

const OFF_SCREEN: &str = "That place is not on the main display, where Flow draws. Use screen points from your reading or the picture.";

/// The part of `r` on the screen, or why it cannot be drawn.
fn fit_rect(r: Rect, s: Rect) -> Result<Rect, String> {
    if ![r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite()) || r.width < 0.0 || r.height < 0.0 {
        return Err("That box is not a place on screen.".into());
    }
    let x = r.x.max(s.x);
    let y = r.y.max(s.y);
    let right = (r.x + r.width).min(s.x + s.width);
    let bottom = (r.y + r.height).min(s.y + s.height);
    if right - x < 2.0 || bottom - y < 2.0 {
        return Err(OFF_SCREEN.into());
    }
    let fit = Rect { x, y, width: right - x, height: bottom - y };
    if fit.width * fit.height > MAX_AREA_SHARE * s.width * s.height {
        return Err("That is too large to frame: point at the one part you mean, so what is around it stays in view.".into());
    }
    Ok(fit)
}

/* ------------------------------------------------------------- the input */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Arrow,
    Circle,
    Box,
    Highlight,
    Underline,
    Path,
    Note,
    Number,
}

impl Kind {
    fn parse(s: &str) -> Option<Kind> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "arrow" => Kind::Arrow,
            "circle" | "ellipse" => Kind::Circle,
            "box" | "rectangle" | "rect" => Kind::Box,
            "highlight" => Kind::Highlight,
            "underline" => Kind::Underline,
            "path" | "line" | "freehand" => Kind::Path,
            "note" | "text" => Kind::Note,
            "number" | "marker" | "step" => Kind::Number,
            _ => return None,
        })
    }
}

/// One shape as the model asked for it, before element ids are looked up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub kind: Option<Kind>,
    /// An element id from the latest reading; its frame stands in for `rect` (and places arrows, notes and numbers).
    pub element: Option<String>,
    pub rect: Option<Rect>,
    pub from: Option<Pt>,
    pub to: Option<Pt>,
    pub at: Option<Pt>,
    pub points: Vec<Pt>,
    pub text: Option<String>,
    pub n: Option<u32>,
}

/// A `draw` call: its shapes, the space their numbers are in, and whether they replace what is on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub shapes: Vec<Raw>,
    pub picture: bool,
    pub replace: bool,
}

fn point(v: &Value) -> Option<Pt> {
    let (x, y) = match v {
        Value::Array(a) if a.len() == 2 => (a[0].as_f64()?, a[1].as_f64()?),
        Value::Object(o) => (o.get("x")?.as_f64()?, o.get("y")?.as_f64()?),
        _ => return None,
    };
    Some(Pt { x, y })
}

fn rect(v: &Value) -> Option<Rect> {
    let (x, y, width, height) = match v {
        Value::Array(a) if a.len() == 4 => (a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?, a[3].as_f64()?),
        Value::Object(o) => (o.get("x")?.as_f64()?, o.get("y")?.as_f64()?, o.get("width").or_else(|| o.get("w"))?.as_f64()?, o.get("height").or_else(|| o.get("h"))?.as_f64()?),
        _ => return None,
    };
    Some(Rect { x, y, width, height })
}

/// Reads a `draw` call.
pub fn parse(input: &Value) -> Result<Request, String> {
    let list = input.get("shapes").and_then(Value::as_array).ok_or("draw needs shapes: a list of things to draw.")?;
    if list.is_empty() {
        return Err("draw needs at least one shape.".into());
    }
    if list.len() > MAX_PER_CALL {
        return Err(format!("Draw at most {MAX_PER_CALL} shapes at a time. Show the one or two things that matter."));
    }
    let picture = match input.get("space").and_then(Value::as_str).map(str::trim) {
        None | Some("") | Some("screen") | Some("points") => false,
        Some("picture") => true,
        Some(other) => return Err(format!("There is no space called {other}: use \"screen\" (screen points) or \"picture\" (pixels of your last look).")),
    };
    let shapes = list
        .iter()
        .map(|s| {
            let str_of = |k: &str| s.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            Raw {
                kind: s.get("kind").and_then(Value::as_str).and_then(Kind::parse),
                element: str_of("id"),
                rect: s.get("box").and_then(rect),
                from: s.get("from").and_then(point),
                to: s.get("to").and_then(point),
                at: s.get("at").and_then(point),
                points: s.get("points").and_then(Value::as_array).map(|a| a.iter().filter_map(point).collect()).unwrap_or_default(),
                text: s.get("text").and_then(Value::as_str).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")),
                n: s.get("n").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
            }
        })
        .collect();
    Ok(Request { shapes, picture, replace: input.get("replace").and_then(Value::as_bool).unwrap_or(false) })
}

/// An arrow that points at `target` from the side with room, ending just short of it.
fn arrow_to(target: Rect, s: Rect) -> (Pt, Pt) {
    let cy = target.y + target.height / 2.0;
    let rise = if cy + 64.0 > s.y + s.height { -56.0 } else { 56.0 };
    if target.x - s.x > 140.0 {
        let to = Pt { x: target.x - 4.0, y: cy };
        (Pt { x: to.x - 96.0, y: to.y + rise }, to)
    } else {
        let to = Pt { x: target.x + target.width + 4.0, y: cy };
        (Pt { x: to.x + 96.0, y: to.y + rise }, to)
    }
}

/// One shape in screen points, checked against the limits. `frame` is the
/// element's frame (screen points) when the shape names an element.
pub fn build(raw: &Raw, frame: Option<Rect>, space: Space, s: Rect) -> Result<Shape, String> {
    let kind = raw.kind.ok_or("Each shape needs a kind: arrow, circle, box, highlight, underline, path, note, or number.")?;
    let area = || -> Result<Rect, String> {
        match (frame, raw.rect) {
            (Some(f), _) => Ok(f),
            (None, Some(r)) => Ok(space.rect_to_screen(r)),
            (None, None) => Err(format!("A {} needs an element id or a box [x, y, width, height].", kind_word(kind))),
        }
    };
    let pt = |p: Option<Pt>, what: &str| -> Result<Pt, String> {
        let p = p.map(|p| space.to_screen(p)).ok_or(format!("A {} needs {what} [x, y].", kind_word(kind)))?;
        if !finite(p) {
            return Err(format!("{what} is not a place on screen."));
        }
        Ok(p)
    };
    let shape = match kind {
        Kind::Circle => {
            let r = area()?;
            Shape::Circle { rect: fit_rect(Rect { x: r.x - CIRCLE_PAD, y: r.y - CIRCLE_PAD, width: r.width + 2.0 * CIRCLE_PAD, height: r.height + 2.0 * CIRCLE_PAD }, s)? }
        }
        Kind::Box => Shape::Box { rect: fit_rect(area()?, s)? },
        Kind::Highlight => Shape::Highlight { rect: fit_rect(area()?, s)? },
        Kind::Underline => {
            let (from, to) = match (frame.or(raw.rect.map(|r| space.rect_to_screen(r))), raw.from, raw.to) {
                (Some(r), _, _) => {
                    let r = fit_rect(r, s)?;
                    let y = (r.y + r.height + 3.0).min(s.y + s.height);
                    (Pt { x: r.x, y }, Pt { x: r.x + r.width, y })
                }
                (None, Some(_), Some(_)) => (pt(raw.from, "from")?, pt(raw.to, "to")?),
                _ => return Err("An underline needs an element id, a box, or from and to.".into()),
            };
            if !on_screen(from, s) && !on_screen(to, s) {
                return Err(OFF_SCREEN.into());
            }
            let (from, to) = (clamp_pt(from, s), clamp_pt(to, s));
            if (to.x - from.x).hypot(to.y - from.y) < MIN_ARROW {
                return Err("That underline is too short to see.".into());
            }
            Shape::Underline { from, to }
        }
        Kind::Arrow => {
            let (from, to) = match (raw.from, raw.to, frame) {
                (Some(_), Some(_), _) => (pt(raw.from, "from")?, pt(raw.to, "to")?),
                (from, None, Some(f)) => {
                    let (auto_from, to) = arrow_to(f, s);
                    (from.map(|p| space.to_screen(p)).unwrap_or(auto_from), to)
                }
                _ => return Err("An arrow needs from and to [x, y], or an element id to point at.".into()),
            };
            if !finite(from) || !finite(to) {
                return Err("That arrow is not a place on screen.".into());
            }
            if !on_screen(to, s) {
                return Err(OFF_SCREEN.into());
            }
            let (from, to) = (clamp_pt(from, s), clamp_pt(to, s));
            if (to.x - from.x).hypot(to.y - from.y) < MIN_ARROW {
                return Err("That arrow is too short to see: start it further away.".into());
            }
            Shape::Arrow { from, to }
        }
        Kind::Path => {
            if raw.points.len() < 2 || raw.points.len() > MAX_PATH_POINTS {
                return Err(format!("A path needs 2 to {MAX_PATH_POINTS} points."));
            }
            let points: Vec<Pt> = raw.points.iter().map(|p| space.to_screen(*p)).collect();
            if !points.iter().all(|p| finite(*p)) || !points.iter().any(|p| on_screen(*p, s)) {
                return Err(OFF_SCREEN.into());
            }
            let points: Vec<Pt> = points.into_iter().map(|p| clamp_pt(p, s)).collect();
            let (min_x, max_x) = points.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
            let (min_y, max_y) = points.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
            if (max_x - min_x) * (max_y - min_y) > MAX_AREA_SHARE * s.width * s.height {
                return Err("That line covers too much of the screen: draw it around the one part you mean.".into());
            }
            Shape::Path { points }
        }
        Kind::Note => {
            let text = raw.text.clone().filter(|t| !t.is_empty()).ok_or("A note needs text.")?;
            if text.chars().count() > NOTE_CHARS {
                return Err(format!("Keep a note to {NOTE_CHARS} characters; say the rest in your answer."));
            }
            let at = match (raw.at, frame) {
                (Some(_), _) => pt(raw.at, "at")?,
                (None, Some(f)) => {
                    let below = f.y + f.height + 10.0;
                    Pt { x: f.x, y: if below + 36.0 > s.y + s.height { f.y - 40.0 } else { below } }
                }
                (None, None) => return Err("A note needs at [x, y] or an element id to sit by.".into()),
            };
            if !on_screen(at, s) {
                return Err(OFF_SCREEN.into());
            }
            // Room for a note box to the right and below, so it never runs off the display.
            Shape::Note { at: Pt { x: at.x.min(s.x + s.width - 120.0).max(s.x), y: at.y.min(s.y + s.height - 32.0).max(s.y) }, text }
        }
        Kind::Number => {
            let n = raw.n.filter(|n| (1..=99).contains(n)).ok_or("A number marker needs n from 1 to 99.")?;
            let at = match (raw.at, frame) {
                (Some(_), _) => pt(raw.at, "at")?,
                (None, Some(f)) => Pt { x: f.x - 12.0, y: f.y - 12.0 },
                (None, None) => return Err("A number marker needs at [x, y] or an element id.".into()),
            };
            // A marker may sit up to its own size off the edge (beside an element at the edge); it is moved on screen.
            if !on_screen(at, Rect { x: s.x - 24.0, y: s.y - 24.0, width: s.width + 48.0, height: s.height + 48.0 }) {
                return Err(OFF_SCREEN.into());
            }
            Shape::Number { at: Pt { x: at.x.clamp(s.x + 12.0, s.x + s.width - 12.0), y: at.y.clamp(s.y + 12.0, s.y + s.height - 12.0) }, n }
        }
    };
    Ok(shape)
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Arrow => "arrow",
        Kind::Circle => "circle",
        Kind::Box => "box",
        Kind::Highlight => "highlight",
        Kind::Underline => "underline",
        Kind::Path => "path",
        Kind::Note => "note",
        Kind::Number => "number marker",
    }
}

/* ------------------------------------------------------------- Ghost mode */

/// Words of a request that asks to be shown where something is.
const POINTING: &[&str] = &["where", "which", "show me", "point", "find the", "how do i", "how can i", "how to", "what is this", "what's this", "circle", "highlight", "draw", "mark ", "explain this"];

/// In Ghost mode the person uses the computer while Flow works: Flow draws only
/// when they asked a question that needs pointing. In Watch mode it may draw.
pub fn may_draw(mode: Mode, goal: &str) -> Result<(), String> {
    if mode == Mode::Watch {
        return Ok(());
    }
    let lower = goal.to_lowercase().replace('\u{2019}', "'");
    if POINTING.iter().any(|w| lower.contains(w)) {
        Ok(())
    } else {
        Err("In Ghost mode the person is using the screen: draw only when they asked where something is or to be shown. Answer in words.".into())
    }
}

/* ------------------------------------------------------------- the board */

#[derive(Clone, Debug)]
struct TaskInfo {
    mode: Mode,
    goal: String,
}

/// What is drawn now, and what each running task needs to draw.
#[derive(Debug, Default)]
pub struct Board {
    drawings: Vec<Drawing>,
    next: u32,
    /// Bumped on every change, so a fade scheduled earlier knows it is stale.
    generation: u64,
    seq: u64,
    /// The task that drew last: its end starts the fade.
    owner: Option<String>,
    tasks: HashMap<String, TaskInfo>,
    pictures: HashMap<String, Picture>,
    /// The passive Esc watch is installed.
    watching: bool,
}

impl Board {
    /// Adds drawings, at most `MAX_SHAPES` on screen; returns their ids.
    pub fn add(&mut self, shapes: Vec<Shape>, owner: Option<&str>) -> Result<Vec<String>, String> {
        if self.drawings.len() + shapes.len() > MAX_SHAPES {
            return Err(format!("There are {} drawings on screen and at most {MAX_SHAPES} fit. Clear the ones you are done with (clear_drawings), or draw with replace true.", self.drawings.len()));
        }
        let ids: Vec<String> = shapes
            .into_iter()
            .map(|shape| {
                self.next += 1;
                let id = format!("d{}", self.next);
                self.drawings.push(Drawing { id: id.clone(), shape });
                id
            })
            .collect();
        if let Some(owner) = owner {
            self.owner = Some(owner.to_string());
        }
        self.generation += 1;
        Ok(ids)
    }

    /// Takes away the drawings with these ids (all when empty); returns how many went and the ids not found.
    pub fn remove(&mut self, ids: &[String]) -> (usize, Vec<String>) {
        let before = self.drawings.len();
        let unknown: Vec<String> = ids.iter().filter(|id| !self.drawings.iter().any(|d| &d.id == *id)).cloned().collect();
        if ids.is_empty() {
            self.drawings.clear();
        } else {
            self.drawings.retain(|d| !ids.contains(&d.id));
        }
        let gone = before - self.drawings.len();
        if gone > 0 {
            self.generation += 1;
        }
        if self.drawings.is_empty() {
            self.owner = None;
        }
        (gone, unknown)
    }

    pub fn len(&self) -> usize {
        self.drawings.len()
    }

    fn snapshot(&mut self, fading: bool) -> Snapshot {
        self.seq += 1;
        Snapshot { drawings: self.drawings.clone(), fading, seq: self.seq, fill_alpha: FILL_ALPHA }
    }
}

static BOARD: LazyLock<Mutex<Board>> = LazyLock::new(Mutex::default);

fn board() -> MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(|p| p.into_inner())
}

/// Sends what is drawn to the overlay, keeps the overlay window up while
/// something is drawn, and watches Esc only while something is drawn.
fn publish(app: &AppHandle, fading: bool) {
    let (snapshot, start_watch, stop_watch) = {
        let mut b = board();
        let snapshot = b.snapshot(fading);
        let on = !b.drawings.is_empty();
        let start = on && !b.watching;
        let stop = !on && b.watching;
        b.watching = on;
        (snapshot, start, stop)
    };
    let on = !snapshot.drawings.is_empty();
    if let Err(e) = app.emit(EVENT, &snapshot) {
        log::warn!("agent: could not send the drawings to the overlay: {e}");
    }
    if let Some(agent) = app.try_state::<super::AgentState>() {
        agent.overlay.set_drawings(on);
    }
    if start_watch {
        let esc = app.clone();
        crate::platform::watch_escape_key(Some(Box::new(move || clear(&esc, "Esc"))));
    } else if stop_watch {
        crate::platform::watch_escape_key(None);
    }
}

/// Takes every drawing away now (Esc, the notch's Clear).
pub fn clear(app: &AppHandle, why: &str) {
    let (gone, _) = board().remove(&[]);
    if gone > 0 {
        log::info!("agent: cleared {gone} drawing(s) ({why})");
    }
    publish(app, false);
}

/// The overlay's page loaded again: it gets what is drawn.
pub fn resend(app: &AppHandle) {
    if board().len() > 0 {
        publish(app, false);
    }
}

/// A task starts: what it may draw depends on its mode and on what the person asked.
pub fn begin(plan_id: &str, mode: Mode, goal: &str) {
    board().tasks.insert(plan_id.to_string(), TaskInfo { mode, goal: goal.to_string() });
}

/// The model got a picture from `look`: `space: "picture"` coordinates are pixels of it.
pub fn note_picture(plan_id: &str, frame: [f64; 4], width: f64, height: f64) {
    if width > 0.0 && height > 0.0 && frame.iter().all(|v| v.is_finite()) && frame[2] > 0.0 && frame[3] > 0.0 {
        board().pictures.insert(plan_id.to_string(), Picture { frame, width, height });
    }
}

/// A task ended: its drawings stay while its answer shows, then fade `LINGER` after.
pub fn ended(app: &AppHandle, plan_id: &str) {
    let generation = {
        let mut b = board();
        b.tasks.remove(plan_id);
        b.pictures.remove(plan_id);
        if b.owner.as_deref() != Some(plan_id) || b.drawings.is_empty() {
            return;
        }
        b.generation
    };
    fade_after(app, ANSWER_SHOWN + LINGER, generation);
}

/// Fades the drawings after `wait` unless something was drawn or cleared since.
fn fade_after(app: &AppHandle, wait: Duration, generation: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(wait).await;
        if board().generation != generation {
            return;
        }
        publish(&app, true);
        tokio::time::sleep(FADE).await;
        if board().generation != generation {
            return;
        }
        board().remove(&[]);
        publish(&app, false);
    });
}

/* ------------------------------------------------------------- the tools */

/// What the model is told about drawing, in the screen task's rules.
pub const PROMPT: &str = "Point things out:
- draw puts arrows, circles, boxes, highlights, underlines, short notes and step numbers on the screen, over the apps. Use it to show, not to decorate, and only when the user asked to see something: where a thing is, or how to do something themselves. Then read the screen, draw one or two marks on the thing (by its element id where you can), and answer in words too. For steps, number them 1, 2, 3 in order. Keep notes to a few words.
- Drawing never stands in for doing: when the user asked you to do something, do it yourself; never circle the answer and leave the clicking to them.
- Drawings never take clicks and stay until you call clear_drawings, the user presses Esc, or a few seconds after your answer. Clear old ones before you point at something new.";

fn spec(name: &'static str, description: &'static str, schema: Value) -> crate::code::tools::ToolSpec {
    crate::code::tools::ToolSpec { name, description, schema }
}

/// `draw` and `clear_drawings`.
pub fn tool_specs() -> Vec<crate::code::tools::ToolSpec> {
    let xy = json!({ "type": "array", "items": { "type": "number" }, "description": "[x, y]" });
    vec![
        spec(
            "draw",
            "Draw on the screen to show the user something: an arrow, a circle or box around a thing, a highlight, an underline, a freehand line, a short note (80 characters at most), or a numbered step marker. Give an element id from your latest reading, or screen points (origin at the main display's top-left, the space of look's frame), or with space \"picture\" pixels of your last look. At most 12 shapes per call and 24 on screen. Returns the drawings' ids.",
            json!({ "type": "object", "properties": {
                "shapes": { "type": "array", "items": { "type": "object", "properties": {
                    "kind": { "type": "string", "enum": ["arrow", "circle", "box", "highlight", "underline", "path", "note", "number"] },
                    "id": { "type": "string", "description": "An element id from your latest reading: the shape goes around, under, by, or points at it." },
                    "box": { "type": "array", "items": { "type": "number" }, "description": "[x, y, width, height] for circle, box, highlight, underline." },
                    "from": xy, "to": xy,
                    "at": { "type": "array", "items": { "type": "number" }, "description": "[x, y]: a note's top-left, or a number marker's centre." },
                    "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "A freehand path: [[x, y], ...], 2 to 64 points." },
                    "text": { "type": "string", "description": "A note's words." },
                    "n": { "type": "integer", "minimum": 1, "maximum": 99, "description": "A number marker's number." }
                }, "required": ["kind"] } },
                "space": { "type": "string", "enum": ["screen", "picture"], "description": "What the numbers are: screen points (the default) or pixels of your last look." },
                "replace": { "type": "boolean", "description": "Clear what is drawn first." }
            }, "required": ["shapes"] }),
        ),
        spec(
            "clear_drawings",
            "Take drawings off the screen: the ones with these ids, or all of them when ids is left out.",
            json!({ "type": "object", "properties": { "ids": { "type": "array", "items": { "type": "string" } } } }),
        ),
    ]
}

/// The step line for the Agent screen and the notch.
pub fn step_title(name: &str) -> &'static str {
    if name == "clear_drawings" { "Clearing the drawings" } else { "Pointing it out on the screen" }
}

/// An element's frame, in screen points.
async fn element_frame(app: &AppHandle, id: &str) -> Result<Rect, String> {
    let uia = app.state::<crate::uia::UiaState>().uia();
    let id = id.to_string();
    let found = tauri::async_runtime::spawn_blocking(move || uia.capture_target(None, Some(&id))).await;
    match found {
        Ok(Ok((_, _, Some(f)))) => Ok(Rect { x: f[0], y: f[1], width: f[2], height: f[3] }),
        Ok(Ok((_, _, None))) => Err("That element has no place on screen; read the screen again or give a box.".into()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("Finding that element failed.".into()),
    }
}

/// Runs `draw` or `clear_drawings` for the task `plan_id`; returns what the model hears and whether it failed.
pub async fn call(app: &AppHandle, plan_id: &str, name: &str, input: &Value) -> (String, bool) {
    if name == "clear_drawings" {
        let ids: Vec<String> = input.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
        let (gone, unknown) = board().remove(&ids);
        publish(app, false);
        let left = board().len();
        let mut said = format!("Cleared {gone} drawing(s); {left} left on screen.");
        if !unknown.is_empty() {
            said.push_str(&format!(" Not on screen: {}.", unknown.join(", ")));
        }
        return (said, false);
    }
    let allowed = app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().abilities.draw);
    if !allowed {
        return ("The user turned drawing on the screen off in Settings. Answer in words instead.".into(), true);
    }
    let (task, picture) = {
        let b = board();
        (b.tasks.get(plan_id).cloned(), b.pictures.get(plan_id).copied())
    };
    let mode = task.as_ref().map(|t| t.mode).unwrap_or(Mode::Watch);
    if let Err(why) = may_draw(mode, task.as_ref().map(|t| t.goal.as_str()).unwrap_or("")) {
        return (why, true);
    }
    let request = match parse(input) {
        Ok(r) => r,
        Err(e) => return (e, true),
    };
    let space = if request.picture {
        match picture {
            Some(p) => Space::Picture(p),
            None => return ("There is no picture to draw on: call look first, or give screen points.".into(), true),
        }
    } else {
        Space::Screen
    };
    let screen = super::overlay::main_screen(app);
    // Screen points to overlay points: the overlay covers the main display.
    let origin = to_overlay(Pt { x: 0.0, y: 0.0 }, screen);
    let mut shapes = Vec::with_capacity(request.shapes.len());
    for (i, raw) in request.shapes.iter().enumerate() {
        let frame = match &raw.element {
            Some(id) => match element_frame(app, id).await {
                Ok(f) => Some(f),
                Err(e) => return (format!("Shape {}: {e} Nothing was drawn.", i + 1), true),
            },
            None => None,
        };
        match build(raw, frame, space, screen) {
            Ok(shape) => shapes.push(shape.moved(origin.x, origin.y)),
            Err(e) => return (format!("Shape {}: {e} Nothing was drawn.", i + 1), true),
        }
    }
    let words: Vec<&'static str> = shapes.iter().map(Shape::word).collect();
    let added = {
        let mut b = board();
        if request.replace {
            b.remove(&[]);
        }
        b.add(shapes, Some(plan_id))
    };
    match added {
        Ok(ids) => {
            publish(app, false);
            let list: Vec<String> = ids.iter().zip(&words).map(|(id, w)| format!("{id} ({w})")).collect();
            (format!("Drew {}. {} on screen now; they stay until clear_drawings, Esc, or a few seconds after your answer.", list.join(", "), board().len()), false)
        }
        Err(e) => (e, true),
    }
}

/* ------------------------------------------------------------- the demo */

/// Whether a command line asks for the drawing demo (`--draw-demo`).
pub fn wants_demo(args: &[String]) -> bool {
    args.iter().any(|a| a == "--draw-demo")
}

/// The demo's shapes around the middle of a screen of this size (overlay points).
pub fn demo_shapes(w: f64, h: f64) -> Vec<Shape> {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let p = |x: f64, y: f64| Pt { x, y };
    vec![
        Shape::Circle { rect: Rect { x: cx - 130.0, y: cy - 50.0, width: 260.0, height: 100.0 } },
        Shape::Arrow { from: p(cx - 340.0, cy + 150.0), to: p(cx - 140.0, cy + 20.0) },
        Shape::Note { at: p(cx - 420.0, cy + 160.0), text: "Export is in this menu".into() },
        Shape::Number { at: p(cx + 200.0, cy - 90.0), n: 1 },
        Shape::Number { at: p(cx + 200.0, cy - 30.0), n: 2 },
        Shape::Number { at: p(cx + 200.0, cy + 30.0), n: 3 },
        Shape::Highlight { rect: Rect { x: cx + 230.0, y: cy - 106.0, width: 180.0, height: 32.0 } },
        Shape::Box { rect: Rect { x: cx + 230.0, y: cy - 46.0, width: 180.0, height: 32.0 } },
        Shape::Underline { from: p(cx + 230.0, cy + 46.0), to: p(cx + 410.0, cy + 46.0) },
        Shape::Path { points: vec![p(cx - 100.0, cy + 90.0), p(cx - 60.0, cy + 120.0), p(cx - 20.0, cy + 92.0), p(cx + 20.0, cy + 124.0), p(cx + 60.0, cy + 94.0)] },
    ]
}

/// Draws the demo set if the command line asks for it, and clears it after a few seconds.
/// True when it did, so the caller does nothing else with the line.
pub fn demo_from_args(app: &AppHandle, args: &[String]) -> bool {
    if !wants_demo(args) {
        return false;
    }
    let screen = super::overlay::main_screen(app);
    let generation = {
        let mut b = board();
        b.remove(&[]);
        if b.add(demo_shapes(screen.width, screen.height), None).is_err() {
            return true;
        }
        b.generation
    };
    log::info!("agent: drawing demo on screen for {DEMO_SECONDS} s");
    publish(app, false);
    fade_after(app, Duration::from_secs(DEMO_SECONDS), generation);
    true
}

/* ------------------------------------------------------------- commands */

/// The notch's Clear: every drawing goes now.
#[tauri::command]
pub fn agent_drawings_clear(app: AppHandle) {
    clear(&app, "the notch's Clear");
}

/// What is drawn now, for a page that just loaded.
#[tauri::command]
pub fn agent_drawings_now() -> Snapshot {
    board().snapshot(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's 14-inch MacBook Pro, and a main display that does not start at 0, 0.
    const MBP: Rect = Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 };
    const SHIFTED: Rect = Rect { x: -200.0, y: 100.0, width: 1000.0, height: 800.0 };

    fn raw(kind: Kind) -> Raw {
        Raw { kind: Some(kind), ..Raw::default() }
    }

    #[test]
    fn screen_points_become_overlay_points_and_picture_pixels_become_screen_points() {
        // Screen points are the overlay's own on a display at 0, 0, and move with the display otherwise.
        assert_eq!(to_overlay(Pt { x: 300.0, y: 40.0 }, MBP), Pt { x: 300.0, y: 40.0 });
        assert_eq!(to_overlay(Pt { x: 0.0, y: 150.0 }, SHIFTED), Pt { x: 200.0, y: 50.0 });
        // A picture of the area at 100, 200 (800 x 600 points), 1568 x 1176 pixels: pixels scale back to points.
        let pic = Space::Picture(Picture { frame: [100.0, 200.0, 800.0, 600.0], width: 1568.0, height: 1176.0 });
        assert_eq!(pic.to_screen(Pt { x: 0.0, y: 0.0 }), Pt { x: 100.0, y: 200.0 });
        assert_eq!(pic.to_screen(Pt { x: 784.0, y: 588.0 }), Pt { x: 500.0, y: 500.0 });
        assert_eq!(pic.rect_to_screen(Rect { x: 1568.0, y: 1176.0, width: -196.0, height: -147.0 }), Rect { x: 800.0, y: 725.0, width: 100.0, height: 75.0 });
        // Built shapes come out in overlay points: a box at screen 0, 150 on the shifted display.
        let mut b = raw(Kind::Box);
        b.rect = Some(Rect { x: 0.0, y: 150.0, width: 50.0, height: 20.0 });
        let shape = build(&b, None, Space::Screen, SHIFTED).unwrap().moved(-SHIFTED.x, -SHIFTED.y);
        assert_eq!(shape, Shape::Box { rect: Rect { x: 200.0, y: 50.0, width: 50.0, height: 20.0 } });
        // The same box in picture pixels.
        let mut p = raw(Kind::Box);
        p.rect = Some(Rect { x: 784.0, y: 588.0, width: 196.0, height: 147.0 });
        assert_eq!(build(&p, None, pic, MBP).unwrap(), Shape::Box { rect: Rect { x: 500.0, y: 500.0, width: 100.0, height: 75.0 } });
    }

    #[test]
    fn an_element_frame_places_every_kind() {
        let export = Rect { x: 600.0, y: 300.0, width: 80.0, height: 24.0 };
        let with = |kind| build(&raw(kind), Some(export), Space::Screen, MBP).unwrap();
        assert_eq!(with(Kind::Circle), Shape::Circle { rect: Rect { x: 594.0, y: 294.0, width: 92.0, height: 36.0 } });
        match with(Kind::Arrow) {
            Shape::Arrow { from, to } => {
                assert_eq!(to, Pt { x: 596.0, y: 312.0 }, "it ends just short of the element");
                assert!(from.x < to.x && from.y > to.y, "it comes from below left");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(with(Kind::Underline), Shape::Underline { from: Pt { x: 600.0, y: 327.0 }, to: Pt { x: 680.0, y: 327.0 } });
        let mut note = raw(Kind::Note);
        note.text = Some("Export is here".into());
        assert_eq!(build(&note, Some(export), Space::Screen, MBP).unwrap(), Shape::Note { at: Pt { x: 600.0, y: 334.0 }, text: "Export is here".into() });
        let mut one = raw(Kind::Number);
        one.n = Some(1);
        assert_eq!(build(&one, Some(export), Space::Screen, MBP).unwrap(), Shape::Number { at: Pt { x: 588.0, y: 288.0 }, n: 1 });
        // A number beside an element at the very edge moves onto the screen instead of being refused.
        assert_eq!(build(&one, Some(Rect { x: 2.0, y: 4.0, width: 40.0, height: 20.0 }), Space::Screen, MBP).unwrap(), Shape::Number { at: Pt { x: 12.0, y: 12.0 }, n: 1 });
        let mut far = raw(Kind::Number);
        far.at = Some(Pt { x: -100.0, y: 50.0 });
        far.n = Some(2);
        assert!(build(&far, None, Space::Screen, MBP).is_err());
        // An element at the left edge gets its arrow from the right.
        match build(&raw(Kind::Arrow), Some(Rect { x: 8.0, y: 300.0, width: 40.0, height: 20.0 }), Space::Screen, MBP).unwrap() {
            Shape::Arrow { from, to } => assert!(from.x > to.x && to.x == 52.0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn limits_keep_the_screen_readable() {
        // Nothing may frame most of the screen.
        let mut big = raw(Kind::Highlight);
        big.rect = Some(Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 });
        assert!(build(&big, None, Space::Screen, MBP).unwrap_err().contains("too large"));
        let mut ok = raw(Kind::Highlight);
        ok.rect = Some(Rect { x: 10.0, y: 10.0, width: 600.0, height: 300.0 });
        assert!(build(&ok, None, Space::Screen, MBP).is_ok());
        const { assert!(FILL_ALPHA <= 0.25, "a highlight's fill leaves what is under it readable") };
        // Off the main display: refused; partly off: clipped to it.
        let mut off = raw(Kind::Box);
        off.rect = Some(Rect { x: 2000.0, y: 10.0, width: 50.0, height: 50.0 });
        assert!(build(&off, None, Space::Screen, MBP).unwrap_err().contains("not on the main display"));
        let mut edge = raw(Kind::Box);
        edge.rect = Some(Rect { x: 1490.0, y: 10.0, width: 50.0, height: 50.0 });
        assert_eq!(build(&edge, None, Space::Screen, MBP).unwrap(), Shape::Box { rect: Rect { x: 1490.0, y: 10.0, width: 22.0, height: 50.0 } });
        // Notes are short.
        let mut long = raw(Kind::Note);
        long.at = Some(Pt { x: 100.0, y: 100.0 });
        long.text = Some("x".repeat(NOTE_CHARS + 1));
        assert!(build(&long, None, Space::Screen, MBP).unwrap_err().contains("80 characters"));
        long.text = Some("x".repeat(NOTE_CHARS));
        assert!(build(&long, None, Space::Screen, MBP).is_ok());
        // A note near the corner stays on the display.
        let mut corner = raw(Kind::Note);
        corner.at = Some(Pt { x: 1510.0, y: 980.0 });
        corner.text = Some("here".into());
        assert_eq!(build(&corner, None, Space::Screen, MBP).unwrap(), Shape::Note { at: Pt { x: 1392.0, y: 950.0 }, text: "here".into() });
        // Paths: 2 to 64 points, not scribbled over the screen.
        let mut path = raw(Kind::Path);
        path.points = vec![Pt { x: 10.0, y: 10.0 }];
        assert!(build(&path, None, Space::Screen, MBP).is_err());
        path.points = (0..=MAX_PATH_POINTS).map(|i| Pt { x: i as f64, y: 5.0 }).collect();
        assert!(build(&path, None, Space::Screen, MBP).is_err());
        path.points = vec![Pt { x: 0.0, y: 0.0 }, Pt { x: 1512.0, y: 982.0 }];
        assert!(build(&path, None, Space::Screen, MBP).unwrap_err().contains("too much"));
        // Numbers 1 to 99; arrows long enough to see; non-finite numbers refused.
        let mut zero = raw(Kind::Number);
        zero.at = Some(Pt { x: 50.0, y: 50.0 });
        zero.n = Some(0);
        assert!(build(&zero, None, Space::Screen, MBP).is_err());
        let mut short = raw(Kind::Arrow);
        short.from = Some(Pt { x: 100.0, y: 100.0 });
        short.to = Some(Pt { x: 104.0, y: 103.0 });
        assert!(build(&short, None, Space::Screen, MBP).unwrap_err().contains("too short"));
        short.to = Some(Pt { x: f64::NAN, y: 3.0 });
        assert!(build(&short, None, Space::Screen, MBP).is_err());
        assert!(build(&raw(Kind::Circle), None, Space::Screen, MBP).unwrap_err().contains("element id or a box"));
    }

    #[test]
    fn a_call_is_read_with_its_limits() {
        let ok = parse(&json!({ "shapes": [
            { "kind": "circle", "id": "e3-12" },
            { "kind": "arrow", "from": [10, 20], "to": { "x": 300, "y": 200 } },
            { "kind": "note", "at": [5, 6], "text": "  Export\n is   here " },
            { "kind": "number", "at": [1, 2], "n": 2 },
            { "kind": "path", "points": [[1, 2], [3, 4], "bad"] }
        ], "space": "picture", "replace": true }))
        .unwrap();
        assert!(ok.picture && ok.replace);
        assert_eq!(ok.shapes[0].element.as_deref(), Some("e3-12"));
        assert_eq!(ok.shapes[1].to, Some(Pt { x: 300.0, y: 200.0 }));
        assert_eq!(ok.shapes[2].text.as_deref(), Some("Export is here"));
        assert_eq!(ok.shapes[3].n, Some(2));
        assert_eq!(ok.shapes[4].points.len(), 2);
        assert!(parse(&json!({ "shapes": [] })).is_err());
        assert!(parse(&json!({})).is_err());
        assert!(parse(&json!({ "shapes": [{ "kind": "box" }], "space": "pixels" })).is_err());
        let many: Vec<Value> = (0..=MAX_PER_CALL).map(|_| json!({ "kind": "box", "box": [1, 1, 10, 10] })).collect();
        assert!(parse(&json!({ "shapes": many })).unwrap_err().contains("at most 12"));
        let unknown = parse(&json!({ "shapes": [{ "kind": "sparkles", "box": [1, 1, 10, 10] }] })).unwrap();
        assert!(build(&unknown.shapes[0], None, Space::Screen, MBP).unwrap_err().contains("needs a kind"));
    }

    #[test]
    fn the_board_holds_at_most_24_and_clears_by_id_or_all() {
        let mut b = Board::default();
        let dot = || Shape::Number { at: Pt { x: 50.0, y: 50.0 }, n: 1 };
        let ids = b.add((0..20).map(|_| dot()).collect(), Some("plan-a")).unwrap();
        assert_eq!(ids.first().map(String::as_str), Some("d1"));
        assert_eq!(ids.last().map(String::as_str), Some("d20"));
        assert!(b.add((0..5).map(|_| dot()).collect(), Some("plan-a")).unwrap_err().contains("at most 24"));
        assert_eq!(b.len(), 20, "a refused call adds nothing");
        assert_eq!(b.add((0..4).map(|_| dot()).collect(), Some("plan-a")).unwrap().len(), 4);
        assert_eq!(b.len(), MAX_SHAPES);
        let generation = b.generation;
        let (gone, unknown) = b.remove(&["d3".into(), "d99".into()]);
        assert_eq!((gone, unknown), (1, vec!["d99".to_string()]));
        assert!(b.generation > generation, "a change makes a pending fade stale");
        assert_eq!(b.add(vec![dot()], None).unwrap(), vec!["d25".to_string()], "ids are never reused");
        assert_eq!(b.remove(&[]).0, MAX_SHAPES);
        assert_eq!(b.len(), 0);
        assert_eq!(b.owner, None);
        let snap = b.snapshot(true);
        assert!(snap.fading && snap.drawings.is_empty());
    }

    #[test]
    fn ghost_mode_draws_only_for_a_question_that_needs_pointing() {
        assert!(may_draw(Mode::Watch, "do my homework").is_ok());
        assert!(may_draw(Mode::Ghost, "Where is the export button?").is_ok());
        assert!(may_draw(Mode::Ghost, "show me how to add a column").is_ok());
        assert!(may_draw(Mode::Ghost, "fill in the form for me").is_err());
    }

    #[test]
    fn the_fade_waits_for_the_answer_card_then_lingers() {
        // The answer card shows for machine.ts RESULT_MS after a task ends.
        let machine = include_str!("../../../src/components/notch/machine.ts");
        assert!(machine.contains(&format!("export const RESULT_MS = {};", ANSWER_SHOWN.as_millis())), "ANSWER_SHOWN matches the notch's RESULT_MS");
        assert_eq!(LINGER, Duration::from_secs(8));
    }

    #[test]
    fn shapes_reach_the_page_in_camel_case() {
        let d = Drawing { id: "d1".into(), shape: Shape::Arrow { from: Pt { x: 1.0, y: 2.0 }, to: Pt { x: 3.0, y: 4.0 } } };
        assert_eq!(serde_json::to_value(&d).unwrap(), json!({ "id": "d1", "kind": "arrow", "from": { "x": 1.0, "y": 2.0 }, "to": { "x": 3.0, "y": 4.0 } }));
        let n = Drawing { id: "d2".into(), shape: Shape::Highlight { rect: Rect { x: 1.0, y: 2.0, width: 3.0, height: 4.0 } } };
        assert_eq!(serde_json::to_value(&n).unwrap(), json!({ "id": "d2", "kind": "highlight", "rect": { "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0 } }));
        let snap = Snapshot { drawings: vec![], fading: false, seq: 3, fill_alpha: FILL_ALPHA };
        assert_eq!(serde_json::to_value(&snap).unwrap(), json!({ "drawings": [], "fading": false, "seq": 3, "fillAlpha": 0.18 }));
    }

    #[test]
    fn the_demo_fits_the_owners_screen_and_the_limits() {
        assert!(wants_demo(&["flowship".into(), "--draw-demo".into()]));
        assert!(!wants_demo(&["flowship".into(), "--notch".into(), "open".into()]));
        let shapes = demo_shapes(MBP.width, MBP.height);
        assert!(shapes.len() <= MAX_PER_CALL);
        for shape in &shapes {
            let inside = |p: &Pt| p.x >= 0.0 && p.y >= 0.0 && p.x <= MBP.width && p.y <= MBP.height;
            match shape {
                Shape::Arrow { from, to } | Shape::Underline { from, to } => assert!(inside(from) && inside(to)),
                Shape::Circle { rect } | Shape::Box { rect } | Shape::Highlight { rect } => {
                    assert!(inside(&Pt { x: rect.x, y: rect.y }) && inside(&Pt { x: rect.x + rect.width, y: rect.y + rect.height }))
                }
                Shape::Path { points } => assert!(points.iter().all(inside)),
                Shape::Note { at, text } => assert!(inside(at) && text.chars().count() <= NOTE_CHARS),
                Shape::Number { at, .. } => assert!(inside(at)),
            }
        }
    }

    #[test]
    fn tools_have_object_schemas_and_the_prompt_says_show_not_decorate() {
        let specs = tool_specs();
        assert_eq!(specs.iter().map(|s| s.name).collect::<Vec<_>>(), vec!["draw", "clear_drawings"]);
        assert!(specs.iter().all(|s| s.schema["type"] == "object"));
        assert!(PROMPT.contains("show, not to decorate"));
        assert!(!PROMPT.contains('\u{2014}') && !PROMPT.contains("Mac"));
    }
}
