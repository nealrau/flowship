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
//! (`notch-dismiss`), wherever the pointer is.
//!
//! While the panel is open or its field has the keyboard, a global and a
//! local mouse-down monitor (`platform::watch_notch_clicks`) hear every
//! click, and one off the visible shape (the transparent rest of the window
//! included) closes the panel at once and gives the keyboard back, whatever
//! held it; the click still goes where it landed. The panel losing key
//! status ends typing too (`platform::on_notch_resign_key`). The field's own
//! blur is never relied on: a panel that never activates FlowShip may not
//! get one. Each hold and its release is one log line, `notch: typing on`
//! and `notch: typing off (why)`, never what was typed.
//!
//! Idle cost: nothing runs while the pointer is still or away from the
//! notch, and the page sleeps until an event arrives.

use crate::agent::Rect;
use crate::platform::{Haptic, NotchScreen};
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
    /// The mouse-down watch is installed (only while the panel is open or its field has the keyboard).
    clicks_watched: AtomicBool,
    /// The window is on screen (after the page's first paint).
    shown: AtomicBool,
    /// Window moves already counted in a motion log line.
    moves_logged: AtomicU64,
    /// Ordered out for a controlled session (`set_allowed`).
    away: AtomicBool,
    /// The motion log's rate limit.
    motion_log: Mutex<MotionLog>,
    /// Whether the window shows only the camera housing now (`set_clip`).
    clip: Mutex<Clip>,
}

/* ------------------------------------------------------------ idle: the window shrinks to the notch */

/// How near the pointer may come to the idle notch before the window is
/// whole again, in points around the camera housing: well before it reaches
/// the shape, so the hover's first frame is drawn in the whole window.
pub const NEAR_MARGIN: f64 = 24.0;
const _: () = assert!(NEAR_MARGIN > HOVER_MARGIN, "the window is whole before the hover margin is reached");

/// At idle the window shows only the camera housing (or, on a display with
/// no notch, the small idle box), which full-screen video never covers: a
/// window over a playing video, even a see-through one, stops macOS from
/// sending the video straight to the display, and it stutters (owner,
/// 2026-12-17). The page keeps its whole size and place on screen
/// (`platform::clip_overlay`); only the window around it shrinks, at the
/// idle boundary only, never during an animation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clip {
    /// The page shows the idle shape and its motion has settled (`notch_idle`).
    pub page_idle: bool,
    /// The pointer is within `NEAR_MARGIN` of the housing.
    pub near: bool,
    /// The window shows only the housing now.
    pub clipped: bool,
}

/// Whether the window shows only the housing: the page is idle and settled, the pointer is away, nothing holds
/// the panel open or the keyboard, and no demo is on it. Pure, so the rule is tested.
pub fn clip_wanted(clip: &Clip, h: &Hover, demo: bool) -> bool {
    clip.page_idle && !clip.near && !h.open && h.field == Field::None && !h.reported && !demo
}

/// The part of the screen the idle window keeps: the camera housing, rounded out to whole points, or the small
/// idle box under the top of a display without a notch.
pub fn clip_rect(screen: &NotchScreen) -> Rect {
    match notch_of(screen) {
        Some(n) => {
            let x = n.x.floor();
            Rect { x: screen.x + x, y: screen.y, width: (n.x + n.width).ceil() - x, height: n.height.ceil() }
        }
        None => {
            let (w, h) = shape_bounds(screen, 0, true);
            let centre = screen.width / 2.0;
            let x = (centre - w / 2.0 - 2.0).floor();
            Rect { x: screen.x + x, y: screen.y, width: (w + 4.0).ceil(), height: (h + 2.0).ceil() }
        }
    }
}

/// The pointer is near the idle notch.
pub fn near_clip(clip: &Rect, at: Option<(f64, f64)>) -> bool {
    at.is_some_and(|(x, y)| contains(clip, x, y, NEAR_MARGIN))
}

/// Shrinks the window to the housing or makes it whole, as `clip_wanted` says now. Returns whether it is clipped.
/// Always on the main thread, one change at a time, and the caller waits: a caller about to draw outside the
/// housing draws in the whole window. No lock is held while it waits for the main thread.
fn set_clip(app: &AppHandle) -> bool {
    let handle = app.clone();
    crate::platform::on_main(Duration::from_millis(300), move || set_clip_now(&handle)).unwrap_or(false)
}

/// `set_clip`, on the main thread.
fn set_clip_now(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<NotchState>() else { return false };
    let Some(screen) = *lock(&state.screen) else { return false };
    let Some(window) = app.get_webview_window(LABEL) else { return false };
    let demo = lock(&state.demo).as_ref().is_some_and(|d| d.state.is_some() || d.bubble);
    let wanted = {
        let h = *lock(&state.hover);
        clip_wanted(&lock(&state.clip), &h, demo)
    };
    let mut clip = lock(&state.clip);
    if clip.clipped == wanted {
        return wanted;
    }
    let full = surface_frame(&screen);
    let rect = clip_rect(&screen);
    let to = wanted.then_some((rect.x, rect.y, rect.width, rect.height));
    match crate::platform::clip_overlay(&window, (full.x, full.y, full.width, full.height), to) {
        Ok(()) => {
            clip.clipped = wanted;
            log::info!("notch: window {}", if wanted { "shows only the notch (idle)" } else { "whole" });
            let _ = app.emit("notch-clip", wanted);
        }
        Err(e) => log::warn!("notch: could not {} the window: {e}", if wanted { "shrink" } else { "restore" }),
    }
    clip.clipped
}

/// A pointer position: near the idle notch the window is whole again at once, before the hover is decided; away
/// from it, an idle page's window shrinks again.
fn clip_pointer(app: &AppHandle, at: Option<(f64, f64)>) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    let Some(screen) = *lock(&state.screen) else { return };
    let near = near_clip(&clip_rect(&screen), at);
    let change = {
        let mut clip = lock(&state.clip);
        let change = clip.near != near;
        clip.near = near;
        change && (clip.page_idle || clip.clipped)
    };
    if change {
        set_clip(app);
    }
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
    /// The page says its panel is open (`notch_open`).
    pub open: bool,
    /// What holds the keyboard in the panel's field, if anything.
    pub field: Field,
}

/// What holds the keyboard in the notch's chat field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Field {
    #[default]
    None,
    /// A request typed to Flow (`notch_typing`).
    Ask,
    /// Tell Flow, a note to the task Flow works on (`agent::agent_note_begin`).
    Note,
}

/// Why the field let go of the keyboard, for the log: one of these words, never what was typed.
pub const RELEASES: [&str; 5] = ["clicked away", "lost the keyboard", "Esc", "sent", "closed"];

/// The log's word for a release: one of `RELEASES`, "closed" for anything else.
pub fn release_reason(why: &str) -> &'static str {
    RELEASES.iter().copied().find(|r| *r == why).unwrap_or("closed")
}

/// Whether the mouse-down watch runs: while the panel is open or its field has the keyboard, never otherwise.
pub fn click_watch(h: &Hover) -> bool {
    h.open || h.field != Field::None
}

/// A mouse-down at `at` (None when its place cannot be read): true when it
/// closes the panel. Anywhere off the visible shape counts, the transparent
/// rest of the window included; a click whose place is unknown counts too,
/// so nothing can hold the panel after the person has gone elsewhere.
pub fn click_away(h: &Hover, at: Option<(f64, f64)>) -> bool {
    let on = match (at, h.region) {
        (Some((x, y)), Some(r)) => on_shape(&r, h.radius, x, y),
        _ => false,
    };
    click_watch(h) && !on
}

/// The person went elsewhere: what to close, if anything (None when the
/// panel is closed, nothing is held and the pointer is away). Wherever the
/// pointer is, the panel closes and the field lets go; it stays closed under
/// a pointer still on the shape until the pointer has left and come back.
pub fn dismiss_step(h: &mut Hover) -> Option<Field> {
    if !(h.open || h.field != Field::None || h.reported) {
        return None;
    }
    h.suppressed = h.suppressed || h.reported;
    h.reported = false;
    h.open = false;
    Some(std::mem::take(&mut h.field))
}

/// The field asks to hold the keyboard: only while the panel is open. False
/// when it closed in between (a click away, another app): the caller hands
/// the keyboard straight back.
pub fn hold_step(h: &mut Hover, field: Field) -> bool {
    if !h.open {
        return false;
    }
    h.field = field;
    true
}

/// The field lets go of the keyboard: what held it, once.
pub fn release_step(h: &mut Hover) -> Option<Field> {
    let was = std::mem::take(&mut h.field);
    (was != Field::None).then_some(was)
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
    feel(app, if on { Haptic::HoverOn } else { Haptic::HoverOff });
}

/* ------------------------------------------------------------- haptics */

/// Hover taps closer together than this are skipped, so a pointer slipping
/// along the edge never buzzes. Listening and results always play.
const HOVER_TAP_GAP: Duration = Duration::from_millis(140);
static LAST_TAP: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_TRACE: Mutex<String> = Mutex::new(String::new());

/// The moment a change of what the notch shows is felt as, if any: Flow
/// starting to listen, or an answer appearing (Done or Stopped). Pure, so
/// the rules are tested.
pub fn trace_haptic(previous: &str, next: &str) -> Option<Haptic> {
    let listening = |t: &str| t.starts_with("wings (listening)");
    if next.contains("(result") && !previous.contains("(result") {
        return Some(if next.contains("stopped") { Haptic::Stopped } else { Haptic::Done });
    }
    (listening(next) && !listening(previous)).then_some(Haptic::Listening)
}

/// Whether a tap may play now: hover taps are spaced, every other moment plays.
pub fn tap_allowed(haptic: Haptic, last: Option<Instant>, now: Instant) -> bool {
    let hover = matches!(haptic, Haptic::HoverOn | Haptic::HoverOff);
    !hover || last.is_none_or(|t| now.duration_since(t) >= HOVER_TAP_GAP)
}

/// The person allowed a request (a click or Tab): a short tap, when the setting is on.
pub(crate) fn feel_allowed(app: &AppHandle) {
    feel(app, Haptic::Allowed);
}

/// Flow asks the person a question (agent/ask.rs): a tap as its card appears, when the setting is on.
pub(crate) fn feel_question(app: &AppHandle) {
    feel(app, Haptic::Question);
}

/// Plays a moment on the trackpad when the setting is on (Settings, Agent).
fn feel(app: &AppHandle, haptic: Haptic) {
    let on = app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().ghost.haptics);
    if !on {
        return;
    }
    let now = Instant::now();
    let mut last = lock(&LAST_TAP);
    if !tap_allowed(haptic, *last, now) {
        return;
    }
    *last = Some(now);
    drop(last);
    crate::platform::haptic(haptic);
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
    // First the window: whole before anything outside the housing is drawn.
    clip_pointer(app, at);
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

/// The person went elsewhere (a mouse-down off the shape, another app came
/// forward, another Space, the screen slept or locked, Esc caught by the
/// app): the panel closes and the field lets go of the keyboard, whatever
/// holds them and wherever the pointer is. Under a pointer still on the
/// shape it opens again only once the pointer has left and come back.
fn dismiss(app: &AppHandle, why: &str) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    let typing_why = release_reason(why);
    let field = {
        let mut h = lock(&state.hover);
        let Some(field) = dismiss_step(&mut h) else { return };
        // Under the lock, like the lookers' word, so the order is kept.
        log::info!("notch: closed ({why})");
        if field != Field::None {
            log::info!("notch: typing off ({})", typing_why);
        }
        let _ = app.emit("notch-hover", false);
        let _ = app.emit("notch-dismiss", why);
        field
    };
    hand_back(app, field, typing_why);
    sync_click_watch(app);
}

/// A mouse-down anywhere, while the panel is open or its field has the
/// keyboard (`watch_notch_clicks`): off the visible shape, it closes. The
/// click itself goes on to wherever it landed.
fn clicked(app: &AppHandle, at: Option<(f64, f64)>) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    let away = click_away(&lock(&state.hover), at);
    if away {
        dismiss(app, "clicked away");
    }
}

/// The notch panel stopped being the key window (another window took the
/// keyboard: a click in another app, FlowShip's own window, Cmd-Tab). The
/// deliberate hand-back never counts: the field has let go before it orders
/// the panel out and in.
fn lost_key(app: &AppHandle) {
    release(app, "lost the keyboard");
}

/// The field lets go of the keyboard and the page is told; the panel stays
/// open while the pointer is on it and closes as usual once it is gone.
fn release(app: &AppHandle, why: &'static str) {
    let Some(field) = typing_off(app, why) else { return };
    hand_back(app, field, why);
    let _ = app.emit("notch-release", why);
}

/// The panel's field took the keyboard (`notch_typing`, or Tell Flow in
/// `agent::agent_note_begin`). False when the panel closed in between; the
/// keyboard has then been handed straight back.
pub fn typing_on(app: &AppHandle, window: &WebviewWindow, field: Field) -> bool {
    if window.label() != LABEL {
        return true;
    }
    let Some(state) = app.try_state::<NotchState>() else { return true };
    let held = {
        let mut h = lock(&state.hover);
        let held = hold_step(&mut h, field);
        if held {
            // Taking the keyboard makes the panel take clicks too; the look below lets them through again off the shape.
            h.clicks = true;
            log::info!("notch: typing on");
        }
        held
    };
    if !held {
        let _ = crate::platform::give_back_overlay_typing(window);
        return false;
    }
    if field == Field::Ask {
        crate::escape::set_field(true);
    }
    sync_click_watch(app);
    pointer_at(app, crate::platform::pointer_location());
    true
}

/// Whether the field may ask for the keyboard now: the notch's panel must be open. Other windows (the agent overlay) always may.
pub fn may_type(app: &AppHandle, window: &WebviewWindow) -> bool {
    window.label() != LABEL || app.try_state::<NotchState>().is_none_or(|state| lock(&state.hover).open)
}

/// The field let go of the keyboard: one log line with why, the first time
/// only. What held it, or None if nothing did. The caller hands the keyboard
/// back after this, so the resign-key that causes is already nobody's.
pub fn typing_off(app: &AppHandle, why: &str) -> Option<Field> {
    let state = app.try_state::<NotchState>()?;
    let was = release_step(&mut lock(&state.hover))?;
    if was == Field::Ask {
        crate::escape::set_field(false);
    }
    log::info!("notch: typing off ({why})", why = release_reason(why));
    sync_click_watch(app);
    Some(was)
}

/// Gives the keyboard back to the app in front after the field let go: a
/// request field directly, Tell Flow through the note's own close (Flow goes on).
fn hand_back(app: &AppHandle, field: Field, why: &str) {
    match field {
        Field::None => {}
        Field::Ask => {
            crate::escape::set_field(false);
            if let Some(window) = app.get_webview_window(LABEL)
                && let Err(e) = crate::platform::give_back_overlay_typing(&window)
            {
                log::warn!("notch: could not give the keyboard back: {e}");
            }
        }
        Field::Note => crate::agent::close_note_why(app, why),
    }
}

/// Esc caught by the app (it had Esc for Flow) while the field has the keyboard: the panel closes and the keyboard goes back.
pub fn escape(app: &AppHandle) {
    dismiss(app, "Esc");
}

/// Starts or stops the mouse-down watch to match the latest state, on the
/// main thread, reading the state when it runs (like `sync_clicks`), so
/// requests from several threads can never leave it in the wrong state.
fn sync_click_watch(app: &AppHandle) {
    let handle = app.clone();
    let posted = app.run_on_main_thread(move || {
        let Some(state) = handle.try_state::<NotchState>() else { return };
        let want = click_watch(&lock(&state.hover));
        if state.clicks_watched.swap(want, Ordering::SeqCst) == want {
            return;
        }
        let heard = handle.clone();
        crate::platform::watch_notch_clicks(want.then(|| Box::new(move |at: Option<(f64, f64)>| clicked(&heard, at)) as crate::platform::ClickHandler));
    });
    if let Err(e) = posted {
        log::warn!("notch: could not reach the main thread for the click watch: {e}");
    }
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
/// A listening wing: the voice's mode icon and its label ("Dictating", "Flow", "Editing").
const MODE_WING: f64 = 80.0;
const CARD_BODY: f64 = 80.0;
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
        // The widest wings: listening, with the mode's label.
        1 => (gap + MODE_WING * 2.0, band),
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
    // The panel losing the keyboard ends typing, however it lost it.
    let resigned = app.clone();
    if let Err(e) = crate::platform::on_notch_resign_key(&window, Box::new(move || lost_key(&resigned))) {
        log::warn!("notch: could not hear the panel losing the keyboard: {e}");
    }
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
    // An app holds this Mac in a controlled session: shown when that is over (`set_allowed`).
    if !crate::restricted::may_show() {
        state.away.store(true, Ordering::SeqCst);
        return;
    }
    if state.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(e) = crate::platform::show_overlay(window) {
        state.shown.store(false, Ordering::SeqCst);
        log::warn!("notch: could not show the window: {e}");
    }
}

/// A controlled session (`crate::restricted`) began, and the notch goes off the screen, or it is over and the notch
/// comes back, without taking the keyboard.
pub fn set_allowed(app: &AppHandle, on: bool) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if on {
        if state.away.swap(false, Ordering::SeqCst) {
            show_once(app, &window);
        }
        return;
    }
    dismiss(app, "a controlled session");
    if state.shown.swap(false, Ordering::SeqCst) {
        state.away.store(true, Ordering::SeqCst);
        if let Err(e) = crate::platform::hide_overlay(&window) {
            log::warn!("notch: could not take the window off the screen: {e}");
        }
    }
}

/// A button beside a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    /// The Kill Switch.
    Kill,
    /// Opens this System Settings pane (`commands::settings_pane`'s names).
    Pane(&'static str),
}

/// One short line on the notch for `ms`, also while Flow is idle, with a button when there is something to do. Where the
/// notch is not on screen (Windows, a controlled session) the popup says it.
pub fn notice(app: &AppHandle, text: &str, ms: u64, action: Option<NoticeAction>) {
    let on_screen = app.try_state::<NotchState>().is_some_and(|s| s.shown.load(Ordering::SeqCst));
    if on_screen {
        let (action, pane) = match action {
            None => (None, None),
            Some(NoticeAction::Kill) => (Some("kill"), None),
            Some(NoticeAction::Pane(pane)) => (Some("pane"), Some(pane)),
        };
        let _ = app.emit("notch-notice", serde_json::json!({ "text": text, "ms": ms, "action": action, "pane": pane }));
    } else if let Some(state) = app.try_state::<crate::state::AppState>() {
        state.bubble.finish(crate::bubble::BubbleState::Cancelled, Some(text.to_string()), Duration::from_millis(ms.min(6_000)));
    }
}

/// A display was added, removed or rearranged: the window takes the new
/// screen's frame (if it differs) and the page measures again.
fn screens_changed(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(screen) = tauri::async_runtime::spawn_blocking(crate::platform::notch_screen).await.ok().flatten() else { return };
        let state = app.state::<NotchState>();
        *lock(&state.screen) = Some(screen);
        if let Some(window) = app.get_webview_window(LABEL) {
            // Whole at the new place, on the main thread like every clip change; the page says when it is idle again.
            let full = surface_frame(&screen);
            let whole = app.clone();
            crate::platform::on_main(Duration::from_millis(300), move || {
                let Some(state) = whole.try_state::<NotchState>() else { return };
                let Some(window) = whole.get_webview_window(LABEL) else { return };
                let mut clip = lock(&state.clip);
                if clip.clipped || clip.page_idle {
                    if let Err(e) = crate::platform::clip_overlay(&window, (full.x, full.y, full.width, full.height), None) {
                        log::warn!("notch: could not restore the window: {e}");
                    }
                    *clip = Clip::default();
                    drop(clip);
                    let _ = whole.emit("notch-clip", false);
                }
            });
            place(&window, full);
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

/// The page shows the idle shape and its motion has settled (true), or is about to draw anything else (false).
/// Idle: the window shrinks to the camera housing while the pointer is away. Anything else: the window is whole
/// before this returns, so the page's next frame is drawn in all of it. Returns whether the window is clipped.
#[tauri::command]
pub fn notch_idle(app: AppHandle, idle: bool) -> bool {
    let Some(state) = app.try_state::<NotchState>() else { return false };
    lock(&state.clip).page_idle = idle;
    set_clip(&app)
}

/// The notch page is idle and settled, and its window shows only the notch (`flowship --transition-test`).
pub fn idle_now(app: &AppHandle) -> Option<(bool, bool)> {
    let state = app.try_state::<NotchState>()?;
    app.get_webview_window(LABEL)?;
    let clip = *lock(&state.clip);
    Some((clip.page_idle, clip.clipped))
}

/// One line from the page for the log: what the notch shows changed. With
/// the pointer's own lines, every open and close can be counted.
#[tauri::command]
pub fn notch_trace(app: AppHandle, line: String) {
    let line: String = line.chars().filter(|c| !c.is_control()).take(TRACE_CHARS).collect();
    log::info!("notch: shows {line}");
    let previous = std::mem::replace(&mut *lock(&LAST_TRACE), line.clone());
    if let Some(haptic) = trace_haptic(&previous, &line) {
        feel(&app, haptic);
    }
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
/// back to the app in front. False where it cannot take typing, and when the
/// panel closed before the keyboard came (a click away while it was asked
/// for): then nothing holds it. `why` the field let go: Esc, sent or closed.
#[tauri::command]
pub fn notch_typing(app: AppHandle, on: bool, why: Option<String>) -> Result<bool, String> {
    let window = app.get_webview_window(LABEL).ok_or("The notch is not on screen.")?;
    if on {
        if !may_type(&app, &window) {
            return Ok(false);
        }
        let typing = crate::platform::set_overlay_typing(&window, true).map_err(|e| e.to_string())?;
        return Ok(typing && typing_on(&app, &window, Field::Ask));
    }
    // Let go first: the resign-key the hand-back causes is then nobody's, not the person leaving.
    typing_off(&app, why.as_deref().unwrap_or("closed"));
    crate::platform::give_back_overlay_typing(&window).map(|()| true).map_err(|e| e.to_string())
}

/// The page's panel opened or closed: the mouse-down watch runs only while
/// it is open or its field has the keyboard.
#[tauri::command]
pub fn notch_open(app: AppHandle, open: bool) {
    let Some(state) = app.try_state::<NotchState>() else { return };
    lock(&state.hover).open = open;
    sync_click_watch(&app);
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
        typing_off(&app, "sent");
        let _ = crate::platform::give_back_overlay_typing(&window);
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

    #[test]
    fn haptics_mark_listening_and_each_answer_once() {
        assert_eq!(trace_haptic("idle", "wings (listening)"), Some(Haptic::Listening));
        assert_eq!(trace_haptic("wings (listening)", "wings (listening)"), None);
        assert_eq!(trace_haptic("card", "card (result)"), Some(Haptic::Done));
        assert_eq!(trace_haptic("card", "card (result, stopped)"), Some(Haptic::Stopped));
        // Opening the panel over an answer already shown is not a second answer.
        assert_eq!(trace_haptic("card (result)", "open (result)"), None);
        assert_eq!(trace_haptic("open", "idle"), None);
    }

    #[test]
    fn hover_taps_are_spaced_and_results_always_play() {
        let t0 = Instant::now();
        assert!(tap_allowed(Haptic::HoverOn, None, t0));
        assert!(!tap_allowed(Haptic::HoverOff, Some(t0), t0 + Duration::from_millis(60)));
        assert!(tap_allowed(Haptic::HoverOff, Some(t0), t0 + HOVER_TAP_GAP));
        assert!(tap_allowed(Haptic::Done, Some(t0), t0 + Duration::from_millis(10)));
    }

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
    fn at_idle_the_window_shows_only_the_camera_housing_and_is_whole_for_anything_else() {
        let housing = clip_rect(&SAMPLE);
        assert_eq!(housing, Rect { x: 663.0, y: 0.0, width: 186.0, height: 32.0 }, "the housing rounded out to whole points");
        // The idle shape the page draws is inside it, so nothing drawn at idle is cut.
        let (w, h) = shape_bounds(&SAMPLE, 0, false);
        let centre = 663.5 + 185.0 / 2.0;
        assert!(centre - w / 2.0 >= housing.x && centre + w / 2.0 <= housing.x + housing.width && h <= housing.height);
        // Full-screen video starts below the menu bar: the housing never overlaps it.
        assert!(housing.y + housing.height <= SAMPLE.menu_bar);
        let mbp16 = clip_rect(&MBP16);
        assert!(mbp16.width >= 180.0 && mbp16.height >= 37.5);
        // No notch: the small idle box at the top.
        let plain = clip_rect(&SAMPLE_PLAIN);
        assert!(plain.width <= 80.0 && plain.height <= 16.0 && plain.width > 0.0);
        assert!((plain.x + plain.width / 2.0 - 756.0).abs() <= 1.0);

        let idle = Clip { page_idle: true, near: false, clipped: false };
        let away = Hover::default();
        assert!(clip_wanted(&idle, &away, false));
        assert!(!clip_wanted(&Clip { page_idle: false, ..idle }, &away, false), "the page draws more than the idle shape");
        assert!(!clip_wanted(&Clip { near: true, ..idle }, &away, false), "the pointer is coming");
        assert!(!clip_wanted(&idle, &Hover { open: true, ..away }, false), "the panel is open");
        assert!(!clip_wanted(&idle, &Hover { field: Field::Ask, ..away }, false), "the field has the keyboard");
        assert!(!clip_wanted(&idle, &Hover { reported: true, ..away }, false), "the pointer is on the shape");
        assert!(!clip_wanted(&idle, &away, true), "a demo is on it");
        // Near means a little before the hover margin: the window is whole before the shape is reached.
        assert!(near_clip(&housing, Some((756.0, 50.0))) && !near_clip(&housing, Some((756.0, 60.0))));
        assert!(near_clip(&housing, Some((663.0 - NEAR_MARGIN + 1.0, 10.0))) && !near_clip(&housing, None));
    }

    #[test]
    fn the_window_is_whole_before_the_hover_is_decided_and_shrinks_only_at_the_idle_boundary() {
        let code = include_str!("notch.rs").split("#[cfg(test)]").next().unwrap();
        let at = code.split("fn pointer_at(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(at.find("clip_pointer(app, at)").unwrap() < at.find("hover_step(").unwrap());
        // The only callers of the native clip: set_clip (the idle boundary) and a display change (whole again).
        assert_eq!(code.matches("crate::platform::clip_overlay(").count(), 2);
        let set = code.split("fn set_clip(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(set.contains("crate::platform::on_main("), "one change at a time, on the main thread");
        let idle = code.split("pub fn notch_idle(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(idle.contains("set_clip(&app)"));
        let lib = include_str!("lib.rs");
        assert!(lib.contains("notch::notch_idle"));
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
            open: false,
            field: Field::None,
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

    /// The open panel with the field holding the keyboard and the pointer gone: the state the owner's log shows at 13:40 (pointer off at 27.363, never "shows idle").
    fn typing_pointer_gone() -> Hover {
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 100.0)));
        h.open = true;
        h.field = Field::Ask;
        assert_eq!(hover_step(&mut h, Some((756.0, 400.0))).0, Some(false), "the pointer left");
        h
    }

    #[test]
    fn typing_held_with_the_pointer_gone_a_click_outside_closes_and_gives_the_keyboard_back() {
        let mut h = typing_pointer_gone();
        assert!(click_watch(&h), "the click watch runs while the field has the keyboard");
        // A click on another app's window, far from the notch.
        assert!(click_away(&h, Some((300.0, 500.0))));
        assert_eq!(dismiss_step(&mut h), Some(Field::Ask), "it closes, and the keyboard goes back");
        assert_eq!(h.field, Field::None);
        assert!(!h.open && !h.reported);
        assert!(!click_watch(&h), "nothing open, nothing held: the click watch stops");
        // Tell Flow is released the same way.
        let mut h = typing_pointer_gone();
        h.field = Field::Note;
        assert!(click_away(&h, Some((1400.0, 20.0))), "a click on the menu bar beside the notch");
        assert_eq!(dismiss_step(&mut h), Some(Field::Note));
    }

    #[test]
    fn typing_held_with_the_pointer_gone_another_app_a_space_or_a_lock_closes_it() {
        // The pointer is nowhere near the notch: `dismiss` must not depend on it.
        for field in [Field::Ask, Field::Note, Field::None] {
            let mut h = typing_pointer_gone();
            h.field = field;
            assert_eq!(dismiss_step(&mut h), Some(field), "{field:?}");
            assert!(!h.open && h.field == Field::None);
            assert!(!h.suppressed, "the pointer is away: the next hover opens it as usual");
        }
        // Nothing open, nothing held, the pointer away: nothing to close and nothing to log.
        let mut h = open_hover();
        assert_eq!(dismiss_step(&mut h), None);
        // The pointer on the shape: it stays closed until the pointer has left and come back.
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 100.0)));
        h.open = true;
        assert_eq!(dismiss_step(&mut h), Some(Field::None));
        assert!(h.suppressed);
        assert_eq!(hover_step(&mut h, Some((756.0, 120.0))).0, None);
    }

    #[test]
    fn a_click_on_the_shape_does_not_close_it() {
        let mut h = typing_pointer_gone();
        for (x, y) in [(756.0, 100.0), (756.0, 2.0), (530.0, 10.0), (990.0, 200.0), (540.0, 210.0)] {
            assert!(!click_away(&h, Some((x, y))), "{x},{y} is on the panel");
        }
        assert_eq!(h.field, Field::Ask);
        // Open by hover alone (nothing typed): the same.
        h.field = Field::None;
        assert!(click_watch(&h));
        assert!(!click_away(&h, Some((756.0, 150.0))));
    }

    #[test]
    fn a_click_on_the_transparent_part_of_the_window_counts_as_outside() {
        let mut h = typing_pointer_gone();
        // The real window on the sample screen: 494 to 1018 wide, 268 tall, the panel 480 by 228 in it.
        let window = surface_frame(&SAMPLE);
        h.window = Some(window);
        // Inside the window: beside the shape, in a rounded-off lower corner, and below it in the slack.
        for (x, y) in [(window.x + 2.0, 100.0), (517.0, 227.0), (995.0, 227.0), (756.0, window.height - 0.5), (514.0, 5.0)] {
            assert!(contains(&window, x, y, 0.0), "{x},{y} is in the window");
            assert!(click_away(&h, Some((x, y))), "{x},{y} is not on the shape");
        }
        // A click whose place cannot be read closes it too: it can never hold the panel.
        assert!(click_away(&h, None));
        // With nothing open and nothing held, no click counts.
        assert!(!click_away(&open_hover(), Some((300.0, 500.0))));
    }

    #[test]
    fn losing_the_keyboard_ends_typing_once() {
        let mut h = typing_pointer_gone();
        assert_eq!(release_step(&mut h), Some(Field::Ask));
        assert_eq!(h.field, Field::None);
        assert_eq!(release_step(&mut h), None, "said once");
        // The panel stays open; the page closes it after the usual delay, the pointer being gone.
        assert!(h.open);
    }

    #[test]
    fn a_field_request_that_lands_after_a_dismissal_holds_nothing() {
        let mut h = typing_pointer_gone();
        h.field = Field::None;
        dismiss_step(&mut h);
        assert!(!hold_step(&mut h, Field::Ask), "the panel closed while the field asked for the keyboard");
        assert_eq!(h.field, Field::None);
        // Open again: it may.
        h.open = true;
        assert!(hold_step(&mut h, Field::Note));
        assert_eq!(h.field, Field::Note);
    }

    #[test]
    fn after_a_click_away_a_new_hover_opens_the_panel_as_usual() {
        let mut h = typing_pointer_gone();
        assert!(click_away(&h, Some((300.0, 500.0))));
        dismiss_step(&mut h);
        assert_eq!(hover_step(&mut h, Some((756.0, 10.0))).0, Some(true));
        // Clicked away a point beside the shape (inside the hover margin): it opens once the pointer has left and come back.
        let mut h = open_hover();
        hover_step(&mut h, Some((756.0, 100.0)));
        h.open = true;
        h.field = Field::Ask;
        hover_step(&mut h, Some((516.0 - 2.0, 100.0)));
        assert!(click_away(&h, Some((516.0 - 2.0, 100.0))));
        dismiss_step(&mut h);
        assert_eq!(hover_step(&mut h, Some((520.0, 100.0))).0, None);
        hover_step(&mut h, Some((300.0, 500.0)));
        assert_eq!(hover_step(&mut h, Some((520.0, 100.0))).0, Some(true));
    }

    #[test]
    fn the_typing_log_says_why_in_a_few_known_words_never_what_was_typed() {
        for why in ["clicked away", "lost the keyboard", "Esc", "sent", "closed"] {
            assert_eq!(release_reason(why), why);
        }
        assert_eq!(release_reason("buy milk and call mum"), "closed");
        assert_eq!(release_reason(""), "closed");
        let code = include_str!("notch.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!(code.matches("\"notch: typing on\"").count(), 1);
        assert_eq!(code.matches("\"notch: typing off ({why})\"").count(), 1);
    }

    #[test]
    fn the_deliberate_hand_back_is_never_taken_for_the_person_leaving() {
        let code = include_str!("notch.rs").split("#[cfg(test)]").next().unwrap();
        // The field is let go before the panel is ordered out and in, so the resign-key that causes is already nobody's.
        let cmd = code.split("pub fn notch_typing(").nth(1).unwrap().split("\n}\n").next().unwrap();
        let off = cmd.find("typing_off(&app").expect("notch_typing releases the field");
        let hand = cmd.rfind("give_back_overlay_typing(&window)").expect("and hands the keyboard back");
        assert!(off < hand);
        let lost = code.split("fn lost_key(").nth(1).expect("the panel losing key status is heard").split("\n}\n").next().unwrap();
        assert!(lost.contains("release(app, \"lost the keyboard\")"));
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
