//! FlowShip's windows: the bubble overlay (created at launch, hidden), the
//! main window and the onboarding window (created on demand).
//!
//! Windows are created from async tasks, never from menu or command handlers
//! on the main thread (on Windows that can deadlock, see wry issue 583).

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const ONBOARDING: &str = "onboarding";

/// Creates the hidden, non-activating bubble panel.
pub fn create_bubble(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(existing) = app.get_webview_window(crate::bubble::LABEL) {
        return Ok(existing);
    }
    let window = WebviewWindowBuilder::new(app, crate::bubble::LABEL, WebviewUrl::App("index.html#/bubble".into()))
        .title(app.package_info().name.clone())
        .inner_size(crate::bubble::WIDTH, crate::bubble::HEIGHT)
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
        .accept_first_mouse(true)
        .visible(false)
        .build()?;
    if let Err(e) = crate::platform::make_overlay(&window, true) {
        log::warn!("could not turn the bubble into an overlay: {e}");
    }
    Ok(window)
}

/// Shows the main window, creating it if needed. Safe from any thread.
pub fn show_main(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = show_main_now(&app) {
            log::warn!("could not open the main window: {e}");
        }
    });
}

fn show_main_now(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = match app.get_webview_window(MAIN) {
        Some(w) => w,
        None => WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html#/".into()))
            .title(app.package_info().name.clone())
            .inner_size(980.0, 660.0)
            .min_inner_size(760.0, 520.0)
            .resizable(true)
            .maximizable(true)
            .center()
            .visible(true)
            .build()?,
    };
    focus(&window);
    Ok(window)
}

/// Shows onboarding (first launch), creating it if needed.
pub fn show_onboarding(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let window = match app.get_webview_window(ONBOARDING) {
            Some(w) => Ok(w),
            None => WebviewWindowBuilder::new(&app, ONBOARDING, WebviewUrl::App("index.html#/onboarding".into()))
                .title(format!("Welcome to {}", app.package_info().name))
                .inner_size(760.0, 600.0)
                // Resizable, so the green button and Control-Command-F take it full screen too.
                .resizable(true)
                .maximizable(true)
                .min_inner_size(760.0, 560.0)
                .center()
                .visible(true)
                .build(),
        };
        match window {
            Ok(w) => focus(&w),
            Err(e) => log::warn!("could not open onboarding: {e}"),
        }
    });
}

/// Closes onboarding and opens the main window.
pub fn finish_onboarding(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window(ONBOARDING)
            && let Err(e) = w.close()
        {
            log::debug!("could not close onboarding: {e}");
        }
        if let Err(e) = show_main_now(&app) {
            log::warn!("could not open the main window: {e}");
        }
    });
}

fn focus(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}
