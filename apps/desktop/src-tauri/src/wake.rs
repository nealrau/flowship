//! The wake word (D85): "Hey Flow" (or the user's own words) said while
//! dictating hands what follows to Flow. The dictation before it is typed as
//! usual. Agent work is planned and run at once, in the mode the request
//! said ("in ninja mode") or the one in Settings, and a screen task hears what
//! was just dictated and where, so "send this email" has a meaning. Coding
//! work opens Code with the task. Finding the wake word is
//! `flowship_core::wake`; every step still goes through the permission modes,
//! and when one needs the user's OK the Agent screen comes up.

use crate::agent::Mode;
use flowship_core::wake::{SaidMode, Wake};
use serde_json::json;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// The main window may be opening; its pages hear events once they load.
const WINDOW_LOAD: Duration = Duration::from_millis(700);

/// What was dictated before the wake word, and where it went.
#[derive(Clone, Debug, Default)]
pub struct Dictated {
    pub app: String,
    pub title: String,
    pub text: String,
}

/// What a screen task hears about the dictation, so "this email" means the
/// text just typed and the window it is in.
pub fn context_for(d: &Dictated) -> Option<String> {
    let text = d.text.trim();
    if text.is_empty() {
        return None;
    }
    let place = match (d.app.trim(), d.title.trim()) {
        ("", _) => "the front app".to_string(),
        (app, "") => app.to_string(),
        (app, title) => format!("{app} (the window \"{title}\")"),
    };
    Some(format!(
        "Context: just before asking, the user dictated this text into {place}, where it is now. \"This\" in the request means that text and the place it is in:\n\"\"\"\n{text}\n\"\"\""
    ))
}

fn mode_of(said: Option<SaidMode>) -> Option<Mode> {
    said.map(|m| match m {
        SaidMode::Watch => Mode::Watch,
        SaidMode::Ninja => Mode::Ninja,
    })
}

/// Cleans the request and routes it again with what the Mac knows (D87):
/// "code hs" becomes "CodeHS" when CodeHS is a site the user visits, "in
/// safar" becomes "in Safari", and a request about a site or a browser stays
/// with Agent. The word list is the system's, so it is there even when the
/// user has not allowed Flow to learn from the Mac.
fn prepare(app: &AppHandle, mut wake: Wake) -> Wake {
    let known = app.state::<crate::state::AppState>().knowledge.known();
    let lexicon = crate::knowledge::lexicon();
    let (request, code) = flowship_core::wake::clean_request(&wake.request, &known, lexicon.as_deref());
    wake.request = request;
    wake.code = code;
    wake
}

/// Hands a request to Flow: Agent work runs, coding work opens in Code.
pub fn hand_to_flow(app: &AppHandle, wake: Wake, dictated: Dictated) {
    let wake = prepare(app, wake);
    let app = app.clone();
    if wake.code {
        log::info!("wake: a coding request, opening Code");
        crate::ui::show_main(&app);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(WINDOW_LOAD).await;
            let _ = app.emit("navigate", json!({ "route": "/code" }));
            let _ = app.emit("flow-wake", json!({ "target": "code", "request": wake.request }));
        });
        return;
    }
    log::info!("wake: an Agent request{}", if wake.mode.is_some() { ", with its mode" } else { "" });
    tauri::async_runtime::spawn(async move {
        let plan = match crate::agent::plan_request(&app, wake.request.clone(), context_for(&dictated)).await {
            Ok(plan) => plan,
            Err(e) => {
                log::info!("wake: no plan ({e})");
                app.state::<crate::state::AppState>().bubble.error(e);
                return;
            }
        };
        crate::agent::mark_wake(&plan.id);
        let _ = app.emit("agent-wake", json!({ "plan": plan, "running": !plan.steps.is_empty() }));
        if plan.steps.is_empty() {
            // Flow cannot do it, or it needs a key: say so where the user can act on it.
            crate::agent::show_wake_plan(&app);
            return;
        }
        match crate::agent::run_plan(&app, &plan.id, mode_of(wake.mode)).await {
            Ok(done) if crate::agent::waiting_for_ok(&done) => crate::agent::show_wake_plan(&app),
            Ok(_) => {}
            Err(e) => log::info!("wake: the run stopped ({e})"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_hears_what_was_dictated_and_where() {
        let d = Dictated { app: "Mail".into(), title: "New Message".into(), text: "Hey Ashlee, the deck is ready.".into() };
        let context = context_for(&d).unwrap();
        assert!(context.contains("into Mail (the window \"New Message\")"), "{context}");
        assert!(context.ends_with("\"\"\"\nHey Ashlee, the deck is ready.\n\"\"\""), "{context}");
        assert_eq!(context_for(&Dictated::default()), None);
        assert_eq!(mode_of(Some(SaidMode::Ninja)), Some(Mode::Ninja));
        assert_eq!(mode_of(None), None);
    }
}
