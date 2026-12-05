//! The floating speech bubble (Windows, experimental, untested on hardware).
//!
//! `make_overlay` first sets the flags tao tracks itself (focusable off,
//! always on top, skip taskbar, ignore cursor events unless `interactive`),
//! because tao rewrites the whole extended style from its own flags whenever
//! any of them changes. It then applies `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW |
//! WS_EX_TOPMOST` (plus `WS_EX_TRANSPARENT | WS_EX_LAYERED` when not
//! interactive) to the HWND directly, and re-applies them on every show, since
//! tao has no flag for `WS_EX_TOOLWINDOW`.
//!
//! `show_overlay` uses `ShowWindow(SW_SHOWNOACTIVATE)` (never `SW_SHOW`, which
//! activates) and moves the window to the top of the topmost band;
//! `hide_overlay` uses `SW_HIDE`. Call `make_overlay` while the bubble is
//! hidden: tao believes the window is hidden after a raw show, and any later
//! tao flag change would hide it again.
//!
//! `bubble_position` takes the work area (excluding the taskbar) of the
//! monitor under the cursor (`MonitorFromPoint` + `GetMonitorInfoW`, physical
//! pixels) and divides by that monitor's scale (`GetDpiForMonitor` / 96) to
//! return logical coordinates. Tauri converts a `LogicalPosition` with the
//! scale of the monitor the window is on, so when monitors have different
//! scales, move the window there first or multiply by the target monitor's
//! scale and use a `PhysicalPosition`.
//!
//! Flow's cursor overlay (`agent::overlay`) covers the main monitor and draws
//! in that monitor's logical pixels, like the page's click areas. The
//! see-and-act layer, the front window frame and the pointer work in physical
//! pixels of the virtual screen on Windows; `to_overlay_space` converts them at
//! the overlay's boundary (`geometry::to_overlay`), and `pointer_location`
//! answers in the overlay's space, as the contract says.
//!
//! Every other monitor gets an overlay window of its own (W39): `agent-overlay-m<n>`,
//! loading `#/overlay?screen=m<n>`, placed in physical pixels over its monitor and
//! always click-through (the banner and its clicks stay on the main one).
//! `emit_visual` hands each one the picture in its own logical pixels
//! (`geometry::between_overlays`), marked with its `screen`, so a target on a
//! second monitor gets Flow's cursor there, at that monitor's own scaling. The
//! ring follows 'agent-working', which every overlay hears.

use std::sync::Mutex;
use std::time::Duration;

use ::windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use ::windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use ::windows::core::BOOL;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

use crate::agent::{AgentVisual, Rect};
use ::windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetWindowLongW, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongW, SetWindowPos,
    ShowWindow, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use super::super::PlatformError;
use super::geometry::{
    BUBBLE_GAP, INDICATOR_GAP, Monitor, QUEUE_GAP, between_overlays, convert_picture, other_monitors, to_overlay, work_area_bottom_centre, work_area_right_edge, work_area_top_centre,
};

/// Windows made into overlays: (HWND value, interactive).
static OVERLAYS: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());

/// An HWND that may cross to the main thread (only its value is sent; it is
/// used on the thread that owns the window).
#[derive(Clone, Copy)]
struct WindowHandle(isize);

impl WindowHandle {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut std::ffi::c_void)
    }
}

fn window_handle(window: &tauri::WebviewWindow) -> Result<WindowHandle, PlatformError> {
    // Tauri's HWND comes from a newer `windows` crate than FlowShip's, so only
    // the raw value crosses over.
    let raw = window.hwnd().map_err(|e| PlatformError::Other(format!("no native window handle: {e}")))?;
    Ok(WindowHandle(raw.0 as isize))
}

fn interactive_for(handle: WindowHandle) -> bool {
    OVERLAYS.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(h, _)| *h == handle.0).is_some_and(|(_, interactive)| *interactive)
}

/* ------------------------------------------------------------- public API */

pub(crate) fn make_overlay(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    // Keep tao's own flags in agreement with the styles applied below.
    let _ = window.set_focusable(false);
    let _ = window.set_always_on_top(true);
    let _ = window.set_skip_taskbar(true);
    window.set_ignore_cursor_events(!interactive).map_err(|e| PlatformError::Other(format!("could not set click-through: {e}")))?;

    let handle = window_handle(window)?;
    {
        let mut overlays = OVERLAYS.lock().unwrap_or_else(|p| p.into_inner());
        overlays.retain(|(h, _)| *h != handle.0);
        overlays.push((handle.0, interactive));
    }
    window.run_on_main_thread(move || apply_styles(handle, interactive)).map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))
}

/// Lets the overlay take clicks or pass them through.
pub(crate) fn set_overlay_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    window.set_ignore_cursor_events(!interactive).map_err(|e| PlatformError::Other(format!("could not set click-through: {e}")))?;
    // tao rewrote the extended style from its own flags and dropped the tool
    // window and no-activate bits; put them back.
    let handle = window_handle(window)?;
    {
        let mut overlays = OVERLAYS.lock().unwrap_or_else(|p| p.into_inner());
        overlays.retain(|(h, _)| *h != handle.0);
        overlays.push((handle.0, interactive));
    }
    window.run_on_main_thread(move || apply_styles(handle, interactive)).map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))
}

pub(crate) fn show_overlay(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    let handle = window_handle(window)?;
    let interactive = interactive_for(handle);
    window
        .run_on_main_thread(move || {
            apply_styles(handle, interactive);
            let hwnd = handle.hwnd();
            // SAFETY: `hwnd` is the bubble's live window, used on its own thread.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        })
        .map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))
}

pub(crate) fn hide_overlay(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    let handle = window_handle(window)?;
    window
        .run_on_main_thread(move || {
            // SAFETY: `hwnd` is the bubble's live window, used on its own thread.
            let _ = unsafe { ShowWindow(handle.hwnd(), SW_HIDE) };
        })
        .map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))
}

pub(crate) fn bubble_position(width: f64, height: f64) -> (f64, f64) {
    let Some((work, scale)) = monitor_at(cursor()) else { return (0.0, 0.0) };
    work_area_bottom_centre(work, scale, width, height, BUBBLE_GAP)
}

/// Top centre of the work area of the monitor under the pointer, for Flow's
/// indicator (PC displays have no notch to sit beside), as a logical top-left
/// corner. The window itself belongs to the Ghost mode work.
#[allow(dead_code)]
pub(crate) fn indicator_position(width: f64, height: f64) -> (f64, f64) {
    let Some((work, scale)) = monitor_at(cursor()) else { return (0.0, 0.0) };
    work_area_top_centre(work, scale, width, height, INDICATOR_GAP)
}

/// Top right of the work area of the monitor under the pointer, for the
/// approval queue along the right edge, as a logical top-left corner.
#[allow(dead_code)]
pub(crate) fn queue_position(width: f64, height: f64) -> (f64, f64) {
    let Some((work, scale)) = monitor_at(cursor()) else { return (0.0, 0.0) };
    work_area_right_edge(work, scale, width, height, QUEUE_GAP)
}

/// Where the pointer is, in the logical pixels of the monitor Flow's cursor
/// overlay covers, from its top-left: the space the overlay page reports its
/// click areas in, so the banner's buttons take clicks where they are drawn.
pub(crate) fn pointer_location() -> Option<(f64, f64)> {
    let point = cursor()?;
    let (x, y, _, _) = to_overlay_space((f64::from(point.x), f64::from(point.y), 0.0, 0.0));
    Some((x, y))
}

/// A frame (x, y, width, height) in physical pixels of the virtual screen, the
/// see-and-act layer's space on Windows, in the logical space Flow's cursor
/// overlay draws in. A point is a frame of size 0.
pub(crate) fn to_overlay_space(frame: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let (origin, scale) = overlay_monitor();
    to_overlay(frame, origin, scale)
}

/// The monitor Flow's cursor overlay covers: the primary one, as
/// `agent::overlay::main_screen` sizes the window (Tauri's primary monitor is
/// the one at the virtual screen's origin). Its physical top-left and scale.
fn overlay_monitor() -> ((i32, i32), f64) {
    // SAFETY: plain query; MONITOR_DEFAULTTOPRIMARY always yields a monitor.
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is sized correctly with cbSize set.
    let origin = if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() { (info.rcMonitor.left, info.rcMonitor.top) } else { (0, 0) };
    (origin, scale_of(monitor))
}

fn cursor() -> Option<POINT> {
    let mut point = POINT::default();
    // SAFETY: valid out pointer.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some(point)
}

/// A monitor's scale (`GetDpiForMonitor` / 96), 1.0 when it cannot be read.
fn scale_of(monitor: HMONITOR) -> f64 {
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: valid out pointers.
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok() && dpi_x > 0 { f64::from(dpi_x) / 96.0 } else { 1.0 }
}

/// The work area (physical pixels: left, top, right, bottom) and scale of the
/// monitor nearest `point` (the primary monitor's origin without one).
fn monitor_at(point: Option<POINT>) -> Option<((i32, i32, i32, i32), f64)> {
    let point = point.unwrap_or_default();
    // SAFETY: plain queries; MONITOR_DEFAULTTONEAREST always yields a monitor.
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is sized correctly with cbSize set.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let work = info.rcWork;
    Some(((work.left, work.top, work.right, work.bottom), scale_of(monitor)))
}

/* ------------------------------------------------- one overlay per monitor */

/// The other monitors' overlay windows are this prefix and their index.
const OTHER_LABEL: &str = "agent-overlay-m";
/// A new overlay page needs a moment before it hears events (as `agent::overlay`'s).
const PAGE_LOAD: Duration = Duration::from_millis(700);
/// The latest picture, in the main overlay's space, for an overlay page that loads after it was sent.
static LATEST: Mutex<Option<AgentVisual>> = Mutex::new(None);

/// What the working state is now, as the 'agent-working' event carries it, for a page that loads late.
pub(crate) type WorkingNow = Box<dyn Fn() -> Option<Value> + Send + Sync>;

/// Sends Flow's picture to every overlay: the main one as it is (in its own space already), and each other
/// monitor's in that monitor's logical pixels, marked with its `screen` (the page keeps only its own).
pub(crate) fn emit_visual(app: &AppHandle, visual: &AgentVisual) -> tauri::Result<()> {
    *LATEST.lock().unwrap_or_else(|p| p.into_inner()) = Some(visual.clone());
    app.emit("agent-visual", visual)?;
    let main = overlay_monitor();
    for (index, monitor) in other_monitors(&monitors(), main.0).into_iter().enumerate() {
        if let Err(e) = emit_for(app, visual, main, monitor, index) {
            log::warn!("agent: could not send the picture to the overlay on monitor {index}: {e}");
        }
    }
    Ok(())
}

fn emit_for(app: &AppHandle, visual: &AgentVisual, main: ((i32, i32), f64), monitor: Monitor, index: usize) -> tauri::Result<()> {
    let there = ((monitor.0.0, monitor.0.1), monitor.1);
    let out = convert_visual(visual, |frame| between_overlays(frame, main, there));
    let mut value = serde_json::to_value(&out)?;
    value["screen"] = Value::String(screen_id(index));
    app.emit("agent-visual", value)
}

/// The picture with its cursor and target through `convert` (`geometry::convert_picture`, tested on the Mac).
pub(crate) fn convert_visual(visual: &AgentVisual, convert: impl Fn((f64, f64, f64, f64)) -> (f64, f64, f64, f64)) -> AgentVisual {
    let mut out = visual.clone();
    let (cursor, target) = convert_picture(out.cursor.as_ref().map(|c| (c.x, c.y)), out.target.as_ref().map(|t| (t.x, t.y, t.width, t.height)), convert);
    if let (Some(c), Some((x, y))) = (out.cursor.as_mut(), cursor) {
        (c.x, c.y) = (x, y);
    }
    out.target = target.map(|(x, y, width, height)| Rect { x, y, width, height });
    out
}

fn screen_id(index: usize) -> String {
    format!("m{index}")
}

/// Shows an overlay over every monitor other than the main one (the main one is `agent::overlay`'s),
/// creating the windows that do not exist yet; the windows of monitors that are gone are hidden.
pub(crate) fn show_other_overlays(app: &AppHandle, working: WorkingNow) {
    let main = overlay_monitor();
    let others = other_monitors(&monitors(), main.0);
    let working: std::sync::Arc<WorkingNow> = std::sync::Arc::new(working);
    for (index, (frame, _)) in others.iter().enumerate() {
        let label = format!("{OTHER_LABEL}{index}");
        let window = match app.get_webview_window(&label) {
            Some(window) => window,
            None => match create_other(app, &label, index, working.clone()) {
                Ok(window) => window,
                Err(e) => {
                    log::warn!("agent: could not create the overlay for monitor {index}: {e}");
                    continue;
                }
            },
        };
        // Physical pixels: each monitor has its own scaling, and only its own pixels place the window exactly over it.
        let _ = window.set_position(PhysicalPosition::new(frame.0, frame.1));
        let _ = window.set_size(PhysicalSize::new(u32::try_from(frame.2 - frame.0).unwrap_or(0), u32::try_from(frame.3 - frame.1).unwrap_or(0)));
        if let Err(e) = show_overlay(&window) {
            log::warn!("agent: could not show the overlay for monitor {index}: {e}");
        }
    }
    for (label, window) in app.webview_windows() {
        let gone = label.strip_prefix(OTHER_LABEL).and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| n >= others.len());
        if gone {
            let _ = hide_overlay(&window);
        }
    }
}

/// Hides every other monitor's overlay.
pub(crate) fn hide_other_overlays(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(OTHER_LABEL)
            && let Err(e) = hide_overlay(&window)
        {
            log::warn!("agent: could not hide the overlay {label}: {e}");
        }
    }
}

fn create_other(app: &AppHandle, label: &str, index: usize, working: std::sync::Arc<WorkingNow>) -> tauri::Result<tauri::WebviewWindow> {
    let url = format!("index.html#/overlay?screen={}", screen_id(index));
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(app.package_info().name.clone())
        // transparent() first: later calls decide focus.
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    // Always click-through: the banner and its buttons are on the main monitor's overlay only.
    if let Err(e) = make_overlay(&window, false) {
        log::warn!("agent: could not make the overlay for monitor {index} click-through: {e}");
    }
    // The page cannot hear what was sent before it loaded: send the latest picture and the working state again.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PAGE_LOAD).await;
        let latest = LATEST.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let main = overlay_monitor();
        if let Some(visual) = latest.filter(|v| v.active)
            && let Some(monitor) = other_monitors(&monitors(), main.0).get(index).copied()
        {
            let _ = emit_for(&app, &visual, main, monitor, index);
        }
        if let Some(work) = working() {
            let _ = app.emit("agent-working", work);
        }
    });
    Ok(window)
}

/// Every monitor: its physical frame (left, top, right, bottom) and scale.
fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn visit(monitor: HMONITOR, _dc: HDC, _clip: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec below, alive for the EnumDisplayMonitors call.
        let found = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: `info` is sized correctly with cbSize set.
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let r = info.rcMonitor;
            found.push(((r.left, r.top, r.right, r.bottom), scale_of(monitor)));
        }
        true.into()
    }
    let mut found: Vec<Monitor> = Vec::new();
    // SAFETY: the callback runs only during this call, while `found` lives.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(visit), LPARAM(&mut found as *mut _ as isize)) };
    found
}

/* ------------------------------------------------------------------ styles */

fn apply_styles(handle: WindowHandle, interactive: bool) {
    let hwnd = handle.hwnd();
    // SAFETY: reading and writing the extended style of the bubble's live window
    // on the thread that owns it.
    unsafe {
        let current = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let wanted = overlay_ex_style(current, interactive);
        if wanted != current {
            SetWindowLongW(hwnd, GWL_EXSTYLE, wanted as i32);
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/* ------------------------------------------------- pure, unit-tested logic */

/// The extended style an overlay should have, given its current one.
pub(crate) fn overlay_ex_style(current: u32, interactive: bool) -> u32 {
    let mut style = current | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
    style &= !WS_EX_APPWINDOW.0;
    let click_through = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
    if interactive { style & !click_through } else { style | click_through }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_for_click_through_and_interactive() {
        let base = 0x0000_0100; // WS_EX_WINDOWEDGE
        let passive = overlay_ex_style(base | WS_EX_APPWINDOW.0, false);
        for bit in [WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_EX_LAYERED] {
            assert_ne!(passive & bit.0, 0);
        }
        assert_eq!(passive & WS_EX_APPWINDOW.0, 0);
        assert_ne!(passive & base, 0);
        let interactive = overlay_ex_style(passive, true);
        assert_eq!(interactive & (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0), 0);
        assert_ne!(interactive & WS_EX_NOACTIVATE.0, 0);
    }
}
