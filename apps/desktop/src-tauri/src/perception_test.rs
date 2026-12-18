//! `flowship --perception-test`: is Flow's compact screen state cheaper and
//! still accurate? Two parts.
//!
//! (a) Fixtures, here, in this process: four accessibility trees shaped like
//! Finder, Safari, System Settings and TextEdit (synthetic, no personal
//! content; `tests/fixtures/perception`). For each it prints the tokens of one
//! full reading and of one small change, the old outline against the compact
//! state (an estimate: characters / 4), and checks that every element the old
//! outline gave an id and that is on screen still has its id in the new one.
//! The same check runs in `cargo test` (`perception_fixtures_are_cheaper_and_lose_no_control`).
//!
//! (b) End to end, on the running FlowShip (handed over like `--fade-test`):
//! a few scripted tasks in Watch mode with the configured model, each run in
//! the old form and the compact one, reporting success, actions, turns,
//! tokens sent (with the cache), pictures and wall time. Read-only navigation
//! and typing into a new untitled TextEdit document only: every question a
//! task would ask the person is answered no (nothing is sent, deleted or
//! changed), and the goals say so too. Without a saved key or Premium, (b)
//! says so and only (a) runs. The untitled TextEdit document stays open, unsaved.
//!
//! `flowship --perception-record <App>` writes the front window of a running
//! app as a fixture (to FlowShip's logs folder), with every word replaced by
//! x's of the same length, so a real tree can be measured without its content.

use crate::uia::perceive::{self, Coverage};
use crate::uia::sight::{self, SightNode, SightOptions};
use crate::uia::{AppRef, Frame, Info, Sight, WindowRef};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub const FLAG: &str = "--perception-test";
const RUN_FLAG: &str = "--perception-test-run";
pub const RECORD_FLAG: &str = "--perception-record";
const RECORD_RUN_FLAG: &str = "--perception-record-run";
/// How long the command waits for part (b).
const WAIT: Duration = Duration::from_secs(20 * 60);
/// One scripted task's limit.
const TASK_LIMIT: Duration = Duration::from_secs(180);

/* ------------------------------------------------------------- fixtures */

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FixtureNode {
    pub depth: usize,
    pub role: String,
    pub subrole: String,
    pub title: String,
    pub description: String,
    pub placeholder: String,
    pub value: Option<String>,
    pub frame: Option<Frame>,
    pub enabled: bool,
    pub focused: bool,
    pub actions: Vec<String>,
    pub selected: bool,
    pub value_settable: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FixtureApp {
    pub name: String,
    pub bundle_id: String,
    pub pid: i32,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FixtureWindow {
    pub title: String,
    pub frame: Frame,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Fixture {
    pub synthetic: bool,
    pub app: FixtureApp,
    pub window: FixtureWindow,
    pub nodes: Vec<FixtureNode>,
}

const FIXTURES: [(&str, &str); 4] = [
    ("Finder", include_str!("../tests/fixtures/perception/finder.json")),
    ("Safari", include_str!("../tests/fixtures/perception/safari.json")),
    ("System Settings", include_str!("../tests/fixtures/perception/settings.json")),
    ("TextEdit", include_str!("../tests/fixtures/perception/textedit.json")),
];

fn info_of(n: &FixtureNode) -> Info {
    Info {
        role: n.role.clone(),
        subrole: n.subrole.clone(),
        title: n.title.clone(),
        description: n.description.clone(),
        placeholder: n.placeholder.clone(),
        value: n.value.clone(),
        frame: n.frame,
        enabled: n.enabled,
        focused: n.focused,
        actions: n.actions.clone(),
        value_settable: n.value_settable,
        selected: n.selected,
        ..Info::default()
    }
}

/// A fixture read the way `Uia::sight` reads a window: ids where `sight::wants_id` gives one.
pub fn sight_of(fixture: &Fixture) -> Sight {
    let mut places = std::collections::HashMap::new();
    let mut focused = None;
    let nodes: Vec<SightNode> = fixture
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let info = info_of(n);
            let id = sight::wants_id(&info).then(|| format!("e1-{i}"));
            if let (Some(id), Some(frame)) = (&id, info.frame) {
                places.insert(id.clone(), frame);
            }
            if info.focused && id.is_some() {
                focused = id.clone();
            }
            SightNode { id, info, depth: n.depth }
        })
        .collect();
    let window = fixture.window.frame;
    let coverage: Coverage = perceive::coverage(&nodes, Some(window));
    let (lines, note) = sight::read(&nodes, Some(window), SightOptions::default());
    Sight {
        app: AppRef { name: fixture.app.name.clone(), bundle_id: fixture.app.bundle_id.clone(), pid: fixture.app.pid },
        window: Some(WindowRef { title: fixture.window.title.clone(), frame: window }),
        lines,
        note,
        busy: false,
        focused,
        places,
        coverage,
    }
}

/// One fixture's numbers.
#[derive(Clone, Debug)]
pub struct Measured {
    pub name: String,
    pub old_tokens: usize,
    pub new_tokens: usize,
    pub old_change_tokens: usize,
    pub new_change_tokens: usize,
    /// Ids on screen in the old outline.
    pub on_screen: usize,
    /// Of those, the ones the compact state lost.
    pub lost: Vec<String>,
    pub picture: bool,
}

fn on_screen(frame: Frame, window: Frame) -> bool {
    frame[0] < window[0] + window[2] && frame[0] + frame[2] > window[0] && frame[1] < window[1] + window[3] && frame[1] + frame[3] > window[1]
}

/// Measures one fixture: a full reading, and the change after one control's value changes.
pub fn measure(name: &str, fixture: &Fixture) -> Measured {
    let seen = sight_of(fixture);
    let old = seen.render();
    let new = seen.render_compact(perceive::DEFAULT_TOKENS);
    let window = fixture.window.frame;
    let shown_old = perceive::ids_in(&old);
    let shown_new = perceive::ids_in(&new);
    let visible: Vec<String> = shown_old.into_iter().filter(|id| seen.places.get(id).is_some_and(|f| on_screen(*f, window))).collect();
    let lost: Vec<String> = visible.iter().filter(|id| !shown_new.contains(id)).cloned().collect();
    // One small change: the first field, box or pop-up with a value says something else.
    let mut changed = fixture.clone();
    if let Some(n) = changed.nodes.iter_mut().find(|n| matches!(n.role.as_str(), "AXTextField" | "AXCheckBox" | "AXPopUpButton" | "AXComboBox") && n.frame.is_some_and(|f| on_screen(f, window))) {
        n.value = Some(match n.role.as_str() {
            "AXCheckBox" => if n.value.as_deref() == Some("1") { "0" } else { "1" }.to_string(),
            _ => format!("{} (changed)", n.value.clone().unwrap_or_default()),
        });
    }
    let after = sight_of(&changed);
    let described = sight::describe(&sight::changes(&seen.lines, &after.lines), 40);
    let new_change = perceive::compact_changes(&described, &after.places, after.view().filter(|_| after.coverage.poor()).as_ref());
    Measured {
        name: name.to_string(),
        old_tokens: perceive::estimate_tokens(&old),
        new_tokens: perceive::estimate_tokens(&new),
        old_change_tokens: perceive::estimate_tokens(&described),
        new_change_tokens: perceive::estimate_tokens(&new_change),
        on_screen: visible.len(),
        lost,
        picture: seen.coverage.poor(),
    }
}

/// Part (a): the table, and whether it passes (cheaper everywhere, no control on screen lost).
pub fn fixtures_report() -> (String, bool) {
    let mut out = String::new();
    let _ = writeln!(out, "Part (a): fixtures (synthetic trees, no personal content). Tokens are an estimate: characters / 4.");
    let _ = writeln!(out, "{:<16} {:>10} {:>10} {:>7} {:>11} {:>11} {:>9} {:>6} {:>8}", "window", "old full", "new full", "saved", "old change", "new change", "on screen", "lost", "picture");
    let mut pass = true;
    let (mut old_sum, mut new_sum) = (0usize, 0usize);
    for (name, text) in FIXTURES {
        let fixture: Fixture = match serde_json::from_str(text) {
            Ok(f) => f,
            Err(e) => {
                let _ = writeln!(out, "{name}: the fixture could not be read: {e}");
                pass = false;
                continue;
            }
        };
        let m = measure(name, &fixture);
        old_sum += m.old_tokens;
        new_sum += m.new_tokens;
        let saved = 100.0 - m.new_tokens as f64 * 100.0 / m.old_tokens.max(1) as f64;
        let _ = writeln!(
            out,
            "{:<16} {:>10} {:>10} {:>6.0}% {:>11} {:>11} {:>9} {:>6} {:>8}",
            m.name,
            m.old_tokens,
            m.new_tokens,
            saved,
            m.old_change_tokens,
            m.new_change_tokens,
            m.on_screen,
            m.lost.len(),
            if m.picture { "yes" } else { "no" }
        );
        if !m.lost.is_empty() {
            let _ = writeln!(out, "  lost on screen: {}", m.lost.join(", "));
        }
        pass &= m.lost.is_empty() && m.new_tokens <= perceive::DEFAULT_TOKENS + 100;
    }
    let _ = writeln!(out, "All four: old {old_sum} tokens, new {new_sum} tokens a full reading ({:.0}% fewer).", 100.0 - new_sum as f64 * 100.0 / old_sum.max(1) as f64);
    (out, pass)
}

/* ------------------------------------------------------- the command line */

/// The command: part (a) here, then part (b) on the running app. The exit code: 0 when everything passed.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == RUN_FLAG || a == RECORD_RUN_FLAG) {
        return None;
    }
    if let Some(at) = args.iter().position(|a| a == RECORD_FLAG) {
        let Some(app) = args.get(at + 1).filter(|a| !a.starts_with("--")).cloned() else {
            println!("Name the app to record, for example: flowship --perception-record TextEdit");
            return Some(2);
        };
        let id = handoff_id();
        return Some(hand_over(&[RECORD_RUN_FLAG, &app, &id], &result_file("perception-record", &id), Duration::from_secs(60)));
    }
    if !args.iter().any(|a| a == FLAG) {
        return None;
    }
    let (table, pass) = fixtures_report();
    print!("{table}");
    if !cfg!(target_os = "macos") {
        println!("Part (b) works on a Mac only for now.\nRESULT {}", if pass { "PASS" } else { "FAIL" });
        return Some(if pass { 0 } else { 1 });
    }
    println!("Part (b): scripted tasks on the running FlowShip, in Watch mode. Leave the computer alone until it ends (up to 20 minutes).");
    let id = handoff_id();
    let code = hand_over(&[RUN_FLAG, &id], &result_file("perception-test", &id), WAIT);
    Some(if pass && code == 0 { 0 } else { 1 })
}

pub(crate) fn handoff_id() -> String {
    format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
}

pub(crate) fn result_file(kind: &str, id: &str) -> std::path::PathBuf {
    crate::paths::Paths::detect().logs().join(format!("{kind}-{id}.txt"))
}

/// Hands `args` to the running FlowShip and prints the result file when it ends with a RESULT line.
pub(crate) fn hand_over(args: &[&str], file: &std::path::Path, limit: Duration) -> i32 {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            println!("Could not find FlowShip's own program: {e}");
            return 2;
        }
    };
    if let Err(e) = flowship_mcp::process::command(exe).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        println!("Could not reach FlowShip: {e}");
        return 2;
    }
    let began = Instant::now();
    while began.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(500));
        if let Ok(text) = std::fs::read_to_string(file)
            && text.contains("\nRESULT ")
        {
            print!("{text}");
            println!("Saved to {}", file.display());
            return if text.contains("\nRESULT PASS") { 0 } else { 1 };
        }
    }
    println!("No result after {} seconds. Is FlowShip running? See its log.", limit.as_secs());
    1
}

/* ------------------------------------------------------------ in the app */

/// A hand-over for this app (a second launch, or this launch). True when it was one.
pub fn start_from_args(app: &AppHandle, args: &[String], first_launch: bool) -> bool {
    let valid = |id: &str| !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if let Some(at) = args.iter().position(|a| a == RUN_FLAG)
        && let Some(id) = args.get(at + 1).filter(|id| valid(id)).cloned()
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if first_launch {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            let text = run_tasks(&app).await;
            for line in text.lines() {
                log::info!("perception test: {line}");
            }
            let _ = std::fs::write(result_file("perception-test", &id), text);
        });
        return true;
    }
    if let Some(at) = args.iter().position(|a| a == RECORD_RUN_FLAG)
        && let (Some(name), Some(id)) = (args.get(at + 1).cloned(), args.get(at + 2).filter(|id| valid(id)).cloned())
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let text = match record(&app, &name).await {
                Ok(path) => format!("Recorded the front window of {name}, every word replaced by x's: {}\nRESULT PASS\n", path.display()),
                Err(e) => format!("Could not record {name}: {e}\nRESULT FAIL\n"),
            };
            let _ = std::fs::write(result_file("perception-record", &id), text);
        });
        return true;
    }
    false
}

/// Every word in a recorded tree becomes x's of the same length; roles, frames and actions stay.
pub fn redact(text: &str) -> String {
    text.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect()
}

async fn record(app: &AppHandle, name: &str) -> Result<std::path::PathBuf, String> {
    use crate::uia::Platform;
    let uia = app.state::<crate::uia::UiaState>().uia();
    let name = name.to_string();
    let fixture = tauri::async_runtime::spawn_blocking(move || -> Result<Fixture, String> {
        let platform = uia.platform();
        let found = platform.find_app(&name).map_err(|e| e.to_string())?;
        platform.prepare(&found);
        let (root, window) = platform.front_window(&found).ok_or("That app has no window open.")?;
        let nodes = platform
            .walk(&root, 4_000)
            .into_iter()
            .map(|n| FixtureNode {
                depth: n.depth,
                role: n.info.role.clone(),
                subrole: n.info.subrole.clone(),
                title: redact(&n.info.title),
                description: redact(&n.info.description),
                placeholder: redact(&n.info.placeholder),
                value: n.info.value.as_deref().map(redact),
                frame: n.info.frame,
                enabled: n.info.enabled,
                focused: n.info.focused,
                actions: n.info.actions.clone(),
                selected: n.info.selected,
                value_settable: n.info.value_settable,
            })
            .collect();
        Ok(Fixture {
            synthetic: false,
            app: FixtureApp { name: found.name.clone(), bundle_id: found.bundle_id.clone(), pid: 0 },
            window: FixtureWindow { title: redact(&window.title), frame: window.frame },
            nodes,
        })
    })
    .await
    .map_err(|_| "Recording stopped unexpectedly.".to_string())??;
    let path = crate::paths::Paths::detect().logs().join(format!("perception-{}.json", fixture.app.name.to_lowercase().replace(' ', "-")));
    std::fs::write(&path, serde_json::to_string(&fixture).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(path)
}

/// One scripted task: what Flow is asked, how to put the screen back first, and how to tell it worked.
struct Script {
    name: &'static str,
    goal: &'static str,
    /// Read-only: opens a place so each run starts from the same screen.
    reset: Option<&'static str>,
    /// The app whose window must show this, afterwards.
    check_app: &'static str,
    check_words: &'static str,
}

const SCRIPTS: &[Script] = &[
    Script {
        name: "type in TextEdit",
        goal: "Open TextEdit and make a new document with File > New, then type exactly: Skydive perception check 42. Type nothing else, and do not save or close anything.",
        reset: None,
        check_app: "TextEdit",
        check_words: "Skydive perception check 42",
    },
    Script {
        name: "open Downloads",
        goal: "In Finder, show the Downloads folder in a Finder window. Only look: do not open, move, rename or delete any file.",
        reset: Some("~"),
        check_app: "Finder",
        check_words: "Downloads",
    },
    Script {
        name: "find the Wi-Fi pane",
        goal: "Open System Settings and show its Wi-Fi pane. Only look: do not turn anything on or off and do not change any setting.",
        reset: Some("x-apple.systempreferences:com.apple.Appearance-Settings.extension"),
        check_app: "System Settings",
        check_words: "Wi-Fi",
    },
];

struct Ran {
    ok: bool,
    actions: usize,
    turns: usize,
    tokens_in: u64,
    cached: u64,
    tokens_out: u64,
    pictures: u32,
    took: Duration,
}

/// Part (b), in the app: each script in the old form and the compact one.
async fn run_tasks(app: &AppHandle) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "FlowShip perception test, part (b): scripted tasks in Watch mode.");
    let Some(state) = app.try_state::<crate::state::AppState>() else {
        let _ = writeln!(out, "FlowShip is still starting.\nRESULT FAIL");
        return out;
    };
    let keys = state.db.keys_list().unwrap_or_default();
    let premium = crate::account::premium_access(app);
    if let Err(e) = crate::code::choose_for_flow(&keys, premium.as_ref()) {
        let _ = writeln!(out, "No API key is configured, so part (b) did not run ({e}). Part (a) above still counts.\nRESULT PASS");
        return out;
    }
    let _ = writeln!(out, "{:<20} {:<8} {:>4} {:>8} {:>6} {:>10} {:>8} {:>8} {:>9} {:>8}", "task", "form", "ok", "actions", "turns", "tokens in", "cached", "out", "pictures", "seconds");
    let mut all_new_ok = true;
    for script in SCRIPTS {
        for (form, old) in [("old", true), ("compact", false)] {
            if let Some(place) = script.reset {
                let place = place.replace('~', &std::env::var("HOME").unwrap_or_default());
                let _ = flowship_mcp::process::command("/usr/bin/open").arg(place).status();
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
            let ran = run_one(app, script, old).await;
            all_new_ok &= old || ran.ok;
            let _ = writeln!(
                out,
                "{:<20} {:<8} {:>4} {:>8} {:>6} {:>10} {:>8} {:>8} {:>9} {:>8.1}",
                script.name,
                form,
                if ran.ok { "yes" } else { "no" },
                ran.actions,
                ran.turns,
                ran.tokens_in,
                ran.cached,
                ran.tokens_out,
                ran.pictures,
                ran.took.as_secs_f64()
            );
        }
    }
    let _ = writeln!(out, "The untitled TextEdit documents stay open and unsaved; close them without saving.");
    let _ = writeln!(out, "\nRESULT {}", if all_new_ok { "PASS: every task worked in the compact form." } else { "FAIL: a task did not work in the compact form." });
    out
}

async fn run_one(app: &AppHandle, script: &Script, old: bool) -> Ran {
    crate::agent::task::use_old_format(old);
    crate::agent::task::test_run(true);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let start = crate::agent::task::TaskStart {
        plan_id: format!("perception-{}", crate::db::new_id()),
        goal: script.goal.to_string(),
        mode: crate::agent::Mode::Watch,
        origin: flowship_core::listen::Origin::Person,
        permission: flowship_core::permissions::PermissionMode::Auto,
        rules: Default::default(),
        stop: stop.clone(),
    };
    let limit = {
        let stop = stop.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(TASK_LIMIT).await;
            stop.store(true, std::sync::atomic::Ordering::SeqCst);
        })
    };
    let (result, timing, took) = crate::agent::task::run_measured(app.clone(), start).await;
    limit.abort();
    crate::agent::task::test_run(false);
    crate::agent::task::use_old_format(false);
    if let Some(uia) = app.try_state::<crate::uia::UiaState>() {
        let check = uia.uia();
        let (name, words) = (script.check_app.to_string(), script.check_words.to_lowercase());
        let seen = tauri::async_runtime::spawn_blocking(move || check.sight(Some(&name), SightOptions { max_chars: 60_000 })).await;
        let ok = result.is_ok() && matches!(&seen, Ok(Ok(s)) if s.window.as_ref().is_some_and(|w| w.title.to_lowercase().contains(&words)) || sight::text(&s.lines).to_lowercase().contains(&words));
        return Ran {
            ok,
            actions: timing.steps_ms.len(),
            turns: timing.turns.len(),
            tokens_in: timing.turns.iter().map(|t| t.tokens_in).sum(),
            cached: timing.turns.iter().map(|t| t.cached).sum(),
            tokens_out: timing.turns.iter().map(|t| t.tokens_out).sum(),
            pictures: timing.pictures,
            took,
        };
    }
    Ran { ok: false, actions: 0, turns: 0, tokens_in: 0, cached: 0, tokens_out: 0, pictures: 0, took }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's check, part (a), in every test run: the compact state is far cheaper on all four
    /// windows, stays within its budget, and keeps every control on screen that the old outline named.
    #[test]
    fn perception_fixtures_are_cheaper_and_lose_no_control() {
        let (table, pass) = fixtures_report();
        println!("{table}");
        assert!(pass, "{table}");
        for (name, text) in FIXTURES {
            let fixture: Fixture = serde_json::from_str(text).unwrap();
            assert!(fixture.synthetic, "{name}: fixtures hold no recorded content");
            let m = measure(name, &fixture);
            assert!(m.new_tokens < m.old_tokens, "{name}: {} against {}", m.new_tokens, m.old_tokens);
            assert!(m.on_screen > 5, "{name}: the fixture has controls on screen");
            assert!(m.new_change_tokens <= m.old_change_tokens + 8, "{name}: a change costs about the same or less");
        }
    }

    #[test]
    fn perception_recordings_keep_no_words() {
        assert_eq!(redact("Ashlee's taxes 2026.pdf"), "xxxxxx'x xxxxx xxxx.xxx");
        assert_eq!(redact(""), "");
    }

    #[test]
    fn perception_command_parses_only_its_own_flags() {
        assert_eq!(from_args(&["flowship".into()]), None);
        assert_eq!(from_args(&["flowship".into(), RUN_FLAG.into(), "1-2".into()]), None, "the running app's own flag is not the command");
    }
}
