//! Update rules: when to check, how a download retries and resumes, what to say
//! when something fails, when an update is safe to apply, and how a new version
//! proves it started (idea 15). Owner: builder-updates.
//!
//! Which version replaces which, and which manifest to trust, is in `update.rs`.
//! This file holds the rest of the lifecycle as plain functions so every rule is
//! tested here without a network, a disk, or a window. Standard library only,
//! like the rest of this crate; the app crate does the real work around them.

use crate::update::Refusal;
use std::time::Duration;

/* --------------------------------------------------------------- scheduling */

/// The largest update file FlowShip downloads. A server that sends no length cannot make it fill the disk.
pub const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;
/// The most an update file may unpack to, and the most entries it may hold.
pub const MAX_UNPACKED_BYTES: u64 = 3 * 1024 * 1024 * 1024;
pub const MAX_UNPACKED_ENTRIES: u64 = 200_000;

/// How often a healthy installation checks.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Why a check is running. Only a person asking by hand gets plain error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Launch,
    Timer,
    Manual,
    /// The network came back after a failed check.
    NetworkBack,
}

impl Trigger {
    pub fn is_manual(self) -> bool {
        self == Trigger::Manual
    }
}

/// How long to wait before the next background check after `failures` failed ones in a row.
/// Short at first (the network is probably coming back), then back to the normal rhythm.
pub fn wait_after_failures(failures: u32) -> Duration {
    match failures {
        0 => CHECK_EVERY,
        1 => Duration::from_secs(5 * 60),
        2 => Duration::from_secs(15 * 60),
        3 => Duration::from_secs(60 * 60),
        4 => Duration::from_secs(3 * 60 * 60),
        _ => CHECK_EVERY,
    }
}

/// Is a background check due? The wall clock is used, so time spent asleep counts.
/// A clock that moved backwards makes a check due rather than never.
pub fn check_is_due(last_attempt_secs: Option<u64>, failures: u32, now_secs: u64) -> bool {
    match last_attempt_secs {
        None => true,
        Some(last) if last > now_secs => true,
        Some(last) => Duration::from_secs(now_secs - last) >= wait_after_failures(failures),
    }
}

/* ------------------------------------------------------------ retry and resume */

/// Retry with doubling waits: `first`, twice that, and so on up to `cap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backoff {
    /// Attempts in all, the first one included.
    pub tries: u32,
    pub first: Duration,
    pub cap: Duration,
}

/// For the update file: patient, because it is large and the connection may drop.
pub const DOWNLOAD_BACKOFF: Backoff = Backoff { tries: 6, first: Duration::from_secs(2), cap: Duration::from_secs(60) };
/// For the small manifest.
pub const MANIFEST_BACKOFF: Backoff = Backoff { tries: 3, first: Duration::from_secs(2), cap: Duration::from_secs(10) };

impl Backoff {
    /// The wait before trying again after `failed` failed attempts, or `None` when the tries are used up.
    pub fn delay_after(&self, failed: u32) -> Option<Duration> {
        if failed == 0 || failed >= self.tries {
            return None;
        }
        let doubled = self.first.checked_mul(1u32 << (failed - 1).min(20)).unwrap_or(self.cap);
        Some(doubled.min(self.cap))
    }

    /// The same schedule with no waiting, for tests.
    pub fn instant(self) -> Backoff {
        Backoff { first: Duration::ZERO, cap: Duration::ZERO, ..self }
    }
}

/// What to do about an answer that is not a success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// Try again after the backoff.
    Retry,
    /// What we kept is not usable: throw it away and start from the first byte.
    StartOver,
    /// Trying again will not help.
    Fail,
}

pub fn classify_status(status: u16) -> Disposition {
    match status {
        408 | 425 | 429 | 500..=599 => Disposition::Retry,
        416 => Disposition::StartOver,
        _ => Disposition::Fail,
    }
}

/// `Content-Range: bytes 100-199/200`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
    pub total: Option<u64>,
}

pub fn parse_content_range(value: &str) -> Option<ByteRange> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    let (start, end): (u64, u64) = (start.trim().parse().ok()?, end.trim().parse().ok()?);
    (end >= start).then_some(ByteRange { start, end, total })
}

/// What the body of a download response is, given where we asked it to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    /// The server resumed where we asked: add the bytes to what we kept.
    Append { total: Option<u64> },
    /// The whole file is coming: replace what we kept.
    Restart { total: Option<u64> },
}

impl Body {
    pub fn total(self) -> Option<u64> {
        match self {
            Body::Append { total } | Body::Restart { total } => total,
        }
    }
}

/// Reads a response to a (possibly ranged) download request. `from` is the byte we asked for.
/// A server that ignores the range answers 200 with the whole file, which is fine: it replaces the partial file.
pub fn plan_body(from: u64, status: u16, content_range: Option<&str>, content_length: Option<u64>) -> Result<Body, Disposition> {
    match status {
        200 => Ok(Body::Restart { total: content_length }),
        206 => {
            let range = content_range.and_then(parse_content_range).ok_or(Disposition::StartOver)?;
            if range.start != from {
                return Err(Disposition::StartOver);
            }
            if from == 0 { Ok(Body::Restart { total: range.total }) } else { Ok(Body::Append { total: range.total }) }
        }
        other => Err(classify_status(other)),
    }
}

/// Is the file we hold the whole update?
pub fn is_complete(have: u64, total: Option<u64>) -> bool {
    total.is_some_and(|t| have == t)
}

/* ------------------------------------------------------------ what to tell people */

/// What went wrong, in the app's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No connection at all.
    Offline,
    /// The computer is online but GitHub did not answer, or answered with an error.
    Unreachable,
    /// There is no release to read yet.
    NotPublished,
    /// The manifest was not trusted.
    Refused(Refusal),
    /// The download kept failing.
    RanOutOfTries,
    /// The update could not be written to the disk.
    Disk,
    /// The bytes did not match their signature.
    Damaged,
    /// Not safe to install right now.
    Busy(String),
    /// Replacing the app failed; the old one is still in place.
    InstallFailed,
    /// This copy of FlowShip does not run from an installed app, so it cannot replace itself.
    NotInstalled,
    /// FlowShip is running from a disk image or a protected folder it cannot change.
    ReadOnly,
    /// The update file is larger than FlowShip accepts.
    TooLarge,
    /// The package verified but is not this app (or not this version), so it was dropped and its version is not tried again.
    NotThisApp,
}

/// The sentence to show, or `None` when nobody asked and nothing needs saying.
///
/// In the background everything is quiet: no connection, an unreachable GitHub, a
/// failed download all just mean "try again later". By hand, the person gets one plain
/// sentence that says what happened and what happens next.
pub fn user_message(failure: &Failure, manual: bool) -> Option<String> {
    if !manual {
        return None;
    }
    Some(match failure {
        Failure::Offline => "No internet connection. FlowShip will check again when you are back online.".into(),
        Failure::Unreachable => "GitHub could not be reached right now. Try again in a few minutes.".into(),
        Failure::NotPublished => "No release has been published on this channel yet.".into(),
        Failure::Refused(r) => r.plain(),
        Failure::RanOutOfTries => "The update download kept stopping. FlowShip will try again later.".into(),
        Failure::Disk => "FlowShip could not save the update. Check that your disk has room.".into(),
        Failure::Damaged => "The update file was damaged on the way, so it was thrown away. FlowShip will download it again.".into(),
        Failure::Busy(what) => what.clone(),
        Failure::InstallFailed => "The update could not be installed, and nothing was changed. FlowShip is still the version you had.".into(),
        Failure::NotInstalled => "This copy of FlowShip runs from a build folder, so it cannot update itself.".into(),
        Failure::ReadOnly => "FlowShip is running from a disk image or a folder it cannot change. Move FlowShip to your Applications folder, open it from there, and try again.".into(),
        Failure::TooLarge => "The update file is larger than expected, so it was not downloaded.".into(),
        Failure::NotThisApp => "The update file was not a proper copy of FlowShip, so it was dropped. FlowShip is waiting for a newer release.".into(),
    })
}

/* ------------------------------------------------------------ when it is safe */

/// What FlowShip is in the middle of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// The microphone is live or a dictation is being cleaned up.
    pub dictating: bool,
    /// Flow is running a task on the screen. `None` when nothing can say (the answer comes from outside the updater).
    pub flow_task: Option<bool>,
}

/// Who asked for the install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    /// FlowShip would install by itself. It never does today; the rule is here so it cannot be added unsafely.
    Automatic,
    /// The person pressed "Reload to update".
    Clicked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Safe {
    Now,
    /// Say this, and go ahead only if the person presses again right away.
    AskFirst(String),
    Wait(String),
}

/// Installing restarts the app. It never starts over a live dictation. While Flow may be running a task, a click
/// gets a clear warning first and goes ahead on the second press (`warned_recently`). "May be" includes not knowing:
/// until the answer is connected (`flow_task` is `None`) a click is treated as if a task could be running, and an
/// automatic install waits.
pub fn safe_to_apply(activity: &Activity, how: Apply, warned_recently: bool) -> Safe {
    if activity.dictating {
        return Safe::Wait("You are dictating right now. Finish, then reload to update.".into());
    }
    match (activity.flow_task, how) {
        (Some(false), _) => Safe::Now,
        (Some(true), Apply::Automatic) | (None, Apply::Automatic) => Safe::Wait("Flow may be working on a task. FlowShip waits until it is done.".into()),
        (Some(true) | None, Apply::Clicked) if warned_recently => Safe::Now,
        (Some(true), Apply::Clicked) => Safe::AskFirst("Flow is working on a task, and reloading now stops it. Press Reload to update again to go ahead anyway.".into()),
        (None, Apply::Clicked) => Safe::AskFirst("Flow may be working on a task, and reloading now would stop it. Press Reload to update again to go ahead anyway.".into()),
    }
}

/* ------------------------------------------------------ the new version starts */

/// The new version has this long to say it started; after that the previous one is put back.
pub const START_WITHIN: Duration = Duration::from_secs(60);
/// A started version is confirmed after it has run this long without trouble.
pub const CONFIRM_AFTER: Duration = Duration::from_secs(15);
/// The whole window, from the moment of the swap: past it with no confirmation, the previous one comes back.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(120);

/// Where an install stands, as written in the marker file next to the app's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The new version is in place and waiting to be launched and to report.
    Installed,
    /// The new version is running; the process id is in the marker.
    Started,
    /// The new version did not report; the previous one was put back.
    RolledBack,
}

impl Phase {
    fn word(self) -> &'static str {
        match self {
            Phase::Installed => "installed",
            Phase::Started => "started",
            Phase::RolledBack => "rolled-back",
        }
    }

    fn from_word(w: &str) -> Option<Phase> {
        Some(match w {
            "installed" => Phase::Installed,
            "started" => Phase::Started,
            "rolled-back" => Phase::RolledBack,
            _ => return None,
        })
    }
}

/// The record of one install, kept until the new version confirms (or is rolled back and the person has been told).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub phase: Phase,
    pub from: String,
    pub to: String,
    /// The installed app, and where the previous one waits.
    pub app: String,
    pub previous: String,
    pub at_secs: u64,
    pub pid: Option<u32>,
    /// When that process started (`ps -o lstart=`), so a reused process id is never taken for it.
    pub pid_start: Option<String>,
    pub reason: Option<String>,
}

impl Pending {
    /// `key=value` lines. Values never contain a line break.
    pub fn to_text(&self) -> String {
        let one = |s: &str| s.replace(['\n', '\r'], " ");
        let mut out = format!("phase={}\nfrom={}\nto={}\napp={}\nprevious={}\nat={}\n", self.phase.word(), one(&self.from), one(&self.to), one(&self.app), one(&self.previous), self.at_secs);
        if let Some(pid) = self.pid {
            out.push_str(&format!("pid={pid}\n"));
        }
        if let Some(start) = &self.pid_start {
            out.push_str(&format!("pidstart={}\n", one(start)));
        }
        if let Some(reason) = &self.reason {
            out.push_str(&format!("reason={}\n", one(reason)));
        }
        out
    }

    pub fn parse(text: &str) -> Option<Pending> {
        let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(str::to_string);
        Some(Pending {
            phase: Phase::from_word(&get("phase")?)?,
            from: get("from")?,
            to: get("to")?,
            app: get("app")?,
            previous: get("previous")?,
            at_secs: get("at")?.parse().ok()?,
            pid: get("pid").and_then(|p| p.parse().ok()),
            pid_start: get("pidstart"),
            reason: get("reason"),
        })
    }
}

/// What a freshly started FlowShip does about the marker, if there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Startup {
    Nothing,
    /// This is the new version: say it started now, and confirm once it has run for `after`.
    Confirm {
        after: Duration,
    },
    /// The previous version was put back: tell the person, and never offer `failed` again.
    RolledBack {
        failed: String,
        restored: String,
        reason: Option<String>,
    },
    /// The marker is left over from something that did not finish: remove it.
    Discard,
    /// This is the version that was rolled back, still starting up from files that were replaced: it must exit.
    Superseded,
}

pub fn startup_action(marker: Option<&Pending>, running: &str) -> Startup {
    let Some(m) = marker else { return Startup::Nothing };
    let same = |a: &str, b: &str| match (crate::update::Version::parse(a), crate::update::Version::parse(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    };
    match m.phase {
        Phase::RolledBack if same(running, &m.from) => Startup::RolledBack { failed: m.to.clone(), restored: m.from.clone(), reason: m.reason.clone() },
        Phase::RolledBack if same(running, &m.to) => Startup::Superseded,
        Phase::Installed | Phase::Started if same(running, &m.to) => Startup::Confirm { after: CONFIRM_AFTER },
        _ => Startup::Discard,
    }
}

/* ------------------------------------------------------------ what it remembers */

/// What FlowShip remembers about updates between launches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub last_attempt_secs: Option<u64>,
    pub last_ok_secs: Option<u64>,
    /// Failed checks in a row.
    pub failures: u32,
    /// Versions that did not start here.
    pub known_bad: Vec<String>,
}

const KNOWN_BAD_LIMIT: usize = 12;

impl Memory {
    pub fn record(&mut self, now_secs: u64, ok: bool) {
        self.last_attempt_secs = Some(now_secs);
        if ok {
            self.last_ok_secs = Some(now_secs);
            self.failures = 0;
        } else {
            self.failures = self.failures.saturating_add(1);
        }
    }

    pub fn mark_bad(&mut self, version: &str) {
        if !self.known_bad.iter().any(|v| v == version) {
            self.known_bad.push(version.to_string());
        }
        while self.known_bad.len() > KNOWN_BAD_LIMIT {
            self.known_bad.remove(0);
        }
    }

    pub fn is_due(&self, now_secs: u64) -> bool {
        check_is_due(self.last_attempt_secs, self.failures, now_secs)
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        if let Some(t) = self.last_attempt_secs {
            out.push_str(&format!("last_attempt={t}\n"));
        }
        if let Some(t) = self.last_ok_secs {
            out.push_str(&format!("last_ok={t}\n"));
        }
        out.push_str(&format!("failures={}\n", self.failures));
        for v in &self.known_bad {
            out.push_str(&format!("bad={}\n", v.replace(['\n', '\r'], " ")));
        }
        out
    }

    /// Reads what `to_text` wrote; anything unreadable is ignored, so a damaged file means "remember nothing".
    pub fn parse(text: &str) -> Memory {
        let mut m = Memory::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key {
                "last_attempt" => m.last_attempt_secs = value.parse().ok(),
                "last_ok" => m.last_ok_secs = value.parse().ok(),
                "failures" => m.failures = value.parse().unwrap_or(0),
                "bad" if !value.is_empty() => m.mark_bad(value),
                _ => {}
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn updates_backoff_doubles_then_stops() {
        let b = DOWNLOAD_BACKOFF;
        assert_eq!(b.delay_after(0), None);
        assert_eq!(b.delay_after(1), Some(secs(2)));
        assert_eq!(b.delay_after(2), Some(secs(4)));
        assert_eq!(b.delay_after(3), Some(secs(8)));
        assert_eq!(b.delay_after(5), Some(secs(32)));
        assert_eq!(b.delay_after(6), None, "six tries in all");
        let long = Backoff { tries: 30, first: secs(2), cap: secs(60) };
        assert_eq!(long.delay_after(20), Some(secs(60)), "capped");
        assert_eq!(long.delay_after(29), Some(secs(60)), "no overflow");
        assert_eq!(b.instant().delay_after(1), Some(Duration::ZERO));
    }

    #[test]
    fn updates_statuses_retry_start_over_or_fail() {
        for s in [408, 429, 500, 502, 503, 504] {
            assert_eq!(classify_status(s), Disposition::Retry, "{s}");
        }
        assert_eq!(classify_status(416), Disposition::StartOver);
        for s in [400, 401, 403, 404, 410] {
            assert_eq!(classify_status(s), Disposition::Fail, "{s}");
        }
    }

    #[test]
    fn updates_content_range_parses() {
        assert_eq!(parse_content_range("bytes 100-199/200"), Some(ByteRange { start: 100, end: 199, total: Some(200) }));
        assert_eq!(parse_content_range("bytes 0-9/*"), Some(ByteRange { start: 0, end: 9, total: None }));
        assert_eq!(parse_content_range("bytes 9-0/10"), None);
        assert_eq!(parse_content_range("items 0-9/10"), None);
        assert_eq!(parse_content_range("bytes */200"), None);
    }

    #[test]
    fn updates_a_resumed_download_appends_and_an_ignored_range_restarts() {
        assert_eq!(plan_body(100, 206, Some("bytes 100-199/200"), Some(100)), Ok(Body::Append { total: Some(200) }));
        // The server ignored the range and sent the whole file.
        assert_eq!(plan_body(100, 200, None, Some(200)), Ok(Body::Restart { total: Some(200) }));
        // A fresh download.
        assert_eq!(plan_body(0, 200, None, Some(200)), Ok(Body::Restart { total: Some(200) }));
        assert_eq!(plan_body(0, 206, Some("bytes 0-199/200"), Some(200)), Ok(Body::Restart { total: Some(200) }));
        // The server resumed somewhere else than we asked: do not glue the bytes together.
        assert_eq!(plan_body(100, 206, Some("bytes 50-199/200"), Some(150)), Err(Disposition::StartOver));
        assert_eq!(plan_body(100, 206, None, Some(100)), Err(Disposition::StartOver));
        // What we kept is longer than the file: start over.
        assert_eq!(plan_body(300, 416, None, None), Err(Disposition::StartOver));
        assert_eq!(plan_body(0, 503, None, None), Err(Disposition::Retry));
        assert_eq!(plan_body(0, 404, None, None), Err(Disposition::Fail));
        assert!(is_complete(200, Some(200)));
        assert!(!is_complete(199, Some(200)));
        assert!(!is_complete(200, None));
    }

    #[test]
    fn updates_checks_come_due_on_the_wall_clock() {
        assert!(check_is_due(None, 0, 1_000));
        assert!(!check_is_due(Some(1_000), 0, 1_000 + 5 * 3600));
        assert!(check_is_due(Some(1_000), 0, 1_000 + 6 * 3600));
        // After a failure the next try comes sooner, then eases off.
        assert!(!check_is_due(Some(1_000), 1, 1_000 + 4 * 60));
        assert!(check_is_due(Some(1_000), 1, 1_000 + 5 * 60));
        assert!(check_is_due(Some(1_000), 2, 1_000 + 15 * 60));
        assert!(!check_is_due(Some(1_000), 5, 1_000 + 5 * 3600));
        // The clock moved back: check rather than wait forever.
        assert!(check_is_due(Some(10_000), 0, 5_000));
        assert_eq!(wait_after_failures(9), CHECK_EVERY);
    }

    #[test]
    fn updates_background_failures_are_quiet_and_manual_ones_are_plain() {
        let all = [
            Failure::Offline,
            Failure::Unreachable,
            Failure::NotPublished,
            Failure::Refused(Refusal::NoBuildForThisPlatform),
            Failure::RanOutOfTries,
            Failure::Disk,
            Failure::Damaged,
            Failure::Busy("Finish first.".into()),
            Failure::InstallFailed,
            Failure::NotInstalled,
            Failure::ReadOnly,
            Failure::TooLarge,
            Failure::NotThisApp,
        ];
        for f in &all {
            assert_eq!(user_message(f, false), None, "{f:?} is quiet in the background");
            let said = user_message(f, true).unwrap_or_else(|| panic!("{f:?} needs a sentence"));
            assert!(!said.contains('\u{2014}') && !said.to_lowercase().contains("error:"), "{said}");
            assert!(said.ends_with('.'), "{said}");
        }
        assert!(user_message(&Failure::Offline, true).unwrap().contains("internet"));
        assert!(user_message(&Failure::Unreachable, true).unwrap().contains("GitHub"));
        // The disk image sentence is pinned: the person is told exactly what to do.
        assert_eq!(
            user_message(&Failure::ReadOnly, true).unwrap(),
            "FlowShip is running from a disk image or a folder it cannot change. Move FlowShip to your Applications folder, open it from there, and try again."
        );
    }

    #[test]
    fn updates_wait_for_dictation_and_warn_about_tasks_before_installing() {
        let idle = Activity { dictating: false, flow_task: Some(false) };
        let task = Activity { dictating: false, flow_task: Some(true) };
        let unknown = Activity { dictating: false, flow_task: None };
        let dictating = Activity { dictating: true, flow_task: Some(false) };
        for how in [Apply::Clicked, Apply::Automatic] {
            assert_eq!(safe_to_apply(&idle, how, false), Safe::Now);
            assert!(matches!(safe_to_apply(&dictating, how, true), Safe::Wait(m) if m.contains("dictating")), "never over a live dictation");
        }
        // A task is running: a click is warned first and goes ahead on the second press; nothing automatic goes ahead.
        assert!(matches!(safe_to_apply(&task, Apply::Clicked, false), Safe::AskFirst(m) if m.contains("stops it")));
        assert_eq!(safe_to_apply(&task, Apply::Clicked, true), Safe::Now);
        assert!(matches!(safe_to_apply(&task, Apply::Automatic, true), Safe::Wait(_)));
        // Nothing can say yet: unknown is treated like "a task may be running", for a click too: the same warning,
        // and the second press goes ahead.
        assert!(matches!(safe_to_apply(&unknown, Apply::Clicked, false), Safe::AskFirst(m) if m.contains("may be working") && m.contains("again")));
        assert_eq!(safe_to_apply(&unknown, Apply::Clicked, true), Safe::Now);
        assert!(matches!(safe_to_apply(&unknown, Apply::Automatic, false), Safe::Wait(_)));
    }

    fn pending(phase: Phase) -> Pending {
        Pending {
            phase,
            from: "0.1.2".into(),
            to: "0.1.3".into(),
            app: "/Applications/FlowShip.app".into(),
            previous: "/Applications/.FlowShip-previous.app".into(),
            at_secs: 1_700_000_000,
            pid: Some(4242),
            pid_start: Some("Thu Dec  4 14:35:02 2026".into()),
            reason: None,
        }
    }

    #[test]
    fn updates_the_marker_round_trips() {
        let mut m = pending(Phase::RolledBack);
        m.reason = Some("it did not start within a minute".into());
        assert_eq!(Pending::parse(&m.to_text()), Some(m));
        let installed = Pending { pid: None, ..pending(Phase::Installed) };
        assert_eq!(Pending::parse(&installed.to_text()), Some(installed));
        assert_eq!(Pending::parse("phase=sideways\n"), None);
        assert_eq!(Pending::parse(""), None);
        // A path with a line break cannot forge another key.
        let sneaky = Pending { app: "/x\nphase=started".into(), ..pending(Phase::Installed) };
        assert_eq!(Pending::parse(&sneaky.to_text()).unwrap().phase, Phase::Installed);
    }

    #[test]
    fn updates_a_new_version_confirms_and_a_rolled_back_one_is_reported() {
        assert_eq!(startup_action(None, "0.1.3"), Startup::Nothing);
        // The new version starting: confirm after a while.
        assert_eq!(startup_action(Some(&pending(Phase::Installed)), "0.1.3"), Startup::Confirm { after: CONFIRM_AFTER });
        assert_eq!(startup_action(Some(&pending(Phase::Started)), "v0.1.3"), Startup::Confirm { after: CONFIRM_AFTER });
        // The previous version after a rollback: tell the person and remember the bad one.
        let mut back = pending(Phase::RolledBack);
        back.reason = Some("never reported".into());
        assert_eq!(startup_action(Some(&back), "0.1.2"), Startup::RolledBack { failed: "0.1.3".into(), restored: "0.1.2".into(), reason: Some("never reported".into()) });
        // Left over from an install that never swapped, or some other version entirely.
        assert_eq!(startup_action(Some(&pending(Phase::Installed)), "0.1.2"), Startup::Discard);
        assert_eq!(startup_action(Some(&pending(Phase::Installed)), "0.9.0"), Startup::Discard);
        assert_eq!(startup_action(Some(&back), "0.1.3"), Startup::Superseded, "the failed version still starting must leave");
    }

    #[test]
    fn updates_memory_round_trips_and_survives_damage() {
        let mut m = Memory::default();
        m.record(100, false);
        m.record(200, false);
        m.mark_bad("0.1.3");
        m.mark_bad("0.1.3");
        assert_eq!(m.failures, 2);
        assert_eq!(m.known_bad, vec!["0.1.3"]);
        assert_eq!(Memory::parse(&m.to_text()), m);
        m.record(300, true);
        assert_eq!((m.failures, m.last_ok_secs), (0, Some(300)));
        assert_eq!(Memory::parse("garbage\n=\nfailures=x\nlast_ok=\n"), Memory::default());
        for i in 0..30 {
            m.mark_bad(&format!("0.2.{i}"));
        }
        assert_eq!(m.known_bad.len(), KNOWN_BAD_LIMIT);
        assert_eq!(m.known_bad.last().unwrap(), "0.2.29");
    }
}
