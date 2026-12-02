//! A small logger for the `log` crate: one line per record to stderr and to
//! `<data>/logs/flowship.log`. The file is rotated at launch once it passes
//! 2 MB. Set `FLOWSHIP_LOG=debug` for more detail.
//!
//! Rule for every log call in this crate: never log transcripts, field
//! contents, clipboard text, or keys. Log lengths, codes, and states instead.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

const MAX_BYTES: u64 = 2 * 1024 * 1024;

struct Logger {
    level: LevelFilter,
    file: Mutex<Option<File>>,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        // Dependencies are noisy at debug level; keep them at warnings.
        let ours = metadata.target().starts_with("flowship");
        metadata.level() <= if ours { self.level } else { LevelFilter::Warn }
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("{} {:<5} {}: {}\n", timestamp(), record.level(), record.target(), record.args());
        if cfg!(debug_assertions) || record.level() <= Level::Warn {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
        if let Ok(mut guard) = self.file.lock()
            && let Some(file) = guard.as_mut()
        {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock()
            && let Some(file) = guard.as_mut()
        {
            let _ = file.flush();
        }
    }
}

fn timestamp() -> String {
    let now = time::OffsetDateTime::now_utc();
    format!("{:02}:{:02}:{:02}.{:03}", now.hour(), now.minute(), now.second(), now.millisecond())
}

/// Installs the logger. Safe to call once; later calls do nothing.
pub fn init(log_dir: &Path) {
    let level = match std::env::var("FLOWSHIP_LOG").ok().as_deref() {
        Some("trace") => LevelFilter::Trace,
        Some("debug") => LevelFilter::Debug,
        Some("warn") => LevelFilter::Warn,
        Some("error") => LevelFilter::Error,
        _ if cfg!(debug_assertions) => LevelFilter::Debug,
        _ => LevelFilter::Info,
    };
    let file = open_log_file(log_dir);
    // Lives for the whole process; `set_logger` needs a static reference.
    let logger: &'static Logger = Box::leak(Box::new(Logger { level, file: Mutex::new(file) }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level.max(LevelFilter::Warn));
    }
}

fn open_log_file(dir: &Path) -> Option<File> {
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join("flowship.log");
    if std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("flowship.log.1"));
    }
    OpenOptions::new().create(true).append(true).open(&path).ok()
}
