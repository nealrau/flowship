//! One-click connect (idea 13): Settings, Other agents, runs the same logic as
//! `flowship-mcp install` for Claude Code, Claude Desktop, or Codex. The edit of
//! each client's config file lives in `flowship_mcp::install`; this file only
//! points it at the server inside this app and reports the result.
//! Turning on "Let other agents use Flow" belongs to the caller (the window sets
//! `mcpEnabled` in the same click), because the setting's side effects run in
//! `settings_set`.
//!
//! A `flow` entry the person made by hand is not FlowShip's to change: Connect leaves it as it is and the
//! screen says "already set up by you". Replacing it is a separate action (`replace: true`), which keeps
//! the old entry in a copy of the file and lets Disconnect put it back.
//!
//! Only the three commands below reach the person's real home folder and the real `claude` program, and
//! only from a click: `real_env()` refuses to run under test.

use flowship_mcp::install::{self, Client, Env};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnection {
    /// "claude-code", "claude-desktop", or "codex".
    pub client: String,
    /// "Claude Code" and so on, for the screen.
    pub title: String,
    /// FlowShip's own entry is there and starts the server inside this app.
    pub connected: bool,
    /// There is a `flow` entry that the person set up themselves. Connect leaves it as it is.
    pub yours: bool,
    /// The config file, for the person who wants to look.
    pub path: String,
    /// One plain sentence saying what happened, or what to do next.
    pub message: String,
    /// What a click will do, said before the click: the program it may run and the file it edits.
    pub will_do: String,
}

fn parse(client: &str) -> Result<Client, String> {
    Client::parse(client).ok_or_else(|| format!("\"{client}\" is not an app this can connect."))
}

fn describe(client: Client, env: &Env, server: &Path, message: Option<String>) -> Result<McpConnection, String> {
    let seen = install::status(client, env, server)?;
    let connected = seen.own && seen.command.as_deref().is_some_and(|c| Path::new(c) == server);
    let yours = seen.configured && !seen.own;
    let flow = crate::brand::assistant_name();
    let message = message.unwrap_or_else(|| {
        if connected {
            format!("{} starts {flow} from this app.", client.title())
        } else if yours {
            format!("{} has a {} entry that you set up yourself. {} leaves it as it is.", client.title(), flowship_mcp::brand::server_name(), crate::brand::app_name())
        } else if seen.configured {
            format!("{} starts a different copy of {flow}.", client.title())
        } else {
            format!("{} is not connected yet.", client.title())
        }
    });
    Ok(McpConnection { client: client.id().into(), title: client.title().into(), connected, yours, path: seen.path.display().to_string(), message, will_do: env.will_do(client) })
}

/// Connects one client to the server at `server`. Safe to run twice. A `flow` entry the person made is left
/// as it is unless `replace` is true, which keeps it in a copy of the file.
pub fn connect_with(client: Client, env: &Env, server: &Path, replace: bool) -> Result<McpConnection, String> {
    let report = install::install(client, env, server, replace)?;
    describe(client, env, server, Some(report.app_message()))
}

/// Removes the connection: FlowShip's own entry only. After a replace, the person's entry comes back.
pub fn disconnect_with(client: Client, env: &Env, server: &Path) -> Result<McpConnection, String> {
    let report = install::uninstall(client, env, server)?;
    describe(client, env, server, Some(report.app_message()))
}

/// Each client's state, in the order the screen shows them.
pub fn connections_with(env: &Env, server: &Path) -> Result<Vec<McpConnection>, String> {
    Client::ALL.iter().map(|c| describe(*c, env, server, None)).collect()
}

/// The person's real home folder and the real `claude` program. A test never gets them.
fn real_env() -> Result<Env, String> {
    if cfg!(test) {
        return Err("The real config files are never touched by a test.".to_string());
    }
    Env::real()
}

fn server() -> Result<std::path::PathBuf, String> {
    super::browser::stable_server_path(super::server_path())
}

#[tauri::command]
pub async fn mcp_connect(client: String, replace: Option<bool>) -> Result<McpConnection, String> {
    let client = parse(&client)?;
    let replace = replace.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || connect_with(client, &real_env()?, &server()?, replace)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mcp_disconnect(client: String) -> Result<McpConnection, String> {
    let client = parse(&client)?;
    tauri::async_runtime::spawn_blocking(move || disconnect_with(client, &real_env()?, &server()?)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mcp_connections() -> Result<Vec<McpConnection>, String> {
    tauri::async_runtime::spawn_blocking(move || connections_with(&real_env()?, &server()?)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> (Env, std::path::PathBuf) {
        let home = std::env::temp_dir().join(format!("fs-connect-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let server = home.join("FlowShip.app").join("flowship-mcp");
        std::fs::create_dir_all(server.parent().unwrap()).unwrap();
        std::fs::write(&server, "#!/bin/sh\n").unwrap();
        (Env::scratch(home), server)
    }

    #[test]
    fn mcp_connect_sets_a_client_up_reports_it_and_undoes_it() {
        let (env, server) = scratch("one");
        let before = connections_with(&env, &server).unwrap();
        assert_eq!(before.iter().map(|c| c.client.as_str()).collect::<Vec<_>>(), ["claude-code", "claude-desktop", "codex"]);
        assert!(before.iter().all(|c| !c.connected && !c.yours && c.message.contains("not connected")));

        let done = connect_with(Client::Codex, &env, &server, false).unwrap();
        assert!(done.connected && !done.yours && done.message.contains("Added flow to Codex"), "{done:?}");
        assert!(done.path.starts_with(env.home.to_str().unwrap()), "the scratch home, never the real one: {}", done.path);
        let again = connect_with(Client::Codex, &env, &server, false).unwrap();
        assert!(again.connected && again.message.contains("Nothing changed"), "{again:?}");
        let states = connections_with(&env, &server).unwrap();
        assert_eq!(states.iter().filter(|c| c.connected).count(), 1);

        let gone = disconnect_with(Client::Codex, &env, &server).unwrap();
        assert!(!gone.connected && gone.message.contains("Removed flow from Codex"), "{gone:?}");
        assert!(parse("nope").is_err());
        let _ = std::fs::remove_dir_all(&env.home);
    }

    #[test]
    fn mcp_connect_says_when_a_client_starts_another_copy_that_flowship_set_up() {
        let (env, server) = scratch("other");
        let old = env.home.join("Old").join("flowship-mcp");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "#!/bin/sh\n").unwrap();
        connect_with(Client::ClaudeDesktop, &env, &old, false).unwrap();
        let seen = &connections_with(&env, &server).unwrap()[1];
        assert!(!seen.connected && !seen.yours && seen.message.contains("different copy"), "{seen:?}");
        let fixed = connect_with(Client::ClaudeDesktop, &env, &server, false).unwrap();
        assert!(fixed.connected && fixed.message.contains("Updated flow"), "FlowShip's own entry follows the app: {fixed:?}");
        let _ = std::fs::remove_dir_all(&env.home);
    }

    #[test]
    fn mcp_connect_leaves_an_entry_the_person_made_and_replaces_it_only_on_request() {
        let (env, server) = scratch("yours");
        let path = env.config_path(Client::ClaudeDesktop);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mine = r#"{"mcpServers":{"flow":{"command":"/Old/flowship-mcp"}}}"#;
        std::fs::write(&path, mine).unwrap();

        let seen = &connections_with(&env, &server).unwrap()[1];
        assert!(!seen.connected && seen.yours, "{seen:?}");
        assert!(seen.message.contains("set up yourself") && seen.message.contains("leaves it as it is"), "{}", seen.message);

        // A plain click changes nothing, and says why.
        let left = connect_with(Client::ClaudeDesktop, &env, &server, false).unwrap();
        assert!(!left.connected && left.yours && left.message.contains("already has a flow entry that you set up yourself") && left.message.contains("left as it is"), "{left:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
        let disconnect = disconnect_with(Client::ClaudeDesktop, &env, &server).unwrap();
        assert!(disconnect.yours && disconnect.message.contains("did not set up"), "{disconnect:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);

        // Replace is its own action; Disconnect then puts the person's entry back.
        let replaced = connect_with(Client::ClaudeDesktop, &env, &server, true).unwrap();
        assert!(replaced.connected && !replaced.yours && replaced.message.contains("Replaced the flow entry you set up yourself"), "{replaced:?}");
        assert!(replaced.message.contains("kept in a copy of the file") && replaced.message.contains("Disconnect puts it back"), "the app speaks of Disconnect, not uninstall: {}", replaced.message);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("/Old/flowship-mcp"));
        let back = disconnect_with(Client::ClaudeDesktop, &env, &server).unwrap();
        assert!(!back.connected && back.yours && back.message.contains("Put the flow entry you set up yourself back"), "{back:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine, "byte for byte");
        let _ = std::fs::remove_dir_all(&env.home);
    }

    #[test]
    fn mcp_connect_says_before_the_click_what_it_will_run_and_which_file_it_edits() {
        let (env, server) = scratch("willdo");
        let states = connections_with(&env, &server).unwrap();
        for connection in &states {
            assert!(connection.will_do.contains(&connection.path), "{}: names the file {}: {}", connection.client, connection.path, connection.will_do);
            assert!(connection.will_do.contains("will edit") && !connection.will_do.contains("claude mcp add"), "no claude program here: {}", connection.will_do);
        }
        // With Claude Code's own command at hand, it says it will run it, and still names the file.
        let stand_in = env.home.join("bin").join("claude");
        std::fs::create_dir_all(stand_in.parent().unwrap()).unwrap();
        std::fs::write(&stand_in, "#!/bin/sh\n").unwrap();
        let env = env.with_claude_stand_in(stand_in).unwrap();
        let code = &connections_with(&env, &server).unwrap()[0];
        assert!(code.will_do.contains("will run claude mcp add") && code.will_do.contains(&code.path), "{}", code.will_do);
        let _ = std::fs::remove_dir_all(&env.home);
    }

    /// Everything in a scratch home: each folder with its mode, each file with its mode and bytes, each link
    /// with where it points (the same snapshot as `crates/flowship-mcp/tests/install.rs`, which this crate
    /// cannot import).
    #[cfg(unix)]
    fn snapshot(home: &Path) -> std::collections::BTreeMap<std::path::PathBuf, String> {
        use std::os::unix::fs::PermissionsExt;
        fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<std::path::PathBuf, String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                let meta = std::fs::symlink_metadata(&path).unwrap();
                let mode = meta.permissions().mode() & 0o7777;
                let at = path.strip_prefix(root).unwrap().to_path_buf();
                if meta.file_type().is_symlink() {
                    out.insert(at, format!("link to {}", std::fs::read_link(&path).unwrap().display()));
                } else if meta.is_dir() {
                    out.insert(at, format!("folder {mode:o}"));
                    walk(root, &path, out);
                } else {
                    out.insert(at, format!("file {mode:o} {:?}", String::from_utf8_lossy(&std::fs::read(&path).unwrap())));
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(home, home, &mut out);
        out
    }

    #[cfg(unix)]
    #[test]
    fn mcp_connect_then_disconnect_leaves_the_home_exactly_as_it_was() {
        for client in Client::ALL {
            // No config file before, and a file without a flow entry before.
            for start in [None, Some(if client == Client::Codex { "model = \"m\"\n" } else { "{\n  \"theme\": \"dark\"\n}\n" })] {
                let (env, server) = scratch(&format!("home-{}-{}", client.id(), start.is_some()));
                if let Some(text) = start {
                    let path = env.config_path(client);
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(&path, text).unwrap();
                }
                let before = snapshot(&env.home);
                let row = &connections_with(&env, &server).unwrap()[Client::ALL.iter().position(|c| *c == client).unwrap()];
                // A connect keeps no copy of the file, so none is promised; a file that is not there is said to be made.
                assert!(!row.will_do.contains("copy"), "{client:?}: {}", row.will_do);
                assert_eq!(row.will_do.contains("There is no file yet, so it is made."), start.is_none(), "{client:?}: {}", row.will_do);

                let done = connect_with(client, &env, &server, false).unwrap();
                assert!(done.connected, "{client:?}: {done:?}");
                assert!(!done.message.contains("copy"), "{client:?}: a connect keeps no copy: {}", done.message);
                let again = connect_with(client, &env, &server, false).unwrap();
                assert!(again.connected && again.message.contains("Nothing changed"), "{again:?}");

                let gone = disconnect_with(client, &env, &server).unwrap();
                assert!(!gone.connected && gone.message.contains("Removed flow"), "{client:?}: {gone:?}");
                assert!(!gone.message.contains("copy"), "{client:?}: nothing is kept, so no copy is spoken of: {}", gone.message);
                assert_eq!(gone.message.contains("deleted"), start.is_none(), "{client:?}: {}", gone.message);
                assert_eq!(snapshot(&env.home), before, "{client:?} / {start:?}: Connect then Disconnect leaves the home exactly as it was");
                let _ = std::fs::remove_dir_all(&env.home);
            }
        }
    }

    #[test]
    fn mcp_connect_commands_cannot_reach_the_real_home_folder_or_claude_from_a_test() {
        // The three commands build their environment with real_env(); under test it refuses, so a test that
        // called one could not touch the person's files or run the real claude program.
        assert!(real_env().unwrap_err().contains("never touched by a test"));
    }
}
