//! After an update: did the new version start? If it did not, put the old one back.
//!
//! The version that is being replaced cannot watch over its own replacement, so
//! just before it relaunches it starts a small shell script, the watchdog, that
//! outlives it. The new version tells the watchdog it is alive by writing its
//! process id (and when that process started) into the marker file at launch,
//! and confirms once it has run a moment with a responsive main thread. A normal
//! exit counts as a good start too (it confirms on the way out), so quitting,
//! logging out or restarting soon after an update never rolls it back. The
//! watchdog puts the previous version back when the new one
//!   * never reports within `START_WITHIN`,
//!   * reported, but its process is gone before it confirmed (it crashed), or
//!   * is still not confirmed at `GIVE_UP_AFTER` (it hangs).
//!
//! The new version's report and the watchdog's decision both happen under one
//! lock (a folder made in one step), and the watchdog decides again once it holds
//! it, so a report that arrives at the last moment is never overtaken by a
//! rollback. A process id is only ever signalled after checking that the process
//! started when the new version said it did, so a reused id is left alone; no other process is signalled (not by
//! a name or a path pattern, which could match unrelated programs). A version that is still starting when it is
//! rolled back finds the record changed when it reports, and leaves by itself. The
//! old version is put back with one exchange of the two folders where the disk
//! can do it, like the install.

use super::bundle::{self, InstallError, Layout};
use super::store;
use super::verify::VerifyError;
use flowship_core::updates::{self, Pending, Phase, Startup};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The watchdog. It reads everything from its environment, so no path is ever pasted into the script text.
const WATCHDOG: &str = r#"
field() { sed -n "s/^$1=//p" "$FS_MARKER" 2>/dev/null | head -n 1; }
alive() {
  p=$(field pid)
  [ -n "$p" ] || return 1
  kill -0 "$p" 2>/dev/null || return 1
  want=$(field pidstart)
  [ -n "$want" ] || return 0
  have=$(ps -o lstart= -p "$p" 2>/dev/null | sed -e 's/^ *//' -e 's/ *$//')
  [ "$have" = "$want" ]
}
lock() {
  n=0
  until mkdir "$FS_LOCK" 2>/dev/null; do
    if [ -n "$(find "$FS_LOCK" -maxdepth 0 -mmin +1 2>/dev/null)" ]; then rmdir "$FS_LOCK" 2>/dev/null; fi
    n=$((n + 1))
    [ "$n" -ge 100 ] && return 1
    sleep 0.1
  done
  return 0
}
unlock() { rmdir "$FS_LOCK" 2>/dev/null; }
verdict() {
  reason=""
  if [ -n "$(field pid)" ]; then
    alive || reason="it stopped before it finished starting"
  elif [ "$elapsed" -ge "$FS_START_WITHIN" ]; then
    reason="it did not start"
  fi
  if [ -z "$reason" ] && [ "$elapsed" -ge "$FS_GIVE_UP" ]; then reason="it did not finish starting"; fi
}
if [ -n "$FS_WATCH_PIDFILE" ]; then echo $$ > "$FS_WATCH_PIDFILE"; fi
elapsed=0
while :; do
  [ -f "$FS_CONFIRMED" ] && exit 0
  [ -f "$FS_MARKER" ] || exit 0
  verdict
  if [ -n "$reason" ]; then
    if lock; then
      if [ -f "$FS_CONFIRMED" ] || [ ! -f "$FS_MARKER" ]; then unlock; exit 0; fi
      # Decide again now that nothing else can change the record: the new version may have reported a moment ago.
      verdict
      if [ -n "$reason" ]; then break; fi
      unlock
    fi
  fi
  sleep 1
  elapsed=$((elapsed + 1))
done
# Holding the lock. The previous version has to be there to be put back.
if [ ! -d "$FS_PREVIOUS" ]; then unlock; exit 1; fi
if alive; then
  kill "$(field pid)" 2>/dev/null
  i=0
  while alive && [ "$i" -lt 30 ]; do sleep 0.1; i=$((i + 1)); done
  if alive; then kill -9 "$(field pid)" 2>/dev/null; fi
fi
swapped=""
if [ -x /usr/bin/osascript ]; then
  out=$(/usr/bin/osascript -l JavaScript -e 'function run(argv) { ObjC.import("stdio"); return $.renamex_np(argv[0], argv[1], 2) === 0 ? "swapped" : "failed"; }' "$FS_PREVIOUS" "$FS_APP" 2>/dev/null)
  [ "$out" = "swapped" ] && swapped=yes
fi
if [ -z "$swapped" ]; then
  # A disk that cannot exchange two folders in one step: two moves, undone if the second fails.
  rm -rf "$FS_FAILED"
  if mv "$FS_APP" "$FS_FAILED"; then
    if mv "$FS_PREVIOUS" "$FS_APP"; then
      mv "$FS_FAILED" "$FS_PREVIOUS"
      swapped=yes
    else
      mv "$FS_FAILED" "$FS_APP"
    fi
  fi
fi
if [ -z "$swapped" ]; then
  unlock
  "$FS_OPEN" "$FS_APP" >/dev/null 2>&1
  exit 1
fi
# The exchange left the version that did not start where the previous one was kept.
rm -rf "$FS_PREVIOUS"
{ sed -e 's/^phase=.*/phase=rolled-back/' -e '/^reason=/d' "$FS_MARKER"; echo "reason=$reason"; } > "$FS_MARKER.tmp" && mv "$FS_MARKER.tmp" "$FS_MARKER"
unlock
"$FS_OPEN" "$FS_APP" >/dev/null 2>&1
exit 0
"#;

/// How the watchdog runs. The defaults are the real ones; tests shorten the times and swap the shell and the opener.
pub struct Watch {
    pub shell: String,
    pub open: String,
    pub start_within_secs: u64,
    pub give_up_secs: u64,
    /// Where the watchdog writes its own process id (tests only).
    pub pid_file: Option<PathBuf>,
}

impl Default for Watch {
    fn default() -> Self {
        Watch { shell: "/bin/sh".into(), open: "/usr/bin/open".into(), start_within_secs: updates::START_WITHIN.as_secs(), give_up_secs: updates::GIVE_UP_AFTER.as_secs(), pid_file: None }
    }
}

fn command(layout: &Layout, dir: &Path, watch: &Watch) -> Command {
    let mut c = Command::new(&watch.shell);
    c.arg("-c")
        .arg(WATCHDOG)
        .env("FS_APP", &layout.app)
        .env("FS_PREVIOUS", &layout.previous)
        .env("FS_FAILED", &layout.failed)
        .env("FS_MARKER", store::marker_file(dir))
        .env("FS_CONFIRMED", store::confirmed_file(dir))
        .env("FS_LOCK", store::lock_dir(dir))
        .env("FS_START_WITHIN", watch.start_within_secs.to_string())
        .env("FS_GIVE_UP", watch.give_up_secs.to_string())
        .env("FS_OPEN", &watch.open)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(file) = &watch.pid_file {
        c.env("FS_WATCH_PIDFILE", file);
    }
    c
}

/// Starts the watchdog in its own process group, so it keeps running after this process exits.
pub fn spawn(layout: &Layout, dir: &Path, watch: &Watch) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    command(layout, dir, watch).process_group(0).spawn().map(|_| ())
}

/// Swaps the new version in and starts the watchdog. If the watchdog cannot start, the swap is undone: an update
/// that cannot be rolled back is not installed. On success the caller relaunches.
pub fn commit(layout: &Layout, pending: &Pending, dir: &Path, watch: &Watch) -> Result<(), InstallError> {
    let _ = std::fs::remove_file(store::confirmed_file(dir));
    // A new install starts clean: a restart flag left by an earlier rollback must not block this one's restart.
    let _ = std::fs::remove_file(restart_flag(dir));
    store::save_pending(dir, pending).map_err(|e| InstallError::Io(e.to_string()))?;
    if let Err(e) = bundle::swap(layout) {
        store::clear_pending(dir);
        return Err(e);
    }
    if let Err(e) = spawn(layout, dir, watch) {
        log::warn!("update watchdog did not start ({e}); putting the old version back");
        let undone = bundle::undo(layout);
        store::clear_pending(dir);
        if let Err(u) = undone {
            return Err(InstallError::Io(format!("the watchdog did not start and the old version could not be restored: {u}")));
        }
        return Err(InstallError::Io(format!("the safety watchdog did not start: {e}")));
    }
    Ok(())
}

/// Why an install did not happen. In every case the installed app is exactly as it was.
#[derive(Debug, PartialEq, Eq)]
pub enum ApplyError {
    /// The file does not pass its signature.
    Damaged,
    /// It passes, but it is not this app at this version.
    NotThisApp(String),
    /// The app folder needs an administrator.
    NeedsPrivileges,
    /// The app runs from a disk image or another read-only place.
    ReadOnly,
    /// Everything was ready, and the last look before the swap said not now (`apply_if`). Nothing was changed.
    NotNow,
    Failed(String),
}

pub struct Apply<'a> {
    pub bytes: &'a [u8],
    pub app: &'a Path,
    pub bundle_id: &'a str,
    pub version: &'a str,
    pub from: &'a str,
    pub dir: &'a Path,
    pub watch: &'a Watch,
    pub now_secs: u64,
}

/// The whole macOS install, on bytes already in memory: verify those exact bytes, check the place, unpack them
/// beside the app, check what came out, then swap and start the watchdog. The same bytes are verified and unpacked,
/// so the file on disk cannot change between the check and the use.
pub fn apply(a: &Apply, verify: &dyn Fn(&[u8]) -> Result<(), VerifyError>) -> Result<(), ApplyError> {
    apply_if(a, verify, &|| true)
}

/// `apply` with one last look right before the swap, the step that cannot be taken back: verifying and unpacking
/// take seconds, and what was true when the install began (Flow is free) may not be true any more. When `go` says
/// no, what was unpacked is removed, the app is untouched, and the answer is `NotNow`.
pub fn apply_if(a: &Apply, verify: &dyn Fn(&[u8]) -> Result<(), VerifyError>, go: &dyn Fn() -> bool) -> Result<(), ApplyError> {
    verify(a.bytes).map_err(|e| {
        log::warn!("the update does not pass its signature: {e}");
        ApplyError::Damaged
    })?;
    let layout = bundle::layout(a.app);
    let fail = |e: InstallError| match e {
        InstallError::Permission => ApplyError::NeedsPrivileges,
        InstallError::ReadOnly => ApplyError::ReadOnly,
        InstallError::Bad(why) => ApplyError::NotThisApp(why),
        InstallError::Io(why) => ApplyError::Failed(why),
    };
    bundle::check_location(a.app).map_err(fail)?;
    bundle::stage(a.bytes, &layout, a.bundle_id, a.version).map_err(fail)?;
    let pending = Pending {
        phase: Phase::Installed,
        from: a.from.to_string(),
        to: a.version.to_string(),
        app: layout.app.display().to_string(),
        previous: layout.previous.display().to_string(),
        at_secs: a.now_secs,
        pid: None,
        pid_start: None,
        reason: None,
    };
    if !go() {
        bundle::clean_up(&layout);
        return Err(ApplyError::NotNow);
    }
    commit(&layout, &pending, a.dir, a.watch).map_err(|e| {
        bundle::clean_up(&layout);
        fail(e)
    })
}

/// When a process started, as `ps` writes it. Together with its id this names one process for good.
pub fn process_start(pid: u32) -> Option<String> {
    let out = Command::new("/bin/ps").args(["-o", "lstart=", "-p", &pid.to_string()]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// The very first thing a launched version does, before plugins, the database, migrations or anything else that can
/// wait: record its process id and start time in the install record, if this is the first process to start from the
/// freshly installed app. Why so early: a version that is slow or stuck before `begin` can run (a long migration, a
/// Keychain prompt during setup) must still be stoppable by the watchdog, exactly that process. If the pid were only
/// recorded after setup, the watchdog could swap the old version back with nothing to stop, delete the new version's
/// files while it runs, and the old version would then hand over to the still-running new one (its single-instance
/// socket) and exit: no FlowShip left.
pub fn report_start(dir: &Path, pid: u32) {
    if let Ok(exe) = std::env::current_exe() {
        report_start_at(dir, pid, &exe);
    }
}

/// `report_start` for a process whose program is `exe`. Only the first process that starts from the installed app is
/// recorded (a second launch that the single-instance check turns away must not take its place), and only while the
/// record says the install is waiting for its new version.
pub fn report_start_at(dir: &Path, pid: u32, exe: &Path) {
    // Almost every launch has no install record: do not even take the lock.
    if !store::marker_file(dir).exists() {
        return;
    }
    store::with_lock(dir, || {
        let Some(m) = store::load_pending(dir) else { return };
        if m.phase != Phase::Installed || m.pid.is_some() {
            return;
        }
        let inside = |a: &Path, b: &Path| a.starts_with(b) || a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a.starts_with(b));
        if !inside(exe, Path::new(&m.app)) {
            return;
        }
        let started = Pending { phase: Phase::Started, pid: Some(pid), pid_start: process_start(pid), ..m };
        if let Err(e) = store::save_pending(dir, &started) {
            log::warn!("could not record the start of this version: {e}");
        }
    });
}

/// At launch: what does the marker say about this run? As the new version this records that it started (its process
/// id and start time) so the watchdog knows to wait for the confirmation. All of it under the lock, so it cannot
/// interleave with the watchdog's decision: if the watchdog got there first, this run is `Superseded` and must exit.
pub fn begin(dir: &Path, running: &str, pid: u32) -> Startup {
    store::with_lock(dir, || {
        let marker = store::load_pending(dir);
        let action = updates::startup_action(marker.as_ref(), running);
        match (&action, marker) {
            (Startup::Confirm { .. }, Some(m)) => {
                let started = Pending { phase: Phase::Started, pid: Some(pid), pid_start: process_start(pid), ..m };
                if let Err(e) = store::save_pending(dir, &started) {
                    log::warn!("could not record that this version started: {e}");
                }
            }
            (Startup::Discard, _) => {
                store::clear_pending(dir);
                let _ = std::fs::remove_file(store::confirmed_file(dir));
            }
            _ => {}
        }
        action
    })
    .unwrap_or(Startup::Nothing)
}

/// The new version has run long enough, or is leaving normally: tell the watchdog, clear the marker, and delete the
/// kept old version. Does nothing when the record says the watchdog already rolled this version back.
pub fn confirm(dir: &Path) -> bool {
    store::with_lock(dir, || {
        let marker = store::load_pending(dir);
        if marker.as_ref().is_some_and(|m| m.phase == Phase::RolledBack) {
            return false;
        }
        if let Err(e) = std::fs::write(store::confirmed_file(dir), b"ok") {
            log::warn!("could not confirm the update: {e}");
            return false;
        }
        store::clear_pending(dir);
        if let Some(m) = marker {
            bundle::clean_up(&bundle::layout(Path::new(&m.app)));
        }
        true
    })
    .unwrap_or(false)
}

static EXIT_DIR: OnceLock<PathBuf> = OnceLock::new();
static HEALTHY: AtomicBool = AtomicBool::new(false);

extern "C" fn confirm_on_clean_exit() {
    confirm_if_healthy();
}

/// Confirms the update if this version got as far as being healthy. Safe to call more than once.
pub fn confirm_if_healthy() {
    if HEALTHY.load(Ordering::SeqCst)
        && let Some(dir) = EXIT_DIR.get()
    {
        confirm(dir);
    }
}

/// A normal exit of the new version counts as a good start: quitting, logging out or restarting a few seconds after
/// an update must not roll it back. Registered once, at launch. A crash, a kill or a hang never reaches it, and it only
/// confirms once `mark_healthy` was called (the version got as far as answering on its main thread).
pub fn confirm_on_exit(dir: &Path) {
    if EXIT_DIR.set(dir.to_path_buf()).is_ok() {
        // SAFETY: registering a plain extern "C" function that takes and returns nothing.
        unsafe { libc::atexit(confirm_on_clean_exit) };
    }
}

pub fn mark_healthy() {
    HEALTHY.store(true, Ordering::SeqCst);
}

/// A version that was rolled back while it was still starting reaches its report and must leave. By then the restored
/// version (opened by the watchdog) has found this one's single-instance socket, handed over to it and exited, so
/// nobody would be running. Before this one leaves, it starts the restored version again, once: the answer is the app
/// to open, the first time this is asked for this rollback, and nothing after that (no loop if the restored version
/// is itself turned away). The flag is cleared when the restored version acknowledges the rollback.
pub fn superseded_restart(dir: &Path) -> Option<PathBuf> {
    store::with_lock(dir, || {
        let marker = store::load_pending(dir)?;
        if marker.phase != Phase::RolledBack {
            return None;
        }
        std::fs::OpenOptions::new().write(true).create_new(true).open(restart_flag(dir)).ok()?;
        Some(PathBuf::from(marker.app))
    })
    .flatten()
}

fn restart_flag(dir: &Path) -> PathBuf {
    dir.join("superseded-restart")
}

/// What a superseded version does on its way out: ask for the restored version to be started (once per rollback) and
/// pass the app to `open`. Returns whether it asked. `open` is a parameter so the decision is tested without
/// starting anything.
pub fn leave_superseded(dir: &Path, open: impl FnOnce(&Path)) -> bool {
    match superseded_restart(dir) {
        Some(app) => {
            open(&app);
            true
        }
        None => false,
    }
}

const OPEN_AFTER_EXIT: &str = "sleep 1; exec /usr/bin/open \"$FS_APP\"";

/// The command that opens `app` a moment from now, in a process group of its own so it outlives this process: this
/// process still holds the single-instance socket until it exits, and the open must find the socket free. The path is
/// handed over in the environment, never pasted into the script text.
fn open_command(app: &Path) -> Command {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg(OPEN_AFTER_EXIT).env("FS_APP", app).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    c
}

/// Starts the restored version a moment from now (see `open_command`).
pub fn open_after_exit(app: &Path) {
    if let Err(e) = open_command(app).spawn() {
        log::warn!("could not start the restored version: {e}");
    }
}

/// The restored version has told the person: remember the version that failed and clear the marker.
pub fn acknowledge_rollback(dir: &Path, failed: &str) {
    store::mark_bad(dir, failed);
    store::clear_pending(dir);
    let _ = std::fs::remove_file(store::confirmed_file(dir));
    let _ = std::fs::remove_file(restart_flag(dir));
}

#[cfg(test)]
mod tests {
    use super::super::bundle::fixtures::*;
    use super::*;
    use flowship_core::update::{Channel, Check, Keys, Manifest, Platform, Refusal, Verdict};
    use std::os::unix::fs::PermissionsExt;
    use std::process::Child;
    use std::time::{Duration, Instant};

    /// Ends a process when the test ends, however it ends.
    struct Reap(Child);
    impl Drop for Reap {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// An installed app that is the new version, the old one kept beside it, and a marker.
    struct Scene {
        _dir: PathBuf,
        data: PathBuf,
        layout: Layout,
        opened: PathBuf,
        opener: PathBuf,
    }

    fn scene(phase: Phase, pid: Option<u32>) -> Scene {
        let dir = scratch("rollback");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let apps = dir.join("Applications");
        std::fs::create_dir_all(&apps).unwrap();
        // After the swap: the app is the new version, the previous one waits beside it.
        let app = fake_app(&apps, "FlowShip.app", "0.1.3", ID);
        let layout = bundle::layout(&app);
        let old = fake_app(&apps, ".FlowShip-previous.app", "0.1.2", ID);
        assert_eq!(old, layout.previous);
        // A stand-in for /usr/bin/open that writes down what it was asked to open.
        let opened = dir.join("opened.txt");
        let opener = dir.join("open.sh");
        std::fs::write(&opener, format!("#!/bin/sh\necho \"$1\" >> '{}'\n", opened.display())).unwrap();
        std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755)).unwrap();
        let marker = Pending {
            phase,
            from: "0.1.2".into(),
            to: "0.1.3".into(),
            app: layout.app.display().to_string(),
            previous: layout.previous.display().to_string(),
            at_secs: 1,
            pid,
            pid_start: pid.and_then(process_start),
            reason: None,
        };
        store::save_pending(&data, &marker).unwrap();
        Scene { _dir: dir, data, layout, opened, opener }
    }

    impl Scene {
        fn watch(&self, start_within: u64, give_up: u64) -> Watch {
            Watch { shell: "/bin/sh".into(), open: self.opener.display().to_string(), start_within_secs: start_within, give_up_secs: give_up, pid_file: None }
        }

        /// Runs the watchdog to its end, but never longer than a minute.
        fn run_watchdog(&self, watch: &Watch) -> (std::process::ExitStatus, Duration) {
            let started = Instant::now();
            let mut child = Reap(command(&self.layout, &self.data, watch).spawn().unwrap());
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(status) = child.0.try_wait().unwrap() {
                    return (status, started.elapsed());
                }
                assert!(Instant::now() < deadline, "the watchdog ran for more than a minute");
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        fn opened(&self) -> Vec<String> {
            std::fs::read_to_string(&self.opened).unwrap_or_default().lines().map(str::to_string).collect()
        }
    }

    fn assert_rolled_back(s: &Scene, why: &str) {
        assert_eq!(version_of(&s.layout.app), "0.1.2", "the previous version is back in place");
        assert!(!s.layout.previous.exists() && !s.layout.failed.exists(), "nothing is left beside the app");
        let marker = store::load_pending(&s.data).expect("the marker records the rollback");
        assert_eq!(marker.phase, Phase::RolledBack);
        assert!(marker.reason.as_deref().is_some_and(|r| r.contains(why)), "{:?}", marker.reason);
        assert_eq!(s.opened(), vec![s.layout.app.display().to_string()], "the restored app was opened");
        assert!(!store::lock_dir(&s.data).exists(), "the lock was released");
    }

    #[test]
    fn update_rollback_puts_the_previous_version_back_when_the_new_one_never_starts() {
        let s = scene(Phase::Installed, None);
        let (status, took) = s.run_watchdog(&s.watch(1, 30));
        assert!(status.success());
        assert!(took < Duration::from_secs(15), "{took:?}");
        assert_rolled_back(&s, "did not start");
    }

    #[test]
    fn update_rollback_when_the_new_version_exits_before_confirming() {
        // A process that has already ended stands in for a crashed new version.
        let mut gone = Command::new("/bin/sh").arg("-c").arg("exit 0").spawn().unwrap();
        gone.wait().unwrap();
        let s = scene(Phase::Started, Some(gone.id()));
        let (status, took) = s.run_watchdog(&s.watch(60, 120));
        assert!(status.success());
        assert!(took < Duration::from_secs(15), "it did not wait out the long deadline: {took:?}");
        assert_rolled_back(&s, "stopped before");
    }

    #[test]
    fn update_rollback_a_new_version_that_hangs_is_stopped_and_replaced() {
        let mut hung = Reap(Command::new("/bin/sleep").arg("120").spawn().unwrap());
        let s = scene(Phase::Started, Some(hung.0.id()));
        let (status, _) = s.run_watchdog(&s.watch(60, 2));
        assert!(status.success());
        assert_rolled_back(&s, "did not finish starting");
        std::thread::sleep(Duration::from_millis(300));
        assert!(hung.0.try_wait().unwrap().is_some(), "the hung process was ended");
    }

    #[test]
    fn update_rollback_a_reused_process_id_is_never_signalled() {
        // The marker names this very test process, but says it started in 1990: some other process has the id now.
        let s = scene(Phase::Started, Some(std::process::id()));
        let mut marker = store::load_pending(&s.data).unwrap();
        marker.pid_start = Some("Mon Jan  1 00:00:00 1990".into());
        store::save_pending(&s.data, &marker).unwrap();
        let (status, _) = s.run_watchdog(&s.watch(60, 120));
        assert!(status.success());
        assert_rolled_back(&s, "stopped before");
        // Still here: the watchdog did not signal it.
        assert!(process_start(std::process::id()).is_some());
    }

    #[test]
    fn update_rollback_only_the_recorded_process_is_signalled_never_one_matched_by_name_or_path() {
        // An unrelated program whose command line happens to contain the app's path. A pattern kill would take it.
        let s = scene(Phase::Installed, None);
        let mut bystander = Reap(Command::new("/bin/sh").arg("-c").arg("while :; do sleep 1; done").arg(format!("{}/Contents/MacOS/flowship", s.layout.app.display())).spawn().unwrap());
        let (status, _) = s.run_watchdog(&s.watch(1, 30));
        assert!(status.success());
        assert_rolled_back(&s, "did not start");
        std::thread::sleep(Duration::from_millis(500));
        assert!(bystander.0.try_wait().unwrap().is_none(), "the unrelated process is still running");
    }

    #[test]
    fn update_rollback_a_new_version_that_is_slow_to_report_is_stopped_before_it_is_replaced() {
        // The new version is running but stuck before it can do anything else (a long migration, a Keychain prompt).
        // It recorded its process id the moment it started, so more than the start limit later the watchdog can end
        // exactly that process before it puts the old version back; no stray new version is left to take over the
        // old one's launch through the single-instance socket.
        let s = scene(Phase::Installed, None);
        let mut slow = Reap(Command::new("/bin/sleep").arg("120").spawn().unwrap());
        report_start_at(&s.data, slow.0.id(), &s.layout.app.join("Contents/MacOS/flowship"));
        let marker = store::load_pending(&s.data).unwrap();
        assert_eq!((marker.phase, marker.pid), (Phase::Started, Some(slow.0.id())), "recorded at once, before anything else");
        assert!(marker.pid_start.is_some());
        // The start limit passes (one second here) while the process is alive and silent; the whole window then runs out.
        let (status, _) = s.run_watchdog(&s.watch(1, 3));
        assert!(status.success());
        assert_rolled_back(&s, "did not finish starting");
        std::thread::sleep(Duration::from_millis(300));
        assert!(slow.0.try_wait().unwrap().is_some(), "the slow new version was stopped, so it cannot answer for the old one");
    }

    #[test]
    fn update_rollback_only_the_first_process_from_the_new_app_is_recorded() {
        let s = scene(Phase::Installed, None);
        let program = s.layout.app.join("Contents/MacOS/flowship");
        // A program from somewhere else is not the new version.
        report_start_at(&s.data, 111, Path::new("/usr/bin/true"));
        assert_eq!(store::load_pending(&s.data).unwrap().pid, None);
        // The first process from the app is. A second launch (turned away by the single-instance check) is not.
        report_start_at(&s.data, std::process::id(), &program);
        report_start_at(&s.data, 222, &program);
        assert_eq!(store::load_pending(&s.data).unwrap().pid, Some(std::process::id()));
        // Once the version was rolled back, a late report changes nothing.
        let s = scene(Phase::RolledBack, None);
        report_start_at(&s.data, 333, &s.layout.app.join("Contents/MacOS/flowship"));
        let marker = store::load_pending(&s.data).unwrap();
        assert_eq!((marker.phase, marker.pid), (Phase::RolledBack, None));
    }

    #[test]
    fn update_rollback_a_superseded_version_restarts_the_restored_one_once_and_never_in_a_loop() {
        // Nothing to restart while the install is still going well.
        let waiting = scene(Phase::Installed, None);
        assert_eq!(superseded_restart(&waiting.data), None);
        // After a rollback the first leaving version is told which app to start; a second one is not.
        let s = scene(Phase::Installed, None);
        s.run_watchdog(&s.watch(1, 30));
        assert_eq!(superseded_restart(&s.data), Some(s.layout.app.clone()));
        assert_eq!(superseded_restart(&s.data), None, "at most once per rollback");
        // The restored version starting up acknowledges the rollback; a later rollback may restart again.
        acknowledge_rollback(&s.data, "0.1.3");
        assert!(!restart_flag(&s.data).exists());
        let again = scene(Phase::RolledBack, None);
        assert!(superseded_restart(&again.data).is_some());
    }

    #[test]
    fn update_rollback_a_new_install_clears_a_restart_flag_an_earlier_rollback_left() {
        // The restored version never acknowledged the rollback, so the flag stayed behind.
        let s = scene(Phase::Installed, None);
        s.run_watchdog(&s.watch(1, 30));
        assert!(superseded_restart(&s.data).is_some());
        assert!(restart_flag(&s.data).exists());
        // A new install in the same data folder.
        let apps = s.layout.app.parent().unwrap().to_path_buf();
        let newer = fake_app(&apps, "newer.app", "0.1.4", ID);
        std::fs::rename(&newer, &s.layout.incoming).unwrap();
        let pending = Pending {
            phase: Phase::Installed,
            from: "0.1.2".into(),
            to: "0.1.4".into(),
            app: s.layout.app.display().to_string(),
            previous: s.layout.previous.display().to_string(),
            at_secs: 1,
            pid: None,
            pid_start: None,
            reason: None,
        };
        let watch = Watch { start_within_secs: 30, give_up_secs: 60, open: "/usr/bin/true".into(), ..Watch::default() };
        commit(&s.layout, &pending, &s.data, &watch).unwrap();
        assert!(!restart_flag(&s.data).exists(), "cleared by the new install");
        // Its own rollback may restart again.
        confirm(&s.data);
        std::thread::sleep(Duration::from_millis(1500));
        let again = scene(Phase::RolledBack, None);
        assert!(superseded_restart(&again.data).is_some());
    }

    #[test]
    fn update_rollback_leaving_asks_for_the_restart_once_and_only_after_a_rollback() {
        let opened = std::cell::RefCell::new(Vec::new());
        let waiting = scene(Phase::Installed, None);
        assert!(!leave_superseded(&waiting.data, |app| opened.borrow_mut().push(app.to_path_buf())));
        assert!(opened.borrow().is_empty(), "nothing to restart while the install is going well");
        let s = scene(Phase::Installed, None);
        s.run_watchdog(&s.watch(1, 30));
        assert!(leave_superseded(&s.data, |app| opened.borrow_mut().push(app.to_path_buf())));
        assert!(!leave_superseded(&s.data, |app| opened.borrow_mut().push(app.to_path_buf())), "not twice");
        assert_eq!(*opened.borrow(), vec![s.layout.app.clone()]);
    }

    #[test]
    fn update_rollback_the_restart_command_hands_the_path_over_in_the_environment_and_in_its_own_group() {
        let app = Path::new("/Applications/Flow Ship [x] $(touch nope).app");
        let c = open_command(app);
        assert_eq!(c.get_program(), "/bin/sh");
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(args, vec!["-c".to_string(), "sleep 1; exec /usr/bin/open \"$FS_APP\"".to_string()]);
        assert!(!args.iter().any(|a| a.contains("Flow Ship")), "the path is never pasted into the script text");
        let env: Vec<_> = c.get_envs().filter_map(|(k, v)| Some((k.to_string_lossy().to_string(), v?.to_string_lossy().to_string()))).collect();
        assert!(env.contains(&("FS_APP".to_string(), app.display().to_string())));
        // `process_group` is set on the builder and cannot be read back: pin it in the function's source.
        let source = include_str!("rollback.rs");
        let body = &source[source.find("fn open_command(").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        assert!(body.contains(".process_group(0)"), "the restart outlives this process in its own group");
        assert!(OPEN_AFTER_EXIT.starts_with("sleep 1;"), "it waits for the single-instance socket to be released");
    }

    #[test]
    fn update_rollback_leaves_the_new_version_when_it_confirms() {
        let s = scene(Phase::Started, Some(std::process::id()));
        let mut dog = Reap(command(&s.layout, &s.data, &s.watch(60, 20)).spawn().unwrap());
        std::thread::sleep(Duration::from_millis(1500));
        assert!(dog.0.try_wait().unwrap().is_none(), "still watching");
        assert!(confirm(&s.data));
        let started = Instant::now();
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(st) = dog.0.try_wait().unwrap() {
                break st;
            }
            assert!(Instant::now() < deadline, "the watchdog did not stop after the confirmation");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(status.success());
        assert!(started.elapsed() < Duration::from_secs(5), "the watchdog stopped once the version confirmed");
        assert_eq!(version_of(&s.layout.app), "0.1.3", "the new version stays");
        assert!(!s.layout.previous.exists(), "the kept old version was deleted after the confirmation");
        assert_eq!(store::load_pending(&s.data), None);
        assert!(s.opened().is_empty());
    }

    #[test]
    fn update_rollback_a_report_that_arrives_at_the_last_moment_is_not_overtaken() {
        // The watchdog reaches "it did not start" while the new version is just reporting. The test plays the new
        // version: it holds the lock, reports (its own, live process), and lets go.
        let s = scene(Phase::Installed, None);
        let mut dog = Reap(command(&s.layout, &s.data, &s.watch(1, 40)).spawn().unwrap());
        let data = s.data.clone();
        let reported = store::with_lock(&data, || {
            // Long enough for the watchdog to pass its one-second start limit and queue behind the lock.
            std::thread::sleep(Duration::from_millis(2500));
            let mut marker = store::load_pending(&data).unwrap();
            marker.phase = Phase::Started;
            marker.pid = Some(std::process::id());
            marker.pid_start = process_start(std::process::id());
            store::save_pending(&data, &marker).unwrap();
        });
        assert!(reported.is_some());
        std::thread::sleep(Duration::from_millis(2500));
        assert!(dog.0.try_wait().unwrap().is_none(), "the watchdog saw the report and went on waiting");
        assert_eq!(version_of(&s.layout.app), "0.1.3", "the running version was not moved aside");
        assert!(s.layout.previous.exists());
        assert!(s.opened().is_empty());
        assert!(confirm(&s.data));
        let deadline = Instant::now() + Duration::from_secs(30);
        while dog.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "the watchdog did not stop");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(version_of(&s.layout.app), "0.1.3");
    }

    #[test]
    fn update_rollback_a_version_rolled_back_a_moment_before_it_reports_learns_it_must_leave() {
        let s = scene(Phase::Installed, None);
        s.run_watchdog(&s.watch(1, 30));
        // The failed version, still starting, now reaches its report: the record says it was rolled back.
        assert_eq!(begin(&s.data, "0.1.3", 4242), Startup::Superseded);
        assert!(!confirm(&s.data), "and it must not clear the rollback by confirming");
        assert_eq!(store::load_pending(&s.data).map(|m| m.phase), Some(Phase::RolledBack));
    }

    #[test]
    fn update_rollback_the_new_version_reports_that_it_started_and_then_confirms() {
        let s = scene(Phase::Installed, None);
        // The new version launches.
        let action = begin(&s.data, "0.1.3", std::process::id());
        assert_eq!(action, Startup::Confirm { after: updates::CONFIRM_AFTER });
        let marker = store::load_pending(&s.data).unwrap();
        assert_eq!((marker.phase, marker.pid), (Phase::Started, Some(std::process::id())));
        assert!(marker.pid_start.is_some(), "the start time is recorded with the id");
        // It stays up and confirms.
        assert!(confirm(&s.data));
        assert!(store::confirmed_file(&s.data).exists());
        assert_eq!(store::load_pending(&s.data), None);
        assert_eq!(version_of(&s.layout.app), "0.1.3");
        assert!(!s.layout.previous.exists());
    }

    #[test]
    fn update_rollback_the_restored_version_tells_the_person_and_never_offers_the_bad_one_again() {
        let s = scene(Phase::Installed, None);
        s.run_watchdog(&s.watch(1, 30));
        // The restored 0.1.2 starts.
        let action = begin(&s.data, "0.1.2", 777);
        let Startup::RolledBack { failed, restored, reason } = action else { panic!("{action:?}") };
        assert_eq!((failed.as_str(), restored.as_str()), ("0.1.3", "0.1.2"));
        assert!(reason.is_some());
        acknowledge_rollback(&s.data, &failed);
        assert_eq!(store::load_pending(&s.data), None);
        // From now on the rules refuse 0.1.3 and take a newer one.
        let memory = store::load_memory(&s.data);
        assert_eq!(memory.known_bad, vec!["0.1.3"]);
        let key = super::super::verify::vector::pubkey();
        let sig = |v: &str| super::super::verify::vector::shaped_signature(v, &key);
        let manifest = |v: &str| Manifest { version: v.into(), notes: None, platforms: vec![Platform { key: "darwin-aarch64".into(), url: "https://example.com/p".into(), signature: sig(v) }] };
        let check = Check {
            current: "0.1.2",
            channel: Channel::Stable,
            os: "darwin",
            arch: "aarch64",
            installer: Some("app"),
            keys: Keys { stable: &key, dev: None },
            known_bad: &memory.known_bad,
            this_computer: false,
        };
        assert_eq!(flowship_core::update::evaluate(&check, &manifest("0.1.3")), Verdict::Refused(Refusal::KnownBad));
        assert!(matches!(flowship_core::update::evaluate(&check, &manifest("0.1.4")), Verdict::Offer(_)));
    }

    #[test]
    fn update_rollback_a_leftover_marker_from_an_install_that_never_swapped_is_dropped() {
        let s = scene(Phase::Installed, None);
        // The running version is neither the new one nor the old one the marker names.
        assert_eq!(begin(&s.data, "0.9.0", 1), Startup::Discard);
        assert_eq!(store::load_pending(&s.data), None);
        assert_eq!(begin(&s.data, "0.9.0", 1), Startup::Nothing);
    }

    #[test]
    fn update_rollback_an_install_whose_watchdog_cannot_start_is_not_installed() {
        let dir = scratch("nowatch");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let app = fake_app(&dir, "FlowShip.app", "0.1.2", ID);
        let layout = bundle::layout(&app);
        let newer = fake_app(&dir, "new.app", "0.1.3", ID);
        std::fs::rename(&newer, &layout.incoming).unwrap();
        let pending = Pending {
            phase: Phase::Installed,
            from: "0.1.2".into(),
            to: "0.1.3".into(),
            app: app.display().to_string(),
            previous: layout.previous.display().to_string(),
            at_secs: 1,
            pid: None,
            pid_start: None,
            reason: None,
        };
        let broken = Watch { shell: "/nonexistent/sh".into(), ..Watch::default() };
        assert!(commit(&layout, &pending, &data, &broken).is_err());
        assert_eq!(version_of(&app), "0.1.2", "the old version is still the app");
        assert!(!layout.previous.exists());
        assert_eq!(store::load_pending(&data), None, "no marker is left for a swap that was undone");
        // With a working shell the same install goes through and the marker is in place.
        let newer = fake_app(&dir, "new2.app", "0.1.3", ID);
        std::fs::rename(&newer, &layout.incoming).unwrap();
        let watch = Watch { start_within_secs: 30, give_up_secs: 60, open: "/usr/bin/true".into(), ..Watch::default() };
        commit(&layout, &pending, &data, &watch).unwrap();
        assert_eq!(version_of(&app), "0.1.3");
        assert_eq!(version_of(&layout.previous), "0.1.2");
        assert_eq!(store::load_pending(&data).map(|m| m.phase), Some(Phase::Installed));
        // Confirm, so the detached watchdog ends instead of outliving the test.
        confirm(&data);
        std::thread::sleep(Duration::from_millis(1500));
    }

    /* ---- the install glue: verify, check the place, unpack, swap, start the watchdog ---- */

    fn apply_scene(name: &str) -> (PathBuf, PathBuf, PathBuf, Vec<u8>) {
        let dir = scratch(name);
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let apps = dir.join("Applications");
        std::fs::create_dir_all(&apps).unwrap();
        let app = fake_app(&apps, "FlowShip.app", "0.1.2", ID);
        let build = scratch("apply-build");
        let new = fake_app(&build, "FlowShip.app", "0.1.3", ID);
        let archive = dir.join("new.tar.gz");
        archive_of(&new, &archive);
        (data, app, dir, std::fs::read(archive).unwrap())
    }

    fn quiet_watch() -> Watch {
        Watch { start_within_secs: 30, give_up_secs: 60, open: "/usr/bin/true".into(), ..Watch::default() }
    }

    fn run_apply(bytes: &[u8], app: &Path, data: &Path, id: &str, version: &str, verify: &dyn Fn(&[u8]) -> Result<(), VerifyError>) -> Result<(), ApplyError> {
        let watch = quiet_watch();
        apply(&Apply { bytes, app, bundle_id: id, version, from: "0.1.2", dir: data, watch: &watch, now_secs: 1 }, verify)
    }

    fn untouched(app: &Path, data: &Path) {
        let l = bundle::layout(app);
        assert_eq!(version_of(app), "0.1.2");
        for p in [&l.staging, &l.incoming, &l.previous, &l.failed] {
            assert!(!p.exists(), "{} was left behind", p.display());
        }
        assert_eq!(store::load_pending(data), None);
    }

    #[test]
    fn update_rollback_apply_installs_the_verified_bytes_and_leaves_a_marker_and_the_old_version() {
        let (data, app, _dir, bytes) = apply_scene("apply-ok");
        let seen = std::cell::RefCell::new(Vec::new());
        let verify = |b: &[u8]| {
            seen.borrow_mut().push(b.len());
            Ok(())
        };
        run_apply(&bytes, &app, &data, ID, "0.1.3", &verify).unwrap();
        assert_eq!(*seen.borrow(), vec![bytes.len()], "the bytes that were verified are the bytes that were unpacked");
        assert_eq!(version_of(&app), "0.1.3");
        let l = bundle::layout(&app);
        assert_eq!(version_of(&l.previous), "0.1.2");
        let marker = store::load_pending(&data).unwrap();
        assert_eq!((marker.phase, marker.from.as_str(), marker.to.as_str()), (Phase::Installed, "0.1.2", "0.1.3"));
        confirm(&data);
        std::thread::sleep(Duration::from_millis(1500));
    }

    #[test]
    fn update_rollback_apply_gives_up_before_the_swap_when_the_last_look_says_not_now() {
        // The last look comes after the bytes are verified and unpacked and right before the swap.
        let (data, app, _dir, bytes) = apply_scene("apply-not-now");
        let watch = quiet_watch();
        let order = std::cell::RefCell::new(Vec::new());
        let verify = |_: &[u8]| {
            order.borrow_mut().push("verified");
            Ok(())
        };
        let staged = std::cell::Cell::new(false);
        let look = || {
            order.borrow_mut().push("looked");
            // What was unpacked is beside the app, and the app is still the old one.
            staged.set(bundle::layout(&app).incoming.exists() || bundle::layout(&app).staging.exists());
            assert_eq!(version_of(&app), "0.1.2");
            false
        };
        let plan = Apply { bytes: &bytes, app: &app, bundle_id: ID, version: "0.1.3", from: "0.1.2", dir: &data, watch: &watch, now_secs: 1 };
        assert_eq!(apply_if(&plan, &verify, &look), Err(ApplyError::NotNow));
        assert_eq!(*order.borrow(), vec!["verified", "looked"]);
        assert!(staged.get(), "the look came after the new version was unpacked");
        untouched(&app, &data);
        // A package that fails its check is never looked at.
        let looked = std::cell::Cell::new(false);
        assert_eq!(
            apply_if(&plan, &|_| Err(VerifyError::Mismatch), &|| {
                looked.set(true);
                true
            }),
            Err(ApplyError::Damaged)
        );
        assert!(!looked.get());
        untouched(&app, &data);
        // The look says go: installed as `apply` does.
        assert_eq!(apply_if(&plan, &|_| Ok(()), &|| true), Ok(()));
        assert_eq!(version_of(&app), "0.1.3");
        confirm(&data);
        std::thread::sleep(Duration::from_millis(1500));
    }

    #[test]
    fn update_rollback_apply_changes_nothing_when_the_signature_fails_or_it_is_not_this_app() {
        let (data, app, _dir, bytes) = apply_scene("apply-bad");
        assert_eq!(run_apply(&bytes, &app, &data, ID, "0.1.3", &|_| Err(VerifyError::Mismatch)), Err(ApplyError::Damaged));
        untouched(&app, &data);
        assert!(matches!(run_apply(&bytes, &app, &data, "com.example.other", "0.1.3", &|_| Ok(())), Err(ApplyError::NotThisApp(_))));
        untouched(&app, &data);
        assert!(matches!(run_apply(&bytes, &app, &data, ID, "0.9.9", &|_| Ok(())), Err(ApplyError::NotThisApp(_))));
        untouched(&app, &data);
        assert!(matches!(run_apply(b"not an archive", &app, &data, ID, "0.1.3", &|_| Ok(())), Err(ApplyError::NotThisApp(_))));
        untouched(&app, &data);
    }

    #[test]
    fn update_rollback_apply_says_so_for_a_read_only_place_and_for_a_folder_that_needs_a_password() {
        let (data, _app, dir, bytes) = apply_scene("apply-place");
        // Run from a translocated copy.
        let moved = dir.join("AppTranslocation").join("ABCD").join("d");
        std::fs::create_dir_all(&moved).unwrap();
        let app = fake_app(&moved, "FlowShip.app", "0.1.2", ID);
        assert_eq!(run_apply(&bytes, &app, &data, ID, "0.1.3", &|_| Ok(())), Err(ApplyError::ReadOnly));
        untouched(&app, &data);
        // A folder we may not write to.
        let (data, app, _dir, bytes) = apply_scene("apply-perm");
        let apps = app.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o555)).unwrap();
        let result = run_apply(&bytes, &app, &data, ID, "0.1.3", &|_| Ok(()));
        std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o755)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(result, Err(ApplyError::NeedsPrivileges));
        }
        untouched(&app, &data);
    }

    /* ---- a normal exit counts as a good start; a crash does not ---- */

    /// Runs this test binary again, running just one helper test, with `env`, and returns how it ended. Never waits
    /// more than a minute.
    fn run_helper(helper: &str, env: &[(&str, &str)]) -> Option<std::process::ExitStatus> {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", helper, "--nocapture", "--test-threads=1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = Reap(c.spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                return Some(status);
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Not a test by itself: the child process of the two tests below runs it with FS_TEST_EXIT_DIR set.
    #[test]
    fn update_rollback_exit_helper() {
        let Some(dir) = std::env::var_os("FS_TEST_EXIT_DIR") else { return };
        confirm_on_exit(Path::new(&dir));
        if std::env::var("FS_TEST_HEALTHY").as_deref() == Ok("1") {
            mark_healthy();
        }
        match std::env::var("FS_TEST_HOW").as_deref() {
            Ok("abort") => std::process::abort(),
            _ => std::process::exit(0),
        }
    }

    #[test]
    fn update_rollback_quitting_soon_after_an_update_counts_as_a_good_start_but_a_crash_does_not() {
        for (healthy, how, confirmed) in [("1", "exit", true), ("1", "abort", false), ("0", "exit", false)] {
            let s = scene(Phase::Started, Some(std::process::id()));
            let status = run_helper("updater::rollback::tests::update_rollback_exit_helper", &[("FS_TEST_EXIT_DIR", s.data.to_str().unwrap()), ("FS_TEST_HEALTHY", healthy), ("FS_TEST_HOW", how)]);
            assert!(status.is_some(), "the helper did not finish");
            assert_eq!(store::confirmed_file(&s.data).exists(), confirmed, "healthy={healthy} how={how}");
            assert_eq!(store::load_pending(&s.data).is_none(), confirmed, "healthy={healthy} how={how}");
        }
    }

    /// Not a test by itself: starts the watchdog and exits at once, as the old version does when it relaunches.
    #[test]
    fn update_rollback_spawn_helper() {
        let (Some(data), Some(app), Some(pid_file)) = (std::env::var_os("FS_TEST_SPAWN_DATA"), std::env::var_os("FS_TEST_SPAWN_APP"), std::env::var_os("FS_TEST_SPAWN_PIDFILE")) else { return };
        let layout = bundle::layout(Path::new(&app));
        let watch = Watch { start_within_secs: 60, give_up_secs: 120, open: "/usr/bin/true".into(), pid_file: Some(PathBuf::from(pid_file)), ..Watch::default() };
        spawn(&layout, Path::new(&data), &watch).unwrap();
        std::process::exit(0);
    }

    #[test]
    fn update_rollback_the_watchdog_keeps_running_after_the_process_that_started_it_exits() {
        let s = scene(Phase::Installed, None);
        let pid_file = s._dir.join("watchdog.pid");
        let status = run_helper(
            "updater::rollback::tests::update_rollback_spawn_helper",
            &[("FS_TEST_SPAWN_DATA", s.data.to_str().unwrap()), ("FS_TEST_SPAWN_APP", s.layout.app.to_str().unwrap()), ("FS_TEST_SPAWN_PIDFILE", pid_file.to_str().unwrap())],
        );
        assert!(status.is_some_and(|st| st.success()), "the helper did not finish");
        // The starter is gone. The watchdog must still be there.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !pid_file.exists() {
            assert!(Instant::now() < deadline, "the watchdog never wrote its pid");
            std::thread::sleep(Duration::from_millis(50));
        }
        let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        // Make sure it is ended whatever happens next.
        struct Stop(u32);
        impl Drop for Stop {
            fn drop(&mut self) {
                let _ = Command::new("/bin/kill").arg(self.0.to_string()).stderr(Stdio::null()).status();
            }
        }
        let _stop = Stop(pid);
        std::thread::sleep(Duration::from_millis(1200));
        assert!(process_start(pid).is_some(), "the watchdog outlived its starter");
        // And it is watching: a confirmation ends it.
        assert!(confirm(&s.data));
        let deadline = Instant::now() + Duration::from_secs(15);
        while process_start(pid).is_some() {
            assert!(Instant::now() < deadline, "the watchdog did not stop after the confirmation");
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(version_of(&s.layout.app), "0.1.3");
    }
}
