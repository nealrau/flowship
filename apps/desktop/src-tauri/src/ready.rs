//! FlowShip is ready the moment it is open (owner, 2026-12-17: "When
//! FlowShip is open, it's ready to go with everything up").
//!
//! At launch, after the windows are made, `start` brings everything up in
//! the background, one after another so nothing competes with the person's
//! first dictation: the speech helper, the open speech model, the permission
//! states, a connection to the AI provider of the key Flow uses, then (only
//! once no dictation is running, and only while the Mac has memory to spare)
//! Flow's on-device model and the voice worker. One line in the log says
//! "ready in N ms" with each part's time.
//!
//! The provider connection is opened with a request that carries nothing (a
//! HEAD to the provider's address, no key, no content) so the first Agent
//! request skips the DNS, TCP and TLS set-up, and it is refreshed before the
//! provider's idle timeout while the person is at the Mac.
//!
//! Keeping warm (`keep_warm`): the model and voice workers used to close a
//! few minutes after their last use. Now, when their idle time comes, they
//! stay while the Mac's memory pressure is normal and close when it is
//! raised, and the log says which and why.

use serde_json::json;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// How often the provider connection is refreshed while the person is at the Mac: under the idle timeouts
/// providers' front ends use for a kept-alive connection (about a minute and more).
pub const REFRESH_EVERY: Duration = Duration::from_secs(50);
/// The heavy parts wait at most this long for a dictation in progress to end.
const AFTER_DICTATION: Duration = Duration::from_secs(20);

/// The Mac's memory pressure, as the system reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure {
    Normal,
    Warn,
    Critical,
    Unknown,
}

impl Pressure {
    /// `kern.memorystatus_vm_pressure_level`: 1 normal, 2 warn, 4 critical.
    pub fn from_level(level: i64) -> Pressure {
        match level {
            1 => Pressure::Normal,
            2 => Pressure::Warn,
            4 => Pressure::Critical,
            _ => Pressure::Unknown,
        }
    }
}

/// Whether an idle worker stays loaded: yes while memory pressure is normal; no when it is raised, or when it
/// cannot be read (the old rule: close when idle). The reason, for the log, when it goes.
pub fn keep_for(p: Pressure) -> Result<(), &'static str> {
    match p {
        Pressure::Normal => Ok(()),
        Pressure::Warn => Err("idle, memory is getting tight"),
        Pressure::Critical => Err("idle, memory is tight"),
        Pressure::Unknown => Err("idle"),
    }
}

/// The memory pressure now.
pub fn pressure() -> Pressure {
    #[cfg(target_os = "macos")]
    {
        let mut level: libc::c_int = 0;
        let mut size = std::mem::size_of::<libc::c_int>();
        // SAFETY: a read-only sysctl into a c_int of the size given.
        let ok = unsafe { libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &raw mut size, std::ptr::null_mut(), 0) } == 0;
        if ok { Pressure::from_level(i64::from(level)) } else { Pressure::Unknown }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Pressure::Unknown
    }
}

static KEPT_SAID: AtomicBool = AtomicBool::new(false);

/// An idle worker's time came: Ok to keep it loaded, Err with why to close it. Logged once while kept.
pub fn keep_warm(what: &str) -> Result<(), &'static str> {
    if cfg!(test) {
        // Tests of the workers' own idle close.
        return Err("idle");
    }
    let p = pressure();
    match keep_for(p) {
        Ok(()) => {
            if !KEPT_SAID.swap(true, Ordering::SeqCst) {
                log::info!("ready: the {what} stays loaded while idle (memory pressure normal)");
            }
            Ok(())
        }
        Err(why) => {
            KEPT_SAID.store(false, Ordering::SeqCst);
            log::info!("ready: the {what} lets go ({why}, pressure {p:?})");
            Err(why)
        }
    }
}

/// One part brought up at launch, and how long it took (None: not needed on this Mac or with these settings).
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub ms: Option<u128>,
    pub note: Option<String>,
}

/// The launch line: "ready in N ms (engine 40 ms, speech 150 ms, ...)".
pub fn ready_line(total_ms: u128, parts: &[Part]) -> String {
    let mut line = format!("ready in {total_ms} ms (");
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            line.push_str(", ");
        }
        match (p.ms, &p.note) {
            (Some(ms), None) => {
                let _ = write!(line, "{} {ms} ms", p.name);
            }
            (Some(ms), Some(note)) => {
                let _ = write!(line, "{} {ms} ms, {note}", p.name);
            }
            (None, Some(note)) => {
                let _ = write!(line, "{} {note}", p.name);
            }
            (None, None) => {
                let _ = write!(line, "{} skipped", p.name);
            }
        }
    }
    line.push(')');
    line
}

/// The order the parts come up in: the light ones the first dictation needs, then the connection, then the heavy
/// ones that must wait for a dictation in progress.
#[cfg_attr(not(test), allow(dead_code))]
pub const ORDER: [&str; 7] = ["engine", "speech", "sounds", "permissions", "provider", "language model", "voice"];

/// Brings everything up in the background, in `ORDER`. Never blocks the windows.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let began = Instant::now();
        let mut parts = Vec::new();
        let Some(state) = app.try_state::<AppState>() else { return };
        let settings = state.settings.get();

        let t = Instant::now();
        let engine_ok = state.engine.request("hello", json!({}), Duration::from_secs(10)).await.is_ok();
        parts.push(Part { name: "engine", ms: Some(t.elapsed().as_millis()), note: (!engine_ok).then(|| "not answering".into()) });

        // The open speech model: `Speech::prewarm` already started loading it at launch; wait for it here.
        let t = Instant::now();
        let mut loaded = state.speech.model_ready(&settings.speech_engine);
        while !loaded && t.elapsed() < Duration::from_secs(15) {
            tokio::time::sleep(Duration::from_millis(25)).await;
            loaded = state.speech.model_ready(&settings.speech_engine);
        }
        parts.push(Part { name: "speech", ms: Some(t.elapsed().as_millis()), note: (!loaded).then(|| "still loading".into()) });

        let t = Instant::now();
        let sounds = state.engine.request("prewarm", json!({ "speech": false, "llm": false, "sounds": true }), Duration::from_secs(5)).await.is_ok();
        parts.push(Part { name: "sounds", ms: Some(t.elapsed().as_millis()), note: (!sounds).then(|| "no output".into()) });

        let t = Instant::now();
        let _ = crate::commands::permission_status(&state).await;
        parts.push(Part { name: "permissions", ms: Some(t.elapsed().as_millis()), note: None });

        let t = Instant::now();
        let provider = connect(&app).await;
        parts.push(Part { name: "provider", ms: provider.as_ref().map(|_| t.elapsed().as_millis()), note: Some(provider.clone().unwrap_or_else(|| "no key in use".into())) });

        // The heavy parts: never while the person is dictating.
        let waited = Instant::now();
        while crate::listen::mic().dictation && waited.elapsed() < AFTER_DICTATION {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let roomy = keep_for(pressure()).is_ok();
        let models = state.paths.models();
        let t = Instant::now();
        if settings.polish_enabled() && crate::llm::RUNS_HERE && crate::llm::ready(&models) && roomy {
            crate::llm::warm(&models).await;
            parts.push(Part { name: "language model", ms: Some(t.elapsed().as_millis()), note: None });
        } else {
            parts.push(Part { name: "language model", ms: None, note: Some(if roomy { "not in use".into() } else { "left for memory".into() }) });
        }
        let t = Instant::now();
        let warmed = if roomy && settings.speak_replies { crate::voice::warm_worker(&models).await } else { None };
        match warmed {
            Some(result) => parts.push(Part { name: "voice", ms: Some(t.elapsed().as_millis()), note: result.err() }),
            // Flow's own voices are not here: the Mac voice that stands in is made ready instead of on the first reply.
            None => match if settings.speak_replies { crate::voice::warm_mac_voice(&app).await } else { None } {
                Some(ms) => parts.push(Part { name: "voice", ms: Some(ms), note: Some("Mac voice".into()) }),
                None => parts.push(Part { name: "voice", ms: None, note: Some("on first reply".into()) }),
            },
        }
        // The lesson window, hidden, so "teach me ..." opens it at once; not while memory is tight.
        if roomy && settings.abilities.lessons {
            let t = Instant::now();
            crate::lesson::prewarm(&app);
            parts.push(Part { name: "lessons", ms: Some(t.elapsed().as_millis()), note: None });
        }
        log::info!("{}", ready_line(began.elapsed().as_millis(), &parts));
        refresh_loop(app).await;
    });
}

/// The AI provider Flow's next task would use, as its base address.
fn provider_base(app: &AppHandle) -> Option<String> {
    let state = app.try_state::<AppState>()?;
    let keys = state.db.keys_list().ok()?;
    let premium = crate::account::premium_access(app);
    let choice = crate::code::choose_for_flow(&keys, premium.as_ref()).ok()?;
    Some(choice.base_url.clone())
}

/// Opens (or refreshes) the connection to the provider. Some(what happened) when there is a provider.
async fn connect(app: &AppHandle) -> Option<String> {
    let base = provider_base(app)?;
    let http = app.try_state::<crate::code::CodeState>()?.http().ok()?;
    let cold = Instant::now();
    crate::agent::task::warm(&http, &base).await;
    let cold = cold.elapsed().as_millis();
    let again = Instant::now();
    crate::agent::task::warm(&http, &base).await;
    let warm = again.elapsed().as_millis();
    let host = base.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("the provider").to_string();
    log::info!("ready: {host} connected (first request {cold} ms, then {warm} ms on the open connection)");
    Some(format!("{host}, first request {cold} ms, then {warm} ms"))
}

/// Keeps the provider connection open while the person is at the Mac.
async fn refresh_loop(app: AppHandle) {
    loop {
        tokio::time::sleep(REFRESH_EVERY).await;
        if !crate::platform::user_present() {
            continue;
        }
        let Some(base) = provider_base(&app) else { continue };
        let Some(http) = app.try_state::<crate::code::CodeState>().and_then(|c| c.http().ok()) else { continue };
        crate::agent::task::warm(&http, &base).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_workers_stay_while_the_mac_has_room_and_go_when_memory_is_tight() {
        assert_eq!(keep_for(Pressure::from_level(1)), Ok(()));
        assert!(keep_for(Pressure::from_level(2)).unwrap_err().contains("tight"));
        assert!(keep_for(Pressure::from_level(4)).unwrap_err().contains("tight"));
        assert_eq!(keep_for(Pressure::from_level(0)), Err("idle"), "unreadable: the old rule");
    }

    #[test]
    fn the_ready_line_names_each_part_and_its_time() {
        let parts = [
            Part { name: "engine", ms: Some(41), note: None },
            Part { name: "speech", ms: Some(152), note: None },
            Part { name: "provider", ms: Some(98), note: Some("api.anthropic.com".into()) },
            Part { name: "voice", ms: None, note: Some("on first reply".into()) },
            Part { name: "x", ms: None, note: None },
        ];
        assert_eq!(ready_line(3120, &parts), "ready in 3120 ms (engine 41 ms, speech 152 ms, provider 98 ms, api.anthropic.com, voice on first reply, x skipped)");
    }

    #[test]
    fn the_light_parts_come_first_and_the_heavy_ones_after_any_dictation() {
        // The first dictation needs the engine, the speech model and the sounds: they come first.
        assert_eq!(&ORDER[..3], &["engine", "speech", "sounds"]);
        let code = include_str!("ready.rs").split("#[cfg(test)]").next().unwrap_or_default().to_string();
        let start = code.split("pub fn start(").nth(1).unwrap();
        let mut at = 0;
        for name in ORDER {
            let found = start[at..].find(&format!("name: \"{name}\"")).unwrap_or_else(|| panic!("{name} out of order"));
            at += found;
        }
        let dictation = start.find("crate::listen::mic().dictation").unwrap();
        assert!(dictation < start.find("crate::llm::warm(").unwrap() && dictation < start.find("crate::voice::warm_worker(").unwrap());
        assert!(REFRESH_EVERY < Duration::from_secs(60));
    }
}
