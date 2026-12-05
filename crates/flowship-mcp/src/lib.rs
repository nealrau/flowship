//! Flow MCP bridge (D72): a small stdio MCP server that lets other agents
//! (Claude Code, Codex, Claude Desktop, any MCP client) use Flow for native
//! computer use on the Mac.
//!
//! The bridge never acts on the system itself. A child of the terminal is
//! attributed to the terminal for privacy permissions, so the running FlowShip
//! app does the work: it holds Accessibility and Screen Recording, shows Flow's
//! cursor, applies the user's permission mode and hard limits, asks the user to
//! approve each new client, and logs every action. This crate only speaks MCP on
//! stdin and stdout and relays each tool call over a per-user Unix socket
//! (`wire`, documented in docs/mcp-protocol.md).
//!
//! MCP support is dual-era: 2025-06-18 and 2025-11-25 clients open with the
//! `initialize` handshake; 2026-07-28 clients send their protocol version,
//! capabilities, and identity in each request's `_meta` and may call
//! `server/discover`.
//!
//! Standard library, serde, and serde_json only. Logs go to stderr; stdout
//! carries nothing but JSON-RPC.

#[macro_use]
mod log;

pub mod brand;
pub mod chrome;
pub mod cli;
pub mod install;
pub mod jsonrpc;
pub mod lines;
/// Who holds the Windows pipe, and what the bridge says when it is not FlowShip (idea 9).
pub mod pipe_owner;
/// Every program FlowShip starts, with no console window on Windows (idea 9).
pub mod process;
pub mod relay;
pub mod render;
pub mod schema;
pub mod server;
pub mod tools;
/// The Windows transport: a per-user named pipe (idea 9).
#[cfg(windows)]
pub mod winpipe;
pub mod wire;

pub use log::{Level, init_from_env as init_logging, set_level as set_log_level};
pub use server::{Config, LATEST_LEGACY, LEGACY_VERSIONS, MODERN_VERSIONS, SUPPORTED_VERSIONS, serve};

/// The bridge's own version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
