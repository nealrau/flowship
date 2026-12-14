//! Flow's pointer companion (Step 2): Flow's mark beside the person's
//! pointer, on the agent overlay (a transparent window that lets every click
//! through and never takes focus), with Flow's short lines in a small bubble
//! next to it, and a flight to what Flow points at.
//!
//! The notch page decides when it shows (`companion_state`): listening,
//! working, speaking, or a task's result, the same state the notch shows, so
//! the two never disagree. While it shows, the pointer's moves come from a
//! native monitor (`platform::watch_pointer_moves`), at most one update a
//! frame; while it is hidden nothing watches the pointer. Settings, Ghost:
//! `companion` turns it off.
//!
//! What later steps call (actions, typing): `point` (fly to a place on screen
//! with a short label, rest, fly back), `say` (a line in the bubble), `hide`.

use crate::agent::Rect;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// At most one pointer update a frame (60 a second).
pub const MOVE_EVERY: Duration = Duration::from_millis(16);
/// The longest line the bubble takes.
pub const LINE_CHARS: usize = 160;
/// The longest label beside a place Flow points at.
pub const LABEL_CHARS: usize = 40;

#[derive(Default)]
pub struct CompanionState {
    shown: AtomicBool,
    last_move: Mutex<Option<Instant>>,
    /// The last word on screen, for an overlay page that has just loaded.
    view: Mutex<Option<View>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The 'companion' event: on screen or not, and the bubble's line.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub shown: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// The 'companion-point' event: where Flow points, in points from the main display's top-left.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pointing {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub label: String,
}

/// A line cut to what the bubble shows: one line of plain text, whole words.
pub fn line_of(text: &str, max: usize) -> Option<String> {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.is_empty() {
        return None;
    }
    if one.chars().count() <= max {
        return Some(one);
    }
    let keep = max.saturating_sub(3);
    let mut cut: String = one.chars().take(keep).collect();
    // Cut inside a word: back to the space before it.
    if one.chars().nth(keep).is_some_and(|c| c != ' ')
        && let Some(space) = cut.rfind(' ')
    {
        cut.truncate(space);
    }
    Some(format!("{cut}..."))
}

fn enabled(app: &AppHandle) -> bool {
    app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().ghost.companion)
}

/// Shows or hides the companion: the pointer watch and the overlay follow.
fn set_shown(app: &AppHandle, shown: bool) {
    let Some(state) = app.try_state::<CompanionState>() else { return };
    if state.shown.swap(shown, Ordering::SeqCst) == shown {
        return;
    }
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        agent.set_companion(shown);
    }
    if shown {
        let moves = app.clone();
        crate::platform::watch_pointer_moves(Some(Box::new(move |x, y| moved(&moves, x, y))));
        // Where the pointer is now, before it next moves.
        if let Some((x, y)) = crate::platform::pointer_location() {
            moved(app, x, y);
        }
    } else {
        crate::platform::watch_pointer_moves(None);
    }
}

fn moved(app: &AppHandle, x: f64, y: f64) {
    let Some(state) = app.try_state::<CompanionState>() else { return };
    {
        let mut last = lock(&state.last_move);
        if last.is_some_and(|t| t.elapsed() < MOVE_EVERY) {
            return;
        }
        *last = Some(Instant::now());
    }
    let _ = app.emit("companion-pointer", serde_json::json!({ "x": x, "y": y }));
}

/* ------------------------------------------------------------ the API */

/// Flies the companion to a place on the main display (points from its
/// top-left) with a short label, where it rests, then back to the pointer.
/// For actions in Ghost mode, where the real pointer must not move.
#[allow(dead_code)]
pub fn point(app: &AppHandle, at: Rect, label: &str) {
    if !enabled(app) || ![at.x, at.y, at.width, at.height].iter().all(|v| v.is_finite()) {
        return;
    }
    set_shown(app, true);
    let label = line_of(label, LABEL_CHARS).unwrap_or_default();
    let _ = app.emit("companion-point", Pointing { x: at.x, y: at.y, width: at.width.max(0.0), height: at.height.max(0.0), label });
}

/// Puts a short line in the companion's bubble; it fades by itself.
pub fn say(app: &AppHandle, text: &str) {
    if !enabled(app) {
        return;
    }
    let Some(line) = line_of(text, LINE_CHARS) else { return };
    set_shown(app, true);
    let _ = app.emit("companion-say", serde_json::json!({ "text": line }));
}

/// Takes the companion off the screen.
pub fn hide(app: &AppHandle) {
    set_shown(app, false);
    tell(app, View { shown: false, line: None });
}

fn tell(app: &AppHandle, view: View) {
    if let Some(state) = app.try_state::<CompanionState>() {
        *lock(&state.view) = Some(view.clone());
    }
    let _ = app.emit("companion", view);
}

/// The overlay's page has loaded: what the companion shows now, and where the pointer is.
#[tauri::command]
pub fn companion_now(app: AppHandle) -> Option<View> {
    let state = app.try_state::<CompanionState>()?;
    let view = lock(&state.view).clone();
    if view.as_ref().is_some_and(|v| v.shown)
        && let Some((x, y)) = crate::platform::pointer_location()
    {
        *lock(&state.last_move) = None;
        moved(&app, x, y);
    }
    view
}

/* ------------------------------------------------------------ commands */

/// From the notch page: what the notch shows, so the companion shows the
/// same (`shown` while listening, working, speaking or showing a result) and
/// its bubble carries the same line.
#[tauri::command]
pub fn companion_state(app: AppHandle, shown: bool, line: Option<String>) {
    let shown = shown && enabled(&app);
    set_shown(&app, shown);
    let line = if shown { line.as_deref().and_then(|l| line_of(l, LINE_CHARS)) } else { None };
    tell(&app, View { shown, line });
}

/* ------------------------------------------------------------ the demo */

/// What `--companion <what>` asks for: `show`, `hide`, `say:<words>`, or `point:<x>,<y>[,<label>]`.
#[derive(Clone, Debug, PartialEq)]
pub enum Demo {
    Show,
    Hide,
    Say(String),
    Point(f64, f64, String),
}

pub fn parse_demo(args: &[String]) -> Option<Demo> {
    let value = args.iter().enumerate().find_map(|(i, a)| match a.strip_prefix("--companion") {
        Some("") => Some(args.get(i + 1..).map(|rest| rest.join(" ")).unwrap_or_default()),
        Some(rest) => rest.strip_prefix('=').map(str::to_string),
        None => None,
    })?;
    let value = value.trim();
    match value {
        "show" => return Some(Demo::Show),
        "hide" | "off" => return Some(Demo::Hide),
        _ => {}
    }
    if let Some(words) = value.strip_prefix("say:") {
        return line_of(words, LINE_CHARS).map(Demo::Say);
    }
    let rest = value.strip_prefix("point:")?;
    let mut parts = rest.splitn(3, ',');
    let x = parts.next()?.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
    let y = parts.next()?.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some(Demo::Point(x, y, parts.next().unwrap_or("Here").trim().to_string()))
}

/// Applies a `--companion` command line. True when it asked for the companion.
pub fn demo_from_args(app: &AppHandle, args: &[String]) -> bool {
    let Some(demo) = parse_demo(args) else { return false };
    log::info!("companion: demo {demo:?}");
    match demo {
        Demo::Show => {
            set_shown(app, true);
            tell(app, View { shown: true, line: None });
        }
        Demo::Hide => hide(app),
        Demo::Say(words) => say(app, &words),
        Demo::Point(x, y, label) => point(app, Rect { x: x - 20.0, y: y - 12.0, width: 40.0, height: 24.0 }, &label),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_bubble_takes_one_short_line_of_whole_words() {
        assert_eq!(line_of("  Found   12 creators.\n", 160).as_deref(), Some("Found 12 creators."));
        assert_eq!(line_of("   ", 160), None);
        let long = line_of("one two three four five six seven", 16).unwrap();
        assert!(long.ends_with("...") && long.chars().count() <= 16, "{long}");
        assert_eq!(long, "one two three...");
    }

    #[test]
    fn the_command_line_shows_says_and_points() {
        assert_eq!(parse_demo(&args("flowship --companion show")), Some(Demo::Show));
        assert_eq!(parse_demo(&args("flowship --companion hide")), Some(Demo::Hide));
        assert_eq!(parse_demo(&args("flowship --companion say:Found 12 creators.")), Some(Demo::Say("Found 12 creators.".into())));
        assert_eq!(parse_demo(&args("flowship --companion point:800,400,Search box")), Some(Demo::Point(800.0, 400.0, "Search box".into())));
        assert_eq!(parse_demo(&args("flowship --companion=point:10,20")), Some(Demo::Point(10.0, 20.0, "Here".into())));
        assert_eq!(parse_demo(&args("flowship --companion point:x,20")), None);
        assert_eq!(parse_demo(&args("flowship --companion dance")), None);
        assert_eq!(parse_demo(&args("flowship --notch working")), None);
    }

    #[test]
    fn its_events_say_what_the_overlay_draws() {
        let v = serde_json::to_value(View { shown: true, line: Some("Done.".into()) }).unwrap();
        assert_eq!(v, serde_json::json!({ "shown": true, "line": "Done." }));
        let hidden = serde_json::to_value(View { shown: false, line: None }).unwrap();
        assert_eq!(hidden, serde_json::json!({ "shown": false }));
        let p = serde_json::to_value(Pointing { x: 1.0, y: 2.0, width: 3.0, height: 4.0, label: "Send".into() }).unwrap();
        assert_eq!(p["label"], "Send");
    }

    #[test]
    fn it_is_drawn_on_a_window_that_never_takes_a_click_or_the_keyboard() {
        let overlay = include_str!("agent/overlay.rs");
        let create = overlay.split("fn create(").nth(1).unwrap().split("\n    }\n").next().unwrap();
        assert!(create.contains(".focusable(false)") && create.contains(".focused(false)"));
        assert!(create.contains("crate::platform::make_overlay(&window, false)"), "click-through");
        // With the notch surface nothing on the overlay takes clicks, so the overlay never turns them on.
        assert!(overlay.contains("if self.app.get_webview_window(crate::notch::LABEL).is_some() {\n            return;\n        }"));
    }

    #[test]
    fn the_pointer_is_watched_only_while_the_companion_shows() {
        let src = include_str!("companion.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        // The only place the moves are watched is set_shown, on when shown and off when hidden.
        assert_eq!(code.matches("watch_pointer_moves(").count(), 2);
        let set = code.split("fn set_shown(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(set.contains("watch_pointer_moves(Some(") && set.contains("watch_pointer_moves(None)"));
    }
}
