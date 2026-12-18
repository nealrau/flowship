//! Keeping the Mac awake for scheduled sessions, and what state it is in.
//!
//! - While a session runs, `caffeinate -i` (Apple's own tool) keeps the Mac
//!   from idle sleep; it ends with FlowShip, so nothing is left behind.
//! - A closed lid puts a Mac to sleep whatever an app asks, unless an
//!   administrator turns sleep off. So "Keep working with the lid closed" is
//!   off until the person turns it on and macOS asks for their password once.
//!   That installs one small root job (`SCRIPT`, launchd, every minute) that can do
//!   two things: hold sleep off while a session is due or running, and wake the Mac for the
//!   next one. It reads two numbers from a file FlowShip keeps fresh; when the
//!   file is old, the battery is low, or FlowShip is gone, it lets the Mac sleep.
//!   Turning the switch off removes all of it.

use flowship_core::schedule::{Moment, STOP_BATTERY};
use flowship_mcp::process::command;
use std::path::PathBuf;
use std::process::{Child, Stdio};

/// The root job's name, and where its parts are.
const LABEL: &str = "io.github.nealrau.flowship.awake";
const HELPER: &str = "/Library/PrivilegedHelperTools/io.github.nealrau.flowship.awake";
const PLIST: &str = "/Library/LaunchDaemons/io.github.nealrau.flowship.awake.plist";
/// The file FlowShip writes: "<hold sleep off until> <wake the Mac at>", seconds since 1970.
pub const FILE: &str = "awake";

/// The whole of what runs as root. `@FILE@` is the request file, `@MIN@` the lowest battery.
const SCRIPT: &str = r#"#!/bin/sh
# FlowShip: keeps this Mac awake for a scheduled session with the lid closed, and wakes it for the next one.
# Reads two numbers from FlowShip's file and runs nothing but pmset. Remove it in FlowShip, Settings, Scheduled.
PATH=/usr/bin:/bin:/usr/sbin:/sbin
FILE='@FILE@'
STATE=/var/db/io.github.nealrau.flowship.awake
mkdir -p "$STATE" && chmod 700 "$STATE"
now=$(date +%s)
line=$(head -c 64 "$FILE" 2>/dev/null | tr -cd '0-9 ')
set -- $line
until=${1:-0}; wake=${2:-0}
[ ${#until} -le 11 ] || until=0
[ ${#wake} -le 11 ] || wake=0
hold=0
# Never longer than ten minutes ahead: FlowShip writes the file again while a session runs.
[ "$until" -gt "$now" ] && [ "$until" -le $((now + 600)) ] && hold=1
# Just woken for a session: give FlowShip four minutes to start it.
[ "$wake" -gt 0 ] && [ "$now" -ge $((wake - 60)) ] && [ "$now" -le $((wake + 240)) ] && hold=1
batt=$(pmset -g batt)
case "$batt" in
  *"AC Power"*) ;;
  *) pct=$(printf '%s' "$batt" | sed -n 's/.*[^0-9]\([0-9][0-9]*\)%.*/\1/p' | head -1); [ "${pct:-0}" -gt @MIN@ ] || hold=0 ;;
esac
if [ "$hold" = 1 ]; then
  [ -f "$STATE/held" ] || { pmset -a disablesleep 1 && : > "$STATE/held"; }
elif [ -f "$STATE/held" ]; then
  pmset -a disablesleep 0 && rm -f "$STATE/held"
fi
last=$(cat "$STATE/wake" 2>/dev/null)
if [ "$wake" -gt $((now + 120)) ] && [ "$wake" != "$last" ]; then
  [ -n "$last" ] && pmset schedule cancel wake "$(date -r "$last" '+%m/%d/%y %H:%M:%S')" FlowShip 2>/dev/null
  pmset schedule wake "$(date -r "$wake" '+%m/%d/%y %H:%M:%S')" FlowShip && printf '%s' "$wake" > "$STATE/wake"
fi
exit 0
"#;

/// What the lid-closed job does on this Mac: sleep held off until a time, and the next wake.
pub fn write_request(hold_until: i64, wake_at: i64) {
    let path = crate::paths::Paths::detect().data.join(FILE);
    if let Err(e) = crate::settings::write_atomic(&path, format!("{hold_until} {wake_at}\n").as_bytes()) {
        log::warn!("schedule: could not write the stay-awake request: {e}");
    }
}

/// The lid-closed job is installed.
pub fn lid_ready() -> bool {
    cfg!(target_os = "macos") && std::path::Path::new(PLIST).exists() && std::path::Path::new(HELPER).exists()
}

fn script() -> Result<String, String> {
    let file: PathBuf = crate::paths::Paths::detect().data.join(FILE);
    let file = file.to_str().ok_or("FlowShip's folder has a name this cannot use.")?;
    if file.contains(['\'', '\n', '\\']) {
        return Err("FlowShip's folder has a name this cannot use.".into());
    }
    Ok(SCRIPT.replace("@FILE@", file).replace("@MIN@", &STOP_BATTERY.to_string()))
}

fn plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>{LABEL}</string><key>ProgramArguments</key><array><string>/bin/sh</string><string>{HELPER}</string></array><key>RunAtLoad</key><true/><key>StartInterval</key><integer>60</integer></dict></plist>
"#
    )
}

/// The commands that put the job in place. Its files travel inside the command, so nothing a program of the
/// person's could change between the password and the install is ever run as root.
fn install_commands() -> Result<String, String> {
    let put = |text: &str, path: &str, mode: &str| format!("printf %s {} | /usr/bin/base64 -D > {path} && /usr/sbin/chown root:wheel {path} && /bin/chmod {mode} {path}", base64(text.as_bytes()));
    Ok([
        "/bin/mkdir -p /Library/PrivilegedHelperTools".to_string(),
        format!("(/bin/launchctl bootout system/{LABEL} 2>/dev/null || true)"),
        put(&script()?, HELPER, "755"),
        put(&plist(), PLIST, "644"),
        format!("/bin/launchctl bootstrap system {PLIST}"),
    ]
    .join(" && "))
}

fn remove_commands() -> String {
    format!(
        "(/bin/launchctl bootout system/{LABEL} 2>/dev/null || true); [ -f /var/db/{LABEL}/held ] && /usr/bin/pmset -a disablesleep 0; /bin/rm -f {HELPER} {PLIST} /var/db/{LABEL}/held /var/db/{LABEL}/wake; true"
    )
}

fn base64(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|c| {
            let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
            (0..4).map(move |i| if i <= c.len() { SET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
        })
        .collect()
}

/// Turns the lid-closed job on or off. macOS shows its own password window; FlowShip never sees the password.
pub fn set_lid(on: bool) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("This is for a Mac.".into());
    }
    if on == lid_ready() {
        return Ok(());
    }
    let commands = if on { install_commands()? } else { remove_commands() };
    let why = if on { "FlowShip wants to keep this Mac awake for scheduled sessions when the lid is closed." } else { "FlowShip wants to remove its stay-awake job." };
    let source = format!("do shell script \"{}\" with prompt \"{why}\" with administrator privileges", commands.replace('\\', "\\\\").replace('"', "\\\""));
    let out = command("/usr/bin/osascript").arg("-e").arg(source).output().map_err(|e| format!("macOS could not ask for the password: {e}"))?;
    if on == lid_ready() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(if said.contains("-128") { "Not changed: the password window was closed.".into() } else { "macOS did not make the change.".into() })
}

/// The Mac does not idle-sleep while this lives.
pub struct Awake(Option<Child>);

impl Awake {
    pub fn hold() -> Awake {
        if !cfg!(target_os = "macos") {
            return Awake(None);
        }
        Awake(command("/usr/bin/caffeinate").args(["-i", "-w", &std::process::id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok())
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn tool(program: &str, args: &[&str]) -> String {
    command(program).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Power and charge from `pmset -g batt`.
fn read_battery(text: &str) -> (bool, Option<u8>) {
    let charge = text.split('%').next().filter(|_| text.contains('%')).and_then(|before| before.rsplit(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok());
    (charge.is_none() || text.contains("AC Power"), charge)
}

/// The Mac right now (macOS; blocking, a few short system tools). `online` and `busy` come from the caller.
pub fn moment(online: bool, busy: bool) -> Moment {
    let (on_power, battery) = if cfg!(target_os = "macos") { read_battery(&tool("/usr/bin/pmset", &["-g", "batt"])) } else { (true, None) };
    let lid_closed = cfg!(target_os = "macos") && tool("/usr/sbin/ioreg", &["-r", "-k", "AppleClamshellState", "-d", "1"]).lines().any(|l| l.contains("\"AppleClamshellState\" = Yes"));
    Moment { on_power, battery, lid_closed, online, hot: hot(), busy }
}

/// macOS says the system is serious or critical on heat (NSProcessInfo.thermalState).
#[cfg(target_os = "macos")]
fn hot() -> bool {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    let Some(class) = AnyClass::get(c"NSProcessInfo") else { return false };
    // SAFETY: +processInfo is the shared object and -thermalState a plain read, allowed on any thread.
    unsafe {
        let info: *mut AnyObject = msg_send![class, processInfo];
        if info.is_null() {
            return false;
        }
        let state: isize = msg_send![&*info, thermalState];
        state >= 2
    }
}

#[cfg(not(target_os = "macos"))]
fn hot() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_reads_from_pmset() {
        let on_battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1234567)\t47%; discharging; 3:12 remaining present: true\n";
        assert_eq!(read_battery(on_battery), (false, Some(47)));
        assert_eq!(read_battery(&on_battery.replace("Battery Power", "AC Power").replace("47%", "100%")), (true, Some(100)));
        assert_eq!(read_battery("Now drawing from 'AC Power'\n"), (true, None), "a Mac without a battery");
    }

    #[test]
    fn base64_is_the_real_thing() {
        for (text, want) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(text.as_bytes()), want);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_root_job_runs_nothing_from_a_place_the_person_can_write() {
        let commands = install_commands().unwrap();
        assert!(!commands.contains("/tmp") && !commands.contains("$HOME") && !commands.contains('"') && !commands.contains('\\'), "{commands}");
        for line in SCRIPT.lines().filter(|l| !l.trim_start().starts_with('#')) {
            assert!(!line.contains("eval") && !line.contains("source "), "{line}");
        }
        assert!(remove_commands().contains("disablesleep 0"));
    }

    /// The job's script with a pretend `pmset`, so nothing on this Mac changes.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_job_holds_sleep_off_only_for_a_fresh_request_and_a_safe_battery() {
        let dir = std::env::temp_dir().join(format!("flowship-awake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, log, batt) = (dir.join("awake"), dir.join("log"), dir.join("batt"));
        let pretend = format!("pmset() {{ if [ \"$1\" = -g ]; then cat '{}'; else echo \"$*\" >> '{}'; fi; }}\n", batt.display(), log.display());
        let body = SCRIPT
            .replace("@FILE@", file.to_str().unwrap())
            .replace("@MIN@", "20")
            .replace("/var/db/io.github.nealrau.flowship.awake", dir.join("state").to_str().unwrap())
            .replace("now=$(date", &format!("{pretend}now=$(date"));
        let run = |request: &str, battery: &str| {
            std::fs::write(&file, request).unwrap();
            std::fs::write(&batt, battery).unwrap();
            let _ = std::fs::remove_file(&log);
            assert!(std::process::Command::new("/bin/sh").arg("-c").arg(&body).status().unwrap().success());
            std::fs::read_to_string(&log).unwrap_or_default()
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let (full, low) = ("'Battery Power'\n -Int (id=12)\t80%; discharging", "'Battery Power'\n -Int (id=12)\t15%; discharging");
        assert_eq!(run(&format!("{} 0", now + 180), full), "-a disablesleep 1\n");
        assert_eq!(run(&format!("{} 0", now + 180), full), "", "already held: nothing to do");
        assert_eq!(run(&format!("{} 0", now + 180), low), "-a disablesleep 0\n", "a low battery lets the Mac sleep");
        assert_eq!(run(&format!("{} 0", now - 10), full), "", "an old request holds nothing");
        assert_eq!(run(&format!("{} 0", now + 99_999), full), "", "nor one far ahead");
        assert_eq!(run("$(touch /tmp/x); rm 9", full), "", "only digits are read");
        assert_eq!(run(&format!("0 {}", now - 30), full), "-a disablesleep 1\n", "just woken for a session");
        assert!(run(&format!("0 {}", now + 7200), full).starts_with("-a disablesleep 0\nschedule wake "));
        assert_eq!(run(&format!("0 {}", now + 7200), full), "", "the same wake is set once");
        assert!(run(&format!("0 {}", now + 9000), full).starts_with("schedule cancel wake "), "a new time replaces the old one");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
