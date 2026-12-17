//! The Agent overlay: a transparent window over the main screen (route
//! /overlay) that draws Flow's own pixel cursor and the screen ring. It
//! never takes focus and never moves the user's real cursor.
//!
//! On a Mac with the notch surface it is made and put on screen at launch
//! (`prewarm`), see-through, and never taken down: Agent mode fades its
//! elements in and out on the page (Step 4, components/agent-fade.ts), so
//! the first frame of an entrance is never a window being ordered in or a
//! page loading. Elsewhere (Windows until Step 10) it is created the first
//! time a run shows it, shown while Flow works, and hidden after.
//!
//! While Flow works on a task the ring stays up from start to finish (user
//! request: "ALL while Flow is working, the borders should be there"), in
//! Watch and Ghost mode, and turns rainbow after five minutes; on a display
//! with a notch it bends around the notch. Clicks pass through to the apps
//! below everywhere except over the banner's buttons: the page reports where
//! those are, and a pointer watcher lets the window take clicks only there.
//! On a Mac the banner and Ghost mode's indicator are drawn by the notch
//! surface instead (notch.rs), so nothing here takes clicks there.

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
    /// The pointer watcher runs while the overlay is shown.
    watching: Arc<AtomicBool>,
    /// Flow's pointer companion is drawn on this overlay (companion.rs): it stays up for it.
    companion: AtomicBool,
    /// Made and shown at launch, and never hidden (`prewarm`): the page fades what it draws.
    keep_up: AtomicBool,
    /// Flow's drawings are on this overlay (draw.rs): it stays up for them.
    drawings: AtomicBool,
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
            watching: Arc::default(),
            companion: AtomicBool::new(false),
            keep_up: AtomicBool::new(false),
            drawings: AtomicBool::new(false),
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
            if !self.shown.swap(true, Ordering::SeqCst) {
                self.show();
            }
        } else if !self.is_working() {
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
        if !self.shown.swap(true, Ordering::SeqCst) {
            self.show();
        }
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
            self.hide();
        }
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

    /// The pointer companion came on screen or went: the overlay shows for it,
    /// and hides after it unless Flow is working or acting.
    pub fn set_companion(&self, on: bool) {
        if self.companion.swap(on, Ordering::SeqCst) == on {
            return;
        }
        if on {
            if !self.shown.swap(true, Ordering::SeqCst) {
                self.show();
            }
        } else if !self.is_working() && !self.acting.load(Ordering::SeqCst) {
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
            if !self.shown.swap(true, Ordering::SeqCst) {
                self.show();
            }
        } else if !self.is_working() && !self.acting.load(Ordering::SeqCst) {
            self.hide();
        }
    }

    /// On a Mac with the notch surface: makes the overlay and puts it on screen now, see-through and
    /// click-through, and keeps it there. Agent mode then only fades what its page draws (Step 4).
    /// The cost: one transparent window and its page, idle between runs.
    pub fn prewarm(&self) {
        if !cfg!(target_os = "macos") || self.app.get_webview_window(crate::notch::LABEL).is_none() {
            return;
        }
        self.keep_up.store(true, Ordering::SeqCst);
        if !self.shown.swap(true, Ordering::SeqCst) {
            self.show();
        }
        log::info!("agent: the overlay is up and see-through, ready for Agent mode");
    }

    fn hide(&self) {
        // The companion or Flow's drawings still show here.
        if self.companion.load(Ordering::SeqCst) || self.drawings.load(Ordering::SeqCst) {
            return;
        }
        // Kept up (`prewarm`): the page fades its elements out; the window stays.
        if self.keep_up.load(Ordering::SeqCst) {
            return;
        }
        if !self.shown.swap(false, Ordering::SeqCst) {
            return;
        }
        self.watching.store(false, Ordering::SeqCst);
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
        let watching = self.watching.clone();
        let spawned = std::thread::Builder::new().name("overlay-pointer".into()).spawn(move || {
            let mut inside = false;
            let set = |on: bool| {
                if let Some(window) = app.get_webview_window(LABEL)
                    && let Err(e) = crate::platform::set_overlay_interactive(&window, on)
                {
                    log::warn!("agent: could not change the overlay's clicks: {e}");
                }
            };
            while watching.load(Ordering::SeqCst) {
                std::thread::sleep(POINTER_POLL);
                let over = crate::platform::pointer_location().is_some_and(|(x, y)| lock(&hits).iter().any(|r| x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height));
                if over != inside {
                    inside = over;
                    set(over);
                }
            }
            if inside {
                set(false);
            }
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

    /// The overlay's page was loaded again (macOS ended its process): it gets what it shows again.
    pub fn page_loaded(&self) {
        resend(&self.app, &self.last, &self.working);
        super::draw::resend(&self.app);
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
