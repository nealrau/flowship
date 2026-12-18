//! Predictable when macOS limits FlowShip. `flowship_core::restricted` has the
//! rules; this module hears what the system says and carries them out. It
//! observes and obeys: nothing here gets around an exam, a kiosk, parental
//! controls, device management or security software.
//!
//! One thread, `flowship-restricted`, sleeps until something happens: another
//! app in front, another presentation (full screen, no app switching), a
//! Space, the session or the screens (`platform::watch_system`), a task that
//! starts, or the key listener stopping. Only while a task runs does it also
//! look at the permissions every `WHILE_WORKING`, and after one was lost it
//! waits for it with growing pauses (`Backoff`), never forever.
//!
//! A controlled session (`rules::controlled_by`): `refusal` answers every
//! request, `uia` and the dictation's reading of the screen stop at
//! `may_look`, the wake word listener closes, and every overlay is ordered
//! out. Nothing is shown over the app that holds the Mac: the menu bar menu
//! says why Flow is quiet, and the dictation popup answers only when the person
//! asks for something. When it ends the same things come back by themselves,
//! and a task that was cut off is offered with the Kill Switch's continuation
//! card (`crate::kill`); it never goes on without the person.

use flowship_core::restricted::{self as rules, Backoff, Change, FrontApp, Grants, Need, Presentation, Session, Signed};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::platform::{self, PermissionKind, PermissionState, SystemFacts};
use crate::state::AppState;

/// How often the permissions are looked at while a task runs.
const WHILE_WORKING: Duration = Duration::from_secs(3);

/// An app holds this Mac in a controlled session. Read on every action, so an atomic.
static CONTROLLED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Inner {
    facts: SystemFacts,
    /// The app that holds the session, and how it is signed once that is known.
    holder: Option<(FrontApp, Presentation, Signed)>,
    /// Permissions a task lost and Flow waits for.
    missing: Vec<Need>,
}

static STATE: Mutex<Option<Inner>> = Mutex::new(None);
static THREAD: OnceLock<Sender<Event>> = OnceLock::new();

enum Event {
    Facts(SystemFacts),
    /// Something changed that the system's own events do not say (a task started, the key listener stopped).
    Look,
}

fn with<T>(f: impl FnOnce(&mut Inner) -> T) -> T {
    let mut state: MutexGuard<'_, Option<Inner>> = STATE.lock().unwrap_or_else(|p| p.into_inner());
    f(state.get_or_insert_with(Inner::default))
}

/* ------------------------------------------------------------- the gates */

/// Why Flow does nothing now, when an app holds this Mac in a controlled session.
pub fn refusal() -> Option<String> {
    if !CONTROLLED.load(Ordering::SeqCst) {
        return None;
    }
    let app = with(|s| s.holder.as_ref().map(|(app, ..)| app.clone())).unwrap_or_default();
    Some(rules::paused_line(crate::brand::assistant_name(), &app))
}

/// `refusal` for a command: Err with the line.
pub fn check() -> Result<(), String> {
    refusal().map_or(Ok(()), Err)
}

/// FlowShip may read the screen and the text around the cursor.
pub fn may_look() -> bool {
    rules::allowed(CONTROLLED.load(Ordering::SeqCst)).look
}

/// FlowShip's overlays may be on screen.
pub fn may_show() -> bool {
    rules::allowed(CONTROLLED.load(Ordering::SeqCst)).overlays
}

/// Counts the moments a missing permission may have come back, for the threads that wait for one.
static MAY_BE_BACK: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

fn may_be_back() {
    *MAY_BE_BACK.0.lock().unwrap_or_else(|p| p.into_inner()) += 1;
    MAY_BE_BACK.1.notify_all();
}

/// Waits `ms` (None: as long as it takes), or until a missing permission may have come back: System Settings came
/// forward or left, or FlowShip asked for one. True when that ended the wait.
pub fn wait_for_permission(ms: Option<u64>) -> bool {
    let count = MAY_BE_BACK.0.lock().unwrap_or_else(|p| p.into_inner());
    let before = *count;
    match ms {
        Some(ms) => MAY_BE_BACK.1.wait_timeout_while(count, Duration::from_millis(ms), |now| *now == before).map_or(true, |(_, timed)| !timed.timed_out()),
        None => {
            drop(MAY_BE_BACK.1.wait_while(count, |now| *now == before));
            true
        }
    }
}

/// Something may have changed: look again soon. Never waits.
pub fn look_now() {
    may_be_back();
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(Event::Look);
    }
}

/* ------------------------------------------------------------ the thread */

/// Starts watching. Once, at launch, after the windows' state is managed.
pub fn start(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<Event>();
    if THREAD.set(tx.clone()).is_err() {
        return;
    }
    let heard = Mutex::new(tx);
    platform::watch_system(Box::new(move |facts| {
        if let Ok(tx) = heard.lock() {
            let _ = tx.send(Event::Facts(facts));
        }
    }));
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("flowship-restricted".into()).spawn(move || watch(&app, &rx));
    if let Err(e) = spawned {
        log::error!("restricted: the watch could not start: {e}");
    }
}

fn watch(app: &AppHandle, rx: &mpsc::Receiver<Event>) {
    let own = app.config().identifier.clone();
    let mut session = Session::new();
    let mut grants = grants();
    let mut backoff = Backoff::new();
    loop {
        let now = platform::clock_ms();
        let waiting = with(|s| !s.missing.is_empty());
        let retry = if waiting { backoff.next_ms().map(Duration::from_millis) } else { None };
        let wait = [session.look_again_in(now).map(Duration::from_millis), crate::agent::run_going().then_some(WHILE_WORKING), retry].into_iter().flatten().min();
        let event = match wait {
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(event) => Some(event),
                Err(_) => return,
            },
        };
        match event {
            Some(Event::Facts(facts)) => {
                // The person was in System Settings: a permission may be back any moment.
                if facts.front.id == "com.apple.systempreferences" || with(|s| s.facts.front.id == "com.apple.systempreferences") {
                    backoff.reset();
                    may_be_back();
                }
                with(|s| s.facts = facts);
            }
            Some(Event::Look) => backoff.reset(),
            None => {}
        }
        let facts = with(|s| s.facts.clone());
        let holder = rules::controlled_by(&facts.front, facts.presentation, &own);
        match session.observe(holder, platform::clock_ms()) {
            Some(Change::Began(holder)) => begin(app, holder, &facts, true),
            Some(Change::Moved(holder)) => begin(app, holder, &facts, false),
            Some(Change::Ended(holder)) => end(app, &holder),
            None => {}
        }
        // Permissions matter while Flow works, and while one is missing; otherwise the next task's start looks.
        if waiting || crate::agent::run_going() {
            let next = self::grants();
            permissions(app, grants, next);
            grants = next;
        } else {
            grants = self::grants();
        }
    }
}

/* ---------------------------------------------------- a controlled session */

/// An app took the Mac. `first`: none had it before.
fn begin(app: &AppHandle, holder: FrontApp, facts: &SystemFacts, first: bool) {
    with(|s| s.holder = Some((holder.clone(), facts.presentation, Signed::Unknown)));
    CONTROLLED.store(true, Ordering::SeqCst);
    log::info!("restricted: {} holds this Mac in a controlled session ({:#x}); Flow is paused", holder.words(), facts.presentation.0);
    if first {
        // Kept before the task is stopped: its end forgets what it was doing.
        if crate::kill::keep(crate::kill::Reason::Controlled, holder.words()) {
            log::info!("restricted: the running task is kept, to be offered when this is over");
        }
        crate::emergency::suspend();
        crate::listen::settings_changed(app);
        show_overlays(app, false);
    }
    crate::tray::refresh_menu(app);
    publish(app);
    // How the app is signed, for the Mac access page: the disk is read, so not here.
    if let Some(path) = facts.path.clone() {
        let app = app.clone();
        let _ = std::thread::Builder::new().name("flowship-signed".into()).spawn(move || {
            let signed = platform::signed(std::path::Path::new(&path));
            with(|s| {
                if let Some(h) = s.holder.as_mut().filter(|h| h.0 == holder) {
                    h.2 = signed;
                }
            });
            publish(&app);
        });
    }
}

/// The session is over: everything that was put away comes back; nothing that was stopped starts.
fn end(app: &AppHandle, holder: &FrontApp) {
    CONTROLLED.store(false, Ordering::SeqCst);
    with(|s| s.holder = None);
    log::info!("restricted: the controlled session of {} is over", holder.words());
    show_overlays(app, true);
    crate::listen::settings_changed(app);
    crate::tray::refresh_menu(app);
    publish(app);
    crate::notch::notice(app, &rules::back_line(crate::brand::assistant_name(), holder), 6_000, None);
    crate::kill::offer(app);
}

/// Takes every standing overlay off the screen, or puts back the ones that stand there when Flow is free.
fn show_overlays(app: &AppHandle, on: bool) {
    crate::notch::set_allowed(app, on);
    if let Some(state) = app.try_state::<AppState>() {
        // A popup that is always there goes; the one for the person's own dictation still comes with it.
        let mode = state.settings.get().bubble;
        state.bubble.set_mode(if on || mode == crate::settings::BubbleMode::Never { mode } else { crate::settings::BubbleMode::WhileDictating });
    }
}

/* ------------------------------------------------------------- permissions */

fn granted(kind: PermissionKind) -> bool {
    platform::permission_state(kind) == PermissionState::Granted
}

fn grants() -> Grants {
    Grants { accessibility: granted(PermissionKind::Accessibility), screen_recording: granted(PermissionKind::ScreenRecording), microphone: granted(PermissionKind::Microphone) }
}

/// The Settings pane that gives `need` back, by the name the window's commands use.
fn pane(need: Need) -> &'static str {
    match need {
        Need::Accessibility => "accessibility",
        Need::ScreenRecording => "screenRecording",
        Need::Microphone => "microphone",
    }
}

/// A permission went away or came back.
fn permissions(app: &AppHandle, before: Grants, now: Grants) {
    let working = crate::agent::run_going();
    for need in before.lost(now) {
        log::warn!("restricted: {} was taken away{}", need.words(), if working { " while Flow worked" } else { "" });
        if !working {
            continue;
        }
        with(|s| {
            if !s.missing.contains(&need) {
                s.missing.push(need);
            }
        });
        if need.stops_a_task() {
            if crate::kill::keep(crate::kill::Reason::Permission, need.words()) {
                log::info!("restricted: the running task is kept, to be offered when {} is back", need.words());
            }
            crate::emergency::suspend();
        }
        crate::notch::notice(app, &rules::lost_line(crate::brand::assistant_name(), need), 20_000, Some(crate::notch::NoticeAction::Pane(pane(need))));
        crate::commands::emit_permissions(app.clone());
        publish(app);
    }
    let back: Vec<Need> = with(|s| {
        let back: Vec<Need> = s.missing.iter().copied().filter(|n| now.has(*n)).collect();
        s.missing.retain(|n| !now.has(*n));
        back
    });
    if back.is_empty() {
        return;
    }
    let names = back.iter().map(|n| n.words()).collect::<Vec<_>>().join(" and ");
    log::info!("restricted: {names} is back");
    crate::notch::notice(app, &format!("{} has {names} again.", crate::brand::assistant_name()), 5_000, None);
    crate::commands::emit_permissions(app.clone());
    publish(app);
    if with(|s| s.missing.is_empty()) {
        crate::kill::offer(app);
    }
}

/* -------------------------------------------------------- the Mac access page */

/// One line of the Mac access page (`AccessRow` in bridge/areas/restricted.ts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: &'static str,
    pub name: &'static str,
    /// Its state in words.
    pub state: String,
    /// What it means for FlowShip.
    pub affects: &'static str,
    /// Something to look at: the row is marked.
    pub attention: bool,
    /// The Settings pane that fixes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<&'static str>,
}

/// Who holds the Mac, when someone does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// "Flow is paused while ...".
    pub line: String,
    /// Only what was checked.
    pub facts: String,
    /// Apple's ways out, for a session the person did not start; empty when Apple has checked the app.
    pub advice: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_url: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub held: Option<Held>,
    pub rows: Vec<Row>,
    /// The rows as text, with nothing personal in it, for Copy details.
    pub details: String,
}

fn held() -> Option<Held> {
    with(|s| s.holder.clone()).map(|(app, presentation, signed)| {
        let advise = rules::offer_advice(signed);
        Held {
            line: rules::paused_line(crate::brand::assistant_name(), &app),
            facts: rules::facts(&app, presentation, signed),
            advice: if advise { rules::ADVICE.to_vec() } else { Vec::new() },
            support_url: advise.then_some(rules::SUPPORT_URL),
        }
    })
}

/// The `restricted` event, and the answer to a page that asks: is Flow paused, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Paused {
    pub held: Option<Held>,
}

fn publish(app: &AppHandle) {
    let _ = app.emit("restricted", Paused { held: held() });
}

/// What the rows are made of.
#[derive(Clone, Debug, Default)]
struct Seen {
    grants: Grants,
    presentation: Presentation,
    secure: (bool, Option<String>),
    session: (bool, bool),
    net: crate::net::Health,
    managed: Option<bool>,
}

fn rows_for(s: &Seen) -> Vec<Row> {
    let on = |yes: bool| if yes { "On" } else { "Off" }.to_string();
    let permission = |id, name, yes: bool, affects, pane| Row { id, name, state: on(yes), affects, attention: !yes, fix: (!yes).then_some(pane) };
    let p = s.presentation;
    vec![
        permission("accessibility", "Accessibility", s.grants.accessibility, "Your dictation key, the emergency stop's keys, typing into apps, and Flow working in them.", "accessibility"),
        permission("screen-recording", "Screen Recording", s.grants.screen_recording, "Flow seeing the window it works in.", "screenRecording"),
        permission("microphone", "Microphone", s.grants.microphone, "Dictation, the wake word, and talking to Flow.", "microphone"),
        Row {
            id: "automation",
            name: "Automation",
            state: "Asked per app, the first time".into(),
            affects: "Flow controlling apps such as Safari or Music directly.",
            attention: false,
            fix: Some("automation"),
        },
        Row {
            id: "front",
            name: "App in front",
            state: match (p.controlled(), p.full_screen(), p.hides_bars()) {
                (true, ..) => "Turned off app switching or Force Quit",
                (_, true, _) => "Full screen",
                (_, _, true) => "Hides the Dock or the menu bar",
                _ => "Nothing limited",
            }
            .into(),
            affects: "Full screen changes nothing. Flow pauses only when an app turns off app switching or Force Quit.",
            attention: p.controlled(),
            fix: None,
        },
        Row {
            id: "secure-input",
            name: "Secure typing",
            state: match &s.secure {
                (false, _) => "Off".into(),
                (true, Some(app)) => format!("On, by {app}"),
                (true, None) => "On".into(),
            },
            affects: "While an app has it on, as for a password, macOS hides your typing from FlowShip, and an Esc emergency stop may not be seen.",
            attention: s.secure.0,
            fix: None,
        },
        Row {
            id: "session",
            name: "This login",
            state: match s.session {
                (_, true) => "Screen locked",
                (false, _) => "Switched to another user",
                (true, false) => "Active",
            }
            .into(),
            affects: "Flow does nothing while the screen is locked or another user is on the screen.",
            attention: s.session != (true, false),
            fix: None,
        },
        Row {
            id: "network",
            name: "Internet",
            state: s.net.words(),
            affects: "Flow's cloud models, your account, downloads and updates. Dictation works without it.",
            attention: s.net.trouble(),
            fix: None,
        },
        Row {
            id: "proxy",
            name: "Network proxy",
            state: if s.net.proxied { "In use, from the system's settings" } else { "None" }.into(),
            affects: "FlowShip follows the proxy set in System Settings, a proxy file included.",
            attention: false,
            fix: None,
        },
        Row {
            id: "managed",
            name: "Device management",
            state: match s.managed {
                Some(true) => "Managed by an organization",
                Some(false) => "Not managed",
                None => "macOS did not say",
            }
            .into(),
            affects: "An organization's profile can turn permissions on or off. Only whoever manages the device can change that.",
            attention: false,
            fix: None,
        },
    ]
}

/// The rows as text. An app's name is left out: which apps someone uses is theirs.
fn details(version: &str, system: &str, held: bool, rows: &[Row]) -> String {
    let mut out = format!("{} {version}, {system}\nControlled session: {}\n", crate::brand::app_name(), if held { "yes" } else { "no" });
    for r in rows {
        let state = if r.id == "secure-input" && r.state.starts_with("On") { "On" } else { r.state.as_str() };
        out.push_str(&format!("{}: {state}\n", r.name));
    }
    out
}

/// Whether the device is enrolled in management: `profiles status -type enrollment`, Apple's documented command, which
/// needs no privilege for this. None when it does not answer in time or says something else.
fn managed() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("flowship-managed".into())
            .spawn(move || {
                let out = flowship_mcp::process::command("/usr/bin/profiles").args(["status", "-type", "enrollment"]).output();
                let _ = tx.send(out.ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()));
            })
            .ok()?;
        managed_from(&rx.recv_timeout(Duration::from_secs(3)).ok()??)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
/// Reads "MDM enrollment: Yes (User Approved)" or "MDM enrollment: No".
fn managed_from(text: &str) -> Option<bool> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix("MDM enrollment:"))?.trim().to_ascii_lowercase();
    match line.split(|c: char| !c.is_alphabetic()).next() {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    }
}

/// Everything on the Mac access page, read now.
#[tauri::command]
pub async fn access_report(app: AppHandle) -> Result<Access, String> {
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let seen = Seen {
            grants: grants(),
            presentation: with(|s| s.facts.presentation),
            secure: platform::secure_input(),
            session: platform::session_state(),
            net: crate::net::health(),
            managed: managed(),
        };
        let held = held();
        let rows = rows_for(&seen);
        let system = format!("macOS {}", crate::commands::machine().os_version);
        Access { details: details(&version, &system, held.is_some(), &rows), held, rows }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Whether Flow is paused now, for a page that just loaded.
#[tauri::command]
pub async fn restricted_now() -> Paused {
    Paused { held: held() }
}

/// Opens Apple's support page about starting in safe mode.
#[tauri::command]
pub async fn restricted_support(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_url(rules::SUPPORT_URL, None::<&str>).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_refused_while_no_app_holds_the_mac() {
        assert_eq!(check(), Ok(()));
        assert!(may_look() && may_show());
    }

    #[test]
    fn a_wait_for_a_permission_ends_when_it_may_be_back() {
        let began = std::time::Instant::now();
        let waiting = std::thread::spawn(|| wait_for_permission(None));
        // Until the thread waits, a notice could come too early for it: say it more than once.
        while !waiting.is_finished() && began.elapsed() < Duration::from_secs(5) {
            may_be_back();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(waiting.is_finished() && waiting.join().unwrap());
    }

    #[test]
    fn missing_permissions_are_marked_and_have_a_way_to_fix_them() {
        let all = Seen { grants: Grants { accessibility: true, screen_recording: true, microphone: true }, session: (true, false), managed: Some(false), ..Seen::default() };
        assert!(rows_for(&all).iter().all(|r| !r.attention), "{:?}", rows_for(&all));
        let none = Seen { grants: Grants::default(), ..all.clone() };
        for id in ["accessibility", "screen-recording", "microphone"] {
            let rows = rows_for(&none);
            let row = rows.iter().find(|r| r.id == id).unwrap();
            assert!(row.attention && crate::commands::settings_pane(row.fix.unwrap()).is_some(), "{row:?}");
        }
        let locked = Seen { session: (true, true), ..all };
        assert!(rows_for(&locked).iter().any(|r| r.id == "session" && r.state == "Screen locked" && r.attention));
    }

    #[test]
    fn copied_details_name_no_app() {
        let seen = Seen { secure: (true, Some("My Bank".into())), session: (true, false), ..Seen::default() };
        let rows = rows_for(&seen);
        assert!(rows.iter().any(|r| r.state == "On, by My Bank"));
        let text = details("1.0.0", "macOS 27.3", true, &rows);
        assert!(!text.contains("My Bank") && text.contains("Secure typing: On\n") && text.contains("Controlled session: yes"));
    }

    #[test]
    fn enrollment_is_read_or_left_open() {
        assert_eq!(managed_from("Enrolled via DEP: No\nMDM enrollment: No\n"), Some(false));
        assert_eq!(managed_from("Enrolled via DEP: Yes\nMDM enrollment: Yes (User Approved)\n"), Some(true));
        assert_eq!(managed_from("profiles: something went wrong"), None);
    }

    /// Every way into Flow's work asks `restricted` first. Read from the code, so a new one that forgets is found.
    #[test]
    fn every_way_in_is_gated() {
        let body = |source: &str, name: &str| {
            let from = source.split(name).nth(1).unwrap_or_else(|| panic!("{name}"));
            from.split("\n}\n").next().unwrap_or_default().to_string()
        };
        let agent = include_str!("agent.rs").replace("\r\n", "\n");
        for name in ["pub async fn plan_request(", "pub fn quick_plan(", "pub async fn run_plan(", "pub async fn continue_task(", "pub async fn agent_approve("] {
            assert!(body(&agent, name).contains("crate::restricted::check()?"), "{name}");
        }
        assert!(body(&include_str!("code/mod.rs").replace("\r\n", "\n"), "pub async fn code_start(").contains("crate::restricted::check()?"));
        assert!(body(&include_str!("agent/hear.rs").replace("\r\n", "\n"), "pub async fn begin(").contains("crate::restricted::check()?"));
        let wake = include_str!("wake.rs").replace("\r\n", "\n");
        for name in ["pub fn hand_to_flow(", "pub fn hand_request(", "pub fn hand_heard("] {
            assert!(body(&wake, name).contains("paused(app)"), "{name}");
        }
        assert!(include_str!("uia/mod.rs").contains("if let Some(line) = crate::restricted::refusal()"));
        assert!(include_str!("mcp/server.rs").contains("crate::restricted::refusal()"));
        let context = include_str!("platform/macos/context.rs");
        let read = context.split("pub(crate) fn capture_context(").nth(1).unwrap().split("read_text_around(").next().unwrap();
        assert!(read.contains("if !look {\n        return ctx;"), "nothing around the cursor is read in a controlled session");
        assert!(include_str!("approvals.rs").contains("crate::restricted::may_show()"));
    }
}
