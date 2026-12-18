//! The Agent overlay: a transparent window over the main screen (route
//! /overlay) that draws Flow's own pixel cursor and the screen ring. It
//! never takes focus and never moves the user's real cursor.
//!
//! On a Mac with the notch surface it is made at launch (`prewarm`) and its
//! page loaded and drawn once, see-through, so Agent mode never waits for a
//! page to load. It is on screen only while something is drawn on it (a
//! task, an action's cursor, Flow's drawings, the pointer companion, a test):
//! a window over the screen, even a see-through one that lets clicks pass,
//! stops macOS from sending a playing video straight to the display, so
//! video is composited every frame and stutters (owner, 2026-12-17: "video
//! performance ... stuttering frames"). Once nothing is drawn it waits for
//! the page's fades to end (`ORDER_OUT_AFTER`) and leaves the screen; the
//! page drew its last frame fully transparent, so ordering it in again shows
//! nothing until the page fades its elements in (Step 4,
//! components/agent-fade.ts). Elsewhere (Windows until Step 10) it is created
//! the first time a run shows it, shown while Flow works, and hidden after.
//!
//! While Flow works on a task the ring stays up from start to finish (user
//! request: "ALL while Flow is working, the borders should be there"), in
//! Watch and Ghost mode, and turns rainbow after five minutes; on a display
//! with a notch it bends around the notch. Clicks pass through to the apps
//! below everywhere except over the banner's buttons: the page reports where
//! those are, and a pointer watcher lets the window take clicks only there.
//! On a Mac the banner and Ghost mode's indicator are drawn by the notch
//! surface instead (notch.rs), so nothing here takes clicks there. Flow's
//! drawings (draw.rs) have small close buttons and a Clear all control: the
//! window takes clicks only while the pointer is inside one of those
//! (`takes_clicks`), never becomes key, and never activates FlowShip.

use super::types::{AgentVisual, Mode, Rect};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "agent-overlay";
/// A new overlay page needs a moment before it hears events.
const PAGE_LOAD: Duration = Duration::from_millis(700);
/// How often the pointer watcher checks whether the pointer is over a button.
const POINTER_POLL: Duration = Duration::from_millis(50);
/// Once nothing is drawn, the window leaves the screen this long after: the
/// page's exits (the ring, the cursor and the companion, 420 ms at most in
/// components/agent-fade.ts) have ended, so its last frame is see-through.
pub const ORDER_OUT_AFTER: Duration = Duration::from_millis(900);
/// At launch the page loads and draws once on screen, see-through, then leaves.
const WARM_FOR: Duration = Duration::from_millis(1500);

/// The 'agent-working' event (`AgentWorking` in bridge/types.ts): Flow is
/// working on a task, from its start to its end, not only during an action.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentWorking {
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    pub mode: Mode,
    /// When the work started, in milliseconds since 1970; the page counts the five minutes from it.
    pub since: u64,
    /// The run never pauses (Rogue): with Ghost, the indicator shows the warning as the run starts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rogue: bool,
}

impl AgentWorking {
    /// Flow starts working on a task in `mode`; `rogue` when it never pauses.
    pub fn start(plan_id: &str, mode: Mode, rogue: bool) -> AgentWorking {
        AgentWorking { active: true, plan_id: Some(plan_id.to_string()), mode, since: now_ms(), rogue }
    }
}

pub struct Overlay {
    app: AppHandle,
    shown: AtomicBool,
    last: Arc<Mutex<Option<AgentVisual>>>,
    /// An action (a cursor) is on screen right now.
    acting: AtomicBool,
    /// The task Flow is working on, while it works.
    working: Arc<Mutex<Option<AgentWorking>>>,
    /// The banner's buttons, in screen points, as the page last reported them.
    hits: Arc<Mutex<Vec<Rect>>>,
    /// The drawings' close buttons and Clear all, in screen points (draw.rs).
    draw_hits: Arc<Mutex<Vec<Rect>>>,
    /// The window takes clicks now (the pointer is over one of the above).
    taking: Arc<AtomicBool>,
    /// The pointer watcher runs while the overlay is shown.
    watching: Arc<AtomicBool>,
    /// Flow's pointer companion is drawn on this overlay (companion.rs): it stays up for it.
    companion: AtomicBool,
    /// A test draws on it (`flowship --fade-test`): it stays up for the test.
    testing: AtomicBool,
    /// Flow's drawings are on this overlay (draw.rs): it stays up for them.
    drawings: AtomicBool,
    /// Bumped by every reason to be on screen, so a pending order-out that is no longer wanted does nothing.
    generation: Arc<std::sync::atomic::AtomicU64>,
}

/// What keeps the overlay on screen. Pure, so the rule is tested.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    pub acting: bool,
    pub working: bool,
    pub companion: bool,
    pub drawings: bool,
    pub testing: bool,
}

impl Wants {
    /// Something is drawn on the overlay: it is on screen.
    pub fn on_screen(&self) -> bool {
        self.acting || self.working || self.companion || self.drawings || self.testing
    }
}

/// Whether the overlay takes clicks with the pointer at `at` (screen points): only inside a button
/// (the banner's, or a drawing's close button or Clear all). Everywhere else clicks pass through.
pub fn takes_clicks(hits: &[Rect], draw_hits: &[Rect], at: Option<(f64, f64)>) -> bool {
    let Some((x, y)) = at else { return false };
    hits.iter().chain(draw_hits).any(|r| x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height)
}

/// Lets the overlay take clicks or pass them through, when that changes.
fn set_taking(app: &AppHandle, taking: &AtomicBool, on: bool) {
    if taking.swap(on, Ordering::SeqCst) == on {
        return;
    }
    if let Some(window) = app.get_webview_window(LABEL)
        && let Err(e) = crate::platform::set_overlay_interactive(&window, on)
    {
        log::warn!("agent: could not change the overlay's clicks: {e}");
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The main display's frame in points (origin top-left), or a common size.
pub fn main_screen(app: &AppHandle) -> Rect {
    app.primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let scale = m.scale_factor().max(1.0);
            let (pos, size) = (m.position(), m.size());
            Rect { x: f64::from(pos.x) / scale, y: f64::from(pos.y) / scale, width: f64::from(size.width) / scale, height: f64::from(size.height) / scale }
        })
        .unwrap_or(Rect { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 })
}

impl Overlay {
    pub fn new(app: AppHandle) -> Overlay {
        Overlay {
            app,
            shown: AtomicBool::new(false),
            last: Arc::default(),
            acting: AtomicBool::new(false),
            working: Arc::default(),
            hits: Arc::default(),
            draw_hits: Arc::default(),
            taking: Arc::default(),
            watching: Arc::default(),
            companion: AtomicBool::new(false),
            testing: AtomicBool::new(false),
            drawings: AtomicBool::new(false),
            generation: Arc::default(),
        }
    }

    fn wants(&self) -> Wants {
        Wants {
            acting: self.acting.load(Ordering::SeqCst),
            working: self.is_working(),
            companion: self.companion.load(Ordering::SeqCst),
            drawings: self.drawings.load(Ordering::SeqCst),
            testing: self.testing.load(Ordering::SeqCst),
        }
    }

    /// Something is drawn now: the window is on screen (ordered in if it was not), and a pending order-out is dropped.
    fn bring_up(&self) {
        // An app holds this Mac in a controlled session: nothing of Flow's goes over it.
        if !crate::restricted::may_show() {
            return;
        }
        self.generation.fetch_add(1, Ordering::SeqCst);
        if !self.shown.swap(true, Ordering::SeqCst) {
            self.show();
        }
    }

    /// The overlay window is on screen now (`flowship --transition-test`).
    pub fn on_screen(&self) -> bool {
        self.shown.load(Ordering::SeqCst)
    }

    /// A test draws on the overlay (`flowship --fade-test`): it stays on screen until the test lets go.
    pub fn hold_for_test(&self, on: bool) {
        self.testing.store(on, Ordering::SeqCst);
        if on {
            self.bring_up();
        } else {
            self.hide();
        }
    }

    /// Sends the visual to the overlay page and shows or hides the window.
    /// Between actions the window stays up while Flow is working on a task.
    pub fn apply(&self, visual: &AgentVisual) {
        *lock(&self.last) = Some(visual.clone());
        self.acting.store(visual.active, Ordering::SeqCst);
        // Windows: every monitor has an overlay, each given the picture in its own pixels (builder-windows, W39).
        #[cfg(target_os = "windows")]
        let sent = crate::platform::windows::emit_visual(&self.app, visual);
        #[cfg(not(target_os = "windows"))]
        let sent = self.app.emit("agent-visual", visual);
        if let Err(e) = sent {
            log::warn!("agent: could not send the overlay update: {e}");
        }
        if visual.active {
            self.bring_up();
        } else {
            self.hide();
        }
    }

    /// Flow started working on a task: the ring goes up and stays until `end_work`.
    /// In Watch mode Esc stops the task the whole time, not only during an action.
    pub fn begin_work(&self, plan_id: &str, mode: Mode, rogue: bool) {
        let working = AgentWorking::start(plan_id, mode, rogue);
        *lock(&self.working) = Some(working.clone());
        if let Err(e) = self.app.emit("agent-working", &working) {
            log::warn!("agent: could not send the working state: {e}");
        }
        if mode == Mode::Watch {
            crate::escape::set_agent(true);
        }
        self.bring_up();
    }

    /// The task ended (finished, failed, or stopped).
    pub fn end_work(&self, plan_id: &str) {
        // Its drawings stay while its answer shows, then fade (draw.rs).
        super::draw::ended(&self.app, plan_id);
        let ended = {
            let mut working = lock(&self.working);
            if working.as_ref().is_some_and(|w| w.plan_id.as_deref() == Some(plan_id)) { working.take() } else { None }
        };
        let Some(ended) = ended else { return };
        // A note box still open on the overlay closes with the task.
        if crate::escape::note_open() {
            crate::agent::close_note(&self.app);
        }
        let _ = self.app.emit("agent-working", &AgentWorking { active: false, since: 0, ..ended });
        if !self.acting.load(Ordering::SeqCst) {
            crate::escape::set_agent(false);
        }
        self.hide();
    }

    /// Everything on the overlay goes now, whatever put it there (`crate::emergency`, `crate::restricted`).
    pub fn take_down(&self) {
        let task = lock(&self.working).as_ref().and_then(|w| w.plan_id.clone());
        if let Some(plan_id) = task {
            self.end_work(&plan_id);
        }
        let mode = lock(&self.last).as_ref().map(|v| v.mode).unwrap_or_default();
        self.apply(&AgentVisual::off(mode));
        crate::escape::set_agent(false);
    }

    /// Flow is working on a task right now.
    pub fn is_working(&self) -> bool {
        lock(&self.working).is_some()
    }

    /// Flow is working on a task in Watch mode, where Esc belongs to it the whole time.
    pub fn working_in_watch(&self) -> bool {
        lock(&self.working).as_ref().is_some_and(|w| w.mode == Mode::Watch)
    }

    /// Where the banner's buttons are, so clicks there reach them.
    pub fn set_hits(&self, rects: Vec<Rect>) {
        *lock(&self.hits) = rects.into_iter().filter(|r| r.width > 0.0 && r.height > 0.0).take(8).collect();
    }

    /// Where the drawings' close buttons and Clear all are (screen points); the window takes clicks
    /// there only. Decided again at once, so a button that went never leaves the window taking clicks.
    pub fn set_drawing_hits(&self, rects: Vec<Rect>) {
        *lock(&self.draw_hits) = rects.into_iter().filter(|r| r.width > 0.0 && r.height > 0.0).take(32).collect();
        self.pointer_at(crate::platform::pointer_location());
    }

    /// The pointer moved (screen points): the window takes clicks only while it is over a button.
    pub fn pointer_at(&self, at: Option<(f64, f64)>) {
        let on = self.shown.load(Ordering::SeqCst) && takes_clicks(&lock(&self.hits), &lock(&self.draw_hits), at);
        set_taking(&self.app, &self.taking, on);
    }

    /// The pointer companion came on screen or went: the overlay shows for it,
    /// and hides after it unless Flow is working or acting.
    pub fn set_companion(&self, on: bool) {
        if self.companion.swap(on, Ordering::SeqCst) == on {
            return;
        }
        if on {
            self.bring_up();
        } else {
            self.hide();
        }
    }

    /// Flow's drawings came on screen or all went: the overlay shows for them,
    /// and hides after them unless something else keeps it up.
    pub fn set_drawings(&self, on: bool) {
        if self.drawings.swap(on, Ordering::SeqCst) == on {
            return;
        }
        if on {
            self.bring_up();
        } else {
            self.hide();
        }
    }

    /// On a Mac with the notch surface: makes the overlay at launch and lets its page load and draw once on
    /// screen, see-through and click-through, then takes it off the screen until something is drawn on it. Agent
    /// mode then orders a warm window in, whose first frame is already the see-through page (Step 4).
    pub fn prewarm(&self) {
        if !cfg!(target_os = "macos") || self.app.get_webview_window(crate::notch::LABEL).is_none() {
            return;
        }
        self.bring_up();
        self.order_out_later(WARM_FOR);
        log::info!("agent: the overlay is made and warm; it is on screen only while Flow draws on it");
    }

    fn hide(&self) {
        if self.wants().on_screen() || !self.shown.load(Ordering::SeqCst) {
            return;
        }
        // On a Mac the page fades its elements out first; elsewhere the window goes at once, as before.
        if cfg!(target_os = "macos") {
            self.order_out_later(ORDER_OUT_AFTER);
        } else {
            self.order_out(self.generation.load(Ordering::SeqCst));
        }
    }

    /// Takes the window off the screen after `after`, unless something is drawn on it by then.
    fn order_out_later(&self, after: Duration) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(after).await;
            if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
                agent.overlay_order_out(generation);
            }
        });
    }

    /// The window leaves the screen, if nothing was drawn on it since `generation` was taken.
    pub fn order_out(&self, generation: u64) {
        if self.generation.load(Ordering::SeqCst) != generation || self.wants().on_screen() {
            return;
        }
        if !self.shown.swap(false, Ordering::SeqCst) {
            return;
        }
        self.watching.store(false, Ordering::SeqCst);
        // Off the screen it takes no clicks, and comes back taking none.
        set_taking(&self.app, &self.taking, false);
        if let Some(window) = self.app.get_webview_window(LABEL)
            && let Err(e) = crate::platform::hide_overlay(&window)
        {
            log::warn!("agent: could not hide the overlay: {e}");
        }
        #[cfg(target_os = "windows")]
        crate::platform::windows::hide_other_overlays(&self.app);
    }

    /// While the overlay is up, lets it take clicks only while the pointer is over a button.
    fn watch_pointer(&self) {
        // With the notch surface nothing on the overlay takes clicks: no need to watch.
        if self.app.get_webview_window(crate::notch::LABEL).is_some() {
            return;
        }
        if self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let app = self.app.clone();
        let hits = self.hits.clone();
        let draw_hits = self.draw_hits.clone();
        let taking = self.taking.clone();
        let watching = self.watching.clone();
        let spawned = std::thread::Builder::new().name("overlay-pointer".into()).spawn(move || {
            while watching.load(Ordering::SeqCst) {
                std::thread::sleep(POINTER_POLL);
                let over = takes_clicks(&lock(&hits), &lock(&draw_hits), crate::platform::pointer_location());
                set_taking(&app, &taking, over);
            }
            set_taking(&app, &taking, false);
        });
        if let Err(e) = spawned {
            self.watching.store(false, Ordering::SeqCst);
            log::warn!("agent: could not watch the pointer for the overlay: {e}");
        }
    }

    fn show(&self) {
        let screen = main_screen(&self.app);
        let window = match self.app.get_webview_window(LABEL) {
            Some(w) => w,
            None => match self.create(screen) {
                Ok(w) => w,
                Err(e) => {
                    log::warn!("agent: could not create the overlay: {e}");
                    return;
                }
            },
        };
        let _ = window.set_position(LogicalPosition::new(screen.x, screen.y));
        let _ = window.set_size(LogicalSize::new(screen.width, screen.height));
        if let Err(e) = crate::platform::show_overlay(&window) {
            log::warn!("agent: could not show the overlay: {e}");
        }
        // Windows: an overlay over every other monitor too, so a target there gets Flow's cursor (builder-windows, W39).
        #[cfg(target_os = "windows")]
        {
            let working = self.working.clone();
            crate::platform::windows::show_other_overlays(&self.app, Box::new(move || lock(&working).clone().and_then(|w| serde_json::to_value(w).ok())));
        }
        self.watch_pointer();
    }

    fn create(&self, screen: Rect) -> tauri::Result<WebviewWindow> {
        // On a Mac the banner and Ghost mode's indicator live in the notch (notch.rs); the page is told so.
        let page = if self.app.get_webview_window(crate::notch::LABEL).is_some() { "index.html#/overlay?surface=notch" } else { "index.html#/overlay" };
        let window = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App(page.into()))
            .title(self.app.package_info().name.clone())
            .position(screen.x, screen.y)
            .inner_size(screen.width, screen.height)
            // transparent() first: later calls decide focus.
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(false)
            .focusable(false)
            // The panel never becomes key, so every click is a first click: the banner's buttons need it.
            .accept_first_mouse(true)
            .visible(false)
            .background_throttling(crate::ui::OVERLAY_THROTTLING)
            .build()?;
        // Click-through and above full-screen apps.
        if let Err(e) = crate::platform::make_overlay(&window, false) {
            log::warn!("agent: could not make the overlay click-through: {e}");
        }
        // A display added, removed or rearranged while the overlay is up: it covers the main display again.
        let refit = self.app.clone();
        crate::platform::on_screens_changed(Box::new(move || {
            let app = refit.clone();
            tauri::async_runtime::spawn(async move {
                let Some(window) = app.get_webview_window(LABEL) else { return };
                if !window.is_visible().unwrap_or(false) {
                    return;
                }
                let screen = main_screen(&app);
                let _ = window.set_position(LogicalPosition::new(screen.x, screen.y));
                let _ = window.set_size(LogicalSize::new(screen.width, screen.height));
            });
        }));
        // The page cannot hear the first update; send the latest one again once it has loaded.
        let app = self.app.clone();
        let last = self.last.clone();
        let working = self.working.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(PAGE_LOAD).await;
            resend(&app, &last, &working);
        });
        Ok(window)
    }

    /// The overlay's page was loaded again (macOS ended its process): it gets what it shows again,
    /// but Flow's drawings go (they never outlive the overlay that showed them).
    pub fn page_loaded(&self) {
        resend(&self.app, &self.last, &self.working);
        super::draw::clear(&self.app, "the overlay restarted");
    }
}

/// The latest picture and the task Flow is working on, for a page that has just loaded.
fn resend(app: &AppHandle, last: &Mutex<Option<AgentVisual>>, working: &Mutex<Option<AgentWorking>>) {
    let latest = lock(last).clone();
    if let Some(visual) = latest.filter(|v| v.active) {
        let _ = app.emit("agent-visual", &visual);
    }
    let work = lock(working).clone();
    if let Some(work) = work {
        let _ = app.emit("agent-working", &work);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_reach_the_overlay_only_inside_a_button() {
        let close = Rect { x: 100.0, y: 100.0, width: 22.0, height: 22.0 };
        let clear_all = Rect { x: 700.0, y: 900.0, width: 96.0, height: 28.0 };
        assert!(takes_clicks(&[], &[close, clear_all], Some((111.0, 111.0))), "inside a close button");
        assert!(takes_clicks(&[], &[close, clear_all], Some((750.0, 910.0))), "inside Clear all");
        assert!(!takes_clicks(&[], &[close, clear_all], Some((99.0, 111.0))), "just outside: the click passes through");
        assert!(!takes_clicks(&[], &[close, clear_all], Some((400.0, 400.0))), "anywhere else: passes through");
        assert!(!takes_clicks(&[], &[close], None), "no pointer: passes through");
        assert!(!takes_clicks(&[], &[], Some((111.0, 111.0))), "the buttons went: nothing takes clicks");
        assert!(takes_clicks(&[close], &[], Some((111.0, 111.0))), "the banner's buttons still work");
        // The window gives up clicks when it leaves the screen.
        let code = include_str!("overlay.rs");
        assert!(code.split("pub fn order_out(").nth(1).unwrap().split("\n    }\n").next().unwrap().contains("set_taking(&self.app, &self.taking, false)"));
    }

    #[test]
    fn the_overlay_is_on_screen_only_while_something_is_drawn_on_it() {
        assert!(!Wants::default().on_screen(), "idle: off the screen, so video goes straight to the display");
        for w in [
            Wants { acting: true, ..Wants::default() },
            Wants { working: true, ..Wants::default() },
            Wants { companion: true, ..Wants::default() },
            Wants { drawings: true, ..Wants::default() },
            Wants { testing: true, ..Wants::default() },
        ] {
            assert!(w.on_screen(), "{w:?}");
        }
    }

    #[test]
    fn the_overlay_leaves_the_screen_after_its_fades_and_is_never_kept_up_at_idle() {
        let code = include_str!("overlay.rs").split("#[cfg(test)]").next().unwrap_or_default().to_string();
        assert!(!code.contains("keep_up"), "nothing keeps the window up while nothing is drawn");
        // Longer than the longest exit on the page (agent-fade.ts EXIT and the ring's), so its last frame is see-through.
        assert!(ORDER_OUT_AFTER >= Duration::from_millis(600) && ORDER_OUT_AFTER <= Duration::from_millis(1200));
        // Every way onto the screen goes through bring_up, which drops a pending order-out.
        assert_eq!(code.matches("self.show();").count(), 1);
        assert!(code.split("fn bring_up(").nth(1).unwrap().split("\n    }\n").next().unwrap().contains("self.show();"));
    }
}
