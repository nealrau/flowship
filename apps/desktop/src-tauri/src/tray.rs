//! The menu bar (tray) icon and its menu.
//!
//! Icons: `icons/tray/tray-idle.png` and `tray-listening.png` (template images
//! on macOS) are embedded when they exist at build time; otherwise a simple
//! pixel waveform is drawn here so the app always has an icon.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

pub const TRAY_ID: &str = "flowship";

static UPDATE_READY: AtomicBool = AtomicBool::new(false);
static LISTENING: AtomicBool = AtomicBool::new(false);
/// The always-on wake word listener has the microphone open.
static WAKE_LISTENING: AtomicBool = AtomicBool::new(false);

#[cfg(flowship_tray_png_2x)]
fn icon_bytes(listening: bool) -> Option<&'static [u8]> {
    Some(if listening { include_bytes!("../icons/tray/tray-listening@2x.png") } else { include_bytes!("../icons/tray/tray-idle@2x.png") })
}

#[cfg(all(flowship_tray_png, not(flowship_tray_png_2x)))]
fn icon_bytes(listening: bool) -> Option<&'static [u8]> {
    Some(if listening { include_bytes!("../icons/tray/tray-listening.png") } else { include_bytes!("../icons/tray/tray-idle.png") })
}

#[cfg(not(any(flowship_tray_png, flowship_tray_png_2x)))]
fn icon_bytes(_listening: bool) -> Option<&'static [u8]> {
    None
}

fn icon(listening: bool) -> Image<'static> {
    match icon_bytes(listening).map(Image::from_bytes) {
        Some(Ok(image)) => image.to_owned(),
        Some(Err(e)) => {
            log::warn!("tray icon could not be decoded ({e}); using the built-in one");
            drawn_icon(listening)
        }
        None => drawn_icon(listening),
    }
}

/// 18x18 pixel grids drawn at 2x (36x36, crisp at the menu bar's 18 pt).
const IDLE: [&str; 18] = [
    "..................",
    "..................",
    "..................",
    "..................",
    "..................",
    "........##........",
    "........##........",
    "....##..##..##....",
    "....##..##..##....",
    "....##..##..##....",
    "....##..##..##....",
    "........##........",
    "........##........",
    "..................",
    "..................",
    "..................",
    "..................",
    "..................",
];

const LISTENING_GRID: [&str; 18] = [
    "..................",
    "..................",
    "........##........",
    "........##........",
    "....##..##..##....",
    "....##..##..##....",
    "##..##..##..##..##",
    "##..##..##..##..##",
    "##..##..##..##..##",
    "##..##..##..##..##",
    "##..##..##..##..##",
    "##..##..##..##..##",
    "....##..##..##....",
    "....##..##..##....",
    "........##........",
    "........##........",
    "..................",
    "..................",
];

fn drawn_icon(listening: bool) -> Image<'static> {
    let grid = if listening { &LISTENING_GRID } else { &IDLE };
    let scale = 2usize;
    let size = 18 * scale;
    let mut rgba = vec![0u8; size * size * 4];
    for (y, row) in grid.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch != '#' {
                continue;
            }
            for dy in 0..scale {
                for dx in 0..scale {
                    let i = ((y * scale + dy) * size + (x * scale + dx)) * 4;
                    rgba[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
    }
    Image::new_owned(rgba, size as u32, size as u32)
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let name = app.package_info().name.clone();
    let menu = Menu::new(app)?;
    // Why Flow is quiet, while an app holds this Mac in a controlled session.
    if let Some(line) = crate::restricted::refusal() {
        menu.append(&MenuItem::with_id(app, "paused", line, false, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    // One click turns the always-on listener off while it has the microphone (idea 1).
    if WAKE_LISTENING.load(Ordering::SeqCst) {
        menu.append(&MenuItem::with_id(app, "stop-listening", "Stop listening", true, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&MenuItem::with_id(app, "open", format!("Open {name}"), true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "start", "Start dictation", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "paste-last", "Paste last transcript", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "copy-last", "Copy last transcript", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "stop-everything", "Stop everything", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    if UPDATE_READY.load(Ordering::SeqCst) {
        menu.append(&MenuItem::with_id(app, "update", "Reload to update", true, None::<&str>)?)?;
    }
    menu.append(&MenuItem::with_id(app, "check-updates", "Check for updates", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", format!("Quit {name}"), true, None::<&str>)?)?;
    Ok(menu)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon(false))
        .icon_as_template(true)
        .tooltip(app.package_info().name.clone())
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .build(app)?;
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    // First, and without the app's state: it must work whatever else does not.
    if id == "stop-everything" {
        crate::emergency::request(crate::emergency::How::Menu);
        return;
    }
    let Some(state) = app.try_state::<crate::state::AppState>() else { return };
    match id {
        "open" => crate::ui::show_main(app),
        "stop-listening" => crate::listen::turn_off(app),
        "start" => state.dictation.ui(crate::dictation::UiCommand::Start { hands_free: true, command: false }),
        "paste-last" => crate::dictation::paste_last(app.clone()),
        "copy-last" => {
            if let Err(e) = crate::dictation::copy_last(&state) {
                log::info!("copy last transcript: {e}");
            }
        }
        "update" => crate::updater::install_in_background(app.clone()),
        "check-updates" => crate::updater::check_in_background(app.clone(), true),
        "quit" => {
            state.engine.shutdown();
            app.exit(0);
        }
        _ => {}
    }
}

/// The microphone indicator (idea 1): the icon shows the open microphone,
/// for a dictation or for the wake word listener, and the tooltip says which.
pub fn set_mic(app: &AppHandle, mic: crate::listen::MicState) {
    let on = mic.on();
    let changed = LISTENING.swap(on, Ordering::SeqCst) != on;
    let listening_changed = WAKE_LISTENING.swap(mic.listening, Ordering::SeqCst) != mic.listening;
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    if changed && let Err(e) = tray.set_icon_with_as_template(Some(icon(on)), true) {
        log::debug!("tray icon update failed: {e}");
    }
    let wake_word = app.try_state::<crate::state::AppState>().map(|s| flowship_core::listen::wake_word(&s.settings.get().wake_word).to_string()).unwrap_or_default();
    let _ = tray.set_tooltip(Some(mic.label(&app.package_info().name, &wake_word)));
    if listening_changed {
        refresh_menu(app);
    }
}

/// Builds the menu again (the listening item follows the listener).
pub fn refresh_menu(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    match build_menu(app) {
        Ok(menu) => {
            if let Err(e) = tray.set_menu(Some(menu)) {
                log::debug!("tray menu update failed: {e}");
            }
        }
        Err(e) => log::debug!("tray menu could not be built: {e}"),
    }
}

/// Shows or hides "Update FlowShip" in the menu.
pub fn set_update_ready(app: &AppHandle, ready: bool) {
    if UPDATE_READY.swap(ready, Ordering::SeqCst) == ready {
        return;
    }
    refresh_menu(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_icons_are_36_pixels_and_differ() {
        let idle = drawn_icon(false);
        let listening = drawn_icon(true);
        assert_eq!((idle.width(), idle.height()), (36, 36));
        assert_ne!(idle.rgba(), listening.rgba());
        assert!(IDLE.iter().chain(LISTENING_GRID.iter()).all(|row| row.len() == 18));
    }
}
