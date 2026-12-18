//! Scheduled sessions (docs/schedule.md): a request Flow does later, once or
//! again and again, on this Mac (`agent`, in Ghost mode) or in the cloud
//! (`cloud`, on the person's own Anthropic key).
//!
//! One loop looks every `TICK` at the wall clock, so a Mac that slept catches
//! up as it wakes. A session due on this Mac starts when the rules allow it
//! (`flowship_core::schedule::may_run`: battery, heat, internet, Flow free)
//! and waits otherwise; after `LATE` it is left for its next time. A running
//! one stops when the battery gets low or the Mac gets hot with its lid
//! closed. The list is one entry in the database, saved before anything runs,
//! so a crash never runs a session twice.

pub mod awake;
pub mod cloud;

use crate::state::AppState;
use cloud::{Cloud, Ran, Setup};
use flowship_core::schedule::{self as rules, Clock, LATE, Moment, Wall, When};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const KEY: &str = "schedules";
const CLOUD_KEY: &str = "schedules.cloud";
/// The list changed.
pub const EVENT: &str = "schedules";
const TICK: Duration = Duration::from_secs(20);
/// How often cloud results are looked for while the Mac is on.
const CLOUD_EVERY: Duration = Duration::from_secs(5 * 60);
const MAX_SCHEDULES: usize = 50;
const MAX_REQUEST: usize = 2_000;
const MAX_RESULT: usize = 6_000;

/// `When` in bridge/areas/schedule.ts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WhenView {
    /// `at` is the wall clock, "2026-12-19T15:00".
    Once { at: String },
    /// Weekdays 0 (Sunday) to 6, and the time, "09:00".
    Weekly { days: Vec<u8>, at: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    #[default]
    Mac,
    Cloud,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Last {
    /// Seconds since 1970.
    pub at: i64,
    pub ok: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub request: String,
    pub when: WhenView,
    pub place: Place,
    pub on: bool,
    /// When it is due next, minutes on the wall clock; None when it is over.
    #[serde(default)]
    due: Option<i64>,
    #[serde(default)]
    pub last: Option<Last>,
    #[serde(default)]
    deployment: Option<String>,
    /// The cloud run whose result was already read.
    #[serde(default)]
    seen_run: Option<String>,
}

/// What the page shows of one (`ScheduledSession` in bridge/areas/schedule.ts).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    id: String,
    request: String,
    when: WhenView,
    words: String,
    next: Option<String>,
    place: Place,
    on: bool,
    /// "running", or why a due session waits, or nothing.
    state: Option<String>,
    last: Option<Last>,
}

/// `ScheduleSnapshot` in bridge/areas/schedule.ts.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    sessions: Vec<View>,
    /// An Anthropic key is saved, so the cloud can be chosen.
    cloud: bool,
    /// The lid-closed job is installed.
    lid: bool,
    /// The most one cloud run may spend, in US cents.
    cap_cents: u32,
}

fn parse_clock(text: &str) -> Option<Clock> {
    let (h, m) = text.split_once(':')?;
    let clock = Clock { hour: h.parse().ok()?, minute: m.parse().ok()? };
    (clock.hour < 24 && clock.minute < 60).then_some(clock)
}

fn parse_wall(text: &str) -> Option<Wall> {
    let (date, time) = text.split_once('T')?;
    let mut d = date.split('-');
    let (year, month, day) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let clock = parse_clock(time)?;
    let wall = Wall { year, month, day, hour: clock.hour, minute: clock.minute };
    // A date that is not on the calendar does not come back as itself.
    ((2020..2200).contains(&year) && (1..=12).contains(&month) && Wall::from_minutes(wall.minutes()) == wall).then_some(wall)
}

fn wall_text(w: Wall) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}", w.year, w.month, w.day, w.hour, w.minute)
}

impl WhenView {
    fn rule(&self) -> Option<When> {
        Some(match self {
            WhenView::Once { at } => When::Once { at: parse_wall(at)? },
            WhenView::Weekly { days, at } => {
                let mut days: Vec<u8> = days.iter().copied().filter(|d| *d < 7).collect();
                days.sort_unstable();
                days.dedup();
                if days.is_empty() {
                    return None;
                }
                When::Weekly { days, at: parse_clock(at)? }
            }
        })
    }

    fn of(when: &When) -> WhenView {
        match when {
            When::Once { at } => WhenView::Once { at: wall_text(*at) },
            When::Weekly { days, at } => WhenView::Weekly { days: days.clone(), at: format!("{:02}:{:02}", at.hour, at.minute) },
        }
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The wall clock of this Mac.
fn wall_now() -> Wall {
    let now = unix_now();
    Wall::from_minutes((now + crate::stats::local_offset_seconds(now)).div_euclid(60))
}

/// The moment a wall-clock minute is, in seconds since 1970.
fn unix_of(minutes: i64) -> i64 {
    let local = minutes * 60;
    let guess = local - crate::stats::local_offset_seconds(local);
    local - crate::stats::local_offset_seconds(guess)
}

/// This Mac's time zone name ("America/New_York"), from where macOS links it.
fn timezone() -> String {
    std::fs::read_link("/etc/localtime").ok().and_then(|p| p.to_str().and_then(|p| p.split("zoneinfo/").nth(1)).map(str::to_string)).unwrap_or_else(|| "UTC".into())
}

/* ------------------------------------------------------------- the list */

/// One change to the list at a time.
static LIST: Mutex<()> = Mutex::new(());
/// The session that runs on this Mac now, and what each due one waits for.
static RUNNING: Mutex<Option<String>> = Mutex::new(None);
static WAITING: Mutex<Vec<(String, &'static str)>> = Mutex::new(Vec::new());
static LOOPING: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn load(app: &AppHandle) -> Vec<Session> {
    let state = app.state::<AppState>();
    let Ok(Some(text)) = state.db.kv_get(KEY) else { return Vec::new() };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        log::warn!("schedule: the saved list could not be read ({e})");
        Vec::new()
    })
}

/// Changes the list and saves it; the page hears of it.
fn change<T>(app: &AppHandle, f: impl FnOnce(&mut Vec<Session>) -> T) -> Result<T, String> {
    let out = {
        let _one = lock(&LIST);
        let mut list = load(app);
        let out = f(&mut list);
        let text = serde_json::to_string(&list).map_err(|e| e.to_string())?;
        app.state::<AppState>().db.kv_set(KEY, &text).map_err(|_| "The schedule could not be saved.".to_string())?;
        out
    };
    tell(app);
    Ok(out)
}

fn tell(app: &AppHandle) {
    let _ = app.emit(EVENT, snapshot(app));
    plan_wake(app);
}

fn anthropic_key(app: &AppHandle) -> bool {
    app.state::<AppState>().db.keys_list().unwrap_or_default().iter().any(|k| k.provider == "anthropic")
}

fn snapshot(app: &AppHandle) -> Snapshot {
    let now = wall_now();
    let running = lock(&RUNNING).clone();
    let waiting = lock(&WAITING).clone();
    let sessions = load(app)
        .into_iter()
        .map(|s| View {
            words: s.when.rule().map(|r| r.words(now)).unwrap_or_default(),
            next: s.due.filter(|_| s.on).map(|d| wall_text(Wall::from_minutes(d))),
            state: if running.as_deref() == Some(&s.id) { Some("running".into()) } else { waiting.iter().find(|(id, _)| *id == s.id).map(|(_, why)| why.to_string()) },
            id: s.id,
            request: s.request,
            when: s.when,
            place: s.place,
            on: s.on,
            last: s.last,
        })
        .collect();
    Snapshot { sessions, cloud: anthropic_key(app), lid: awake::lid_ready(), cap_cents: cloud::CAP_CENTS }
}

/// Tells the lid-closed job when to wake the Mac next, and that nothing runs now.
fn plan_wake(app: &AppHandle) {
    if !awake::lid_ready() || lock(&RUNNING).is_some() {
        return;
    }
    let next = load(app).iter().filter(|s| s.on && s.place == Place::Mac).filter_map(|s| s.due).min().map_or(0, |d| unix_of(d) - 45);
    awake::write_request(0, next.max(0));
}

/* --------------------------------------------------------------- adding */

/// "Every weekday at 9 summarize the news": saved, and the line that says so. None when the words do not say when.
pub async fn from_words(app: &AppHandle, request: &str) -> Option<Result<String, String>> {
    let now = wall_now();
    let (when, rest) = rules::parse(request, now)?;
    // Where it says nothing about this Mac and a key is saved, the cloud does it, so the Mac need not be on.
    let place = if rules::place(&rest) == rules::Place::Cloud && anthropic_key(app) { Place::Cloud } else { Place::Mac };
    let line = format!("Scheduled: {}, {}. {}", when.words(now).to_lowercase(), if place == Place::Cloud { "in the cloud" } else { "on this Mac" }, rest);
    Some(add(app, rest, WhenView::of(&when), place).await.map(|_| line))
}

async fn add(app: &AppHandle, request: String, when: WhenView, place: Place) -> Result<String, String> {
    let request = request.trim().to_string();
    if request.is_empty() {
        return Err("Say what Flow should do.".into());
    }
    if request.chars().count() > MAX_REQUEST {
        return Err("That request is very long.".into());
    }
    let rule = when.rule().ok_or("Choose a day and a time.")?;
    let due = rule.next(wall_now()).ok_or("That time has passed.")?.minutes();
    if load(app).len() >= MAX_SCHEDULES {
        return Err(format!("There are already {MAX_SCHEDULES} scheduled sessions. Remove one first."));
    }
    let deployment = match place {
        Place::Cloud => Some(deploy(app, &request, &rule).await?),
        Place::Mac => None,
    };
    let session = Session { id: crate::db::new_id(), request, when, place, on: true, due: Some(due), last: None, deployment, seen_run: None };
    let id = session.id.clone();
    change(app, |list| list.push(session))?;
    log::info!("schedule: added one ({})", if place == Place::Cloud { "cloud" } else { "this Mac" });
    Ok(id)
}

async fn cloud(app: &AppHandle) -> Result<Cloud, String> {
    if !anthropic_key(app) {
        return Err("Cloud sessions run on an Anthropic key. Add one in Code, Key and folder.".into());
    }
    let http = app.state::<crate::code::CodeState>().http()?;
    let key = tauri::async_runtime::spawn_blocking(|| crate::keys::load_secret("anthropic")).await.map_err(|_| "The keychain did not answer.".to_string())??;
    Ok(Cloud { http, key: key.ok_or("The Anthropic key is missing from the keychain. Add it again in Code, Key and folder.")? })
}

async fn deploy(app: &AppHandle, request: &str, rule: &When) -> Result<String, String> {
    let cloud = cloud(app).await?;
    let saved: Option<Setup> = app.state::<AppState>().db.kv_get(CLOUD_KEY).ok().flatten().and_then(|t| serde_json::from_str(&t).ok());
    let setup = match saved {
        Some(setup) => setup,
        None => make_setup(app, &cloud).await?,
    };
    let name: String = format!("FlowShip: {request}");
    match cloud.deploy(&setup, &name, request, &rule.cron(), &timezone()).await {
        // The agent or the environment is gone (deleted in the Console, or another key is in use): make them once more.
        Err(e) if cloud::setup_is_gone(&e) => {
            let setup = make_setup(app, &cloud).await?;
            cloud.deploy(&setup, &name, request, &rule.cron(), &timezone()).await
        }
        other => other,
    }
}

async fn make_setup(app: &AppHandle, cloud: &Cloud) -> Result<Setup, String> {
    let setup = cloud.setup().await?;
    if let Ok(text) = serde_json::to_string(&setup) {
        let _ = app.state::<AppState>().db.kv_set(CLOUD_KEY, &text);
    }
    Ok(setup)
}

/* -------------------------------------------------------------- running */

/// What to do with a due session.
#[derive(Debug, PartialEq)]
enum Turn {
    NotYet,
    Run,
    /// Its time is long past: the next one.
    TooLate,
}

fn turn(due: i64, now: i64) -> Turn {
    if now < due {
        Turn::NotYet
    } else if now - due > LATE {
        Turn::TooLate
    } else {
        Turn::Run
    }
}

/// Starts the loop, once.
pub fn start(app: &AppHandle) {
    if LOOPING.swap(true, Ordering::SeqCst) {
        return;
    }
    plan_wake(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut cloud_at: Option<Instant> = None;
        loop {
            tick(&app).await;
            if cloud_at.is_none_or(|t| t.elapsed() >= CLOUD_EVERY) {
                cloud_at = Some(Instant::now());
                fetch_cloud(&app).await;
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

async fn tick(app: &AppHandle) {
    let now = wall_now().minutes();
    let due: Vec<Session> = load(app).into_iter().filter(|s| s.on && s.place == Place::Mac && s.due.is_some_and(|d| turn(d, now) != Turn::NotYet)).collect();
    if due.is_empty() {
        if !std::mem::take(&mut *lock(&WAITING)).is_empty() {
            tell(app);
        }
        return;
    }
    for session in &due {
        if turn(session.due.unwrap_or(now), now) == Turn::TooLate {
            let why = lock(&WAITING).iter().find(|(id, _)| *id == session.id).map_or("This Mac was asleep or FlowShip was closed", |(_, w)| w);
            let text = format!("Skipped. {why}, and its time passed.");
            let _ = change(app, |list| after(list, &session.id, Some(Last { at: unix_now(), ok: false, text })));
        }
    }
    let Some(next) = due.into_iter().find(|s| turn(s.due.unwrap_or(now), now) == Turn::Run) else { return };
    match rules::may_run(&moment(app).await) {
        Ok(()) => {
            lock(&WAITING).clear();
            run_on_mac(app, next).await;
        }
        Err(wait) => {
            let mut waiting = lock(&WAITING);
            let entry = (next.id, wait.words());
            if !waiting.contains(&entry) {
                log::info!("schedule: a session waits ({wait:?})");
                *waiting = vec![entry];
                drop(waiting);
                tell(app);
            }
        }
    }
}

/// Moves a session to its next time, keeping how this one went. A one-time session is over.
fn after(list: &mut [Session], id: &str, last: Option<Last>) {
    if let Some(s) = list.iter_mut().find(|s| s.id == id) {
        s.due = s.when.rule().and_then(|r| r.next(wall_now())).map(Wall::minutes);
        s.on &= s.due.is_some();
        if last.is_some() {
            s.last = last;
        }
    }
}

async fn moment(app: &AppHandle) -> Moment {
    let busy = crate::agent::busy(app) || crate::listen::mic().dictation || crate::lesson::active();
    let online = online(app).await;
    tauri::async_runtime::spawn_blocking(move || awake::moment(online, busy)).await.unwrap_or(Moment { on_power: true, battery: None, lid_closed: false, online, hot: false, busy })
}

/// The provider Flow would use answers at all.
async fn online(app: &AppHandle) -> bool {
    let Some(http) = app.try_state::<crate::code::CodeState>().and_then(|c| c.http().ok()) else { return false };
    let state = app.state::<AppState>();
    let keys = state.db.keys_list().unwrap_or_default();
    let base = crate::code::choose_for_flow(&keys, crate::account::premium_access(app).as_ref()).map_or_else(|_| "https://api.anthropic.com".to_string(), |c| c.base_url);
    http.head(base).timeout(Duration::from_secs(8)).send().await.is_ok()
}

const CONTEXT: &str = "(The person scheduled this and may not be at the Mac. Do the whole request without asking. If it needs something only they can do, stop and say what in one sentence. End with one or two sentences on what was done.)";

async fn run_on_mac(app: &AppHandle, session: Session) {
    {
        let mut running = lock(&RUNNING);
        if running.is_some() {
            return;
        }
        *running = Some(session.id.clone());
    }
    // Its next time is saved before it starts, so a crash in the middle never runs it again.
    let _ = change(app, |list| after(list, &session.id, None));
    let _awake = awake::Awake::hold();
    log::info!("schedule: a session starts on this Mac");
    let work = async {
        let plan = crate::agent::plan_request(app, session.request.clone(), Some(CONTEXT.into()), crate::agent::Origin::Person).await?;
        if plan.steps.is_empty() {
            return Err(plan.reply.unwrap_or(plan.summary));
        }
        // Nothing comes forward: the person may be in the middle of something, or the lid may be closed.
        Ok((plan.id.clone(), crate::agent::run_plan(app, &plan.id, Some(crate::agent::Mode::Ghost)).await?))
    };
    tokio::pin!(work);
    let mut stopped = None;
    let result = loop {
        if awake::lid_ready() {
            awake::write_request(unix_now() + 180, 0);
        }
        tokio::select! {
            result = &mut work => break result,
            () = tokio::time::sleep(Duration::from_secs(30)), if stopped.is_none() => {
                let now = tauri::async_runtime::spawn_blocking(|| awake::moment(true, false)).await;
                if let Some(wait) = now.ok().and_then(|m| rules::must_stop(&m)) {
                    log::info!("schedule: the session stops ({wait:?})");
                    stopped = Some(wait);
                    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
                        agent.stop_active();
                    }
                }
            }
        }
    };
    let last = match (stopped, result) {
        (Some(wait), _) => Last { at: unix_now(), ok: false, text: format!("Stopped early. {}.", wait.words()) },
        (None, Ok((_, plan))) => {
            let ok = plan.steps.iter().all(|s| s.status == crate::agent::StepStatus::Done);
            let text = plan.steps.iter().rev().find_map(|s| s.result.clone()).or(plan.reply).unwrap_or_else(|| "Done.".into());
            Last { at: unix_now(), ok, text }
        }
        (None, Err(e)) => Last { at: unix_now(), ok: false, text: e },
    };
    log::info!("schedule: the session ended ({})", if last.ok { "done" } else { "not done" });
    *lock(&RUNNING) = None;
    let _ = change(app, |list| keep(list, &session.id, last));
}

fn keep(list: &mut [Session], id: &str, mut last: Last) {
    last.text = last.text.chars().take(MAX_RESULT).collect();
    if let Some(s) = list.iter_mut().find(|s| s.id == id) {
        s.last = Some(last);
    }
}

/// Reads what finished in the cloud since the last look.
async fn fetch_cloud(app: &AppHandle) {
    let sessions: Vec<Session> = load(app).into_iter().filter(|s| s.deployment.is_some()).collect();
    if sessions.is_empty() {
        return;
    }
    let Ok(cloud) = cloud(app).await else { return };
    for s in sessions {
        let Some(deployment) = &s.deployment else { continue };
        let run = match cloud.latest_run(deployment).await {
            Ok(Some((run, started))) if s.seen_run.as_deref() != Some(&run) => (run, started),
            Ok(_) => continue,
            Err(e) => {
                log::info!("schedule: the cloud could not be asked ({e})");
                return;
            }
        };
        let last = match &run.1 {
            Err(why) => Last { at: unix_now(), ok: false, text: why.clone() },
            Ok(session) => match cloud.session(session).await {
                Ok(Ran::Done(text)) => Last { at: unix_now(), ok: true, text },
                Ok(Ran::Failed(text)) => Last { at: unix_now(), ok: false, text },
                Ok(Ran::Going) | Err(_) => continue,
            },
        };
        if let Ok(session) = &run.1 {
            cloud.forget(session).await;
        }
        let once = matches!(s.when, WhenView::Once { .. });
        let over = once && cloud.archive(deployment).await.is_ok();
        let _ = change(app, |list| {
            keep(list, &s.id, last);
            after(list, &s.id, None);
            if let Some(x) = list.iter_mut().find(|x| x.id == s.id) {
                x.seen_run = Some(run.0.clone());
                if over {
                    x.deployment = None;
                }
            }
        });
        log::info!("schedule: a cloud session's result came");
    }
}

/* ------------------------------------------------------------- commands */

#[tauri::command]
pub async fn schedule_list(app: AppHandle) -> Snapshot {
    snapshot(&app)
}

/// What the words of the form's field say about when, for its other fields: the rule and the rest.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    when: WhenView,
    request: String,
    words: String,
}

#[tauri::command]
pub fn schedule_read(text: String) -> Option<Reading> {
    let now = wall_now();
    rules::parse(&text, now).map(|(when, request)| Reading { words: when.words(now), when: WhenView::of(&when), request })
}

#[tauri::command]
pub async fn schedule_add(app: AppHandle, request: String, when: WhenView, place: Place) -> Result<String, String> {
    add(&app, request, when, place).await
}

#[tauri::command]
pub async fn schedule_set(app: AppHandle, id: String, on: bool) -> Result<(), String> {
    let session = load(&app).into_iter().find(|s| s.id == id).ok_or("That session is gone.")?;
    let due = session.when.rule().and_then(|r| r.next(wall_now())).map(Wall::minutes);
    if on && due.is_none() {
        return Err("Its time has passed. Add it again with a new time.".into());
    }
    if let Some(deployment) = &session.deployment {
        cloud(&app).await?.pause(deployment, !on).await?;
    }
    change(&app, |list| {
        if let Some(s) = list.iter_mut().find(|s| s.id == id) {
            (s.on, s.due) = (on, due);
        }
    })
}

#[tauri::command]
pub async fn schedule_remove(app: AppHandle, id: String) -> Result<(), String> {
    let session = load(&app).into_iter().find(|s| s.id == id).ok_or("That session is gone.")?;
    // Off the list only once the cloud has ended it, so nothing goes on running and spending unseen.
    if let Some(deployment) = &session.deployment {
        cloud(&app).await?.archive(deployment).await.map_err(|e| format!("It is still scheduled in the cloud, so it stays here. {e}"))?;
    }
    change(&app, |list| list.retain(|s| s.id != id))
}

#[tauri::command]
pub async fn schedule_run(app: AppHandle, id: String) -> Result<(), String> {
    let session = load(&app).into_iter().find(|s| s.id == id).ok_or("That session is gone.")?;
    if let Some(deployment) = &session.deployment {
        return cloud(&app).await?.run_now(deployment).await;
    }
    rules::may_run(&moment(&app).await).map_err(|w| format!("{}.", w.words()))?;
    tauri::async_runtime::spawn(async move { run_on_mac(&app, session).await });
    Ok(())
}

/// "Keep working with the lid closed". macOS asks for an administrator's password.
#[tauri::command]
pub async fn schedule_lid(app: AppHandle, on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || awake::set_lid(on)).await.map_err(|_| "macOS did not answer.".to_string())??;
    tell(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(when: WhenView) -> Session {
        Session { id: "s".into(), request: "Upload this video".into(), when, place: Place::Mac, on: true, due: Some(1), last: None, deployment: None, seen_run: None }
    }

    #[test]
    fn times_go_to_the_page_and_back() {
        let wall = parse_wall("2026-12-19T15:05").unwrap();
        assert_eq!(wall_text(wall), "2026-12-19T15:05");
        for bad in ["2026-02-30T10:00", "2026-13-01T10:00", "2026-12-19", "x", "2026-12-19T24:00", "1999-01-01T00:00"] {
            assert_eq!(parse_wall(bad), None, "{bad}");
        }
        assert_eq!(WhenView::Weekly { days: vec![], at: "09:00".into() }.rule(), None);
        let weekly = WhenView::Weekly { days: vec![5, 1, 1, 9], at: "09:30".into() };
        assert_eq!(WhenView::of(&weekly.rule().unwrap()), WhenView::Weekly { days: vec![1, 5], at: "09:30".into() });
        let json = serde_json::to_value(&weekly).unwrap();
        assert_eq!(json["kind"], "weekly");
    }

    #[test]
    fn the_wall_clock_and_the_moment_agree() {
        let now = wall_now();
        let back = unix_of(now.minutes());
        assert!((unix_now() - back).abs() < 120, "{back} against {}", unix_now());
        assert!(!timezone().is_empty());
    }

    #[test]
    fn a_session_runs_when_due_and_not_long_after() {
        assert_eq!(turn(100, 99), Turn::NotYet);
        assert_eq!(turn(100, 100), Turn::Run);
        assert_eq!(turn(100, 100 + LATE), Turn::Run);
        assert_eq!(turn(100, 101 + LATE), Turn::TooLate);
    }

    #[test]
    fn a_one_time_session_is_over_after_it_ran_and_a_repeating_one_moves_on() {
        let mut list = vec![session(WhenView::Once { at: "2021-01-01T09:00".into() })];
        after(&mut list, "s", None);
        assert!(!list[0].on && list[0].due.is_none());
        let mut list = vec![session(WhenView::Weekly { days: (0..7).collect(), at: "09:00".into() })];
        after(&mut list, "s", None);
        assert!(list[0].on && list[0].due.unwrap() > wall_now().minutes());
        keep(&mut list, "s", Last { at: 1, ok: true, text: "x".repeat(MAX_RESULT * 2) });
        assert_eq!(list[0].last.as_ref().unwrap().text.len(), MAX_RESULT);
    }

    /// Its next time is saved before a session starts, and a cloud session leaves the list only after the cloud ended it.
    #[test]
    fn nothing_runs_twice_or_unseen() {
        let code = include_str!("mod.rs").split("#[cfg(test)]").next().unwrap().to_string();
        let run = code.split("async fn run_on_mac(").nth(1).unwrap();
        assert!(run.find("after(list, &session.id, None)").unwrap() < run.find("plan_request(").unwrap());
        let remove = code.split("pub async fn schedule_remove(").nth(1).unwrap();
        assert!(remove.find(".archive(deployment)").unwrap() < remove.find("list.retain(").unwrap());
    }
}
