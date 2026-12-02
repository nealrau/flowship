//! The Agent overlay: a transparent, click-through window over the main
//! screen (route /overlay) that draws Flow's own pixel cursor and, in Watch
//! mode, the screen ring. It is created the first time a run shows it, shown
//! while a run is active, and hidden after. It never takes focus and never
//! moves the user's real cursor.

use super::types::{AgentVisual, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "agent-overlay";
/// A new overlay page needs a moment before it hears events.
const PAGE_LOAD: Duration = Duration::from_millis(700);

pub struct Overlay {
    app: AppHandle,
    shown: AtomicBool,
    last: Arc<Mutex<Option<AgentVisual>>>,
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
        Overlay { app, shown: AtomicBool::new(false), last: Arc::default() }
    }

    /// Sends the visual to the overlay page and shows or hides the window.
    pub fn apply(&self, visual: &AgentVisual) {
        if let Ok(mut last) = self.last.lock() {
            *last = Some(visual.clone());
        }
        if let Err(e) = self.app.emit("agent-visual", visual) {
            log::warn!("agent: could not send the overlay update: {e}");
        }
        if visual.active {
            if !self.shown.swap(true, Ordering::SeqCst) {
                self.show();
            }
        } else if self.shown.swap(false, Ordering::SeqCst)
            && let Some(window) = self.app.get_webview_window(LABEL)
            && let Err(e) = crate::platform::hide_overlay(&window)
        {
            log::warn!("agent: could not hide the overlay: {e}");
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
    }

    fn create(&self, screen: Rect) -> tauri::Result<WebviewWindow> {
        let window = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::App("index.html#/overlay".into()))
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
            .visible(false)
            .build()?;
        // Click-through and above full-screen apps.
        if let Err(e) = crate::platform::make_overlay(&window, false) {
            log::warn!("agent: could not make the overlay click-through: {e}");
        }
        // The page cannot hear the first update; send the latest one again once it has loaded.
        let app = self.app.clone();
        let last = self.last.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(PAGE_LOAD).await;
            let latest = last.lock().ok().and_then(|l| l.clone());
            if let Some(visual) = latest.filter(|v| v.active) {
                let _ = app.emit("agent-visual", &visual);
            }
        });
        Ok(window)
    }
}
