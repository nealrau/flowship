//! Obvious mode's answers and small jobs on the Mac: a question worked out by
//! `flowship_core::obvious::compute`, dark mode, a screenshot, the lock, a
//! note in Notes and a reminder in Reminders. Each is fixed: no model, and
//! nothing the person said is ever part of a script's source; it is handed
//! over as an argument. Everything runs through `Host`, so tests use a fake.

use super::files::UndoAction;
use super::tools::{Host, RunOutput, StepOutcome, clip};
use super::types::Args;
use flowship_core::obvious::compute;
use flowship_core::obvious::system::{Action, Due, Now, due};
use std::time::Duration;

const SCRIPT_TIMEOUT: Duration = Duration::from_secs(20);
const PROGRAM_TIMEOUT: Duration = Duration::from_secs(5);

fn arg<'a>(args: &'a Args, name: &str) -> Option<&'a str> {
    args.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

fn worked(out: &RunOutput) -> bool {
    !out.timed_out && out.code == Some(0)
}

/// Runs an AppleScript of ours with what the person said as its arguments.
fn script(host: &dyn Host, app: &str, source: &str, argv: &[&str]) -> Result<String, String> {
    let mut args = vec!["-e".to_string(), source.to_string()];
    args.extend(argv.iter().map(|a| a.to_string()));
    let out = host.run("osascript", &args, None, SCRIPT_TIMEOUT)?;
    if out.timed_out {
        return Err(format!("{app} did not answer in time."));
    }
    if !worked(&out) {
        let problem = out.stderr.trim();
        return Err(if problem.contains("-1743") || problem.contains("Not authorized") {
            format!("{} is not allowed to control {app}. Allow it in System Settings, Privacy & Security, Automation.", crate::brand::app_name())
        } else {
            format!("{app} could not do that. {}", clip(problem, 200))
        });
    }
    Ok(out.stdout.trim().to_string())
}

/// The clock here, or in `zone`, from the system's own time zone data.
fn clock(host: &dyn Host, zone: Option<&str>) -> Result<Now, String> {
    const FORMAT: &str = "+%Y-%m-%d %H:%M";
    let out = match zone {
        Some(zone) => host.run("env", &[format!("TZ={zone}"), "date".into(), FORMAT.into()], None, PROGRAM_TIMEOUT)?,
        None => host.run("date", &[FORMAT.to_string()], None, PROGRAM_TIMEOUT)?,
    };
    Now::parse(&out.stdout).filter(|_| worked(&out)).ok_or_else(|| "The clock could not be read.".to_string())
}

/// `answer.compute`.
pub fn answer(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    let asked = arg(args, "question").ok_or("The step is missing its question.")?;
    let question = compute::read(asked).ok_or("That question has no answer that can be worked out here.")?;
    if let compute::Question::Fixed(text) = &question {
        return Ok(StepOutcome::done(text.clone()));
    }
    let here = clock(host, None)?;
    let there = question.zone().map(|zone| clock(host, Some(zone))).transpose()?;
    question.answer(&here, there.as_ref()).map(StepOutcome::done).ok_or_else(|| "That date could not be worked out.".to_string())
}

/// Locks the screen as Control, Command and Q does. The function is the one
/// the menu's Lock Screen uses; where a macOS does not have it, the script
/// fails and the step says which keys do it.
const LOCK: &str = "ObjC.import('Foundation'); $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/login.framework').load; ObjC.bindFunction('SACLockScreenImmediate', ['int', []]); if ($.SACLockScreenImmediate() !== 0) throw new Error('not locked');";

/// `system.quick`.
pub fn system(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    match arg(args, "action").and_then(Action::parse).ok_or("The step is missing its action.")? {
        Action::DarkMode(on) => {
            let source = format!("tell application \"System Events\" to tell appearance preferences to set dark mode to {on}");
            script(host, "System Events", &source, &[])?;
            Ok(StepOutcome::done(if on { "Dark mode is on." } else { "Dark mode is off." }))
        }
        Action::Screenshot => screenshot(host),
        Action::Lock => {
            let out = host.run("osascript", &["-l".into(), "JavaScript".into(), "-e".into(), LOCK.into()], None, PROGRAM_TIMEOUT)?;
            if worked(&out) { Ok(StepOutcome::done("Locked the screen.")) } else { Err("This Mac did not lock its screen this way. Press Control, Command and Q.".into()) }
        }
    }
}

/// Saves the main screen where macOS saves screenshots, without its sound.
fn screenshot(host: &dyn Host) -> Result<StepOutcome, String> {
    if !host.sees_screen() {
        return Err(format!("{} needs Screen Recording for a screenshot. Allow it in System Settings, Privacy & Security, Screen & System Audio Recording.", crate::brand::app_name()));
    }
    let home = super::files::home_dir().ok_or("Your home folder could not be found.")?;
    let set = host.run("defaults", &["read".into(), "com.apple.screencapture".into(), "location".into()], None, PROGRAM_TIMEOUT).ok().filter(worked).map(|out| out.stdout.trim().to_string());
    let folder = match set.as_deref() {
        Some(path) if path.starts_with('/') => std::path::PathBuf::from(path),
        Some(path) if path.starts_with("~/") => home.join(&path[2..]),
        _ => home.join("Desktop"),
    };
    let name = format!("Screenshot {} at {}.png", crate::stats::today(), crate::stats::clock_now().replace(':', "."));
    let path = folder.join(&name).display().to_string();
    let out = host.run("screencapture", &["-x".into(), "-m".into(), path.clone()], None, PROGRAM_TIMEOUT)?;
    // screencapture can fail and still say it worked: the file is what counts.
    let saved = worked(&out) && host.run("stat", &["-f".into(), "%z".into(), path], None, PROGRAM_TIMEOUT).is_ok_and(|out| worked(&out));
    let place = folder.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    if saved { Ok(StepOutcome::done(format!("Saved {name} in {place}."))) } else { Err("The screenshot could not be saved.".into()) }
}

const NOTE: &str = r#"on run argv
	tell application "Notes"
		set n to make new note with properties {body:item 1 of argv}
		return id of n
	end tell
end run"#;

const REMOVE_NOTE: &str = r#"on run argv
	tell application "Notes" to delete note id (item 1 of argv)
end run"#;

/// The note's text as Notes takes it (HTML).
fn note_body(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>")
}

/// `note.add`.
pub fn note(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    let text = arg(args, "text").ok_or("The step is missing its text.")?;
    let mut chars = text.chars();
    let text = chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default();
    let id = script(host, "Notes", NOTE, &[&note_body(&text)])?;
    Ok(StepOutcome { undo: (!id.is_empty()).then_some(UndoAction::RemoveNote { id }), ..StepOutcome::done("Made a note in Notes.") })
}

/// The date is put together from numbers, so it does not depend on the Mac's language.
const REMINDER: &str = r#"on run argv
	if (count of argv) > 1 then
		set d to current date
		set day of d to 1
		set year of d to (item 2 of argv) as integer
		set month of d to (item 3 of argv) as integer
		set day of d to (item 4 of argv) as integer
		set time of d to (item 5 of argv) as integer
	end if
	tell application "Reminders"
		set r to make new reminder with properties {name:item 1 of argv}
		if (count of argv) > 1 then
			if item 6 of argv is "day" then
				set allday due date of r to d
			else
				set due date of r to d
				set remind me date of r to d
			end if
		end if
		return id of r
	end tell
end run"#;

const REMOVE_REMINDER: &str = r#"on run argv
	tell application "Reminders" to delete reminder id (item 1 of argv)
end run"#;

/// `reminder.add`. When it is due is worked out now, and said in the result.
pub fn reminder(host: &dyn Host, args: &Args) -> Result<StepOutcome, String> {
    let what = arg(args, "what").ok_or("The step is missing what to remind you of.")?;
    let mut chars = what.chars();
    let name = chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default();
    let (said, argv) = match arg(args, "when") {
        Some(when) => {
            let now = clock(host, None)?;
            let at = due(when, &now).ok_or_else(|| format!("\u{201c}{when}\u{201d} is not a time that is still to come, so no reminder was made."))?;
            let Due { date, time } = at;
            let seconds = time.map_or(0, |(h, m)| h * 3600 + m * 60);
            let parts = [date.year.to_string(), date.month.to_string(), date.day.to_string(), seconds.to_string(), if time.is_some() { "time" } else { "day" }.to_string()];
            (format!("Added to Reminders: {name}, {}.", at.said(&now)), parts.to_vec())
        }
        None => (format!("Added to Reminders: {name}."), Vec::new()),
    };
    let argv: Vec<&str> = std::iter::once(name.as_str()).chain(argv.iter().map(String::as_str)).collect();
    let id = script(host, "Reminders", REMINDER, &argv)?;
    Ok(StepOutcome { undo: (!id.is_empty()).then_some(UndoAction::RemoveReminder { id }), ..StepOutcome::done(said) })
}

/// Undo: takes away the note Flow made. Notes keeps it in Recently Deleted.
pub fn remove_note(host: &dyn Host, id: &str) -> Result<String, String> {
    script(host, "Notes", REMOVE_NOTE, &[id]).map(|_| "Moved the note to Recently Deleted.".to_string())
}

/// Undo: takes away the reminder Flow made.
pub fn remove_reminder(host: &dyn Host, id: &str) -> Result<String, String> {
    script(host, "Reminders", REMOVE_REMINDER, &[id]).map(|_| "Removed the reminder.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::AppInfo;
    use std::path::Path;
    use std::sync::Mutex;

    /// A Mac that runs nothing: what was asked of it, and its scripted answers.
    struct Mac {
        ran: Mutex<Vec<Vec<String>>>,
        says: Vec<(&'static str, RunOutput)>,
        sees: bool,
    }

    fn mac(says: &[(&'static str, i32, &str)]) -> Mac {
        let out = |code: i32, text: &str| RunOutput {
            code: Some(code),
            stdout: if code == 0 { text.into() } else { String::new() },
            stderr: if code == 0 { String::new() } else { text.into() },
            timed_out: false,
        };
        Mac { ran: Mutex::default(), says: says.iter().map(|(needle, code, text)| (*needle, out(*code, text))).collect(), sees: true }
    }

    impl Host for Mac {
        fn default_browser(&self) -> Option<AppInfo> {
            None
        }
        fn frontmost_app(&self) -> Option<AppInfo> {
            None
        }
        fn open_url(&self, _: &str, _: Option<&str>, _: bool) -> Result<(), String> {
            panic!("opens nothing")
        }
        fn open_app(&self, _: &str, _: bool) -> Result<(), String> {
            panic!("opens nothing")
        }
        fn open_settings(&self, _: &super::super::tools::SettingsTarget, _: bool) -> Result<(), String> {
            panic!("opens nothing")
        }
        fn run(&self, program: &str, args: &[String], _: Option<&Path>, _: Duration) -> Result<RunOutput, String> {
            let line = format!("{program} {}", args.join(" "));
            self.ran.lock().unwrap().push(std::iter::once(program.to_string()).chain(args.iter().cloned()).collect());
            Ok(self.says.iter().find(|(needle, _)| line.contains(needle)).map(|(_, out)| out.clone()).unwrap_or(RunOutput {
                code: Some(1),
                stderr: format!("not scripted: {line}"),
                ..RunOutput::default()
            }))
        }
        fn front_window(&self) -> Option<super::super::types::Rect> {
            None
        }
        fn sees_screen(&self) -> bool {
            self.sees
        }
    }

    fn args(pairs: &[(&str, &str)]) -> Args {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn obvious_answers_read_the_clock_only_when_they_need_it() {
        let none = mac(&[]);
        assert_eq!(answer(&none, &args(&[("question", "what is 15 percent of 80")])).unwrap().result, "15% of 80 is 12.");
        assert!(none.ran.lock().unwrap().is_empty());
        let here = mac(&[("TZ=Asia/Tokyo date", 0, "2026-12-18 22:40\n"), ("date", 0, "2026-12-18 08:40\n")]);
        assert_eq!(answer(&here, &args(&[("question", "what time is it in Tokyo")])).unwrap().result, "It's 10:40 PM in Tokyo.");
        assert_eq!(answer(&here, &args(&[("question", "how many days until Christmas")])).unwrap().result, "7 days until Friday, December 25, 2026.");
        assert!(answer(&here, &args(&[("question", "what is the weather")])).is_err());
    }

    #[test]
    fn obvious_note_is_an_argument_never_part_of_the_script() {
        let m = mac(&[("make new note", 0, "x-coredata://1/ICNote/p1\n")]);
        let said = "milk & \"eggs\" <b>\" & (do shell script \"x\")";
        let out = note(&m, &args(&[("text", said)])).unwrap();
        assert_eq!(out.undo, Some(UndoAction::RemoveNote { id: "x-coredata://1/ICNote/p1".into() }));
        let ran = m.ran.lock().unwrap().clone();
        assert_eq!(ran[0][2], NOTE, "the script is ours, word for word");
        assert_eq!(ran[0][3], "Milk &amp; \"eggs\" &lt;b&gt;\" &amp; (do shell script \"x\")");
        let refused = mac(&[("make new note", 1, "Not authorized to send Apple events to Notes. (-1743)")]);
        assert!(note(&refused, &args(&[("text", "x")])).unwrap_err().contains("is not allowed to control Notes"));
    }

    #[test]
    fn obvious_reminder_says_when_it_is_due() {
        let m = mac(&[("make new reminder", 0, "x-apple-reminder://7"), ("date", 0, "2026-12-18 08:40")]);
        let out = reminder(&m, &args(&[("what", "call Dad"), ("when", "at 5")])).unwrap();
        assert_eq!(out.result, "Added to Reminders: Call Dad, today at 5:00 PM.");
        assert_eq!(out.undo, Some(UndoAction::RemoveReminder { id: "x-apple-reminder://7".into() }));
        let last = m.ran.lock().unwrap().last().unwrap()[3..].to_vec();
        assert_eq!(last, ["Call Dad", "2026", "12", "18", "61200", "time"]);
        let out = reminder(&m, &args(&[("what", "pay rent"), ("when", "on January 1st")])).unwrap();
        assert_eq!(out.result, "Added to Reminders: Pay rent, Friday, January 1, 2027.");
        assert_eq!(m.ran.lock().unwrap().last().unwrap().last().map(String::as_str), Some("day"));
        // A time that has passed makes no reminder.
        let before = m.ran.lock().unwrap().len();
        assert!(reminder(&m, &args(&[("what", "x"), ("when", "today at 5 am")])).unwrap_err().contains("no reminder was made"));
        assert_eq!(m.ran.lock().unwrap().len(), before + 1, "only the clock was read");
    }

    #[test]
    fn obvious_small_jobs_say_what_happened() {
        let m = mac(&[("set dark mode to true", 0, ""), ("location", 0, "~/Pictures/Shots\n"), ("screencapture", 0, ""), ("stat", 0, "12"), ("JavaScript", 1, "no such function")]);
        assert_eq!(system(&m, &args(&[("action", "dark-on")])).unwrap().result, "Dark mode is on.");
        let shot = system(&m, &args(&[("action", "screenshot")])).unwrap().result;
        assert!(shot.starts_with("Saved Screenshot ") && shot.ends_with(".png in Shots."), "{shot}");
        assert!(system(&m, &args(&[("action", "lock")])).unwrap_err().contains("Control, Command and Q"));
        let blind = Mac { sees: false, ..mac(&[]) };
        assert!(system(&blind, &args(&[("action", "screenshot")])).unwrap_err().contains("Screen Recording"));
        assert!(blind.ran.lock().unwrap().is_empty());
        assert!(system(&m, &args(&[("action", "restart")])).is_err());
    }
}
