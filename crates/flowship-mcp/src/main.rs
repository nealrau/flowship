//! flowship-mcp: Flow's MCP server for other agents. An MCP client starts it
//! with no arguments and speaks JSON-RPC on stdin and stdout; every tool call is
//! relayed to the running FlowShip app. Logs go to stderr.

use flowship_mcp::brand::fill;
use std::io;
use std::process::ExitCode;

fn help() -> String {
    fill(&format!(
        "flowship-mcp {version}: {{flow}}'s MCP server. It lets MCP clients such as Claude Code \
         and Codex use {{app}} for native computer use on this Mac.

An MCP client starts it with no arguments and speaks JSON-RPC on stdin and stdout
(MCP 2025-06-18, 2025-11-25, and 2026-07-28). Each tool call goes to the running
{{app}} app, which does the work, applies the user's permission mode, and logs it.
This program never starts {{app}} and never acts on the system itself.

Options:
  --version   Print the version.
  --help      Print this help.

Environment:
  FLOWSHIP_SOCKET    Socket path. Default: flow.sock in {{app}}'s data folder,
                     ~/Library/Application Support/{{app}} on macOS.
  FLOWSHIP_MCP_LOG   error, warn, info (default), or debug. Logs go to stderr.
",
        version = flowship_mcp::VERSION
    ))
}

fn main() -> ExitCode {
    if let Some(arg) = std::env::args().nth(1) {
        return match arg.as_str() {
            "--version" | "-V" => {
                println!("flowship-mcp {}", flowship_mcp::VERSION);
                ExitCode::SUCCESS
            }
            "--help" | "-h" => {
                print!("{}", help());
                ExitCode::SUCCESS
            }
            other => {
                eprintln!("flowship-mcp: unknown argument {other:?}; run flowship-mcp --help");
                ExitCode::from(2)
            }
        };
    }
    flowship_mcp::init_logging();
    let config = flowship_mcp::Config::from_env();
    match flowship_mcp::serve(io::stdin().lock(), io::stdout(), config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("flowship-mcp: reading stdin failed: {e}");
            ExitCode::FAILURE
        }
    }
}
