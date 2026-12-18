//! The dictation streak and usage totals (decision D76): per-day totals in the database,
//! the streak rules from `flowship_core::streak`, and a `stats` event after each finished
//! dictation. Mirrors `apps/desktop/src/lib/streak.ts`, which the browser preview uses.

use crate::state::AppState;
use flowship_core::streak;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDay {
    pub date: String,
    pub words: u64,
    pub tokens: u64,
    pub seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStats {
    pub streak: u32,
    pub best_streak: u32,
    pub active_today: bool,
    pub total_words: u64,
    pub total_tokens: u64,
    pub total_seconds: u64,
    pub since: Option<String>,
    pub days: Vec<UsageDay>,
}

/// Today's date on the Mac's own clock and time zone.
pub fn today() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| i64::try_from(d.as_secs()).unwrap_or(0)).unwrap_or(0);
    streak::local_date(now, local_offset_seconds(now))
}

/// The local time of day now, as "14:03:12".
pub fn clock_now() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| i64::try_from(d.as_secs()).unwrap_or(0)).unwrap_or(0);
    let local = (now + local_offset_seconds(now)).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", local / 3600, local % 3600 / 60, local % 60)
}

#[cfg(unix)]
pub(crate) fn local_offset_seconds(unix: i64) -> i64 {
    let t = unix as libc::time_t;
    // SAFETY: `tm` is plain data that localtime_r fills in; both live for the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    if ok { tm.tm_gmtoff as i64 } else { 0 }
}

/// Windows counts days in UTC until a local-time source is added there.
#[cfg(not(unix))]
pub(crate) fn local_offset_seconds(_unix: i64) -> i64 {
    0
}

/// The stats for stored per-day totals (any order) as of `today`.
pub fn build(days: &[(String, u64, u64, u64)], today: &str) -> UsageStats {
    let active: BTreeSet<String> = days.iter().filter(|d| d.1 > 0).map(|d| d.0.clone()).collect();
    let by_date: HashMap<&str, &(String, u64, u64, u64)> = days.iter().map(|d| (d.0.as_str(), d)).collect();
    let calendar = (0..streak::CALENDAR_DAYS)
        .rev()
        .map(|back| {
            let date = streak::add_days(today, -back);
            match by_date.get(date.as_str()) {
                Some(&(_, words, tokens, seconds)) => UsageDay { date, words: *words, tokens: *tokens, seconds: *seconds },
                None => UsageDay { date, words: 0, tokens: 0, seconds: 0 },
            }
        })
        .collect();
    UsageStats {
        streak: streak::current_streak(&active, today),
        best_streak: streak::best_streak(&active),
        active_today: active.contains(today),
        total_words: days.iter().map(|d| d.1).sum(),
        total_tokens: days.iter().map(|d| d.2).sum(),
        total_seconds: days.iter().map(|d| d.3).sum(),
        since: active.iter().next().cloned(),
        days: calendar,
    }
}

pub fn get(app: &AppHandle) -> Result<UsageStats, String> {
    let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
    let days = state.db.usage_days()?;
    Ok(build(&days, &today()))
}

/// Counts one finished dictation and tells the windows. Empty text does not count.
pub fn record(app: &AppHandle, text: &str, duration_ms: u64) {
    let words = text.split_whitespace().count() as u64;
    if words == 0 {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else { return };
    if let Err(e) = state.db.usage_add(&today(), words, streak::estimate_tokens(text), duration_ms.div_ceil(1000)) {
        log::warn!("could not count this dictation for the streak: {e}");
        return;
    }
    match get(app) {
        Ok(stats) => {
            let _ = app.emit("stats", &stats);
        }
        Err(e) => log::warn!("could not read the streak: {e}"),
    }
}

#[tauri::command]
pub async fn stats_get(app: AppHandle) -> Result<UsageStats, String> {
    get(&app)
}

#[tauri::command]
pub async fn stats_reset(app: AppHandle) -> Result<UsageStats, String> {
    let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
    state.db.usage_reset()?;
    let stats = get(&app)?;
    let _ = app.emit("stats", &stats);
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_same_stats_as_the_preview() {
        let days = vec![("2026-12-02".to_string(), 10, 13, 4), ("2026-12-01".to_string(), 5, 7, 2)];
        let s = build(&days, "2026-12-02");
        assert_eq!((s.streak, s.best_streak, s.active_today), (2, 2, true));
        assert_eq!((s.total_words, s.total_tokens, s.total_seconds), (15, 20, 6));
        assert_eq!(s.since.as_deref(), Some("2026-12-01"));
        assert_eq!(s.days.len(), 84);
        assert_eq!(s.days.last().map(|d| (d.date.as_str(), d.words)), Some(("2026-12-02", 10)));
        let v = serde_json::to_value(&s).unwrap();
        assert!(v.get("bestStreak").is_some() && v.get("activeToday").is_some() && v.get("totalTokens").is_some());
    }

    #[test]
    fn yesterday_keeps_the_streak_alive() {
        let days = vec![("2026-12-01".to_string(), 5, 7, 2)];
        let s = build(&days, "2026-12-02");
        assert_eq!((s.streak, s.active_today), (1, false));
    }

    #[test]
    fn today_has_a_date() {
        let t = today();
        assert_eq!(t.len(), 10);
        assert_eq!(streak::add_days(&t, 0), t);
    }
}
