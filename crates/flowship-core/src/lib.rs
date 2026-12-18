//! FlowShip core: the platform-independent parts of Scribe, Agent, and Code.
//!
//! Standard library only, so it builds and tests offline in seconds. The app
//! crate wraps these types for the UI boundary.

pub mod agent;
pub mod answer_keys;
pub mod approvals;
pub mod ask;
pub mod bindings;
pub mod buddies;
pub mod converse;
pub mod device;
pub mod dictation;
pub mod diff;
pub mod disclosure;
pub mod edits;
pub mod emergency;
pub mod faithful;
pub mod gate;
pub mod goal;
pub mod intent;
pub mod interview;
pub mod known;
pub mod learn;
pub mod lesson;
pub mod listen;
pub mod live;
pub mod model_pick;
pub mod motion;
pub mod netfail;
pub mod obvious;
pub mod permissions;
pub mod pipeline;
pub mod plan;
pub mod prompt;
pub mod providers;
pub mod refusal;
pub mod restricted;
pub mod schedule;
pub mod smart;
pub mod sound;
pub mod spoken;
pub mod streak;
pub mod task;
pub mod text;
pub mod token;
pub mod ui_risk;
pub mod unfinished;
pub mod update;
pub mod updates;
pub mod wake;

pub use known::{Known, KnownKind, Lexicon};
pub use pipeline::{Cleanup, Context, Options, Output, Stage, process};
pub use prompt::{Agent, PromptKind};
pub use smart::{AppKind, StyleCategory, classify};
pub use text::{DictEntry, Snippet, Tone};
