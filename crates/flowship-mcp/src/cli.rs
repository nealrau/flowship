//! The setup commands of the `flowship-mcp` binary: `install`, `uninstall`,
//! and `status`. They connect FlowShip to an MCP client's config file
//! (`install.rs`) and never talk to the app.

use crate::brand::{app_name, assistant_name, server_name};
use crate::install::{self, Change, Client, Env, Report};
use std::path::PathBuf;

/// The exit code when a `flow` entry the person made was left as it is. Scripts can tell it from success
/// (0), a failure (1), and wrong use (2).
pub const EXIT_LEFT_ALONE: i32 = 3;

/// Text for `--help`.
pub fn help_text() -> String {
    format!(
        "Set up {flow} in an MCP client (this edits that client's own config file):
  flowship-mcp install   --client claude-code|claude-desktop|codex|all [--replace] [--path SERVER] [--home DIR]
  flowship-mcp uninstall --client claude-code|claude-desktop|codex|all [--path SERVER] [--home DIR]
  flowship-mcp status    --client claude-code|claude-desktop|codex|all [--path SERVER] [--home DIR]

  --replace       If the client already has a \"{name}\" entry that you set up yourself, install leaves
                  it as it is and says so. With --replace it is replaced on purpose: your entry is kept
                  in a copy of the file, and uninstall puts it back.
  --path SERVER   The flowship-mcp program the client should start. Default: this program.
  --home DIR      Use DIR as the home folder, for trying it out without touching your real
                  config. Variables such as CLAUDE_CONFIG_DIR and CODEX_HOME are ignored then.
                  Without it, a Claude Code setup runs `claude mcp add` when `claude` is installed.

Running install twice changes nothing the second time. Uninstall removes only the entry {app} set
up. Exit codes: 0 done, 1 failed, 2 wrong use, {left} a \"{name}\" entry that {app} did not set up was
left as it is. {app} must be open, with \"Let other agents use {flow}\" on, before a client can use it.
",
        flow = assistant_name(),
        app = app_name(),
        name = server_name(),
        left = EXIT_LEFT_ALONE
    )
}

/// True for the words that start a setup command.
pub fn is_command(word: &str) -> bool {
    matches!(word, "install" | "uninstall" | "status")
}

/// What the command prints for one client's report. A `flow` entry that was left alone also gets what to do
/// about it and the lines that install would have written.
fn describe(report: &Report) -> String {
    let mut out = report.message();
    if report.change == Change::LeftAlone
        && let Some(lines) = &report.would_write
    {
        out.push_str(&format!(
            "\nTo use {}'s entry instead, run the same command again with --replace. Your entry is then kept in a copy of the file, and uninstall puts it back.\nThis is what install would write:\n{}",
            app_name(),
            lines.trim_end()
        ));
    }
    out
}

/// Runs a setup command. Returns the text to print and the exit code: 0 done, 1 failed, 2 wrong use,
/// 3 (`EXIT_LEFT_ALONE`) a `flow` entry that is not FlowShip's own was left as it is.
pub fn run(args: &[String]) -> (String, i32) {
    let Some((command, rest)) = args.split_first() else {
        return (help_text(), 2);
    };
    let mut client = None;
    let mut path: Option<PathBuf> = None;
    let mut home: Option<PathBuf> = None;
    let mut replace = false;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = || inline.clone().or_else(|| it.next().cloned());
        match flag {
            "--client" => client = value(),
            "--path" => path = value().map(PathBuf::from),
            "--home" => home = value().map(PathBuf::from),
            "--replace" if inline.is_none() => replace = true,
            other => return (format!("Unknown option {other:?}.\n\n{}", help_text()), 2),
        }
    }
    if replace && command != "install" {
        return (format!("--replace goes with install only.\n\n{}", help_text()), 2);
    }
    let Some(client) = client else {
        return (format!("Say which client with --client.\n\n{}", help_text()), 2);
    };
    let clients: Vec<Client> = if client.eq_ignore_ascii_case("all") {
        Client::ALL.to_vec()
    } else {
        match Client::parse(&client) {
            Some(c) => vec![c],
            None => return (format!("Unknown client {client:?}. Use claude-code, claude-desktop, codex, or all.\n"), 2),
        }
    };
    // Only a command line call without --home reaches the person's real files and the real `claude` command.
    let env = match home {
        Some(dir) => Env::scratch(dir),
        None => match Env::real() {
            Ok(env) => env,
            Err(why) if why.contains("--home") => return (format!("{why}\n"), 1),
            Err(why) => return (format!("{why} Give one with --home.\n"), 1),
        },
    };
    let binary = match path {
        Some(p) => Ok(p),
        None => std::env::current_exe().map_err(|e| format!("Could not find this program's own path ({e}). Give it with --path.")),
    };
    let mut out = String::new();
    let mut code = 0;
    for c in clients {
        let line = match command.as_str() {
            "install" => binary.clone().and_then(|b| install::install(c, &env, &b, replace)).map(|r| (describe(&r), r.change == Change::LeftAlone)),
            "uninstall" => binary.clone().and_then(|b| install::uninstall(c, &env, &b)).map(|r| (describe(&r), r.change == Change::LeftAlone)),
            _ => binary.clone().and_then(|b| install::status(c, &env, &b)).map(|s| {
                let text = match (s.command, s.own) {
                    (Some(cmd), true) => format!("{}: set up, starts {cmd} ({}).", c.title(), s.path.display()),
                    (cmd, false) if s.configured => {
                        format!("{}: has a {} entry that you set up yourself, starts {} ({}).", c.title(), server_name(), cmd.as_deref().unwrap_or("something else"), s.path.display())
                    }
                    _ => format!("{}: not set up ({}).", c.title(), s.path.display()),
                };
                (text, false)
            }),
        };
        match line {
            Ok((text, left_alone)) => {
                // A failure anywhere outranks a left-alone entry.
                if left_alone && code == 0 {
                    code = EXIT_LEFT_ALONE;
                }
                out.push_str(&format!("{text}\n"));
            }
            Err(e) => {
                code = 1;
                out.push_str(&format!("{}: {e}\n", c.title()));
            }
        }
    }
    (out, code)
}
