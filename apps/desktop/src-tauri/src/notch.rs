//! The notch surface (Step 2 of the notch plan): one small panel at the top
//! centre of the main display that shows what Flow is doing. On a Mac with a
//! camera notch it is a black shape that continues the notch; on a display
//! without one it is a box at the top centre. The page (#/notch,
//! routes/notch.tsx) decides what it shows and how big it is; this module
//! makes the window, places it where the page asks, reports the pointer
//! coming onto it and leaving it, and carries the chat field's typing.
//!
//! The window is a non-activating panel (`platform::make_overlay`) that
//! takes clicks but never the keyboard, so showing it or pointing at it never
//! brings FlowShip forward. It becomes the key window only while the person
//! types in its chat field (`notch_typing`, or Tell Flow through
//! `agent::agent_note_begin`), and gives the keyboard back when they are done.
//!
//! One place makes and shows the window (`create`, `show`) and one place
//! sizes it (`place`), so the window level above full-screen apps (Step 3)
//! and the Agent-mode fade (Step 4) change here and nowhere else.
//!
//! Idle cost: nothing runs here between events. The pointer is reported by
//! AppKit when it crosses the window's edge (no polling), and the page sleeps
//! until an event arrives.

use crate::agent::Rect;
use crate::platform::NotchScreen;
use serde::Serialize;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "notch";
/// The tallest the page may make the window: the open panel and its chat, with room to spare.
pub const MAX_HEIGHT: f64 = 420.0;
/// The widest the page may make the window.
pub const MAX_WIDTH: f64 = 720.0;
/// A new page needs a moment before it hears events.
const PAGE_LOAD: Duration = Duration::from_millis(700);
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

/// Managed state: the screen the surface is on and the demo, if any.
#[derive(Default)]
pub struct NotchState {
    screen: Mutex<Option<NotchScreen>>,
    demo: Mutex<Option<Demo>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/* ------------------------------------------------------------- the window */

/// How the notch window is made: it never takes focus, takes clicks, and
/// starts hidden. Checked by scripts/check-no-focus-steal.mjs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSpec {
    pub frame: Rect,
    pub focused: bool,
    pub focusable: bool,
    pub accept_first_mouse: bool,
    pub interactive: bool,
}

pub fn window_spec(frame: Rect) -> WindowSpec {
    WindowSpec { frame, focused: false, focusable: false, accept_first_mouse: true, interactive: true }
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

/// How far the idle shape reaches past the camera housing on each side: a
/// point of its own, and the ear that flares into the screen's top edge
/// (`IDLE_GROW` and `RADII.notch.idle.ear` in components/notch/geometry.ts).
const IDLE_REACH: f64 = 1.0 + 6.0;

/// The idle frame: the camera housing and its ears, or a small box at the top
/// centre. The page places the window itself once it has loaded.
pub fn idle_frame(screen: &NotchScreen) -> Rect {
    match screen.notch {
        Some(n) => Rect { x: screen.x + n.x - IDLE_REACH, y: screen.y, width: n.width.max(1.0) + IDLE_REACH * 2.0, height: n.height.max(1.0) + 1.0 },
        None => {
            let width = 72.0_f64.min(screen.width);
            Rect { x: screen.x + (screen.width - width) / 2.0, y: screen.y, width, height: 12.0 }
        }
    }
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
            Ok(window) => show(&window),
            Err(e) => log::warn!("notch: could not make the window: {e}"),
        }
    });
}

fn create(app: &AppHandle, screen: &NotchScreen) -> tauri::Result<WebviewWindow> {
    if let Some(existing) = app.get_webview_window(LABEL) {
        return Ok(existing);
    }
    let spec = window_spec(idle_frame(screen));
    let config = window_config(&spec, &app.package_info().name);
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    if let Err(e) = crate::platform::make_overlay(&window, spec.interactive) {
        log::warn!("notch: could not make the window a panel: {e}");
    }
    let hover = app.clone();
    if let Err(e) = crate::platform::track_pointer(
        &window,
        Box::new(move |inside| {
            // One line per crossing (never more often than the pointer crosses the edge), so a hover can be checked in the log.
            log::info!("notch: pointer {}", if inside { "on" } else { "off" });
            let _ = hover.emit("notch-hover", inside);
        }),
    ) {
        log::warn!("notch: could not watch the pointer: {e}");
    }
    let changed = app.clone();
    crate::platform::on_screens_changed(Box::new(move || screens_changed(&changed)));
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

/// Shows the notch without activating FlowShip or taking the keyboard.
fn show(window: &WebviewWindow) {
    if let Err(e) = crate::platform::show_overlay(window) {
        log::warn!("notch: could not show the window: {e}");
    }
}

/// A display was added, removed or rearranged: the page measures again.
fn screens_changed(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(screen) = tauri::async_runtime::spawn_blocking(crate::platform::notch_screen).await.ok().flatten() else { return };
        *lock(&app.state::<NotchState>().screen) = Some(screen);
        if let Some(window) = app.get_webview_window(LABEL) {
            place(&window, idle_frame(&screen));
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

/// Keeps a frame the page asked for on its screen: within the screen's width,
/// no taller than `MAX_HEIGHT`, at the top. `asked` is in points from the
/// screen's top-left; the result is in points from the main display's.
pub fn fit(screen: &NotchScreen, asked: Rect) -> Option<Rect> {
    if ![asked.x, asked.y, asked.width, asked.height].iter().all(|v| v.is_finite()) || asked.width < 1.0 || asked.height < 1.0 {
        return None;
    }
    let width = asked.width.min(screen.width).min(MAX_WIDTH);
    let height = asked.height.min(screen.height).min(MAX_HEIGHT);
    let x = asked.x.clamp(0.0, (screen.width - width).max(0.0));
    let y = asked.y.clamp(0.0, 8.0);
    Some(Rect { x: screen.x + x, y: screen.y + y, width, height })
}

fn place(window: &WebviewWindow, frame: Rect) {
    if let Err(e) = crate::platform::place_overlay(window, frame.x, frame.y, frame.width, frame.height) {
        log::warn!("notch: could not place the window: {e}");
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

/// The page's frame for the window: the shape it is about to draw, in points from the screen's top-left.
#[tauri::command]
pub fn notch_place(app: AppHandle, state: tauri::State<'_, NotchState>, frame: Rect) -> Result<(), String> {
    let screen = (*lock(&state.screen)).ok_or("The notch is not on screen.")?;
    let fitted = fit(&screen, frame).ok_or("That is not a size the notch can take.")?;
    let window = app.get_webview_window(LABEL).ok_or("The notch is not on screen.")?;
    place(&window, fitted);
    Ok(())
}

/// The person clicked into the chat field (`on`), or is done with it: the
/// panel takes the keyboard without bringing FlowShip forward, or gives it
/// back to the app in front. False where it cannot take typing.
#[tauri::command]
pub fn notch_typing(app: AppHandle, on: bool) -> Result<bool, String> {
    let window = app.get_webview_window(LABEL).ok_or("The notch is not on screen.")?;
    crate::platform::set_overlay_typing(&window, on).map_err(|e| e.to_string())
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

    #[test]
    fn the_window_never_takes_focus_and_starts_hidden() {
        let spec = window_spec(idle_frame(&MBP));
        assert!(!spec.focused && !spec.focusable, "showing the notch must never take the keyboard");
        assert!(spec.accept_first_mouse, "a click on a button works the first time");
        assert!(spec.interactive, "the panel takes clicks over its own shape");
        let config = window_config(&spec, "FlowShip");
        assert!(!config.focus && !config.focusable && !config.visible && config.transparent && !config.decorations);
        assert_eq!(config.label, LABEL);
    }

    #[test]
    fn idle_covers_the_camera_housing_or_is_a_small_box_at_the_top_centre() {
        assert_eq!(idle_frame(&MBP), Rect { x: 657.0, y: 0.0, width: 199.0, height: 33.0 });
        let f = idle_frame(&MBP);
        assert_eq!(f.x + f.width / 2.0, 664.0 + 185.0 / 2.0, "centred on the notch");
        let plain = idle_frame(&PLAIN);
        assert_eq!(plain.x + plain.width / 2.0, 1512.0 + 960.0, "centred on its screen");
        assert_eq!(plain.y, -200.0, "at the screen's top");
        assert!(plain.height <= 12.0, "small when idle");
    }

    #[test]
    fn a_frame_from_the_page_stays_on_its_screen() {
        // The open panel, centred on the notch.
        let open = fit(&MBP, Rect { x: 516.5, y: 0.0, width: 480.0, height: 228.0 }).unwrap();
        assert_eq!(open, Rect { x: 516.5, y: 0.0, width: 480.0, height: 228.0 });
        // Too wide, too tall, off the edge, below the top: kept on the screen, at the top.
        let wild = fit(&MBP, Rect { x: -40.0, y: 300.0, width: 5000.0, height: 5000.0 }).unwrap();
        assert_eq!(wild, Rect { x: 0.0, y: 8.0, width: MAX_WIDTH, height: MAX_HEIGHT });
        let right = fit(&MBP, Rect { x: 1500.0, y: 0.0, width: 100.0, height: 30.0 }).unwrap();
        assert_eq!(right.x + right.width, 1512.0);
        // Another screen's origin is added.
        let other = fit(&PLAIN, Rect { x: 900.0, y: 4.0, width: 120.0, height: 30.0 }).unwrap();
        assert_eq!((other.x, other.y), (2412.0, -196.0));
        // Not a size at all.
        assert!(fit(&MBP, Rect { x: 0.0, y: 0.0, width: f64::NAN, height: 10.0 }).is_none());
        assert!(fit(&MBP, Rect { x: 0.0, y: 0.0, width: 0.0, height: 10.0 }).is_none());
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
