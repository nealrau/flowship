//! FlowShip's windows: the bubble overlay (created at launch, hidden), the
//! main window and the onboarding window (created on demand).
//!
//! Windows are created from async tasks, never from menu or command handlers
//! on the main thread (on Windows that can deadlock, see wry issue 583).

use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const ONBOARDING: &str = "onboarding";

/// The overlays (the dictation popup, Flow's box and ring, the approval queue) keep their pages running while
/// their window is hidden. WebKit's default suspends a hidden page and may unload it after a few minutes; the
/// overlays are hidden most of the time, so a suspended page could be ordered in and never paint: the panel came
/// up empty, and the popup and Flow's box were gone while the app kept working. A hidden overlay page does nothing
/// until an event comes, so running costs next to nothing.
pub const OVERLAY_THROTTLING: BackgroundThrottlingPolicy = BackgroundThrottlingPolicy::Disabled;
/// A page that was loaded again needs a moment before it hears events.
const PAGE_RELOAD: std::time::Duration = std::time::Duration::from_millis(700);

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
        .background_throttling(OVERLAY_THROTTLING)
        .build()?;
    if let Err(e) = crate::platform::make_overlay(&window, true) {
        log::warn!("could not turn the bubble into an overlay: {e}");
    }
    Ok(window)
}

thread_local! {
    /// Times code on this thread asked for the main window to come forward.
    /// Approvals never do (idea 4); a test checks its own thread, so tests
    /// running at the same time do not count each other's calls.
    static MAIN_REQUESTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn main_window_requests() -> usize {
    MAIN_REQUESTS.with(std::cell::Cell::get)
}

/// Shows the main window, creating it if needed. Safe from any thread.
pub fn show_main(app: &AppHandle) {
    MAIN_REQUESTS.with(|n| n.set(n.get() + 1));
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

/// The Dock icon was clicked, or FlowShip was opened again: setup while it is not done, the main window after.
pub fn reopen(app: &AppHandle) {
    let in_setup = app.get_webview_window(ONBOARDING).is_some() || app.try_state::<crate::state::AppState>().is_some_and(|state| !crate::commands::onboarding_done(&state));
    if in_setup {
        show_onboarding(app);
    } else {
        show_main(app);
    }
}

/// macOS ended a window's page process (memory pressure, a WebKit crash). Without a reload the window stays
/// blank for the rest of the session: an overlay would order in empty. The page loads again; the popup and the
/// queue read their state when they load, and Flow's overlay is sent its state again once its page can hear it.
#[cfg(target_os = "macos")]
pub fn page_ended(webview: &tauri::Webview) {
    let label = webview.label().to_string();
    log::warn!("the page of the {label} window stopped; loading it again");
    let webview = webview.clone();
    // Not from inside WebKit's callback: the reload goes through the event loop.
    tauri::async_runtime::spawn(async move {
        if let Err(e) = webview.reload() {
            log::warn!("could not load the page of the {label} window again: {e}");
            return;
        }
        if label == crate::agent::OVERLAY_LABEL {
            tokio::time::sleep(PAGE_RELOAD).await;
            if let Some(agent) = webview.app_handle().try_state::<crate::agent::AgentState>() {
                agent.overlay_page_loaded();
            }
        }
    });
}

pub(crate) fn focus(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// The value of `const NAME: &str = "..."` in a file.
    fn const_in(file: &Path, name: &str) -> Option<String> {
        let text = std::fs::read_to_string(file).ok()?;
        let at = text.find(&format!("const {name}: &str = \""))?;
        let rest = &text[at..];
        let start = rest.find('"')? + 1;
        let end = rest[start..].find('"')? + start;
        Some(rest[start..end].to_string())
    }

    /// A label expression: a string, a const in this file, or `crate::a::b::NAME`.
    fn resolve(src: &Path, file: &Path, expr: &str) -> String {
        let expr = expr.trim();
        if let Some(text) = expr.strip_prefix('"') {
            return text.trim_end_matches('"').to_string();
        }
        let parts: Vec<&str> = expr.split("::").collect();
        let (name, path) = parts.split_last().unwrap();
        let file = if path.first() == Some(&"crate") {
            let rel = path[1..].join("/");
            [src.join(format!("{rel}.rs")), src.join(&rel).join("mod.rs")].into_iter().find(|p| p.is_file()).unwrap_or_else(|| panic!("no file for {expr}"))
        } else {
            file.to_path_buf()
        };
        if let Some(label) = const_in(&file, name) {
            return label;
        }
        // A label made of a const and a number (one window per extra monitor on Windows): `format!("{NAME}{index}")`.
        // The capabilities file names such windows with a pattern, the const's value and a star.
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let made = text.find(&format!("let {name} = format!(\"{{")).map(|at| &text[at..]).and_then(|rest| rest.split('{').nth(1)).and_then(|rest| rest.split('}').next());
        match made.and_then(|prefix| const_in(&file, prefix)) {
            Some(prefix) => format!("{prefix}*"),
            None => panic!("{expr} in {} is not a string const", file.display()),
        }
    }

    /// Every capability file: its name, the windows it is for, and its permissions.
    fn capabilities(root: &Path) -> Vec<(String, Vec<String>, Vec<String>)> {
        let mut out = Vec::new();
        let mut files: Vec<_> = std::fs::read_dir(root.join("capabilities")).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        for file in files {
            let caps: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            let list = |key: &str| caps[key].as_array().unwrap_or_else(|| panic!("{} has no {key}", file.display())).iter().filter_map(|w| w.as_str().map(str::to_string)).collect::<Vec<_>>();
            out.push((file.file_name().unwrap().to_string_lossy().into_owned(), list("windows"), list("permissions")));
        }
        out
    }

    /// The text of every page file under `path` (a file or a folder), tests left out.
    fn page_text(path: &Path, out: &mut String) {
        if path.is_dir() {
            for entry in std::fs::read_dir(path).unwrap().flatten() {
                page_text(&entry.path(), out);
            }
        } else if path.extension().is_some_and(|e| e == "ts" || e == "tsx") && !path.to_string_lossy().contains(".test.") {
            out.push_str(&std::fs::read_to_string(path).unwrap_or_default());
        }
    }

    /// A capability gates what a window's page may call (Rust's own calls are
    /// not gated). A window holds only the permissions its page really uses:
    /// a page that can be made to run someone else's script should find
    /// nothing to call. The queue and the overlays never get a window
    /// permission: `show` and `set-focus` there would let a page take the
    /// keyboard from the app the person is in.
    #[test]
    fn no_window_holds_a_permission_its_page_does_not_use() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let pages = root.join("../src");
        // Each window's page: what only it loads. Every page also loads the bridge.
        let page_of = |window: &str| -> Vec<&'static str> {
            match window {
                "main" => vec!["routes/main"],
                "lesson" => vec!["routes/lesson.tsx", "lesson"],
                "onboarding" => vec!["routes/onboarding"],
                "bubble" => vec!["routes/bubble.tsx"],
                "agent-overlay" | "agent-overlay-m*" => vec!["components/agent-overlay.tsx"],
                "approval-queue" => vec!["routes/approvals.tsx"],
                "notch" => vec!["routes/notch.tsx", "components/notch"],
                other => panic!("the window \"{other}\" has no page listed in this test"),
            }
        };
        // What a page must contain to use a permission: the import of that part of Tauri's API.
        let used_by = |permission: &str| -> Option<Vec<&'static str>> {
            Some(match permission {
                p if p.starts_with("core:event:") => vec!["@tauri-apps/api/event"],
                p if p.starts_with("core:window:") => vec!["@tauri-apps/api/window", "@tauri-apps/api/webviewWindow", "data-tauri-drag-region"],
                p if p.starts_with("core:webview:") => vec!["@tauri-apps/api/webview"],
                p if p.starts_with("core:app:") => vec!["@tauri-apps/api/app"],
                p if p.starts_with("core:path:") => vec!["@tauri-apps/api/path"],
                p if p.starts_with("opener:") => vec!["@tauri-apps/plugin-opener"],
                p if p.starts_with("dialog:") => vec!["@tauri-apps/plugin-dialog"],
                p if p.starts_with("updater:") => vec!["@tauri-apps/plugin-updater"],
                p if p.starts_with("autostart:") => vec!["@tauri-apps/plugin-autostart"],
                _ => return None,
            })
        };
        let caps = capabilities(root);
        assert!(!caps.is_empty());
        let mut seen = Vec::new();
        for (file, windows, permissions) in &caps {
            for window in windows {
                assert!(!seen.contains(window), "the window \"{window}\" is in two capability files");
                seen.push(window.clone());
                let mut text = String::new();
                page_text(&pages.join("bridge"), &mut text);
                for part in page_of(window) {
                    let path = pages.join(part);
                    assert!(path.exists(), "{} is gone; update this test with the page of \"{window}\"", path.display());
                    page_text(&path, &mut text);
                }
                for permission in permissions {
                    let Some(marks) = used_by(permission) else {
                        panic!(
                            "{file}: \"{permission}\" for the window \"{window}\" is a set this test cannot check against the page. Name the single permissions the page uses (core:default holds many it does not)."
                        );
                    };
                    assert!(
                        marks.iter().any(|m| text.contains(m)),
                        "{file}: the window \"{window}\" holds \"{permission}\", and its page uses nothing of it ({marks:?} is not in its sources). Take it out."
                    );
                }
            }
            // The panels that must never take the keyboard hold no window permission at all.
            if windows.iter().any(|w| w == "approval-queue" || w.starts_with("agent-overlay") || w == "bubble" || w == "notch") {
                assert_eq!(permissions, &vec!["core:event:default".to_string()], "{file}: the queue, the overlays, the bubble and the notch hear events and nothing else");
            }
            for never in ["core:window:allow-show", "core:window:allow-set-focus"] {
                assert!(!permissions.iter().any(|p| p == never), "{file}: no page calls {never}; a page that could would take the keyboard from the person's app");
            }
        }
        for window in ["main", "onboarding", "lesson", "bubble", "agent-overlay", "approval-queue", "notch"] {
            assert!(seen.iter().any(|w| w == window), "\"{window}\" has no capability, so its page could not hear events");
        }
    }

    /// Every window the app creates is in the capabilities file. In Tauri 2 a
    /// window missing there cannot even listen to events, and fails silently
    /// (the approval queue did, until this test).
    #[test]
    fn every_window_the_app_creates_has_its_capabilities() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let src = root.join("src");
        let allowed: Vec<String> = capabilities(root).into_iter().flat_map(|(_, windows, _)| windows).collect();
        let mut files = Vec::new();
        sources(&src, &mut files);
        let mut created = Vec::new();
        for file in &files {
            let whole = std::fs::read_to_string(file).unwrap();
            // The app's own code, not its tests (this test names the builder too).
            let text = whole.split("#[cfg(test)]\nmod tests {").next().unwrap_or_default();
            for (at, _) in text.match_indices("WebviewWindowBuilder::new(") {
                let args = &text[at + "WebviewWindowBuilder::new(".len()..];
                let label = args.split(',').nth(1).unwrap();
                created.push((resolve(&src, file, label), file.clone()));
            }
            if text.contains("WebviewWindowBuilder::from_config(") {
                // A window built from a config takes its label from the file's LABEL.
                created.push((const_in(file, "LABEL").unwrap_or_else(|| panic!("{} builds a window from a config without a LABEL", file.display())), file.clone()));
            }
        }
        assert!(created.len() >= 5, "found the windows: {created:?}");
        for (label, file) in &created {
            assert!(allowed.contains(label), "the window \"{label}\" ({}) is missing from the files in capabilities/", file.display());
        }
        assert!(allowed.iter().any(|w| w == crate::approvals::LABEL));
    }

    /// Every window the app makes, except the settings window, setup and the lesson window, is an
    /// overlay, and every overlay is given the overlay layer the moment it is
    /// built: `platform::make_overlay` on the window, in the same function,
    /// before anything shows it. That one call sets the level above full-screen
    /// apps, every Space, full-screen auxiliary, stationary, ignores cycle and
    /// non-activating (platform/macos/overlay.rs, `overlay_layer`). A new
    /// surface built without it fails here.
    #[test]
    fn every_overlay_window_gets_the_overlay_layer_when_it_is_built() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        let mut overlays = Vec::new();
        for file in &files {
            let whole = std::fs::read_to_string(file).unwrap();
            let text = whole.split("#[cfg(test)]\nmod tests {").next().unwrap_or_default();
            let starts: Vec<(usize, String)> = text
                .match_indices("WebviewWindowBuilder::new(")
                .map(|(at, _)| (at, resolve(&src, file, text[at + "WebviewWindowBuilder::new(".len()..].split(',').nth(1).unwrap())))
                .chain(text.match_indices("WebviewWindowBuilder::from_config(").map(|(at, _)| (at, const_in(file, "LABEL").unwrap())))
                .collect();
            for (at, label) in starts {
                if label == super::MAIN || label == super::ONBOARDING || label == crate::lesson::LABEL {
                    continue;
                }
                // The rest of the function the window is built in.
                let rest = &text[at..];
                let body = &rest[..rest.find("\n}\n").or_else(|| rest.find("\n    }\n\n")).unwrap_or(rest.len())];
                let built = body.find(".build()").unwrap_or_else(|| panic!("{}: the window \"{label}\" is never built", file.display()));
                let layered = body
                    .find("make_overlay(&window")
                    .unwrap_or_else(|| panic!("{}: the window \"{label}\" is built without make_overlay, so it would sit under full-screen apps and could take focus", file.display()));
                assert!(layered > built, "{}: make_overlay must come right after the window \"{label}\" is built", file.display());
                for show in ["show_overlay(", ".show()"] {
                    if let Some(shown) = body.find(show) {
                        assert!(shown > layered, "{}: the window \"{label}\" is shown before it has the overlay layer", file.display());
                    }
                }
                overlays.push(label);
            }
        }
        for surface in [crate::notch::LABEL, crate::bubble::LABEL, crate::approvals::LABEL, crate::agent::OVERLAY_LABEL] {
            assert!(overlays.iter().any(|l| l == surface), "the {surface} window was not found among the overlays: {overlays:?}");
        }
    }
}
