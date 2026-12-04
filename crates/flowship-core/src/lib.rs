//! FlowShip core: the platform-independent parts of Scribe, Agent, and Code.
//!
//! Standard library only, so it builds and tests offline in seconds. The app
//! crate wraps these types for the UI boundary.

pub mod agent;
pub mod dictation;
pub mod diff;
pub mod edits;
pub mod known;
pub mod learn;
pub mod permissions;
pub mod pipeline;
pub mod providers;
pub mod smart;
pub mod spoken;
pub mod streak;
pub mod task;
pub mod text;
pub mod token;
pub mod ui_risk;
pub mod update;
pub mod wake;

pub use known::{Known, KnownKind, Lexicon};
pub use pipeline::{Cleanup, Context, Options, Output, process};
pub use smart::{AppKind, StyleCategory, classify, prompt_mode};
pub use text::{DictEntry, Snippet, Tone};
