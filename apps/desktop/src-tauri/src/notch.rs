//! The notch surface (Step 2 of the notch plan): one small panel at the top
//! centre of the main display that shows what Flow is doing. On a Mac with a
//! camera notch it is a black shape that continues the notch; on a display
//! without one it is a box at the top centre. The page (#/notch,
//! routes/notch.tsx) decides what it shows; this module makes the window,
//! decides from the pointer's real position whether the pointer is on the
//! shape and whether the window takes clicks, and carries the chat field's
//! typing.
//!
//! The window is a non-activating panel (`platform::make_overlay`) that
//! never takes the keyboard by itself, so showing it or pointing at it never
//! brings FlowShip forward. It becomes the key window only while the person
//! types in its chat field (`notch_typing`, or Tell Flow through
//! `agent::agent_note_begin`), and gives the keyboard back when they are done.
//!
//! The window never moves or changes size when what it shows changes. It is
//! made once at `surface_frame`, large enough for every shape on its screen
//! (the open panel included), and placed again only when the displays change
//! (`place`, the only caller of `place_overlay`; `WINDOW_MOVES` counts them
//! and each motion log line says how many happened). Only the shape inside it
//! moves, drawn by the page.
//!
//! Most of that window is transparent, so it lets every click through
//! (ignoresMouseEvents) except while the pointer is on the visible shape the
//! page reports (`notch_region`). Both decisions come from the pointer's
//! position, never from page events: a global and a local mouse-moved
//! monitor (`platform::watch_notch_pointer`) hear every move, whichever app
//! is in front and whether or not the window takes mouse events, and while
//! the pointer is inside the window a watcher also reads its position every
//! 50 ms, in case a move over FlowShip's own window is not reported. The
//! panel opens and closes on `notch-hover`; another app coming forward,
//! another Space, the screen sleeping or locking close it too
//! (`notch-dismiss`).
//!
//! Idle cost: nothing runs while the pointer is still or away from the
//! notch, and the page sleeps until an event arrives.

use crate::agent::Rect;
use crate::platform::NotchScreen;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "notch";
/// A new page needs a moment before it hears events.
const PAGE_LOAD: Duration = Duration::from_millis(700);
/// How long the window waits for the page's first paint before it shows anyway.
const READY_FALLBACK: Duration = Duration::from_secs(4);
/// The longest line the page may write to the log.
const TRACE_CHARS: usize = 80;
/// The longest request the chat field sends, as the overlay's note box allows.
pub const MAX_ASK: usize = 2000;

/// What the page reads when it loads (`NotchSurface` in bridge/areas/ghost.ts).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Surface {
    pub screen: NotchScreen,
    /// A state asked for from the command line (`--notch`), for screenshots.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub demo: Option<Demo>,
}

/// A state put on the notch on demand (`flowship --notch working`), so each
/// one can be seen without starting a real task. Developer use only: it
/// changes what the notch shows, never what Flow does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Demo {
    /// idle, listening, speaking, working, or open (the panel, as on hover). None: the live state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Draw the box used on a display without a notch, on this display too.
    pub bubble: bool,
}

/// Managed state: the screen the surface is on, the demo, and the pointer.
#[derive(Default)]
pub struct NotchState {
    screen: Mutex<Option<NotchScreen>>,
    demo: Mutex<Option<Demo>>,
    hover: Mutex<Hover>,
    /// The pointer watcher runs (only while the pointer is inside the window).
    watching: AtomicBool,
    /// The window is on screen (after the page's first paint).
    shown: AtomicBool,
    /// Window moves already counted in a motion log line.
    moves_logged: AtomicU64,
    /// The motion log's rate limit.
    motion_log: Mutex<MotionLog>,
}

/// Every `setFrame` the notch window has had since launch: once when it is
/// made, once per display change. A state change adds none.
pub static WINDOW_MOVES: AtomicU64 = AtomicU64::new(0);

/* ------------------------------------------------------------ the pointer */

/// How far around the visible shape the pointer still counts as on it, in points.
pub const HOVER_MARGIN: f64 = 4.0;
/// How often the pointer's position is read while it is near the notch. Never while it is away.
pub const HOVER_POLL: Duration = Duration::from_millis(50);

/// What is known about the pointer and the notch, in points from the main display's top-left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hover {
    /// The visible shape, as the page last drew it (`notch_region`).
    pub region: Option<Rect>,
    /// The shape's lower corners' radius: outside them the window lets clicks through.
    pub radius: f64,
    /// The window, as last placed.
    pub window: Option<Rect>,
    /// What the page was last told: the pointer is on the shape.
    pub reported: bool,
    /// The panel was dismissed (another app, another Space, the screen locked) while the pointer was on it:
    /// it does not count as on it again until it has left.
    pub suppressed: bool,
    /// What the window was last set to: it takes clicks (true) or lets them all through.
    pub clicks: bool,
}

fn contains(r: &Rect, x: f64, y: f64, margin: f64) -> bool {
    x >= r.x - margin && x <= r.x + r.width + margin && y >= r.y - margin && y <= r.y + r.height + margin
}

/// On the drawn shape itself: inside its bounds and not in the rounded-off
/// space at its two lower corners. No margin: a click a point outside the
/// shape goes to the app under it.
pub fn on_shape(r: &Rect, radius: f64, x: f64, y: f64) -> bool {
    if !contains(r, x, y, 0.0) {
        return false;
    }
    let radius = radius.clamp(0.0, (r.width / 2.0).min(r.height));
    let bottom = r.y + r.height;
    if y <= bottom - radius {
        return true;
    }
    let cx = if x < r.x + radius {
        r.x + radius
    } else if x > r.x + r.width - radius {
        r.x + r.width - radius
    } else {
        return true;
    };
    let (dx, dy) = (x - cx, y - (bottom - radius));
    dx * dx + dy * dy <= radius * radius
}

/// Whether the window should take clicks with the pointer at `at`: only on
/// the visible shape; everywhere else in the window (and with the pointer
/// unknown) every click goes through to the apps under it. The change to
/// make, if any.
pub fn clicks_step(h: &mut Hover, at: Option<(f64, f64)>) -> Option<bool> {
    let take = match (at, h.region) {
        (Some((x, y)), Some(r)) => on_shape(&r, h.radius, x, y),
        _ => false,
    };
    (take != h.clicks).then(|| {
        h.clicks = take;
        take
    })
}

/// One look at the pointer (`at`, None when it cannot be read): the change to
/// tell the page, if any, and whether to keep looking. The decision is the
/// pointer's position against the visible shape, never a page event: the
/// system's crossing reports only start the looking, and it stops once the
/// pointer is off the shape and out of the window.
pub fn hover_step(h: &mut Hover, at: Option<(f64, f64)>) -> (Option<bool>, bool) {
    let (on_shape, in_window) = match at {
        Some((x, y)) => (h.region.is_some_and(|r| contains(&r, x, y, HOVER_MARGIN)), h.window.is_some_and(|w| contains(&w, x, y, 0.0))),
        None => (false, false),
    };
    if h.suppressed && !on_shape {
        h.suppressed = false;
    }
    let on = on_shape && !h.suppressed;
    let change = (on != h.reported).then(|| {
        h.reported = on;
        on
    });
    (change, on || on_shape || in_window)
}

/// Tells the page what the pointer is doing. One log line per change, so a hover can be checked in the log.
fn tell(app: &AppHandle, on: bool) {
    log::info!("notch: pointer {}", if on { "on" } else { "off" });
    let _ = app.emit("notch-hover", on);
}

/// Brings the window's click-through in line with the latest decision
/// (`Hover::clicks`), on the main thread. It reads the decision when it runs,
/// not when it was asked, so however the two lookers' requests interleave the
/// window ends as the last decision says.
fn sync_clicks(app: &AppHandle) {
    let handle = app.clone();
    let posted = app.run_on_main_thread(move || {
        let Some(state) = handle.try_state::<NotchState>() else { return };
        let take = lock(&state.hover).clicks;
        let Some(window) = handle.get_webview_window(LABEL) else { return };
        if let Err(e) = crate::platform::set_notch_interactive(&window, take) {
            log::warn!("notch: could not {} clicks: {e}", if take { "take" } else { "pass on" });
        }
    });
    if let Err(e) = posted {
        log::warn!("notch: could not reach the main thread for clicks: {e}");
    }
}

/// One look at the pointer: the hover and click decisions, applied. True
/// while the pointer is near enough to keep looking. Two lookers may run at
/// once (the move monitor on the main thread, the watcher on its own), so the
/// page is told while the decision is still held: its word can never arrive
/// out of order and leave the panel open with the pointer gone.
fn pointer_at(app: &AppHandle, at: Option<(f64, f64)>) -> bool {
    let Some(state) = app.try_state::<NotchState>() else { return false };
    let mut h = lock(&state.hover);
    let (hover, keep) = hover_step(&mut h, at);
    let clicks = clicks_step(&mut h, at);
    if let Some(on) = hover {
        tell(app, on);
    }
    drop(h);
    if clicks.is_some() {
        sync_clicks(app);
    }
    keep
}

/// A move reported by the system (`watch_notch_pointer`): decided at once,
/// and the watcher started while the pointer is near.
fn moved(app: &AppHandle, x: f64, y: f64) {
    if pointer_at(app, Some((x, y))) {
        watch_pointer(app);
    }
}

/// Reads the pointer's position every 50 ms while it is inside the window,
/// in case a move over FlowShip's own window is not reported. Started by a
/// reported move or a new shape; it stops by itself once the pointer is off
/// the shape and out of the window.
fn watch_pointer(app: &AppHandle) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    if state.watching.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = app.clone();
    let spawned = std::thread::Builder::new().name("notch-pointer".into()).spawn(move || {
        let app = handle;
        let Some(state) = app.try_state::<NotchState>() else { return };
        while pointer_at(&app, crate::platform::pointer_location()) {
            std::thread::sleep(HOVER_POLL);
        }
        state.watching.store(false, Ordering::SeqCst);
        // The pointer may have come back in the moment between the last look and now.
        if pointer_at(&app, crate::platform::pointer_location()) {
            watch_pointer(&app);
        }
    });
    if let Err(e) = spawned {
        state.watching.store(false, Ordering::SeqCst);
        log::warn!("notch: could not watch the pointer: {e}");
    }
}

/// The person went elsewhere (another app came forward, another Space, the
/// screen slept or locked): the panel closes whatever the pointer is on, and
/// opens again only once the pointer has left and come back.
fn dismiss(app: &AppHandle, why: &str) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    let mut h = lock(&state.hover);
    if !h.reported && !h.suppressed {
        return;
    }
    h.reported = false;
    h.suppressed = true;
    // Under the lock, like the lookers' word, so the order is kept.
    log::info!("notch: closed ({why})");
    let _ = app.emit("notch-hover", false);
    let _ = app.emit("notch-dismiss", why);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/* ------------------------------------------------------------- the window */

/// How the notch window is made: it never takes focus, starts hidden, and
/// starts letting every click through (it takes clicks only while the
/// pointer is on its shape, `clicks_step`). A click on a button still works
/// the first time. Checked by scripts/check-no-focus-steal.mjs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSpec {
    pub frame: Rect,
    pub focused: bool,
    pub focusable: bool,
    pub accept_first_mouse: bool,
    pub interactive: bool,
}

pub fn window_spec(frame: Rect) -> WindowSpec {
    WindowSpec { frame, focused: false, focusable: false, accept_first_mouse: true, interactive: false }
}

/// The window options the notch window is built from (`create`).
pub fn window_config(spec: &WindowSpec, title: &str) -> tauri::utils::config::WindowConfig {
    tauri::utils::config::WindowConfig {
        label: LABEL.into(),
        create: false,
        url: WebviewUrl::App("index.html#/notch".into()),
        title: title.into(),
        x: Some(spec.frame.x),
        y: Some(spec.frame.y),
        width: spec.frame.width,
        height: spec.frame.height,
        transparent: true,
        decorations: false,
        shadow: false,
        always_on_top: true,
        visible_on_all_workspaces: true,
        skip_taskbar: true,
        resizable: false,
        maximizable: false,
        minimizable: false,
        focus: spec.focused,
        focusable: spec.focusable,
        accept_first_mouse: spec.accept_first_mouse,
        visible: false,
        background_throttling: Some(crate::ui::OVERLAY_THROTTLING),
        ..Default::default()
    }
}

/* The sizes the page draws, in points (components/notch/geometry.ts; the
 * same names there). `surface_frame` is `surfaceFrame` there: both tests
 * check the same numbers, so the window always holds every shape. */
const WING: f64 = 40.0;
const CARD_BODY: f64 = 64.0;
const CARD_WIDTH: f64 = 340.0;
const OPEN_WIDTH: f64 = 480.0;
const OPEN_BODY: f64 = 196.0;
const BUBBLE_TOP: f64 = 4.0;
const BUBBLE_ROW: f64 = 28.0;
const BUBBLE_GAP: f64 = 8.0;
const IDLE_LIP: (f64, f64) = (72.0, 8.0);
const IDLE_INSET: f64 = 0.5;
const EDGE: f64 = 8.0;
const SLACK: f64 = 8.0;
/// The ears on a notch: idle, wings, working, open (`RADII.notch` there). The box has none.
const EARS: [f64; 4] = [0.0, 6.0, 6.0, 14.0];

/// To the nearest half point, as the page rounds.
fn half(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

fn notch_of(screen: &NotchScreen) -> Option<crate::platform::Notch> {
    screen.notch.filter(|n| n.width > 0.0 && n.height > 0.0)
}

/// One shape's bounds with its ears (width, and height from the screen's
/// top): `kind` 0 idle, 1 wings, 2 working, 3 open; `bubble` the box.
fn shape_bounds(screen: &NotchScreen, kind: usize, bubble: bool) -> (f64, f64) {
    let notch = if bubble { None } else { notch_of(screen) };
    let gap = notch.map(|n| half(n.width)).unwrap_or(BUBBLE_GAP);
    let band = notch.map(|n| half(n.height)).unwrap_or(BUBBLE_ROW);
    let top = if notch.is_some() { 0.0 } else { BUBBLE_TOP + screen.notch.map(|n| half(n.height)).unwrap_or(0.0) };
    let ear = if notch.is_some() { EARS[kind] } else { 0.0 };
    let room = (screen.width - EDGE * 2.0 - ear * 2.0).max(0.0);
    let (width, height): (f64, f64) = match kind {
        0 if notch.is_some() => (gap - IDLE_INSET * 2.0, band - IDLE_INSET),
        0 => IDLE_LIP,
        1 => (gap + WING * 2.0, band),
        2 => ((gap + WING * 2.0).max(CARD_WIDTH), band + CARD_BODY),
        _ => ((gap + WING * 2.0).max(OPEN_WIDTH), band + OPEN_BODY),
    };
    let width = half(width.min(if room > 0.0 { room } else { width }));
    (width + ear * 2.0, top + half(height))
}

/// The notch window, in points from the main display's top-left: made once
/// at this frame and never moved or resized when what it shows changes. It
/// is centred on the notch (the screen without one), as wide and as tall as
/// the largest shape any state draws there, the open panel and the box
/// included, plus `SLACK` for the spring's overshoot.
pub fn surface_frame(screen: &NotchScreen) -> Rect {
    let mut width: f64 = 0.0;
    let mut height: f64 = 0.0;
    for bubble in [false, true] {
        for kind in 0..4 {
            let (w, h) = shape_bounds(screen, kind, bubble);
            width = width.max(w);
            height = height.max(h);
        }
    }
    let centre = notch_of(screen).map(|n| n.x + n.width / 2.0).unwrap_or(screen.width / 2.0);
    let half_width = (width / 2.0 + SLACK).min(centre).min(screen.width - centre).max(0.0);
    Rect { x: screen.x + half(centre - half_width), y: screen.y, width: half(half_width * 2.0), height: half(height + SLACK) }
}

/// Makes the notch window on the main display and shows it. macOS only: on
/// Windows the agent overlay keeps its own banner until Step 10.
pub fn start(app: &AppHandle) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let app = app.clone();
    // Windows are made from async tasks, never on the main thread (ui.rs).
    tauri::async_runtime::spawn(async move {
        let Some(screen) = tauri::async_runtime::spawn_blocking(crate::platform::notch_screen).await.ok().flatten() else {
            log::warn!("notch: could not read the main display; no notch surface");
            return;
        };
        *lock(&app.state::<NotchState>().screen) = Some(screen);
        match create(&app, &screen) {
            // The page shows it once it has painted (`notch_ready`); this is only in case it never says so.
            Ok(window) => {
                // The agent overlay too, now that it knows the notch draws the banner: up and see-through before Agent mode first starts (Step 4).
                if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
                    agent.prewarm_overlay();
                }
                tokio::time::sleep(READY_FALLBACK).await;
                if !app.state::<NotchState>().shown.load(Ordering::SeqCst) {
                    log::warn!("notch: the page did not say it was ready; showing the window anyway");
                    show_once(&app, &window);
                }
            }
            Err(e) => log::warn!("notch: could not make the window: {e}"),
        }
    });
}

fn create(app: &AppHandle, screen: &NotchScreen) -> tauri::Result<WebviewWindow> {
    if let Some(existing) = app.get_webview_window(LABEL) {
        return Ok(existing);
    }
    let spec = window_spec(surface_frame(screen));
    let config = window_config(&spec, &app.package_info().name);
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    if let Err(e) = crate::platform::make_overlay(&window, spec.interactive) {
        log::warn!("notch: could not make the window a panel: {e}");
    }
    // Placed once, exactly, before it is ever shown; again only when the displays change.
    place(&window, spec.frame);
    let state = app.state::<NotchState>();
    state.moves_logged.store(WINDOW_MOVES.load(Ordering::SeqCst), Ordering::SeqCst);
    // Every move of the pointer, wherever it is: the hover and click decisions come from its position.
    let moves = app.clone();
    crate::platform::watch_notch_pointer(Some(Box::new(move |x, y| moved(&moves, x, y))));
    let changed = app.clone();
    crate::platform::on_screens_changed(Box::new(move || screens_changed(&changed)));
    let away = app.clone();
    crate::platform::on_person_away(Box::new(move |why| dismiss(&away, why)));
    // The page cannot hear events until it has loaded; it reads the surface itself then.
    let loaded = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PAGE_LOAD).await;
        if let Some(surface) = surface(&loaded) {
            let _ = loaded.emit("notch-screen", &surface);
        }
    });
    Ok(window)
}

/// Shows the notch without activating FlowShip or taking the keyboard. Once:
/// after that the window stays on screen and only its drawing changes, never
/// ordered out and in on a state change.
fn show_once(app: &AppHandle, window: &WebviewWindow) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    if state.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(e) = crate::platform::show_overlay(window) {
        state.shown.store(false, Ordering::SeqCst);
        log::warn!("notch: could not show the window: {e}");
    }
}

/// A display was added, removed or rearranged: the window takes the new
/// screen's frame (if it differs) and the page measures again.
fn screens_changed(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(screen) = tauri::async_runtime::spawn_blocking(crate::platform::notch_screen).await.ok().flatten() else { return };
        *lock(&app.state::<NotchState>().screen) = Some(screen);
        if let Some(window) = app.get_webview_window(LABEL) {
            place(&window, surface_frame(&screen));
        }
        if let Some(surface) = surface(&app) {
            let _ = app.emit("notch-screen", &surface);
        }
    });
}

fn surface(app: &AppHandle) -> Option<Surface> {
    let state = app.try_state::<NotchState>()?;
    app.get_webview_window(LABEL)?;
    let screen = (*lock(&state.screen))?;
    Some(Surface { screen, demo: lock(&state.demo).clone() })
}

/// Moves the window to `frame`, if it is not there already. The only caller
/// of `place_overlay`: from `create` and `screens_changed`, never from a
/// state change (a test checks). Each real move is counted in `WINDOW_MOVES`.
fn place(window: &WebviewWindow, frame: Rect) {
    let state = window.app_handle().try_state::<NotchState>();
    if state.as_ref().is_some_and(|s| lock(&s.hover).window == Some(frame)) {
        return;
    }
    if let Err(e) = crate::platform::place_overlay(window, frame.x, frame.y, frame.width, frame.height) {
        log::warn!("notch: could not place the window: {e}");
        return;
    }
    WINDOW_MOVES.fetch_add(1, Ordering::SeqCst);
    if let Some(state) = state {
        lock(&state.hover).window = Some(frame);
    }
}

/// The window that takes the keyboard for a note to Flow: the notch where
/// there is one, the agent overlay elsewhere (Windows, until Step 10).
pub fn typing_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL).or_else(|| app.get_webview_window(crate::agent::OVERLAY_LABEL))
}

/* ------------------------------------------------------------ the demo */

/// The states `--notch` accepts.
pub const DEMO_STATES: [&str; 5] = ["idle", "listening", "speaking", "working", "open"];

/// Reads `--notch <what>` (or `--notch=<what>`) from a command line: a state
/// and, after a comma, `bubble` for the box drawn without a notch, or `off`
/// for the live state again. None when the flag is not there or says nothing known.
pub fn parse_demo(args: &[String]) -> Option<Demo> {
    let value = args.iter().enumerate().find_map(|(i, a)| match a.strip_prefix("--notch") {
        Some("") => Some(args.get(i + 1).cloned().unwrap_or_default()),
        Some(rest) => rest.strip_prefix('=').map(str::to_string),
        None => None,
    })?;
    let mut demo = Demo::default();
    let mut known = false;
    for part in value.split(',').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "off" | "live" => known = true,
            "bubble" => {
                demo.bubble = true;
                known = true;
            }
            state if DEMO_STATES.contains(&state) => {
                demo.state = Some(state.to_string());
                known = true;
            }
            _ => {}
        }
    }
    known.then_some(demo)
}

/// Applies a `--notch` command line, from a second launch or this one.
/// True when the line asked for the notch, so the caller does nothing else.
pub fn demo_from_args(app: &AppHandle, args: &[String]) -> bool {
    let Some(demo) = parse_demo(args) else { return false };
    let live = demo.state.is_none() && !demo.bubble;
    log::info!("notch: demo {}", if live { "off".to_string() } else { format!("{:?}{}", demo.state, if demo.bubble { " in the box" } else { "" }) });
    if let Some(state) = app.try_state::<NotchState>() {
        *lock(&state.demo) = (!live).then(|| demo.clone());
    }
    let _ = app.emit("notch-demo", &demo);
    true
}

/* ------------------------------------------------- the voice's level */

/// Flow's voice level while it speaks, 0 to 1, for the speaking waveform.
/// The one input the voice (Step 9) drives; until it does, the page moves
/// the waveform with each spoken word ('speech' events).
#[allow(dead_code)]
pub fn voice_level(app: &AppHandle, level: f32) {
    let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
    let _ = app.emit("notch-voice", level);
}

/* ------------------------------------------------------------ commands */

/// The surface's screen and demo, or None where there is no notch window.
#[tauri::command]
pub fn notch_surface(app: AppHandle) -> Option<Surface> {
    surface(&app)
}

/// The page has painted: the window may show now, with nothing but the shape on it.
#[tauri::command]
pub fn notch_ready(app: AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        show_once(&app, &window);
    }
}

/// One line from the page for the log: what the notch shows changed. With
/// the pointer's own lines, every open and close can be counted.
#[tauri::command]
pub fn notch_trace(line: String) {
    let line: String = line.chars().filter(|c| !c.is_control()).take(TRACE_CHARS).collect();
    log::info!("notch: shows {line}");
}

/// The panel's Settings, pressed by the person: FlowShip's settings.
#[tauri::command]
pub fn notch_settings(app: AppHandle) {
    if let Some(state) = app.try_state::<NotchState>() {
        lock(&state.hover).suppressed = true;
    }
    crate::ui::show_main(&app);
    let _ = app.emit("navigate", serde_json::json!({ "route": "/settings" }));
}

/// The visible shape the page draws (`notch_region`), in points from its screen's top-left.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Its lower corners' radius.
    #[serde(default)]
    pub radius: f64,
}

/// The visible shape the page is drawing: the pointer counts as on the notch
/// only there (and a few points around it), and the window takes clicks only
/// there, never over the transparent rest of it.
#[tauri::command]
pub fn notch_region(app: AppHandle, state: tauri::State<'_, NotchState>, shape: Region) -> Result<(), String> {
    let screen = (*lock(&state.screen)).ok_or("The notch is not on screen.")?;
    if ![shape.x, shape.y, shape.width, shape.height, shape.radius].iter().all(|v| v.is_finite()) || shape.width <= 0.0 || shape.height <= 0.0 {
        return Err("That is not a shape the notch can take.".into());
    }
    {
        let mut h = lock(&state.hover);
        h.region = Some(Rect { x: screen.x + shape.x, y: screen.y + shape.y, width: shape.width, height: shape.height });
        h.radius = shape.radius.max(0.0);
    }
    // A shape that changed under a still pointer: look again now.
    if pointer_at(&app, crate::platform::pointer_location()) {
        watch_pointer(&app);
    }
    Ok(())
}

/* ------------------------------------------------------------ the motion log */

/// One finished movement of the shape, from the page (components/notch/motion.ts `MotionReport`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
    pub to: String,
    pub ms: f64,
    pub frames: u32,
    pub longest_ms: f64,
    pub retargets: u32,
    pub held_back: bool,
}

/// At most one motion line in this long; the ones in between are counted on the next.
pub const MOTION_LOG_EVERY: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct MotionLog {
    last: Option<Instant>,
    skipped: u32,
}

/// The line for one movement, or None when the rate limit holds it back
/// (counted, and said on the next line). `moves`: the window's moves since
/// the last line, which a state change never adds to.
pub fn motion_line(log: &mut MotionLog, now: Instant, m: &Motion, moves: u64) -> Option<String> {
    if log.last.is_some_and(|t| now.duration_since(t) < MOTION_LOG_EVERY) {
        log.skipped = log.skipped.saturating_add(1);
        return None;
    }
    log.last = Some(now);
    let to: String = m.to.chars().filter(|c| !c.is_control()).take(TRACE_CHARS).collect();
    let mut line = format!("notch: {to} in {:.0} ms, {} frames, longest {:.0} ms, {} window moves", m.ms.max(0.0), m.frames, m.longest_ms.max(0.0), moves);
    if m.retargets > 0 {
        line.push_str(&format!(", turned {} times", m.retargets));
    }
    if m.held_back {
        line.push_str(", frames held back");
    }
    if log.skipped > 0 {
        line.push_str(&format!(" ({} more not logged)", log.skipped));
        log.skipped = 0;
    }
    Some(line)
}

/// One finished movement of the shape: one quiet log line, so the owner's
/// normal use shows whether it ran smoothly (frames, longest frame) and
/// that the window never moved with it. No per-frame logging.
#[tauri::command]
pub fn notch_motion(state: tauri::State<'_, NotchState>, report: Motion) {
    let moves = WINDOW_MOVES.load(Ordering::SeqCst);
    let since = moves.saturating_sub(state.moves_logged.swap(moves, Ordering::SeqCst));
    if let Some(line) = motion_line(&mut lock(&state.motion_log), Instant::now(), &report, since) {
        log::info!("{line}");
    }
}

/// The person clicked into the chat field (`on`), or is done with it: the
/// panel takes the keyboard without bringing FlowShip forward, or gives it
/// back to the app in front. False where it cannot take typing.
#[tauri::command]
pub fn notch_typing(app: AppHandle, on: bool) -> Result<bool, String> {
    let window = app.get_webview_window(LABEL).ok_or("The notch is not on screen.")?;
    let typing = crate::platform::set_overlay_typing(&window, on).map_err(|e| e.to_string())?;
    // Taking the keyboard makes the panel take clicks too; the next look at the pointer lets them through again off the shape.
    if on
        && typing
        && let Some(state) = app.try_state::<NotchState>()
    {
        lock(&state.hover).clicks = true;
    }
    Ok(typing)
}

/// A request typed in the notch's chat field: the same path as a request said
/// in Agent mode (`wake::hand_request`), with the person's own origin. The
/// keyboard goes back to the app in front first, so Flow's own keys reach it.
#[tauri::command]
pub fn notch_ask(app: AppHandle, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Type what Flow should do.".into());
    }
    if text.chars().count() > MAX_ASK {
        return Err("That is too long for one request.".into());
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = crate::platform::set_overlay_typing(&window, false);
    }
    crate::wake::hand_request(&app, text, None, crate::wake::Dictated::default());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Notch;

    /// The owner's 14-inch MacBook Pro.
    const MBP: NotchScreen = NotchScreen { x: 0.0, y: 0.0, width: 1512.0, height: 982.0, notch: Some(Notch { x: 664.0, width: 185.0, height: 32.0 }), menu_bar: 32.0 };
    /// A display without a notch, to the right of the main one.
    const PLAIN: NotchScreen = NotchScreen { x: 1512.0, y: -200.0, width: 1920.0, height: 1080.0, notch: None, menu_bar: 25.0 };

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// The preview's screens (SAMPLE_NOTCH_SCREEN and SAMPLE_PLAIN_SCREEN in bridge/areas/ghost.ts) and a 16-inch MacBook Pro, as notch.test.tsx has them.
    const SAMPLE: NotchScreen = NotchScreen { x: 0.0, y: 0.0, width: 1512.0, height: 982.0, notch: Some(Notch { x: 663.5, width: 185.0, height: 32.0 }), menu_bar: 32.0 };
    const SAMPLE_PLAIN: NotchScreen = NotchScreen { x: 0.0, y: 0.0, width: 1512.0, height: 982.0, notch: None, menu_bar: 24.0 };
    const MBP16: NotchScreen = NotchScreen { x: 0.0, y: 0.0, width: 1728.0, height: 1117.0, notch: Some(Notch { x: 774.0, width: 180.0, height: 37.5 }), menu_bar: 37.5 };

    #[test]
    fn the_window_never_takes_focus_starts_hidden_and_lets_clicks_through() {
        let spec = window_spec(surface_frame(&MBP));
        assert!(!spec.focused && !spec.focusable, "showing the notch must never take the keyboard");
        assert!(spec.accept_first_mouse, "a click on a button works the first time");
        assert!(!spec.interactive, "made click-through: it takes clicks only while the pointer is on its shape");
        let config = window_config(&spec, "FlowShip");
        assert!(!config.focus && !config.focusable && !config.visible && config.transparent && !config.decorations);
        assert_eq!(config.label, LABEL);
    }

    #[test]
    fn one_window_for_every_state_the_same_numbers_as_the_page() {
        // geometry.ts surfaceFrame gives the same (notch.test.tsx 'one window holds every shape').
        assert_eq!(surface_frame(&SAMPLE), Rect { x: 494.0, y: 0.0, width: 524.0, height: 268.0 });
        assert_eq!(surface_frame(&SAMPLE_PLAIN), Rect { x: 508.0, y: 0.0, width: 496.0, height: 236.0 });
        assert_eq!(surface_frame(&MBP16), Rect { x: 602.0, y: 0.0, width: 524.0, height: 273.5 });
        // Centred on the notch, on the screen, and holding every shape of every state, both variants.
        for screen in [SAMPLE, SAMPLE_PLAIN, MBP16, MBP] {
            let f = surface_frame(&screen);
            let centre = notch_of(&screen).map(|n| n.x + n.width / 2.0).unwrap_or(screen.width / 2.0);
            assert_eq!(f.x + f.width / 2.0, screen.x + centre);
            assert!(f.x >= screen.x && f.x + f.width <= screen.x + screen.width);
            for bubble in [false, true] {
                for kind in 0..4 {
                    let (w, h) = shape_bounds(&screen, kind, bubble);
                    assert!(w + SLACK * 2.0 <= f.width + 0.01 && h + SLACK <= f.height + 0.01, "{kind} {bubble}");
                }
            }
        }
        // Another screen's origin is added, and a narrow screen trims both sides alike.
        let other = surface_frame(&PLAIN);
        assert_eq!((other.x, other.y), (1512.0 + 960.0 - 248.0, -200.0));
        let narrow = surface_frame(&NotchScreen { width: 300.0, ..SAMPLE_PLAIN });
        assert_eq!((narrow.x, narrow.width), (0.0, 300.0));
    }

    #[test]
    fn the_window_moves_only_when_it_is_made_and_when_the_displays_change() {
        let src = include_str!("notch.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        // One call of the native setFrame, in place; place is called from create and screens_changed only.
        assert_eq!(code.matches("crate::platform::place_overlay(").count(), 1);
        let place_fn = code.split("fn place(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(place_fn.contains("crate::platform::place_overlay(") && place_fn.contains("WINDOW_MOVES.fetch_add(1"));
        let mut callers = Vec::new();
        let mut current = "";
        for line in code.lines() {
            if let Some(rest) = line.strip_prefix("fn ").or_else(|| line.strip_prefix("pub fn ")) {
                current = rest.split(['(', '<']).next().unwrap_or("");
            } else if line.contains(" place(&window") && !callers.contains(&current) {
                callers.push(current);
            }
        }
        assert_eq!(callers, vec!["create", "screens_changed"]);
        // No command lets the page move or size the window any more.
        assert!(!code.contains("fn notch_place"));
        let lib = include_str!("lib.rs");
        assert!(!lib.contains("notch::notch_place"));
        // The page never asks either (routes/notch.tsx and the bridge have no notchPlace; notch.test.tsx checks).
    }

    #[test]
    fn clicks_go_through_everywhere_but_the_drawn_shape() {
        // The open panel on the sample screen: 480 by 228 from x 516, lower corners 28.
        let mut h = Hover { region: Some(Rect { x: 516.0, y: 0.0, width: 480.0, height: 228.0 }), radius: 28.0, window: Some(surface_frame(&SAMPLE)), ..Hover::default() };
        assert_eq!(clicks_step(&mut h, Some((756.0, 100.0))), Some(true), "on the panel: it takes the click");
        assert_eq!(clicks_step(&mut h, Some((756.0, 120.0))), None, "still on it: nothing to change");
        // Inside the window but beside the shape: the app under it gets the click.
        assert_eq!(clicks_step(&mut h, Some((505.0, 100.0))), Some(false));
        // The rounded-off space at a lower corner is not the shape.
        assert_eq!(clicks_step(&mut h, Some((517.0, 227.0))), None);
        assert!(!h.clicks);
        assert_eq!(clicks_step(&mut h, Some((540.0, 210.0))), Some(true), "inside the corner's curve");
        // Below the shape, in the window's slack, and far away.
        assert_eq!(clicks_step(&mut h, Some((756.0, 232.0))), Some(false));
        assert_eq!(clicks_step(&mut h, Some((1400.0, 600.0))), None);
        // The pointer cannot be read, or the page has not said where its shape is: every click goes through.
        clicks_step(&mut h, Some((756.0, 100.0)));
        assert_eq!(clicks_step(&mut h, None), Some(false));
        let mut none = Hover::default();
        assert_eq!(clicks_step(&mut none, Some((756.0, 10.0))), None);
        assert!(!none.clicks);
    }

    #[test]
    fn idle_on_the_notch_the_menu_bar_beside_it_stays_clickable() {
        // At rest the shape is inside the camera housing (663.5 to 848.5, 32 tall): the menu bar a point beside it is the apps'.
        let mut h = Hover { region: Some(Rect { x: 664.0, y: 0.0, width: 184.0, height: 31.5 }), radius: 12.0, window: Some(surface_frame(&SAMPLE)), ..Hover::default() };
        for (x, y) in [(662.0, 10.0), (850.0, 10.0), (600.0, 12.0), (900.0, 20.0), (756.0, 34.0), (494.5, 1.0), (1017.0, 267.0)] {
            assert_eq!(clicks_step(&mut h, Some((x, y))), None, "{x},{y} goes through");
            assert!(!h.clicks);
        }
        assert!(on_shape(&h.region.unwrap(), h.radius, 756.0, 10.0));
    }

    #[test]
    fn the_motion_line_says_time_frames_the_longest_frame_and_window_moves_and_is_rate_limited() {
        let mut log = MotionLog::default();
        let t0 = Instant::now();
        let open = Motion { to: "open".into(), ms: 412.4, frames: 49, longest_ms: 9.2, retargets: 0, held_back: false };
        assert_eq!(motion_line(&mut log, t0, &open, 0).as_deref(), Some("notch: open in 412 ms, 49 frames, longest 9 ms, 0 window moves"));
        // Too soon after: held back and counted.
        assert_eq!(motion_line(&mut log, t0 + Duration::from_millis(100), &open, 0), None);
        let turned = Motion { to: "wings (listening)\n".into(), ms: 520.0, frames: 61, longest_ms: 17.0, retargets: 2, held_back: true };
        assert_eq!(
            motion_line(&mut log, t0 + MOTION_LOG_EVERY + Duration::from_millis(100), &turned, 0).as_deref(),
            Some("notch: wings (listening) in 520 ms, 61 frames, longest 17 ms, 0 window moves, turned 2 times, frames held back (1 more not logged)")
        );
    }

    #[test]
    fn the_command_line_puts_each_state_on_the_notch() {
        for state in DEMO_STATES {
            assert_eq!(parse_demo(&args(&format!("flowship --notch {state}"))), Some(Demo { state: Some(state.into()), bubble: false }));
        }
        assert_eq!(parse_demo(&args("flowship --notch=working,bubble")), Some(Demo { state: Some("working".into()), bubble: true }));
        assert_eq!(parse_demo(&args("flowship --notch bubble")), Some(Demo { state: None, bubble: true }));
        assert_eq!(parse_demo(&args("flowship --notch off")), Some(Demo::default()));
        assert_eq!(parse_demo(&args("flowship --notch Speaking")), Some(Demo { state: Some("speaking".into()), bubble: false }));
        // Not asked, or nothing known: the launch goes on as usual.
        assert_eq!(parse_demo(&args("flowship")), None);
        assert_eq!(parse_demo(&args("flowship --notch")), None);
        assert_eq!(parse_demo(&args("flowship --notch dancing")), None);
        assert_eq!(parse_demo(&args("flowship --notchy working")), None);
    }

    /// The open panel on the owner's Mac: its shape, and its window with the ears beside it.
    fn open_hover() -> Hover {
        Hover {
            region: Some(Rect { x: 516.0, y: 0.0, width: 480.0, height: 228.0 }),
            radius: 28.0,
            window: Some(Rect { x: 502.0, y: 0.0, width: 508.0, height: 228.0 }),
            reported: false,
            suppressed: false,
            clicks: false,
        }
    }

    #[test]
    fn the_pointer_on_the_shape_opens_and_off_it_closes_by_position_alone() {
        let mut h = open_hover();
        assert_eq!(hover_step(&mut h, Some((756.0, 10.0))), (Some(true), true), "on the shape");
        assert_eq!(hover_step(&mut h, Some((756.0, 120.0))), (None, true), "still on it: nothing new");
        // Down and out below the panel.
        assert_eq!(hover_step(&mut h, Some((756.0, 400.0))), (Some(false), false), "off it and out of the window: stop watching");
    }

    #[test]
    fn every_way_out_closes() {
        // Fast, far to the side in one jump (no crossing reported in between).
        let mut h = open_hover();
        hover_step(&mut h, Some((600.0, 100.0)));
        assert_eq!(hover_step(&mut h, Some((1400.0, 600.0))).0, Some(false));
        // Up off the top edge, onto a display above.
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 2.0)));
        assert_eq!(hover_step(&mut h, Some((756.0, -40.0))).0, Some(false));
        // Onto the transparent part of the window beside the shape: off the shape, still watched.
        let mut h = open_hover();
        hover_step(&mut h, Some((520.0, 100.0)));
        assert_eq!(hover_step(&mut h, Some((505.0, 200.0))), (Some(false), true));
        // The pointer cannot be read: off.
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 100.0)));
        assert_eq!(hover_step(&mut h, None), (Some(false), false));
    }

    #[test]
    fn a_few_points_around_the_shape_still_count_so_a_slip_does_not_close_it() {
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 100.0)));
        assert_eq!(hover_step(&mut h, Some((516.0 - HOVER_MARGIN + 1.0, 100.0))).0, None);
        assert_eq!(hover_step(&mut h, Some((756.0, 228.0 + HOVER_MARGIN - 1.0))).0, None);
        assert_eq!(hover_step(&mut h, Some((756.0, 228.0 + HOVER_MARGIN + 1.0))).0, Some(false));
    }

    #[test]
    fn after_another_app_or_space_or_a_lock_it_stays_closed_until_the_pointer_leaves_and_returns() {
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 100.0)));
        // What `dismiss` does.
        h.reported = false;
        h.suppressed = true;
        assert_eq!(hover_step(&mut h, Some((756.0, 100.0))), (None, true), "still on it, but dismissed: stays closed");
        assert_eq!(hover_step(&mut h, Some((756.0, 400.0))), (None, false), "it left");
        assert!(!h.suppressed);
        assert_eq!(hover_step(&mut h, Some((756.0, 100.0))).0, Some(true), "and came back: opens again");
    }

    #[test]
    fn the_hover_decision_comes_from_the_pointer_position_not_page_events() {
        let src = include_str!("notch.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        // The system's move reports and the watcher both decide through pointer_at, from a position.
        let create = code.split("fn create(").nth(1).unwrap().split("\nfn ").next().unwrap();
        assert!(create.contains("crate::platform::watch_notch_pointer(Some(Box::new(move |x, y| moved(&moves, x, y))))"), "every move is heard");
        assert!(!create.contains("notch-hover"), "making the window decides nothing");
        let at = code.split("fn pointer_at(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(at.contains("hover_step(") && at.contains("clicks_step("));
        // The page is told before the decision is let go; the window reads the latest decision when it applies it.
        assert!(at.find("tell(app, on)").unwrap() < at.find("drop(h)").unwrap());
        let sync = code.split("fn sync_clicks(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(sync.contains("let take = lock(&state.hover).clicks;"));
        let watch = code.split("fn watch_pointer(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(watch.contains("pointer_at(&app, crate::platform::pointer_location())"));
        // Only `tell` and `dismiss` send notch-hover.
        assert_eq!(code.matches("\"notch-hover\"").count(), 2);
    }

    #[test]
    fn the_surface_says_its_screen_in_camel_case() {
        let json = serde_json::to_value(Surface { screen: MBP, demo: Some(Demo { state: Some("open".into()), bubble: true }) }).unwrap();
        assert_eq!(json["screen"]["menuBar"], 32.0);
        assert_eq!(json["screen"]["notch"]["width"], 185.0);
        assert_eq!(json["demo"]["state"], "open");
        assert_eq!(json["demo"]["bubble"], true);
        let plain = serde_json::to_value(Surface { screen: PLAIN, demo: None }).unwrap();
        assert!(plain["screen"]["notch"].is_null());
        assert!(plain.get("demo").is_none());
    }
}
