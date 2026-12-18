//! Flow draws on the screen (owner: "Let Flow draw on the screen"): arrows,
//! circles and boxes around things, highlights, a spotlight, underlines,
//! freehand lines, short notes and numbered step markers, on the overlay
//! (overlay.rs, components/agent-drawings.tsx). It points at things; it never
//! acts. Only its close buttons and Clear all take a click.
//!
//! Never sticky (owner: "Flow's drawings stick on screen and it pissed me
//! off"). Every drawing has its own short life: `LIFE` (notes `NOTE_LIFE`),
//! at most `MAX_LIFE` whatever the model asks, fade included. Any end of a
//! task (finish, failure, error, Stop, Esc, Kill, a panic) takes every drawing
//! off at once: the task holds a `Scope`, whose drop runs `ended`, so no exit
//! path can skip it. A new task starting, the overlay page loading again, a
//! key or a click by the person anywhere, a drawing's close button, Clear
//! all, the notch's Clear and the model's `clear_drawings` take them away too.
//! Once none are left the overlay leaves the screen (overlay.rs).
//!
//! Accurate. Coordinates come from real geometry, best first: an element id
//! (its accessibility frame, in screen points, origin at the main display's
//! top-left, the overlay's own space there), pixels of the window picture
//! (`space: "window"`, what `zoom` and `locate` answer in: the window's
//! origin plus pixels over the picture's scale), pixels of the last `look`
//! picture (`space: "picture"`: its crop origin plus pixels times its scale),
//! or screen points. A picture is refused when it is stale (Flow acted since,
//! the window moved or changed size, or it is older than `PICTURE_FRESH`),
//! with a message telling the model to read again. Arrows stop `TIP_GAP`
//! short of the target's edge and never cross it; boxes, highlights and
//! spotlights wrap its frame with `PAD`; circles go around its corners.
//! While a drawing on an element is up it follows the element's frame, and
//! goes when the element does.
//!
//! Limits, so Flow can show but never cover the screen: at most `MAX_SHAPES`
//! drawings at once and `MAX_PER_CALL` per call, notes of at most
//! `NOTE_CHARS` characters, no shape that frames more than `MAX_AREA_SHARE`
//! of the screen, nothing off the main display, one spotlight at a time
//! dimming the rest at `SPOT_DIM`, and no filled shape but a highlight at
//! `FILL_ALPHA`. The page chooses colors and opacity; the model cannot.
//!
//! `flowship --draw-demo` draws a sample set that goes by itself after
//! `MAX_LIFE`, so it can be checked on screen.

use super::types::{Mode, Rect};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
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
/// How much a spotlight dims the rest of the screen, on the page: slightly, so it stays readable.
pub const SPOT_DIM: f64 = 0.28;
/// The shortest arrow or underline, in points.
const MIN_ARROW: f64 = 12.0;
/// Space between a box, a circle or a spotlight and the frame it goes around.
pub const PAD: f64 = 6.0;
/// A highlight sits just outside the text it marks.
pub const HIGHLIGHT_PAD: f64 = 2.0;
/// Space between an arrow's tip (or a number marker) and the edge of its target.
pub const TIP_GAP: f64 = 6.0;
/// An arrow's length when Flow places its tail.
const ARROW_LEN: f64 = 84.0;
/// A number marker's radius (the page draws the same circle).
pub const MARKER_R: f64 = 13.0;

/// How long a drawing stays, its fade included, unless the model asks otherwise.
pub const LIFE: Duration = Duration::from_secs(5);
/// A note stays a little longer, to be read.
pub const NOTE_LIFE: Duration = Duration::from_secs(7);
/// The longest any drawing stays, whatever the model asks.
pub const MAX_LIFE: Duration = Duration::from_secs(10);
/// The page's fade-out (agent-drawings.tsx `FADE_MS`): it starts this long before a drawing's life ends.
pub const FADE_OUT: Duration = Duration::from_millis(200);
/// Every drawing is gone this soon after a task ends: taken off at once, then faded by the page.
#[cfg(test)]
pub const GONE_WITHIN: Duration = Duration::from_millis(300);
/// A picture older than this is too old to draw on.
pub const PICTURE_FRESH: Duration = Duration::from_secs(30);
/// How often drawings on an element follow its frame.
const FOLLOW_EVERY: Duration = Duration::from_millis(250);
/// A frame that moved less than this (points) has not moved.
const MOVED: f64 = 1.0;

/// A close button's side, in points.
pub const CLOSE_SIZE: f64 = 22.0;
/// How near the pointer comes to a drawing before its close button shows.
pub const NEAR: f64 = 28.0;
/// Clear all shows while at least this many drawings are up.
pub const CLEAR_ALL_FROM: usize = 2;
const CLEAR_ALL_W: f64 = 96.0;
const CLEAR_ALL_H: f64 = 28.0;
/// Clear all sits this far above the bottom of the main display (clear of the Dock).
const CLEAR_ALL_BOTTOM: f64 = 96.0;

/// A note card: the page sets the same width, font and padding.
pub const NOTE_MAX_W: f64 = 240.0;
const NOTE_CHAR_W: f64 = 6.8;
const NOTE_PAD_X: f64 = 10.0;
const NOTE_PAD_Y: f64 = 6.0;
const NOTE_LINE: f64 = 18.0;

/// The event the overlay page draws from.
pub const EVENT: &str = "agent-drawings";
/// The drawing the pointer is near (its close button shows), or none.
pub const HOVER_EVENT: &str = "agent-drawings-hover";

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
    /// From the tail to the tip; the tip stops short of the target.
    Arrow {
        from: Pt,
        to: Pt,
    },
    /// An ellipse inside `rect`, which goes around the target's corners.
    Circle {
        rect: Rect,
    },
    /// A rounded box around the target.
    Box {
        rect: Rect,
    },
    /// A rounded box filled with `mark` at `FILL_ALPHA`.
    Highlight {
        rect: Rect,
    },
    /// The rest of the screen dims at `SPOT_DIM`; `rect` stays clear.
    Spotlight {
        rect: Rect,
    },
    Underline {
        from: Pt,
        to: Pt,
    },
    Path {
        points: Vec<Pt>,
    },
    /// A small card: `rect` gives its top-left and width (the page wraps the text in it).
    Note {
        rect: Rect,
        text: String,
    },
    /// A numbered step marker centred at `at`.
    Number {
        at: Pt,
        n: u32,
    },
}

fn bbox(points: impl IntoIterator<Item = Pt>) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in points {
        (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
    }
    if x0 > x1 { Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 } } else { Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } }
}

fn inflate(r: Rect, by: f64) -> Rect {
    Rect { x: r.x - by, y: r.y - by, width: r.width + 2.0 * by, height: r.height + 2.0 * by }
}

fn contains(r: Rect, p: Pt) -> bool {
    p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height
}

/// How far `p` is from `r` (0 inside).
fn distance(r: Rect, p: Pt) -> f64 {
    let dx = (r.x - p.x).max(p.x - (r.x + r.width)).max(0.0);
    let dy = (r.y - p.y).max(p.y - (r.y + r.height)).max(0.0);
    dx.hypot(dy)
}

impl Shape {
    fn word(&self) -> &'static str {
        match self {
            Shape::Arrow { .. } => "arrow",
            Shape::Circle { .. } => "circle",
            Shape::Box { .. } => "box",
            Shape::Highlight { .. } => "highlight",
            Shape::Spotlight { .. } => "spotlight",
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
            Shape::Spotlight { rect } => Shape::Spotlight { rect: r(rect) },
            Shape::Underline { from, to } => Shape::Underline { from: p(from), to: p(to) },
            Shape::Path { points } => Shape::Path { points: points.into_iter().map(p).collect() },
            Shape::Note { rect, text } => Shape::Note { rect: r(rect), text },
            Shape::Number { at, n } => Shape::Number { at: p(at), n },
        }
    }

    /// Where the drawing is: the box its lines, card or marker take up.
    pub fn bounds(&self) -> Rect {
        match self {
            Shape::Arrow { from, to } | Shape::Underline { from, to } => bbox([*from, *to]),
            Shape::Circle { rect } | Shape::Box { rect } | Shape::Highlight { rect } | Shape::Spotlight { rect } | Shape::Note { rect, .. } => *rect,
            Shape::Path { points } => bbox(points.iter().copied()),
            Shape::Number { at, .. } => Rect { x: at.x - MARKER_R, y: at.y - MARKER_R, width: 2.0 * MARKER_R, height: 2.0 * MARKER_R },
        }
    }

    /// The centre of the drawing's close button: by its tail for an arrow (never over what it points at), past
    /// the end of an underline, at the top-right of everything else.
    fn close_centre(&self) -> Pt {
        let b = self.bounds();
        match self {
            Shape::Arrow { from, to } => {
                let len = (to.x - from.x).hypot(to.y - from.y).max(1.0);
                let back = 16.0 / len;
                Pt { x: from.x - (to.x - from.x) * back, y: from.y - (to.y - from.y) * back }
            }
            Shape::Underline { from, to } => {
                let end = if to.x >= from.x { *to } else { *from };
                Pt { x: end.x + 14.0, y: end.y }
            }
            Shape::Number { at, .. } => Pt { x: at.x + MARKER_R, y: at.y - MARKER_R },
            _ => Pt { x: b.x + b.width, y: b.y },
        }
    }
}

/// The close button of a drawing shaped `shape` on an overlay of `w` by `h` points, kept on it.
pub fn close_button(shape: &Shape, w: f64, h: f64) -> Rect {
    let c = shape.close_centre();
    let half = CLOSE_SIZE / 2.0;
    Rect { x: (c.x - half).clamp(2.0, (w - CLOSE_SIZE - 2.0).max(2.0)), y: (c.y - half).clamp(2.0, (h - CLOSE_SIZE - 2.0).max(2.0)), width: CLOSE_SIZE, height: CLOSE_SIZE }
}

/// Clear all, centred near the bottom of an overlay of `w` by `h` points.
pub fn clear_all_button(w: f64, h: f64) -> Rect {
    Rect { x: (w - CLEAR_ALL_W) / 2.0, y: (h - CLEAR_ALL_BOTTOM - CLEAR_ALL_H).max(0.0), width: CLEAR_ALL_W, height: CLEAR_ALL_H }
}

/// A note card's width and height for `text` (the page sets the same width; the height is a guess for hovering).
pub fn note_size(text: &str) -> (f64, f64) {
    let inner = NOTE_MAX_W - 2.0 * NOTE_PAD_X;
    let run = text.chars().count() as f64 * NOTE_CHAR_W;
    let lines = (run / inner).ceil().max(1.0);
    ((run.min(inner) + 2.0 * NOTE_PAD_X).ceil(), lines * NOTE_LINE + 2.0 * NOTE_PAD_Y)
}

/// What a drawing on an element needs to follow it.
#[derive(Clone, Debug, PartialEq)]
struct Anchor {
    element: String,
    /// The element's frame (screen points) the drawing was built on.
    frame: Rect,
    /// The model's request, its own points already in screen points.
    raw: Raw,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drawing {
    pub id: String,
    #[serde(flatten)]
    pub shape: Shape,
    /// Where it is, for the close button showing when the pointer comes near.
    pub bounds: Rect,
    /// Its close button (overlay points).
    pub close: Rect,
    /// How long it stays, its fade included; the page fades it in its last `FADE_OUT`.
    pub life_ms: u64,
    #[serde(skip)]
    born: Instant,
    #[serde(skip)]
    life: Duration,
    #[serde(skip)]
    anchor: Option<Anchor>,
}

impl Drawing {
    fn new(id: String, shape: Shape, life: Duration, born: Instant, anchor: Option<Anchor>, w: f64, h: f64) -> Drawing {
        // Long enough to fade, never longer than MAX_LIFE.
        let life = life.clamp(FADE_OUT, MAX_LIFE);
        Drawing { id, bounds: shape.bounds(), close: close_button(&shape, w, h), shape, life_ms: life.as_millis() as u64, born, life, anchor }
    }

    /// When it leaves the board: the page has faded it by then.
    pub fn due(&self) -> Instant {
        self.born + self.life
    }
}

/// What the overlay page gets (`DrawingsSnapshot` in bridge/areas/abilities.ts).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub drawings: Vec<Drawing>,
    pub seq: u64,
    /// The highlight's fill opacity (`FILL_ALPHA`), so the page never fills more than that.
    pub fill_alpha: f64,
    /// How much a spotlight dims the rest (`SPOT_DIM`).
    pub spot_dim: f64,
    /// Clear all, while several drawings are up.
    pub clear_all: Option<Rect>,
}

/* ----------------------------------------------------------- coordinates */

/// A picture the model drew from: the area it shows (screen points) and its size in pixels, and how to tell
/// whether it is still what is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub frame: [f64; 4],
    pub width: f64,
    pub height: f64,
    /// The window it shows, as it was then (screen points).
    pub window: Option<Rect>,
    /// The task's count of actions then (`TaskInfo::acted`).
    pub acted: u64,
    pub at: Instant,
}

impl Picture {
    /// The window picture of the pointer tools, `zoom` and `locate`: `origin` the window's top-left (screen
    /// points), `scale` picture pixels per point, `size` in pixels (uia::perceive::View).
    pub fn of_window(origin: (f64, f64), scale: f64, size: (u32, u32), window: Rect, acted: u64, at: Instant) -> Picture {
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let scale = if scale > 0.0 { scale } else { 1.0 };
        Picture { frame: [origin.0, origin.1, w / scale, h / scale], width: w, height: h, window: Some(window), acted, at }
    }
}

/// Why a picture can no longer be drawn on, if it cannot: Flow acted since, its window moved or changed size,
/// or it is old.
pub fn stale(p: &Picture, acted_now: u64, window_now: Option<Rect>, now: Instant) -> Option<String> {
    const READ_AGAIN: &str = "Read the screen (or look) again, then draw with the new numbers, or draw on an element id.";
    if p.acted != acted_now {
        return Some(format!("That picture is out of date: Flow acted since it was taken, so things may have moved. {READ_AGAIN}"));
    }
    if let (Some(then), Some(now)) = (p.window, window_now)
        && [then.x - now.x, then.y - now.y, then.width - now.width, then.height - now.height].iter().any(|d| d.abs() > MOVED)
    {
        return Some(format!("That picture is out of date: the window moved or changed size since. {READ_AGAIN}"));
    }
    if now.saturating_duration_since(p.at) > PICTURE_FRESH {
        return Some(format!("That picture is too old to draw on. {READ_AGAIN}"));
    }
    None
}

/// The space the model's coordinates are in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Space {
    /// Screen points, origin at the main display's top-left.
    Screen,
    /// Pixels of a picture: its crop origin plus pixels times its scale.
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

/// A screen point as a point on the overlay, which covers the main display (`screen`, in points: an
/// accessibility frame and the overlay are both in points, so a Retina display's scale never enters here).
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
    contains(s, p)
}

const OFF_SCREEN: &str = "That place is not on the main display, where Flow draws (it may be on another display). Say where it is in words.";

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

/// Where a line from `from` towards the centre of `r` first meets `r`'s edge, or None when `from` is inside.
pub fn edge_point(r: Rect, from: Pt) -> Option<Pt> {
    if contains(r, from) {
        return None;
    }
    let c = Pt { x: r.x + r.width / 2.0, y: r.y + r.height / 2.0 };
    let (dx, dy) = (c.x - from.x, c.y - from.y);
    let enter = |p: f64, d: f64, lo: f64, hi: f64| -> f64 {
        if d.abs() < 1e-9 {
            return 0.0;
        }
        let (a, b) = ((lo - p) / d, (hi - p) / d);
        a.min(b)
    };
    let t = enter(from.x, dx, r.x, r.x + r.width).max(enter(from.y, dy, r.y, r.y + r.height)).clamp(0.0, 1.0);
    Some(Pt { x: from.x + dx * t, y: from.y + dy * t })
}

/// An arrow at `target`: its tail from below-left (or the first other corner with room on the screen), its tip
/// `TIP_GAP` short of the target's edge.
pub fn arrow_at(target: Rect, from: Option<Pt>, s: Rect) -> Result<(Pt, Pt), String> {
    let ring = inflate(target, TIP_GAP);
    let tail = match from {
        Some(p) => p,
        None => {
            let d = ARROW_LEN * std::f64::consts::FRAC_1_SQRT_2;
            let cy = target.y + target.height / 2.0;
            let (left, right) = (ring.x - d, ring.x + ring.width + d);
            let (below, above) = (cy + d.max(target.height / 2.0 + TIP_GAP + 8.0), cy - d.max(target.height / 2.0 + TIP_GAP + 8.0));
            let inside = |p: &Pt| on_screen(*p, inflate(s, -8.0));
            [Pt { x: left, y: below }, Pt { x: right, y: below }, Pt { x: left, y: above }, Pt { x: right, y: above }]
                .into_iter()
                .find(inside)
                .unwrap_or(Pt { x: left.max(s.x + 8.0), y: below.min(s.y + s.height - 8.0) })
        }
    };
    let hit = edge_point(target, tail).filter(|_| distance(target, tail) > TIP_GAP).ok_or("Start the arrow outside the thing it points at, so it never covers it.")?;
    // The tip is exactly TIP_GAP from the target, also when it comes in at a corner: the distance falls along the shaft.
    let (mut near, mut far) = (1.0_f64, 0.0_f64);
    let at = |t: f64| Pt { x: tail.x + (hit.x - tail.x) * t, y: tail.y + (hit.y - tail.y) * t };
    for _ in 0..48 {
        let mid = (near + far) / 2.0;
        if distance(target, at(mid)) > TIP_GAP { far = mid } else { near = mid }
    }
    let tip = at(far);
    Ok((tail, Pt { x: (tip.x * 100.0).round() / 100.0, y: (tip.y * 100.0).round() / 100.0 }))
}

/// The box an ellipse needs to go around the corners of `r` padded by `PAD`.
pub fn circle_around(r: Rect) -> Rect {
    let p = inflate(r, PAD);
    let (cx, cy) = (p.x + p.width / 2.0, p.y + p.height / 2.0);
    let (rx, ry) = (p.width / 2.0 * std::f64::consts::SQRT_2, p.height / 2.0 * std::f64::consts::SQRT_2);
    Rect { x: cx - rx, y: cy - ry, width: 2.0 * rx, height: 2.0 * ry }
}

/* ------------------------------------------------------------- the input */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Arrow,
    Circle,
    Box,
    Highlight,
    Spotlight,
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
            "spotlight" | "focus" => Kind::Spotlight,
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
    /// An element id from the latest reading; its frame stands in for `box` (and places arrows, notes and numbers).
    pub element: Option<String>,
    pub rect: Option<Rect>,
    pub from: Option<Pt>,
    pub to: Option<Pt>,
    pub at: Option<Pt>,
    pub points: Vec<Pt>,
    pub text: Option<String>,
    pub n: Option<u32>,
}

impl Raw {
    /// The same request with its own points in screen points.
    fn in_screen(&self, space: Space) -> Raw {
        Raw {
            rect: self.rect.map(|r| space.rect_to_screen(r)),
            from: self.from.map(|p| space.to_screen(p)),
            to: self.to.map(|p| space.to_screen(p)),
            at: self.at.map(|p| space.to_screen(p)),
            points: self.points.iter().map(|p| space.to_screen(*p)).collect(),
            ..self.clone()
        }
    }
}

/// Which space a `draw` call's numbers are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceName {
    Screen,
    /// Pixels of the last `look`.
    Look,
    /// Pixels of the window picture (`zoom`, `locate`, the pointer tools).
    Window,
}

/// A `draw` call: its shapes, the space their numbers are in, how long they stay, and whether they replace what is on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub shapes: Vec<Raw>,
    pub space: SpaceName,
    /// What the model asked for, capped at `MAX_LIFE`; None: `LIFE`, notes `NOTE_LIFE`.
    pub life: Option<Duration>,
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
    let space = match input.get("space").and_then(Value::as_str).map(str::trim) {
        None | Some("") | Some("screen") | Some("points") => SpaceName::Screen,
        Some("picture") | Some("look") => SpaceName::Look,
        Some("window") => SpaceName::Window,
        Some(other) => {
            return Err(format!(
                "There is no space called {other}: use \"screen\" (screen points), \"window\" (window picture pixels, as zoom and locate give) or \"picture\" (pixels of your last look)."
            ));
        }
    };
    let life = input.get("seconds").and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0).map(|s| Duration::from_secs_f64(s.min(MAX_LIFE.as_secs_f64())));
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
    Ok(Request { shapes, space, life, replace: input.get("replace").and_then(Value::as_bool).unwrap_or(false) })
}

/// One shape in screen points, checked against the limits. `frame` is the element's frame (screen points) when
/// the shape names an element; `space` is what the model's own numbers are in; `s` is the main display.
pub fn build(raw: &Raw, frame: Option<Rect>, space: Space, s: Rect) -> Result<Shape, String> {
    let kind = raw.kind.ok_or("Each shape needs a kind: arrow, circle, box, highlight, spotlight, underline, path, note, or number.")?;
    let target = frame.or(raw.rect.map(|r| space.rect_to_screen(r)));
    let area = || -> Result<Rect, String> { target.ok_or(format!("A {} needs an element id or a box [x, y, width, height].", kind_word(kind))) };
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
            fit_rect(inflate(r, PAD), s)?;
            Shape::Circle { rect: circle_around(r) }
        }
        Kind::Box => Shape::Box { rect: fit_rect(inflate(area()?, PAD), s)? },
        Kind::Highlight => Shape::Highlight { rect: fit_rect(inflate(area()?, HIGHLIGHT_PAD), s)? },
        Kind::Spotlight => Shape::Spotlight { rect: fit_rect(inflate(area()?, PAD), s)? },
        Kind::Underline => {
            let (from, to) = match (target, raw.from, raw.to) {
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
            let (from, to) = match (target, raw.from, raw.to) {
                // On a thing: the tip stops at its edge, wherever the model put it.
                (Some(t), from, _) => {
                    let from = match from {
                        Some(_) => Some(pt(raw.from, "from")?),
                        None => None,
                    };
                    if !on_screen(Pt { x: t.x + t.width / 2.0, y: t.y + t.height / 2.0 }, s) {
                        return Err(OFF_SCREEN.into());
                    }
                    arrow_at(t, from, s)?
                }
                (None, Some(_), Some(_)) => (pt(raw.from, "from")?, pt(raw.to, "to")?),
                _ => return Err("An arrow needs an element id (best) or a box to point at, or from and to [x, y].".into()),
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
            let b = bbox(points.iter().copied());
            if b.width * b.height > MAX_AREA_SHARE * s.width * s.height {
                return Err("That line covers too much of the screen: draw it around the one part you mean.".into());
            }
            Shape::Path { points }
        }
        Kind::Note => {
            let text = raw.text.clone().filter(|t| !t.is_empty()).ok_or("A note needs text.")?;
            if text.chars().count() > NOTE_CHARS {
                return Err(format!("Keep a note to {NOTE_CHARS} characters; say the rest in your answer."));
            }
            let (w, h) = note_size(&text);
            let at = match (raw.at, frame) {
                (Some(_), _) => pt(raw.at, "at")?,
                // Under the element, or above it when there is no room below; never over it.
                (None, Some(f)) => {
                    let below = f.y + f.height + 10.0;
                    Pt { x: f.x, y: if below + h > s.y + s.height { f.y - 10.0 - h } else { below } }
                }
                (None, None) => return Err("A note needs at [x, y] or an element id to sit by.".into()),
            };
            if !on_screen(at, s) {
                return Err(OFF_SCREEN.into());
            }
            // The card stays on the display.
            let x = at.x.min(s.x + s.width - w - 4.0).max(s.x + 4.0);
            let y = at.y.min(s.y + s.height - h - 4.0).max(s.y + 4.0);
            Shape::Note { rect: Rect { x, y, width: w, height: h }, text }
        }
        Kind::Number => {
            let n = raw.n.filter(|n| (1..=99).contains(n)).ok_or("A number marker needs n from 1 to 99.")?;
            let at = match (raw.at, frame.or(target)) {
                (Some(_), _) => pt(raw.at, "at")?,
                // Beside the element, left of it (right when there is no room), never over it.
                (None, Some(f)) => {
                    let cy = f.y + f.height / 2.0;
                    let left = f.x - TIP_GAP - MARKER_R;
                    if left - MARKER_R >= s.x { Pt { x: left, y: cy } } else { Pt { x: f.x + f.width + TIP_GAP + MARKER_R, y: cy } }
                }
                (None, None) => return Err("A number marker needs at [x, y] or an element id.".into()),
            };
            // A marker may sit up to its own size off the edge (beside an element at the edge); it is moved on screen.
            if !on_screen(at, inflate(s, 2.0 * MARKER_R)) {
                return Err(OFF_SCREEN.into());
            }
            Shape::Number { at: Pt { x: at.x.clamp(s.x + MARKER_R, s.x + s.width - MARKER_R), y: at.y.clamp(s.y + MARKER_R, s.y + s.height - MARKER_R) }, n }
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
        Kind::Spotlight => "spotlight",
        Kind::Underline => "underline",
        Kind::Path => "path",
        Kind::Note => "note",
        Kind::Number => "number marker",
    }
}

/// What a drawing on an element does when the element's frame is read again.
#[derive(Clone, Debug, PartialEq)]
pub enum Follow {
    /// The element has not moved.
    Stay,
    /// It moved: the drawing, built again on its new frame (screen points).
    Moved(Shape),
    /// It went, or its new place cannot be drawn: the drawing goes.
    Gone,
}

fn same_frame(a: Rect, b: Rect) -> bool {
    [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height].iter().all(|d| d.abs() <= MOVED)
}

/// A drawing built on `then` (an element's frame) when the element is now at `now` (None: gone).
pub fn follow(raw: &Raw, then: Rect, now: Option<Rect>, s: Rect) -> Follow {
    match now {
        None => Follow::Gone,
        Some(now) if same_frame(then, now) => Follow::Stay,
        Some(now) => build(raw, Some(now), Space::Screen, s).map_or(Follow::Gone, Follow::Moved),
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
    /// Tools that may change the screen, run so far: a picture taken before the last one is stale.
    acted: u64,
    /// `acted` when the window was last read (read_screen, find, zoom, locate): the window picture's time.
    window_read: Option<u64>,
}

/// Tools that read the window, so its picture is current.
const READS: &[&str] = &["read_screen", "find", "zoom", "locate", "look"];
/// Tools that change nothing on screen.
const QUIET: &[&str] = &["draw", "clear_drawings", "web_search", "read_page", "think_harder"];

/// What is drawn now, and what each running task needs to draw.
#[derive(Debug, Default)]
pub struct Board {
    drawings: Vec<Drawing>,
    next: u32,
    seq: u64,
    tasks: HashMap<String, TaskInfo>,
    pictures: HashMap<String, Picture>,
    /// The main display (screen points), as of the last publish.
    screen: Option<Rect>,
    /// The person's clicks, keys and pointer are watched (only while something is drawn).
    watching: bool,
    /// A loop follows the drawings on elements.
    following: bool,
    /// The drawing the pointer is near.
    hover: Option<String>,
}

fn size_of(screen: Option<Rect>) -> (f64, f64) {
    screen.map_or((1440.0, 900.0), |s| (s.width, s.height))
}

impl Board {
    /// Adds drawings (overlay points) that stay `life` each (`None`: `LIFE`, notes `NOTE_LIFE`), at most
    /// `MAX_SHAPES` on screen and one spotlight; returns their ids.
    fn add_at(&mut self, shapes: Vec<(Shape, Option<Anchor>)>, life: Option<Duration>, now: Instant) -> Result<Vec<String>, String> {
        let spots = shapes.iter().filter(|(s, _)| matches!(s, Shape::Spotlight { .. })).count();
        if spots > 1 {
            return Err("One spotlight at a time: put it on the one thing that matters.".into());
        }
        if spots == 1 {
            self.drawings.retain(|d| !matches!(d.shape, Shape::Spotlight { .. }));
        }
        if self.drawings.len() + shapes.len() > MAX_SHAPES {
            return Err(format!("There are {} drawings on screen and at most {MAX_SHAPES} fit. Clear the ones you are done with (clear_drawings), or draw with replace true.", self.drawings.len()));
        }
        let (w, h) = size_of(self.screen);
        let ids = shapes
            .into_iter()
            .map(|(shape, anchor)| {
                self.next += 1;
                let id = format!("d{}", self.next);
                let life = life.unwrap_or(if matches!(shape, Shape::Note { .. }) { NOTE_LIFE } else { LIFE });
                self.drawings.push(Drawing::new(id.clone(), shape, life, now, anchor, w, h));
                id
            })
            .collect();
        Ok(ids)
    }

    /// Adds drawings with the default lives, now.
    #[cfg(test)]
    pub fn add(&mut self, shapes: Vec<Shape>) -> Result<Vec<String>, String> {
        self.add_at(shapes.into_iter().map(|s| (s, None)).collect(), None, Instant::now())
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
        (before - self.drawings.len(), unknown)
    }

    /// Takes away every drawing whose life is over at `now`; returns how many went.
    pub fn expire(&mut self, now: Instant) -> usize {
        let before = self.drawings.len();
        self.drawings.retain(|d| d.due() > now);
        before - self.drawings.len()
    }

    /// When the next drawing's life is over.
    pub fn next_due(&self) -> Option<Instant> {
        self.drawings.iter().map(Drawing::due).min()
    }

    pub fn len(&self) -> usize {
        self.drawings.len()
    }

    /// A task starts: what an earlier one drew goes, and what this one may draw depends on its mode and on what the person asked.
    fn begin_task(&mut self, plan_id: &str, mode: Mode, goal: &str) -> usize {
        self.tasks.insert(plan_id.to_string(), TaskInfo { mode, goal: goal.to_string(), acted: 0, window_read: None });
        self.pictures.remove(plan_id);
        self.remove(&[]).0
    }

    /// A task ended, however it ended: every drawing goes now.
    fn end_task(&mut self, plan_id: &str) -> usize {
        self.tasks.remove(plan_id);
        self.pictures.remove(plan_id);
        self.remove(&[]).0
    }

    /// A tool of task `plan_id` runs: a read makes the window picture current, anything that may change the
    /// screen makes every earlier picture stale.
    fn tool_called(&mut self, plan_id: &str, name: &str) {
        if let Some(t) = self.tasks.get_mut(plan_id) {
            if READS.contains(&name) {
                t.window_read = Some(t.acted);
            } else if !QUIET.contains(&name) {
                t.acted += 1;
            }
        }
    }

    /// Clear all, while several drawings are up (overlay points).
    fn clear_all(&self) -> Option<Rect> {
        let (w, h) = size_of(self.screen);
        (self.drawings.len() >= CLEAR_ALL_FROM).then(|| clear_all_button(w, h))
    }

    /// Where the window takes clicks (overlay points): every close button, and Clear all.
    pub fn hits(&self) -> Vec<Rect> {
        self.drawings.iter().map(|d| d.close).chain(self.clear_all()).collect()
    }

    /// The drawing whose close button shows with the pointer at `p` (overlay points): the one whose button it
    /// is on, else the nearest within `NEAR`. Never a spotlight's when another drawing is near.
    pub fn hovered(&self, p: Pt) -> Option<String> {
        if let Some(d) = self.drawings.iter().rev().find(|d| contains(d.close, p)) {
            return Some(d.id.clone());
        }
        let near = |d: &&Drawing| distance(d.bounds, p) <= NEAR;
        let rank = |d: &Drawing| (matches!(d.shape, Shape::Spotlight { .. }), (distance(d.bounds, p) * 100.0) as i64);
        self.drawings.iter().filter(near).min_by_key(|d| rank(d)).map(|d| d.id.clone())
    }

    fn snapshot(&mut self) -> Snapshot {
        self.seq += 1;
        Snapshot { drawings: self.drawings.clone(), seq: self.seq, fill_alpha: FILL_ALPHA, spot_dim: SPOT_DIM, clear_all: self.clear_all() }
    }

    /// The drawings on elements, as (id, element, frame then, request).
    fn anchored(&self) -> Vec<(String, String, Rect, Raw)> {
        self.drawings.iter().filter_map(|d| d.anchor.as_ref().map(|a| (d.id.clone(), a.element.clone(), a.frame, a.raw.clone()))).collect()
    }

    /// Drawing `id` follows its element to `frame` (screen points) as `shape` (overlay points), or goes.
    fn apply_follow(&mut self, id: &str, follow: Follow, frame: Option<Rect>, origin: Pt) -> bool {
        let (w, h) = size_of(self.screen);
        match follow {
            Follow::Stay => false,
            Follow::Gone => self.remove(&[id.to_string()]).0 > 0,
            Follow::Moved(shape) => {
                let Some(d) = self.drawings.iter_mut().find(|d| d.id == id) else { return false };
                let shape = shape.moved(origin.x, origin.y);
                d.bounds = shape.bounds();
                d.close = close_button(&shape, w, h);
                d.shape = shape;
                if let (Some(a), Some(f)) = (d.anchor.as_mut(), frame) {
                    a.frame = f;
                }
                true
            }
        }
    }
}

static BOARD: LazyLock<Mutex<Board>> = LazyLock::new(Mutex::default);

fn lock(board: &Mutex<Board>) -> MutexGuard<'_, Board> {
    board.lock().unwrap_or_else(|p| p.into_inner())
}

fn board() -> MutexGuard<'static, Board> {
    lock(&BOARD)
}

/// Sends what is drawn to the overlay, keeps the overlay window up only while something is drawn, lets it take
/// clicks only on the close buttons, and watches the person's keys, clicks and pointer only while something is drawn.
fn publish(app: &AppHandle) {
    let screen = super::overlay::main_screen(app);
    let (snapshot, hits, start, stop) = {
        let mut b = board();
        b.screen = Some(screen);
        let (w, h) = (screen.width, screen.height);
        for d in &mut b.drawings {
            d.close = close_button(&d.shape, w, h);
        }
        let snapshot = b.snapshot();
        let on = !b.drawings.is_empty();
        let hits: Vec<Rect> = b.hits().into_iter().map(|r| Rect { x: r.x + screen.x, y: r.y + screen.y, ..r }).collect();
        let start = on && !b.watching;
        let stop = !on && b.watching;
        b.watching = on;
        if !on {
            b.hover = None;
        }
        (snapshot, hits, start, stop)
    };
    let on = !snapshot.drawings.is_empty();
    if let Err(e) = app.emit(EVENT, &snapshot) {
        log::warn!("agent: could not send the drawings to the overlay: {e}");
    }
    if let Some(agent) = app.try_state::<super::AgentState>() {
        // Up first, then the buttons; buttons gone first, then down: the window never takes clicks with nothing on it.
        if on {
            agent.overlay.set_drawings(true);
            agent.overlay.set_drawing_hits(hits);
        } else {
            agent.overlay.set_drawing_hits(Vec::new());
            agent.overlay.set_drawings(false);
        }
    }
    if start {
        let keys = app.clone();
        crate::platform::watch_person_keys(Some(Box::new(move |esc| clear(&keys, if esc { "Esc" } else { "the person typed" }))));
        let clicks = app.clone();
        crate::platform::watch_person_clicks(Some(Box::new(move |at| person_clicked(&clicks, at))));
        let moves = app.clone();
        crate::platform::watch_drawings_pointer(Some(Box::new(move |x, y| pointer_moved(&moves, x, y))));
    } else if stop {
        crate::platform::watch_person_keys(None);
        crate::platform::watch_person_clicks(None);
        crate::platform::watch_drawings_pointer(None);
    }
}

/// The person clicked at `at` (screen points): on a close button or Clear all the page handles it; anywhere
/// else every drawing goes.
fn person_clicked(app: &AppHandle, at: Option<(f64, f64)>) {
    let on_button = {
        let b = board();
        let origin = b.screen.map_or(Pt { x: 0.0, y: 0.0 }, |s| Pt { x: s.x, y: s.y });
        at.is_some_and(|(x, y)| b.hits().iter().any(|r| contains(*r, Pt { x: x - origin.x, y: y - origin.y })))
    };
    if !on_button {
        clear(app, "a click");
    }
}

/// The pointer moved (screen points): the close button of the drawing it is near shows, and the overlay takes
/// the click only over a button.
fn pointer_moved(app: &AppHandle, x: f64, y: f64) {
    let changed = {
        let mut b = board();
        let origin = b.screen.map_or(Pt { x: 0.0, y: 0.0 }, |s| Pt { x: s.x, y: s.y });
        let hover = b.hovered(Pt { x: x - origin.x, y: y - origin.y });
        (b.hover != hover).then(|| {
            b.hover.clone_from(&hover);
            hover
        })
    };
    if let Some(hover) = changed {
        let _ = app.emit(HOVER_EVENT, json!({ "id": hover }));
    }
    if let Some(agent) = app.try_state::<super::AgentState>() {
        agent.overlay.pointer_at(Some((x, y)));
    }
}

/// Takes every drawing away now (Esc, a key, a click, Clear all, the notch's Clear, the overlay restarting).
pub fn clear(app: &AppHandle, why: &str) {
    let (gone, _) = board().remove(&[]);
    if gone > 0 {
        log::info!("agent: cleared {gone} drawing(s) ({why})");
    }
    publish(app);
}

/// Takes each drawing away when its life is over.
fn expire_at(app: &AppHandle, due: Instant) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep_until(tokio::time::Instant::from_std(due)).await;
        if board().expire(Instant::now()) > 0 {
            publish(&app);
        }
    });
}

/// While drawings on elements are up, they follow their elements' frames, or go with them.
fn follow_elements(app: &AppHandle) {
    {
        let mut b = board();
        if b.following || b.anchored().is_empty() {
            return;
        }
        b.following = true;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(FOLLOW_EVERY).await;
            let anchored = {
                let mut b = board();
                let a = b.anchored();
                if a.is_empty() {
                    b.following = false;
                    return;
                }
                a
            };
            let mut frames: HashMap<String, Option<Rect>> = HashMap::new();
            for (_, element, _, _) in &anchored {
                if !frames.contains_key(element) {
                    frames.insert(element.clone(), element_frame(&app, element).await.ok());
                }
            }
            let screen = super::overlay::main_screen(&app);
            let origin = to_overlay(Pt { x: 0.0, y: 0.0 }, screen);
            let changed = {
                let mut b = board();
                let mut changed = false;
                for (id, element, then, raw) in &anchored {
                    let now = frames.get(element).copied().flatten();
                    changed |= b.apply_follow(id, follow(raw, *then, now, screen), now, origin);
                }
                changed
            };
            if changed {
                publish(&app);
            }
        }
    });
}

/// Drawing for one task: made as the task starts (what an earlier task drew goes), and dropped however the task
/// ends (finished, failed, an error, Stop, Esc, Kill, a panic, its future dropped), which takes every drawing off.
pub struct Scope {
    app: Option<AppHandle>,
    plan_id: String,
    board: &'static Mutex<Board>,
}

impl Scope {
    pub fn begin(app: &AppHandle, plan_id: &str, mode: Mode, goal: &str) -> Scope {
        let scope = Scope::on(&BOARD, Some(app.clone()), plan_id, mode, goal);
        publish(app);
        scope
    }

    fn on(board: &'static Mutex<Board>, app: Option<AppHandle>, plan_id: &str, mode: Mode, goal: &str) -> Scope {
        lock(board).begin_task(plan_id, mode, goal);
        Scope { app, plan_id: plan_id.to_string(), board }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        let gone = lock(self.board).end_task(&self.plan_id);
        if gone > 0 {
            log::info!("agent: the task ended; {gone} drawing(s) went with it");
        }
        if let Some(app) = &self.app {
            publish(app);
        }
    }
}

/// A task ended (the overlay's end of work, overlay.rs): every drawing goes now. The task's `Scope` does the
/// same; whichever comes first takes them, the other finds nothing.
pub fn ended(app: &AppHandle, plan_id: &str) {
    let gone = board().end_task(plan_id);
    if gone > 0 {
        log::info!("agent: the task ended; {gone} drawing(s) went with it");
    }
    publish(app);
}

/// A tool of task `plan_id` is about to run (task.rs): pictures taken before an action are stale after it.
pub fn tool_called(plan_id: &str, name: &str) {
    board().tool_called(plan_id, name);
}

/// The model got a picture from `look`: `space: "picture"` coordinates are pixels of it. `window`: the window
/// it shows, as it is now (screen points).
pub fn note_picture(plan_id: &str, frame: [f64; 4], width: f64, height: f64, window: Option<[f64; 4]>) {
    if width > 0.0 && height > 0.0 && frame.iter().all(|v| v.is_finite()) && frame[2] > 0.0 && frame[3] > 0.0 {
        let mut b = board();
        let acted = b.tasks.get(plan_id).map_or(0, |t| t.acted);
        let window = window.map(|w| Rect { x: w[0], y: w[1], width: w[2], height: w[3] });
        b.pictures.insert(plan_id.to_string(), Picture { frame, width, height, window, acted, at: Instant::now() });
    }
}

/* ------------------------------------------------------------- the tools */

/// What the model is told about drawing, in the screen task's rules.
pub const PROMPT: &str = "Point things out:
- Draw rarely: only when the user asked to be shown something (where a thing is, or how to do something themselves). Never draw as decoration or to show your own progress while you work. Drawing never stands in for doing: when the user asked you to do something, do it yourself; never circle the answer and leave the clicking to them.
- To show: read the screen, draw one or two marks on the thing by its element id (best: drawings land on its exact frame and follow it), or with the window picture pixels zoom and locate give (space \"window\"), and answer in words too. For steps, number them 1, 2, 3 in order. Keep notes to a few words. A spotlight dims the rest of the screen around the one thing that matters.
- Drawings never take clicks, fade by themselves after a few seconds (10 at most), and go when the task ends or the user clicks or types. Pixel numbers are refused once you acted or the window moved: read again first.";

fn spec(name: &'static str, description: &'static str, schema: Value) -> crate::code::tools::ToolSpec {
    crate::code::tools::ToolSpec { name, description, schema }
}

/// `draw` and `clear_drawings`.
pub fn tool_specs() -> Vec<crate::code::tools::ToolSpec> {
    let xy = json!({ "type": "array", "items": { "type": "number" }, "description": "[x, y]" });
    vec![
        spec(
            "draw",
            "Only when the user asked to be shown something: draw on the screen to point at it. An arrow, a circle or box around a thing, a highlight, a spotlight (dims the rest), an underline, a freehand line, a short note (80 characters at most), or a numbered step marker. Best: give an element id from your latest reading. Otherwise give a box or points: in window picture pixels (space \"window\", what zoom and locate give), in pixels of your last look (space \"picture\"), or in screen points (the default). Each drawing fades by itself after 5 seconds (notes 7); seconds asks for up to 10. At most 12 shapes per call and 24 on screen. Returns the drawings' ids.",
            json!({ "type": "object", "properties": {
                "shapes": { "type": "array", "items": { "type": "object", "properties": {
                    "kind": { "type": "string", "enum": ["arrow", "circle", "box", "highlight", "spotlight", "underline", "path", "note", "number"] },
                    "id": { "type": "string", "description": "An element id from your latest reading: the shape goes around, under, by, or points at its exact frame, and follows it if it moves." },
                    "box": { "type": "array", "items": { "type": "number" }, "description": "[x, y, width, height] of the thing, for arrow, circle, box, highlight, spotlight, underline, number." },
                    "from": xy, "to": xy,
                    "at": { "type": "array", "items": { "type": "number" }, "description": "[x, y]: a note's top-left, or a number marker's centre." },
                    "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "A freehand path: [[x, y], ...], 2 to 64 points." },
                    "text": { "type": "string", "description": "A note's words." },
                    "n": { "type": "integer", "minimum": 1, "maximum": 99, "description": "A number marker's number." }
                }, "required": ["kind"] } },
                "space": { "type": "string", "enum": ["screen", "window", "picture"], "description": "What the numbers are: screen points (the default), window picture pixels (zoom, locate, click_at), or pixels of your last look." },
                "seconds": { "type": "number", "minimum": 1, "maximum": 10, "description": "How long the drawings stay (default 5, notes 7, at most 10)." },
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

/// An element's frame, in screen points (its accessibility frame).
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

/// The front window's frame now (screen points), to tell whether a picture is stale.
async fn front_window(app: &AppHandle) -> Option<Rect> {
    let uia = app.state::<crate::uia::UiaState>().uia();
    let found = tauri::async_runtime::spawn_blocking(move || uia.capture_target(None, None)).await;
    match found {
        Ok(Ok((_, w, _))) => Some(Rect { x: w.frame[0], y: w.frame[1], width: w.frame[2], height: w.frame[3] }),
        _ => None,
    }
}

/// The window picture of the task's latest reading, for `space: "window"`: its view's origin, scale and size, and the window's frame.
pub type WindowView = ((f64, f64), f64, (u32, u32), [f64; 4]);

/// Runs `draw` or `clear_drawings` for the task `plan_id`; returns what the model hears and whether it failed.
/// `window` is the window picture of the task's latest reading.
pub async fn call(app: &AppHandle, plan_id: &str, name: &str, input: &Value, window: Option<WindowView>) -> (String, bool) {
    if name == "clear_drawings" {
        let ids: Vec<String> = input.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
        let (gone, unknown) = board().remove(&ids);
        publish(app);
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
    let (task, look) = {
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
    let acted = task.as_ref().map_or(0, |t| t.acted);
    let picture = match request.space {
        SpaceName::Screen => None,
        SpaceName::Look => match look {
            Some(p) => Some(p),
            None => return ("There is no picture to draw on: call look first, or draw on an element id.".into(), true),
        },
        SpaceName::Window => match (window, task.as_ref().and_then(|t| t.window_read)) {
            (Some((origin, scale, size, w)), Some(read)) => Some(Picture::of_window(origin, scale, size, Rect { x: w[0], y: w[1], width: w[2], height: w[3] }, read, Instant::now())),
            _ => return ("There is no window picture to draw on: read the screen first, or draw on an element id.".into(), true),
        },
    };
    let space = match picture {
        Some(p) => {
            if let Some(why) = stale(&p, acted, front_window(app).await, Instant::now()) {
                return (why, true);
            }
            Space::Picture(p)
        }
        None => Space::Screen,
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
            Ok(shape) => {
                let anchor = raw.element.clone().zip(frame).map(|(element, frame)| Anchor { element, frame, raw: raw.in_screen(space) });
                shapes.push((shape.moved(origin.x, origin.y), anchor));
            }
            Err(e) => return (format!("Shape {}: {e} Nothing was drawn.", i + 1), true),
        }
    }
    let words: Vec<&'static str> = shapes.iter().map(|(s, _)| s.word()).collect();
    let added = {
        let mut b = board();
        b.screen = Some(screen);
        if request.replace {
            b.remove(&[]);
        }
        b.add_at(shapes, request.life, Instant::now()).map(|ids| {
            let dues: Vec<Instant> = b.drawings.iter().filter(|d| ids.contains(&d.id)).map(Drawing::due).collect();
            (ids, dues)
        })
    };
    match added {
        Ok((ids, dues)) => {
            publish(app);
            for due in dues {
                expire_at(app, due);
            }
            follow_elements(app);
            let list: Vec<String> = ids.iter().zip(&words).map(|(id, w)| format!("{id} ({w})")).collect();
            (format!("Drew {}. {} on screen now; each fades by itself in a few seconds, and goes sooner when the user clicks or types.", list.join(", "), board().len()), false)
        }
        Err(e) => (e, true),
    }
}

/* ------------------------------------------------------------- the demo */

/// Whether a command line asks for the drawing demo (`--draw-demo`).
pub fn wants_demo(args: &[String]) -> bool {
    args.iter().any(|a| a == "--draw-demo")
}

/// The demo's shapes around the middle of a screen of this size (overlay points): each kind once, built the way
/// an element's frame would place it.
pub fn demo_shapes(w: f64, h: f64) -> Vec<Shape> {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let s = Rect { x: 0.0, y: 0.0, width: w, height: h };
    let el = |x: f64, y: f64, width: f64, height: f64| Rect { x: cx + x, y: cy + y, width, height };
    let on = |kind: Kind, f: Rect| build(&Raw { kind: Some(kind), n: Some(1), text: Some("Export is in this menu".into()), ..Raw::default() }, Some(f), Space::Screen, s);
    let export = el(-60.0, -16.0, 120.0, 32.0);
    let mut shapes: Vec<Shape> = [
        on(Kind::Circle, export),
        on(Kind::Arrow, export),
        on(Kind::Note, el(-200.0, 60.0, 120.0, 20.0)),
        on(Kind::Spotlight, export),
        on(Kind::Highlight, el(230.0, -100.0, 180.0, 20.0)),
        on(Kind::Box, el(230.0, -40.0, 180.0, 24.0)),
        on(Kind::Underline, el(230.0, 20.0, 180.0, 18.0)),
    ]
    .into_iter()
    .flatten()
    .collect();
    for (i, y) in [-100.0, -40.0, 20.0].into_iter().enumerate() {
        shapes.push(Shape::Number { at: Pt { x: cx + 230.0 - TIP_GAP - MARKER_R - 8.0, y: cy + y + 10.0 }, n: i as u32 + 1 });
    }
    let p = |x: f64, y: f64| Pt { x: cx + x, y: cy + y };
    shapes.push(Shape::Path { points: vec![p(-300.0, 120.0), p(-260.0, 150.0), p(-220.0, 122.0), p(-180.0, 154.0), p(-140.0, 124.0)] });
    shapes
}

/// Draws the demo set if the command line asks for it; it goes by itself after `MAX_LIFE`.
/// True when it did, so the caller does nothing else with the line.
pub fn demo_from_args(app: &AppHandle, args: &[String]) -> bool {
    if !wants_demo(args) {
        return false;
    }
    let screen = super::overlay::main_screen(app);
    let due = {
        let mut b = board();
        b.remove(&[]);
        b.screen = Some(screen);
        let shapes = demo_shapes(screen.width, screen.height).into_iter().map(|s| (s, None)).collect();
        if b.add_at(shapes, Some(MAX_LIFE), Instant::now()).is_err() {
            return true;
        }
        b.next_due()
    };
    log::info!("agent: drawing demo on screen for {} s", MAX_LIFE.as_secs());
    publish(app);
    if let Some(due) = due {
        expire_at(app, due);
    }
    true
}

/* ------------------------------------------------------------- commands */

/// The notch's Clear, and Clear all on the overlay: every drawing goes now.
#[tauri::command]
pub fn agent_drawings_clear(app: AppHandle) {
    clear(&app, "Clear");
}

/// A drawing's close button: that drawing goes now.
#[tauri::command]
pub fn agent_drawings_remove(app: AppHandle, id: String) {
    if board().remove(&[id]).0 > 0 {
        log::info!("agent: a drawing was closed");
    }
    publish(&app);
}

/// What is drawn now, for a page that just loaded.
#[tauri::command]
pub fn agent_drawings_now() -> Snapshot {
    board().snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's 14-inch MacBook Pro (3024 x 1964 pixels at 2x: 1512 x 982 points), and a main display that
    /// does not start at 0, 0.
    const MBP: Rect = Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 };
    const SHIFTED: Rect = Rect { x: -200.0, y: 100.0, width: 1000.0, height: 800.0 };

    fn raw(kind: Kind) -> Raw {
        Raw { kind: Some(kind), ..Raw::default() }
    }

    fn pic(frame: [f64; 4], width: f64, height: f64) -> Picture {
        Picture { frame, width, height, window: None, acted: 0, at: Instant::now() }
    }

    fn fresh_board() -> &'static Mutex<Board> {
        let b: &'static Mutex<Board> = Box::leak(Box::default());
        lock(b).screen = Some(MBP);
        b
    }

    fn dot() -> Shape {
        Shape::Number { at: Pt { x: 50.0, y: 50.0 }, n: 1 }
    }

    /* ------------------------------------------------------ coordinates */

    #[test]
    fn coordinates_convert_at_1x_and_2x_with_offsets_and_crops() {
        // Element frames and the overlay are both in points: on the main display at 0, 0 they are the same,
        // at 1x and on a Retina display alike, and they move with a main display that does not start at 0, 0.
        assert_eq!(to_overlay(Pt { x: 300.0, y: 40.0 }, MBP), Pt { x: 300.0, y: 40.0 });
        assert_eq!(to_overlay(Pt { x: 0.0, y: 150.0 }, SHIFTED), Pt { x: 200.0, y: 50.0 });
        // A look at 2x: the area at 100, 200 (800 x 600 points) came as 1600 x 1200 pixels; pixels halve to points.
        let retina = Space::Picture(pic([100.0, 200.0, 800.0, 600.0], 1600.0, 1200.0));
        assert_eq!(retina.to_screen(Pt { x: 0.0, y: 0.0 }), Pt { x: 100.0, y: 200.0 });
        assert_eq!(retina.to_screen(Pt { x: 800.0, y: 600.0 }), Pt { x: 500.0, y: 500.0 });
        // The same area at 1x: pixels are points, plus the crop's origin.
        let flat = Space::Picture(pic([100.0, 200.0, 800.0, 600.0], 800.0, 600.0));
        assert_eq!(flat.to_screen(Pt { x: 400.0, y: 300.0 }), Pt { x: 500.0, y: 500.0 });
        // A downscaled look (the model's pictures are at most 1568 pixels long): crop plus scale.
        let small = Space::Picture(pic([100.0, 200.0, 800.0, 600.0], 1568.0, 1176.0));
        assert_eq!(small.to_screen(Pt { x: 784.0, y: 588.0 }), Pt { x: 500.0, y: 500.0 });
        assert_eq!(small.rect_to_screen(Rect { x: 1568.0, y: 1176.0, width: -196.0, height: -147.0 }), Rect { x: 800.0, y: 725.0, width: 100.0, height: 75.0 });
        // The window picture of zoom and locate: window at 300, 120, 0.8 picture pixels a point.
        let window = Space::Picture(Picture::of_window((300.0, 120.0), 0.8, (960, 640), Rect { x: 300.0, y: 120.0, width: 1200.0, height: 800.0 }, 0, Instant::now()));
        assert_eq!(window.to_screen(Pt { x: 80.0, y: 40.0 }), Pt { x: 400.0, y: 170.0 });
        // A box in window pixels lands on the thing's screen points, padded.
        let mut b = raw(Kind::Box);
        b.rect = Some(Rect { x: 80.0, y: 40.0, width: 80.0, height: 16.0 });
        assert_eq!(build(&b, None, window, MBP).unwrap(), Shape::Box { rect: Rect { x: 394.0, y: 164.0, width: 112.0, height: 32.0 } });
        // Built shapes come out in overlay points on a shifted display.
        let mut s = raw(Kind::Box);
        s.rect = Some(Rect { x: 0.0, y: 150.0, width: 50.0, height: 20.0 });
        let shape = build(&s, None, Space::Screen, SHIFTED).unwrap().moved(-SHIFTED.x, -SHIFTED.y);
        assert_eq!(shape, Shape::Box { rect: Rect { x: 194.0, y: 44.0, width: 62.0, height: 32.0 } });
    }

    #[test]
    fn a_window_on_another_display_is_refused_with_a_reason() {
        // The overlay covers the main display; a second display to its right starts at x 1512.
        let mut b = raw(Kind::Circle);
        let on_second = Rect { x: 1700.0, y: 300.0, width: 80.0, height: 24.0 };
        assert!(build(&b, Some(on_second), Space::Screen, MBP).unwrap_err().contains("another display"));
        b.kind = Some(Kind::Arrow);
        assert!(build(&b, Some(on_second), Space::Screen, MBP).unwrap_err().contains("another display"));
    }

    #[test]
    fn stale_pictures_are_refused_with_a_message_to_read_again() {
        let now = Instant::now();
        let window = Rect { x: 100.0, y: 80.0, width: 1000.0, height: 700.0 };
        let p = Picture { frame: [100.0, 80.0, 1000.0, 700.0], width: 1000.0, height: 700.0, window: Some(window), acted: 3, at: now };
        assert_eq!(stale(&p, 3, Some(window), now), None, "nothing changed");
        assert_eq!(stale(&p, 3, None, now), None, "the window cannot be read: the counts still hold");
        assert!(stale(&p, 4, Some(window), now).unwrap().contains("Flow acted since"));
        let moved = Rect { x: 140.0, ..window };
        assert!(stale(&p, 3, Some(moved), now).unwrap().contains("window moved"));
        let resized = Rect { height: 600.0, ..window };
        assert!(stale(&p, 3, Some(resized), now).unwrap().contains("window moved"));
        assert!(stale(&p, 3, Some(window), now + PICTURE_FRESH + Duration::from_secs(1)).unwrap().contains("too old"));
        for why in [stale(&p, 4, None, now), stale(&p, 3, Some(moved), now)] {
            assert!(why.unwrap().contains("Read the screen"));
        }
        // Reading counts: a read keeps the window picture current, an action makes it stale.
        let mut b = Board::default();
        b.begin_task("p", Mode::Watch, "where is export");
        b.tool_called("p", "read_screen");
        assert_eq!(b.tasks["p"].window_read, Some(0));
        b.tool_called("p", "draw");
        b.tool_called("p", "zoom");
        assert_eq!((b.tasks["p"].acted, b.tasks["p"].window_read), (0, Some(0)));
        b.tool_called("p", "click_at");
        b.tool_called("p", "scroll");
        assert_eq!(b.tasks["p"].acted, 2, "an action, then a scroll");
    }

    /* ------------------------------------------------------- anchoring */

    #[test]
    fn arrows_stop_at_the_edge_and_never_cover_the_target() {
        let export = Rect { x: 600.0, y: 300.0, width: 80.0, height: 24.0 };
        let Shape::Arrow { from, to } = build(&raw(Kind::Arrow), Some(export), Space::Screen, MBP).unwrap() else { panic!() };
        // The tip is on the ring TIP_GAP around the target, not at its centre.
        assert!((distance(export, to) - TIP_GAP).abs() < 0.01, "tip {to:?}");
        assert!(from.x < export.x && from.y > export.y + export.height, "the tail comes from below left");
        // No point of the shaft is on the target.
        for i in 0..=100 {
            let t = f64::from(i) / 100.0;
            let p = Pt { x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t };
            assert!(!contains(export, p), "the shaft crosses the target at {p:?}");
        }
        // A tail the model gives is kept; the tip still stops at the edge, even when it aimed at the centre.
        let mut aimed = raw(Kind::Arrow);
        aimed.from = Some(Pt { x: 400.0, y: 312.0 });
        aimed.to = Some(Pt { x: 640.0, y: 312.0 });
        assert_eq!(build(&aimed, Some(export), Space::Screen, MBP).unwrap(), Shape::Arrow { from: Pt { x: 400.0, y: 312.0 }, to: Pt { x: 594.0, y: 312.0 } });
        // A tail inside the target is refused.
        aimed.from = Some(Pt { x: 620.0, y: 310.0 });
        assert!(build(&aimed, Some(export), Space::Screen, MBP).unwrap_err().contains("outside"));
        // At the left and bottom edges the tail comes from a side with room.
        let corner = Rect { x: 8.0, y: 940.0, width: 40.0, height: 20.0 };
        let Shape::Arrow { from, to } = build(&raw(Kind::Arrow), Some(corner), Space::Screen, MBP).unwrap() else { panic!() };
        assert!(from.x > corner.x + corner.width && from.y < corner.y, "from above right: {from:?}");
        assert!((distance(corner, to) - TIP_GAP).abs() < 0.01);
    }

    #[test]
    fn frames_are_wrapped_with_a_fixed_padding() {
        let export = Rect { x: 600.0, y: 300.0, width: 80.0, height: 24.0 };
        let with = |kind| build(&raw(kind), Some(export), Space::Screen, MBP).unwrap();
        assert_eq!(with(Kind::Box), Shape::Box { rect: Rect { x: 594.0, y: 294.0, width: 92.0, height: 36.0 } });
        assert_eq!(with(Kind::Spotlight), Shape::Spotlight { rect: Rect { x: 594.0, y: 294.0, width: 92.0, height: 36.0 } });
        assert_eq!(with(Kind::Highlight), Shape::Highlight { rect: Rect { x: 598.0, y: 298.0, width: 84.0, height: 28.0 } });
        // The circle's ellipse passes outside every corner of the padded frame.
        let Shape::Circle { rect } = with(Kind::Circle) else { panic!() };
        let (cx, cy, rx, ry) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0, rect.width / 2.0, rect.height / 2.0);
        let padded = inflate(export, PAD);
        for (x, y) in [(padded.x, padded.y), (padded.x + padded.width, padded.y + padded.height)] {
            assert!(((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0 + 1e-9, "corner {x}, {y} is inside the circle");
        }
        assert_eq!(with(Kind::Underline), Shape::Underline { from: Pt { x: 600.0, y: 327.0 }, to: Pt { x: 680.0, y: 327.0 } });
        // Notes go under the element (above when there is no room), numbers beside it: never over it.
        let mut note = raw(Kind::Note);
        note.text = Some("Export is here".into());
        let Shape::Note { rect, .. } = build(&note, Some(export), Space::Screen, MBP).unwrap() else { panic!() };
        assert_eq!((rect.x, rect.y), (600.0, 334.0));
        let low = Rect { y: 960.0, ..export };
        let Shape::Note { rect, .. } = build(&note, Some(low), Space::Screen, MBP).unwrap() else { panic!() };
        assert!(rect.y + rect.height <= low.y, "above the element at the bottom");
        let mut one = raw(Kind::Number);
        one.n = Some(1);
        let Shape::Number { at, .. } = build(&one, Some(export), Space::Screen, MBP).unwrap() else { panic!() };
        assert_eq!(at, Pt { x: 600.0 - TIP_GAP - MARKER_R, y: 312.0 });
        let Shape::Number { at, .. } = build(&one, Some(Rect { x: 2.0, y: 300.0, width: 40.0, height: 20.0 }), Space::Screen, MBP).unwrap() else { panic!() };
        assert!(at.x - MARKER_R >= 42.0, "right of an element at the left edge");
    }

    #[test]
    fn a_drawing_follows_its_element_or_goes() {
        let export = Rect { x: 600.0, y: 300.0, width: 80.0, height: 24.0 };
        let mut r = raw(Kind::Box);
        r.element = Some("e1".into());
        assert_eq!(follow(&r, export, Some(export), MBP), Follow::Stay);
        assert_eq!(follow(&r, export, Some(Rect { x: 600.5, ..export }), MBP), Follow::Stay, "under a point is not a move");
        let moved = Rect { x: 700.0, y: 340.0, ..export };
        assert_eq!(follow(&r, export, Some(moved), MBP), Follow::Moved(Shape::Box { rect: Rect { x: 694.0, y: 334.0, width: 92.0, height: 36.0 } }));
        assert_eq!(follow(&r, export, None, MBP), Follow::Gone, "the element went");
        assert_eq!(follow(&r, export, Some(Rect { x: 3000.0, ..export }), MBP), Follow::Gone, "it went off the main display");
        // On the board: the drawing and its close button move; a gone element takes its drawing.
        let mut b = Board { screen: Some(MBP), ..Board::default() };
        let shape = build(&r, Some(export), Space::Screen, MBP).unwrap();
        let ids = b.add_at(vec![(shape, Some(Anchor { element: "e1".into(), frame: export, raw: r.clone() }))], None, Instant::now()).unwrap();
        let before = b.drawings[0].close;
        assert!(b.apply_follow(&ids[0], follow(&r, export, Some(moved), MBP), Some(moved), Pt { x: 0.0, y: 0.0 }));
        assert_eq!(b.drawings[0].bounds, Rect { x: 694.0, y: 334.0, width: 92.0, height: 36.0 });
        assert_eq!(b.drawings[0].close.x - before.x, 100.0);
        assert_eq!(b.anchored()[0].2, moved, "it follows from the new frame next time");
        assert!(b.apply_follow(&ids[0], Follow::Gone, None, Pt { x: 0.0, y: 0.0 }));
        assert_eq!(b.len(), 0);
    }

    /* ------------------------------------------------------------ limits */

    #[test]
    fn limits_keep_the_screen_readable() {
        let mut big = raw(Kind::Highlight);
        big.rect = Some(Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 });
        assert!(build(&big, None, Space::Screen, MBP).unwrap_err().contains("too large"));
        big.kind = Some(Kind::Spotlight);
        assert!(build(&big, None, Space::Screen, MBP).unwrap_err().contains("too large"), "a spotlight never leaves almost nothing dimmed");
        let mut ok = raw(Kind::Highlight);
        ok.rect = Some(Rect { x: 10.0, y: 10.0, width: 600.0, height: 300.0 });
        assert!(build(&ok, None, Space::Screen, MBP).is_ok());
        const { assert!(FILL_ALPHA <= 0.25, "a highlight's fill leaves what is under it readable") };
        const { assert!(SPOT_DIM <= 0.35, "a spotlight dims, never blacks out") };
        let mut off = raw(Kind::Box);
        off.rect = Some(Rect { x: 2000.0, y: 10.0, width: 50.0, height: 50.0 });
        assert!(build(&off, None, Space::Screen, MBP).unwrap_err().contains("not on the main display"));
        let mut edge = raw(Kind::Box);
        edge.rect = Some(Rect { x: 1490.0, y: 10.0, width: 50.0, height: 50.0 });
        assert_eq!(build(&edge, None, Space::Screen, MBP).unwrap(), Shape::Box { rect: Rect { x: 1484.0, y: 4.0, width: 28.0, height: 62.0 } });
        let mut long = raw(Kind::Note);
        long.at = Some(Pt { x: 100.0, y: 100.0 });
        long.text = Some("x".repeat(NOTE_CHARS + 1));
        assert!(build(&long, None, Space::Screen, MBP).unwrap_err().contains("80 characters"));
        long.text = Some("x".repeat(NOTE_CHARS));
        let Shape::Note { rect, .. } = build(&long, None, Space::Screen, MBP).unwrap() else { panic!() };
        assert!(rect.width <= NOTE_MAX_W);
        let mut corner = raw(Kind::Note);
        corner.at = Some(Pt { x: 1510.0, y: 980.0 });
        corner.text = Some("here".into());
        let Shape::Note { rect, .. } = build(&corner, None, Space::Screen, MBP).unwrap() else { panic!() };
        assert!(rect.x + rect.width <= 1512.0 && rect.y + rect.height <= 982.0, "a note near the corner stays on the display");
        let mut path = raw(Kind::Path);
        path.points = vec![Pt { x: 10.0, y: 10.0 }];
        assert!(build(&path, None, Space::Screen, MBP).is_err());
        path.points = (0..=MAX_PATH_POINTS).map(|i| Pt { x: i as f64, y: 5.0 }).collect();
        assert!(build(&path, None, Space::Screen, MBP).is_err());
        path.points = vec![Pt { x: 0.0, y: 0.0 }, Pt { x: 1512.0, y: 982.0 }];
        assert!(build(&path, None, Space::Screen, MBP).unwrap_err().contains("too much"));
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
        // One spotlight at a time: a new one replaces the old, two in one call are refused.
        let mut b = Board { screen: Some(MBP), ..Board::default() };
        let spot = || (Shape::Spotlight { rect: Rect { x: 10.0, y: 10.0, width: 50.0, height: 50.0 } }, None);
        b.add_at(vec![spot()], None, Instant::now()).unwrap();
        b.add_at(vec![spot()], None, Instant::now()).unwrap();
        assert_eq!(b.len(), 1);
        assert!(b.add_at(vec![spot(), spot()], None, Instant::now()).unwrap_err().contains("One spotlight"));
    }

    #[test]
    fn a_call_is_read_with_its_limits() {
        let ok = parse(&json!({ "shapes": [
            { "kind": "circle", "id": "e3-12" },
            { "kind": "arrow", "from": [10, 20], "to": { "x": 300, "y": 200 } },
            { "kind": "note", "at": [5, 6], "text": "  Export\n is   here " },
            { "kind": "number", "at": [1, 2], "n": 2 },
            { "kind": "path", "points": [[1, 2], [3, 4], "bad"] },
            { "kind": "spotlight", "id": "e3-12" }
        ], "space": "picture", "replace": true, "seconds": 30 }))
        .unwrap();
        assert!(ok.space == SpaceName::Look && ok.replace);
        assert_eq!(ok.life, Some(MAX_LIFE), "the model may ask for 10 seconds at most");
        assert_eq!(ok.shapes[0].element.as_deref(), Some("e3-12"));
        assert_eq!(ok.shapes[1].to, Some(Pt { x: 300.0, y: 200.0 }));
        assert_eq!(ok.shapes[2].text.as_deref(), Some("Export is here"));
        assert_eq!(ok.shapes[3].n, Some(2));
        assert_eq!(ok.shapes[4].points.len(), 2);
        assert_eq!(ok.shapes[5].kind, Some(Kind::Spotlight));
        assert_eq!(parse(&json!({ "shapes": [{ "kind": "box" }], "space": "window" })).unwrap().space, SpaceName::Window);
        assert_eq!(parse(&json!({ "shapes": [{ "kind": "box" }], "seconds": 3 })).unwrap().life, Some(Duration::from_secs(3)));
        assert!(parse(&json!({ "shapes": [] })).is_err());
        assert!(parse(&json!({})).is_err());
        assert!(parse(&json!({ "shapes": [{ "kind": "box" }], "space": "pixels" })).is_err());
        let many: Vec<Value> = (0..=MAX_PER_CALL).map(|_| json!({ "kind": "box", "box": [1, 1, 10, 10] })).collect();
        assert!(parse(&json!({ "shapes": many })).unwrap_err().contains("at most 12"));
        let unknown = parse(&json!({ "shapes": [{ "kind": "sparkles", "box": [1, 1, 10, 10] }] })).unwrap();
        assert!(build(&unknown.shapes[0], None, Space::Screen, MBP).unwrap_err().contains("needs a kind"));
    }

    /* ----------------------------------------------------- never sticky */

    #[test]
    fn drawings_expire_by_time() {
        let mut b = Board { screen: Some(MBP), ..Board::default() };
        let t0 = Instant::now();
        let note = Shape::Note { rect: Rect { x: 10.0, y: 10.0, width: 100.0, height: 30.0 }, text: "hi".into() };
        b.add_at(vec![(dot(), None), (note, None)], None, t0).unwrap();
        b.add_at(vec![(dot(), None)], Some(Duration::from_secs(9)), t0).unwrap();
        assert_eq!(b.drawings.iter().map(|d| d.life_ms).collect::<Vec<_>>(), vec![5000, 7000, 9000]);
        assert_eq!(b.next_due(), Some(t0 + LIFE));
        assert_eq!(b.expire(t0 + Duration::from_millis(4999)), 0);
        assert_eq!(b.expire(t0 + LIFE), 1, "the marker goes at 5 s");
        assert_eq!(b.expire(t0 + NOTE_LIFE), 1, "the note at 7 s");
        assert_eq!(b.expire(t0 + MAX_LIFE), 1, "the one asked for 9 s by then");
        assert_eq!(b.len(), 0);
        // Whatever is asked, nothing lives past MAX_LIFE.
        b.add_at(vec![(dot(), None)], Some(Duration::from_secs(3600)), t0).unwrap();
        assert_eq!(b.drawings[0].life_ms, 10_000);
        assert_eq!(b.expire(t0 + MAX_LIFE), 1);
        // The page fades in the last FADE_OUT of a life, and everything is gone within GONE_WITHIN of a task's end.
        let page = include_str!("../../../src/components/agent-drawings.tsx");
        assert!(page.contains(&format!("export const FADE_MS = {};", FADE_OUT.as_millis())));
        assert!(FADE_OUT < GONE_WITHIN);
    }

    #[test]
    fn every_task_exit_path_clears_the_drawings() {
        fn draw_some(board: &'static Mutex<Board>) {
            lock(board).add((0..3).map(|_| dot()).collect()).unwrap();
        }
        // It finishes.
        let board = fresh_board();
        {
            let _scope = Scope::on(board, None, "done", Mode::Watch, "where is export");
            draw_some(board);
            assert_eq!(lock(board).len(), 3);
        }
        assert_eq!(lock(board).len(), 0, "finished");
        // An error returns early.
        let board = fresh_board();
        let failed = || -> Result<(), String> {
            let _scope = Scope::on(board, None, "err", Mode::Watch, "show me");
            draw_some(board);
            Err::<(), String>("the model failed".to_string())?;
            Ok(())
        };
        assert!(failed().is_err());
        assert_eq!(lock(board).len(), 0, "an early return");
        // A panic.
        let board = fresh_board();
        let panicked = std::panic::catch_unwind(|| {
            let _scope = Scope::on(board, None, "panic", Mode::Watch, "show me");
            draw_some(board);
            panic!("boom");
        });
        assert!(panicked.is_err());
        assert_eq!(lock(board).len(), 0, "a panic");
        // A new task starting takes what an earlier one left.
        let board = fresh_board();
        draw_some(board);
        let _next = Scope::on(board, None, "next", Mode::Watch, "show me");
        assert_eq!(lock(board).len(), 0, "a new task");
        // The overlay's own end of work does the same, and a second end finds nothing.
        let board = fresh_board();
        lock(board).begin_task("p", Mode::Watch, "show me");
        draw_some(board);
        assert_eq!(lock(board).end_task("p"), 3);
        assert_eq!(lock(board).end_task("p"), 0);
        // The screen task holds the scope, and the overlay's end of work calls ended.
        let task = include_str!("task.rs");
        assert!(task.contains("let _drawings = super::draw::Scope::begin("));
        let overlay = include_str!("overlay.rs");
        assert!(overlay.split("pub fn end_work(").nth(1).unwrap().split("\n    }\n").next().unwrap().contains("super::draw::ended(&self.app, plan_id);"));
    }

    #[test]
    fn nothing_remains_after_a_stopped_or_killed_task() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let board = fresh_board();
        rt.block_on(async {
            let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let task = async move {
                let _scope = Scope::on(board, None, "stop", Mode::Watch, "show me where");
                lock(board).add(vec![dot(), dot()]).unwrap();
                // The task waits on the model; Stop wins the race and the task's future is dropped.
                tokio::time::sleep(Duration::from_secs(60)).await;
            };
            tokio::select! {
                biased;
                () = task => panic!("the task should not finish"),
                _ = async { stop.send(()).ok(); stopped.await } => {}
            }
        });
        assert_eq!(lock(board).len(), 0, "Stop");
        // Kill aborts the spawned task.
        let board = fresh_board();
        rt.block_on(async {
            let handle = tokio::spawn(async move {
                let _scope = Scope::on(board, None, "kill", Mode::Watch, "show me where");
                lock(board).add(vec![dot()]).unwrap();
                std::future::pending::<()>().await;
            });
            tokio::task::yield_now().await;
            assert_eq!(lock(board).len(), 1);
            handle.abort();
            let _ = handle.await;
        });
        assert_eq!(lock(board).len(), 0, "Kill");
    }

    /* ------------------------------------------------- close buttons */

    #[test]
    fn each_drawing_has_a_close_button_and_clear_all_comes_with_several() {
        let mut b = Board { screen: Some(MBP), ..Board::default() };
        let box_ = Shape::Box { rect: Rect { x: 600.0, y: 300.0, width: 92.0, height: 36.0 } };
        let ids = b.add(vec![box_]).unwrap();
        let close = b.drawings[0].close;
        assert_eq!(close, Rect { x: 692.0 - 11.0, y: 300.0 - 11.0, width: CLOSE_SIZE, height: CLOSE_SIZE }, "at its top-right corner");
        assert_eq!(b.hits(), vec![close], "one drawing: its button, no Clear all");
        // The arrow's button sits by its tail, never over what it points at.
        let arrow = Shape::Arrow { from: Pt { x: 400.0, y: 400.0 }, to: Pt { x: 500.0, y: 300.0 } };
        let a = close_button(&arrow, MBP.width, MBP.height);
        let back = 16.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(contains(inflate(a, 1.0), Pt { x: 400.0 - back, y: 400.0 + back }));
        // A button at the screen's edge stays on it.
        let edge = close_button(&Shape::Box { rect: Rect { x: 1400.0, y: 0.0, width: 112.0, height: 30.0 } }, MBP.width, MBP.height);
        assert!(edge.x + edge.width <= MBP.width && edge.y >= 0.0);
        b.add(vec![dot()]).unwrap();
        let all = clear_all_button(MBP.width, MBP.height);
        assert_eq!(b.hits().len(), 3);
        assert_eq!(b.hits()[2], all);
        assert!(all.y + all.height <= MBP.height - 90.0, "Clear all is clear of the Dock");
        // Hovering: on a button, or near a drawing, shows that drawing's button; far away, none.
        assert_eq!(b.hovered(Pt { x: close.x + 5.0, y: close.y + 5.0 }), Some(ids[0].clone()));
        assert_eq!(b.hovered(Pt { x: 640.0, y: 350.0 }), Some(ids[0].clone()), "near the box");
        assert_eq!(b.hovered(Pt { x: 1000.0, y: 700.0 }), None);
        // A close button takes its drawing away at once; the rest stay.
        assert_eq!(b.remove(&[ids[0].clone()]).0, 1);
        assert_eq!(b.len(), 1);
        assert_eq!(b.hits().len(), 1, "one left: no Clear all");
        assert_eq!(b.remove(&[]).0, 1);
        assert!(b.hits().is_empty(), "nothing drawn: nothing takes clicks");
    }

    #[test]
    fn the_board_holds_at_most_24_and_clears_by_id_or_all() {
        let mut b = Board::default();
        let ids = b.add((0..20).map(|_| dot()).collect()).unwrap();
        assert_eq!(ids.first().map(String::as_str), Some("d1"));
        assert_eq!(ids.last().map(String::as_str), Some("d20"));
        assert!(b.add((0..5).map(|_| dot()).collect()).unwrap_err().contains("at most 24"));
        assert_eq!(b.len(), 20, "a refused call adds nothing");
        assert_eq!(b.add((0..4).map(|_| dot()).collect()).unwrap().len(), 4);
        assert_eq!(b.len(), MAX_SHAPES);
        let (gone, unknown) = b.remove(&["d3".into(), "d99".into()]);
        assert_eq!((gone, unknown), (1, vec!["d99".to_string()]));
        assert_eq!(b.add(vec![dot()]).unwrap(), vec!["d25".to_string()], "ids are never reused");
        assert_eq!(b.remove(&[]).0, MAX_SHAPES);
        assert_eq!(b.len(), 0);
        assert!(b.snapshot().drawings.is_empty());
    }

    #[test]
    fn ghost_mode_draws_only_for_a_question_that_needs_pointing() {
        assert!(may_draw(Mode::Watch, "do my homework").is_ok());
        assert!(may_draw(Mode::Ghost, "Where is the export button?").is_ok());
        assert!(may_draw(Mode::Ghost, "show me how to add a column").is_ok());
        assert!(may_draw(Mode::Ghost, "fill in the form for me").is_err());
    }

    #[test]
    fn shapes_reach_the_page_in_camel_case() {
        let mut b = Board { screen: Some(MBP), ..Board::default() };
        b.add(vec![Shape::Arrow { from: Pt { x: 100.0, y: 200.0 }, to: Pt { x: 300.0, y: 100.0 } }]).unwrap();
        let v = serde_json::to_value(&b.drawings[0]).unwrap();
        assert_eq!(v["id"], "d1");
        assert_eq!(v["kind"], "arrow");
        assert_eq!(v["from"], json!({ "x": 100.0, "y": 200.0 }));
        assert_eq!(v["bounds"], json!({ "x": 100.0, "y": 100.0, "width": 200.0, "height": 100.0 }));
        assert_eq!(v["lifeMs"], 5000);
        assert!(v.get("close").is_some() && v.get("born").is_none() && v.get("anchor").is_none());
        let n = Shape::Spotlight { rect: Rect { x: 1.0, y: 2.0, width: 3.0, height: 4.0 } };
        assert_eq!(serde_json::to_value(&n).unwrap(), json!({ "kind": "spotlight", "rect": { "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0 } }));
        let snap = Snapshot { drawings: vec![], seq: 3, fill_alpha: FILL_ALPHA, spot_dim: SPOT_DIM, clear_all: None };
        assert_eq!(serde_json::to_value(&snap).unwrap(), json!({ "drawings": [], "seq": 3, "fillAlpha": 0.18, "spotDim": 0.28, "clearAll": null }));
    }

    #[test]
    fn the_demo_fits_the_owners_screen_and_the_limits() {
        assert!(wants_demo(&["flowship".into(), "--draw-demo".into()]));
        assert!(!wants_demo(&["flowship".into(), "--notch".into(), "open".into()]));
        let shapes = demo_shapes(MBP.width, MBP.height);
        assert!(shapes.len() <= MAX_PER_CALL);
        let kinds: std::collections::BTreeSet<&str> = shapes.iter().map(Shape::word).collect();
        assert_eq!(kinds.len(), 9, "every kind once: {kinds:?}");
        for shape in &shapes {
            let b = shape.bounds();
            assert!(b.x >= 0.0 && b.y >= 0.0 && b.x + b.width <= MBP.width && b.y + b.height <= MBP.height, "{shape:?}");
        }
    }

    #[test]
    fn tools_have_object_schemas_and_the_prompt_says_draw_rarely() {
        let specs = tool_specs();
        assert_eq!(specs.iter().map(|s| s.name).collect::<Vec<_>>(), vec!["draw", "clear_drawings"]);
        assert!(specs.iter().all(|s| s.schema["type"] == "object"));
        assert!(PROMPT.contains("Draw rarely: only when the user asked to be shown something"));
        assert!(PROMPT.contains("Never draw as decoration"));
        assert!(specs[0].description.starts_with("Only when the user asked to be shown something"));
        assert!(!PROMPT.contains('\u{2014}') && !PROMPT.contains("Mac"));
    }
}
