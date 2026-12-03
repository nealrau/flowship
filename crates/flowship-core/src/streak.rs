//! The dictation streak (decision D76): pure date and streak arithmetic, mirrored by
//! `apps/desktop/src/lib/streak.ts` for the browser preview. Dates are local calendar
//! days as `YYYY-MM-DD`; callers supply today's local date.

use std::collections::BTreeSet;

/// Days the activity calendar shows (12 weeks).
pub const CALENDAR_DAYS: i64 = 84;

/// Tokens in text, estimated the usual way for English: about four characters per token.
pub fn estimate_tokens(text: &str) -> u64 {
    let n = text.trim().chars().count() as u64;
    if n == 0 { 0 } else { n.div_ceil(4).max(1) }
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date for days since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

fn parse(date: &str) -> Option<i64> {
    let mut it = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// `YYYY-MM-DD` for days since 1970-01-01.
pub fn format_day(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `date` moved by `n` days, or the input unchanged when it is not a date.
pub fn add_days(date: &str, n: i64) -> String {
    parse(date).map_or_else(|| date.to_string(), |days| format_day(days + n))
}

/// The local date for a Unix time in seconds and the local offset from UTC in seconds.
pub fn local_date(unix_seconds: i64, offset_seconds: i64) -> String {
    format_day((unix_seconds + offset_seconds).div_euclid(86_400))
}

/// The current streak: consecutive active days ending today, or ending yesterday while
/// today has nothing yet, so a streak is not lost before the day is over.
pub fn current_streak(active: &BTreeSet<String>, today: &str) -> u32 {
    let mut day = if active.contains(today) { today.to_string() } else { add_days(today, -1) };
    let mut n = 0;
    while active.contains(&day) {
        n += 1;
        day = add_days(&day, -1);
    }
    n
}

/// The longest run of consecutive active days ever.
pub fn best_streak(active: &BTreeSet<String>) -> u32 {
    let mut best = 0;
    for day in active {
        if active.contains(&add_days(day, -1)) {
            continue;
        }
        let mut n = 0;
        let mut d = day.clone();
        while active.contains(&d) {
            n += 1;
            d = add_days(&d, 1);
        }
        best = best.max(n);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(days: &[&str]) -> BTreeSet<String> {
        days.iter().map(|d| d.to_string()).collect()
    }

    #[test]
    fn dates_round_trip_and_cross_months_and_leap_days() {
        assert_eq!(add_days("2026-12-01", -1), "2026-11-30");
        assert_eq!(add_days("2026-12-31", 1), "2027-01-01");
        assert_eq!(add_days("2028-02-28", 1), "2028-02-29");
        assert_eq!(add_days("2027-03-01", -1), "2027-02-28");
        assert_eq!(local_date(0, 0), "1970-01-01");
        // 2026-12-02 03:00 UTC is still December 1 in New York (UTC-5).
        assert_eq!(local_date(1_796_180_400, -5 * 3600), "2026-12-01");
        assert_eq!(add_days("not a date", 1), "not a date");
    }

    #[test]
    fn streaks_follow_the_same_rules_as_the_app() {
        assert_eq!(current_streak(&set(&["2026-12-02", "2026-12-01", "2026-11-30"]), "2026-12-02"), 3);
        assert_eq!(current_streak(&set(&["2026-12-01", "2026-11-30"]), "2026-12-02"), 2);
        assert_eq!(current_streak(&set(&["2026-11-30", "2026-11-29"]), "2026-12-02"), 0);
        assert_eq!(current_streak(&set(&["2026-12-01", "2026-11-30", "2026-11-29"]), "2026-12-01"), 3);
        assert_eq!(best_streak(&set(&["2026-11-01", "2026-11-02", "2026-11-03", "2026-11-10", "2026-11-11"])), 3);
        assert_eq!(best_streak(&set(&[])), 0);
    }

    #[test]
    fn tokens_are_about_four_characters() {
        assert_eq!(estimate_tokens(&"a".repeat(40)), 10);
        assert_eq!(estimate_tokens("hi"), 1);
        assert_eq!(estimate_tokens("   "), 0);
    }
}
