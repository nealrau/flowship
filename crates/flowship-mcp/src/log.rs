//! Logs go to stderr only; stdout carries nothing but JSON-RPC. Tool arguments
//! and results are never logged: they can hold what the user typed or what is
//! on the screen. Set `FLOWSHIP_MCP_LOG` to error, warn, info (default), or debug.

use std::fmt;
use std::io::Write;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
}

impl Level {
    pub fn parse(s: &str) -> Option<Level> {
        match s.trim().to_ascii_lowercase().as_str() {
            "error" => Some(Level::Error),
            "warn" | "warning" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "debug" | "trace" => Some(Level::Debug),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
        }
    }
}

static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);

pub fn set_level(level: Level) {
    LEVEL.store(level as u8, Ordering::Relaxed);
}

pub fn enabled(level: Level) -> bool {
    level as u8 <= LEVEL.load(Ordering::Relaxed)
}

/// Reads `FLOWSHIP_MCP_LOG`; unknown values keep the default.
pub fn init_from_env() {
    if let Some(level) = std::env::var("FLOWSHIP_MCP_LOG")
        .ok()
        .and_then(|v| Level::parse(&v))
    {
        set_level(level);
    }
}

/// Writes one line to stderr. Errors are ignored: a client that closed our
/// stderr must not stop the bridge.
pub fn write(level: Level, args: fmt::Arguments) {
    if enabled(level) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "flowship-mcp {}: {}",
            level.name(),
            args
        );
    }
}

macro_rules! log_error {
    ($($t:tt)*) => { $crate::log::write($crate::log::Level::Error, format_args!($($t)*)) };
}
macro_rules! log_warn {
    ($($t:tt)*) => { $crate::log::write($crate::log::Level::Warn, format_args!($($t)*)) };
}
macro_rules! log_info {
    ($($t:tt)*) => { $crate::log::write($crate::log::Level::Info, format_args!($($t)*)) };
}
macro_rules! log_debug {
    ($($t:tt)*) => { $crate::log::write($crate::log::Level::Debug, format_args!($($t)*)) };
}
