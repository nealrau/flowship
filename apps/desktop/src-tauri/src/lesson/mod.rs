//! Lessons (docs/lessons.md): Flow teaches on a board in its own window.

mod prompt;
mod script;

use tauri::AppHandle;

/// Why a lesson stops where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// Stop in the window, or Esc.
    Stop,
    /// The emergency stop (emergency.rs).
    Emergency,
    /// The window closed.
    Closed,
    /// macOS took away what Flow needs (restricted.rs).
    Suspended,
}

/// Stops the lesson: the model's reply, the voice, the drawing. Safe from any thread; returns at once. True when one was going.
pub fn halt(_app: &AppHandle, _why: Halt) -> bool {
    false
}

/// Flow is writing or playing a lesson right now.
pub fn active() -> bool {
    false
}
