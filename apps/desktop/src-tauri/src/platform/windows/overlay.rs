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

use std::sync::Mutex;

use ::windows::Win32::Foundation::{HWND, POINT};
use ::windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use ::windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetWindowLongW, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongW,
    SetWindowPos, ShowWindow, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use super::super::PlatformError;

/// Gap between the bubble's bottom edge and the taskbar, in logical pixels.
pub(crate) const BUBBLE_GAP: f64 = 8.0;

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
    let raw = window
        .hwnd()
        .map_err(|e| PlatformError::Other(format!("no native window handle: {e}")))?;
    Ok(WindowHandle(raw.0 as isize))
}

fn interactive_for(handle: WindowHandle) -> bool {
    OVERLAYS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|(h, _)| *h == handle.0)
        .is_some_and(|(_, interactive)| *interactive)
}

/* ------------------------------------------------------------- public API */

pub(crate) fn make_overlay(
    window: &tauri::WebviewWindow,
    interactive: bool,
) -> Result<(), PlatformError> {
    // Keep tao's own flags in agreement with the styles applied below.
    let _ = window.set_focusable(false);
    let _ = window.set_always_on_top(true);
    let _ = window.set_skip_taskbar(true);
    window
        .set_ignore_cursor_events(!interactive)
        .map_err(|e| PlatformError::Other(format!("could not set click-through: {e}")))?;

    let handle = window_handle(window)?;
    {
        let mut overlays = OVERLAYS.lock().unwrap_or_else(|p| p.into_inner());
        overlays.retain(|(h, _)| *h != handle.0);
        overlays.push((handle.0, interactive));
    }
    window
        .run_on_main_thread(move || apply_styles(handle, interactive))
        .map_err(|e| PlatformError::Other(format!("could not reach the main thread: {e}")))
}

/// Lets the overlay take clicks or pass them through.
pub(crate) fn set_overlay_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    window
        .set_ignore_cursor_events(!interactive)
        .map_err(|e| PlatformError::Other(format!("could not set click-through: {e}")))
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
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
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
    let mut cursor = POINT::default();
    // SAFETY: valid out pointer; on failure the origin is used.
    if unsafe { GetCursorPos(&mut cursor) }.is_err() {
        cursor = POINT::default();
    }
    // SAFETY: plain queries; MONITOR_DEFAULTTONEAREST always yields a monitor.
    let monitor = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is sized correctly with cbSize set.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return (0.0, 0.0);
    }
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: valid out pointers.
    let scale = if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
        .is_ok()
    {
        f64::from(dpi_x) / 96.0
    } else {
        1.0
    };
    let work = info.rcWork;
    work_area_bottom_centre(
        (work.left, work.top, work.right, work.bottom),
        scale,
        width,
        height,
        BUBBLE_GAP,
    )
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
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/* ------------------------------------------------- pure, unit-tested logic */

/// The extended style an overlay should have, given its current one.
pub(crate) fn overlay_ex_style(current: u32, interactive: bool) -> u32 {
    let mut style = current | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
    style &= !WS_EX_APPWINDOW.0;
    let click_through = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
    if interactive {
        style & !click_through
    } else {
        style | click_through
    }
}

/// Bottom-centre of a work area given in physical pixels (left, top, right,
/// bottom), as a logical top-left corner.
pub(crate) fn work_area_bottom_centre(
    work: (i32, i32, i32, i32),
    scale: f64,
    width: f64,
    height: f64,
    gap: f64,
) -> (f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let width = if width.is_finite() && width > 0.0 {
        width
    } else {
        0.0
    };
    let height = if height.is_finite() && height > 0.0 {
        height
    } else {
        0.0
    };
    let left = f64::from(work.0) / scale;
    let top = f64::from(work.1) / scale;
    let right = f64::from(work.2) / scale;
    let bottom = f64::from(work.3) / scale;
    let x = if width >= right - left {
        left
    } else {
        left + (right - left - width) / 2.0
    };
    let y = (bottom - height - gap).max(top);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_for_click_through_and_interactive() {
        let base = 0x0000_0100; // WS_EX_WINDOWEDGE
        let passive = overlay_ex_style(base | WS_EX_APPWINDOW.0, false);
        for bit in [
            WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST,
            WS_EX_TRANSPARENT,
            WS_EX_LAYERED,
        ] {
            assert_ne!(passive & bit.0, 0);
        }
        assert_eq!(passive & WS_EX_APPWINDOW.0, 0);
        assert_ne!(passive & base, 0);
        let interactive = overlay_ex_style(passive, true);
        assert_eq!(interactive & (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0), 0);
        assert_ne!(interactive & WS_EX_NOACTIVATE.0, 0);
    }

    #[test]
    fn bottom_centre_at_100_percent() {
        // 1920x1080 with a 48 px taskbar at the bottom.
        let (x, y) = work_area_bottom_centre((0, 0, 1920, 1032), 1.0, 200.0, 50.0, 8.0);
        assert_eq!((x, y), (860.0, 974.0));
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn bottom_centre_at_150_percent_on_a_second_monitor() {
        // Second monitor to the right: physical 2560..5440, work area height 2088.
        let (x, y) = work_area_bottom_centre((2560, 0, 5440, 2088), 1.5, 300.0, 60.0, 8.0);
        assert!(close(x, 2560.0 / 1.5 + (1920.0 - 300.0) / 2.0), "x = {x}");
        assert!(close(y, 2088.0 / 1.5 - 60.0 - 8.0), "y = {y}");
    }

    #[test]
    fn degenerate_inputs_stay_on_screen() {
        let (x, y) = work_area_bottom_centre((0, 0, 100, 100), f64::NAN, 500.0, 500.0, 8.0);
        assert_eq!((x, y), (0.0, 0.0));
        let (x, _) = work_area_bottom_centre((0, 0, 100, 100), 0.0, -5.0, 10.0, 0.0);
        assert_eq!(x, 50.0);
    }
}
