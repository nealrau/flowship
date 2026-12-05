//! `flowship-mcp install` and `uninstall` against a scratch home folder: each
//! client's file gets the entry, a second run changes nothing, other content is
//! kept, an uninstall puts the file back, and a broken file is left alone. The
//! real home folder is never touched: every path here is inside a temp folder.

use flowship_mcp::install::{Change, Client, Env, Method, install, status, uninstall};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_flowship-mcp");

struct Scratch {
    home: PathBuf,
    server: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let home = std::env::temp_dir().join(format!("fmcp-install-{}-{tag}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let server = home.join("FlowShip.app").join("flowship-mcp");
        std::fs::create_dir_all(server.parent().unwrap()).unwrap();
        std::fs::write(&server, "#!/bin/sh\n").unwrap();
        Scratch { home, server }
    }

    fn env(&self) -> Env {
        Env::scratch(&self.home)
    }

    fn path(&self, client: Client) -> PathBuf {
        self.env().config_path(client)
    }

    fn write(&self, client: Client, text: &str) {
        let path = self.path(client);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, client: Client) -> String {
        std::fs::read_to_string(self.path(client)).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("not JSON ({e}): {text}"))
}

#[test]
fn install_sets_up_each_client_in_a_scratch_home() {
    let s = Scratch::new("each");
    let server = s.server.to_str().unwrap();
    for client in Client::ALL {
        let report = install(client, &s.env(), &s.server, false).unwrap();
        assert_eq!(report.change, Change::Added, "{client:?}");
        assert!(report.path.starts_with(&s.home), "the file is inside the scratch home: {}", report.path.display());
        assert!(report.message().contains(client.title()));
        let seen = status(client, &s.env(), &s.server).unwrap();
        assert!(seen.configured, "{client:?}");
        assert_eq!(seen.command.as_deref(), Some(server));
    }
    let code = json_of(&s.read(Client::ClaudeCode));
    assert_eq!(code["mcpServers"]["flow"], json!({ "type": "stdio", "command": server, "args": [], "env": {} }));
    let desktop = json_of(&s.read(Client::ClaudeDesktop));
    assert_eq!(desktop["mcpServers"]["flow"], json!({ "command": server }));
    assert!(s.path(Client::ClaudeDesktop).ends_with("Library/Application Support/Claude/claude_desktop_config.json") || !cfg!(target_os = "macos"));
    let codex = s.read(Client::Codex);
    assert!(codex.contains("[mcp_servers.flow]") && codex.contains(&format!("command = \"{server}\"")), "{codex}");
    assert!(codex.contains("startup_timeout_sec = 20") && codex.contains("tool_timeout_sec = 180"), "{codex}");
}

#[test]
fn install_twice_changes_nothing_the_second_time() {
    let s = Scratch::new("twice");
    for client in Client::ALL {
        install(client, &s.env(), &s.server, false).unwrap();
        let first = s.read(client);
        let report = install(client, &s.env(), &s.server, false).unwrap();
        assert_eq!(report.change, Change::Unchanged, "{client:?}");
        assert_eq!(s.read(client), first, "{client:?} was rewritten");
        assert!(report.message().contains("Nothing changed"));
    }
}

#[test]
fn install_keeps_what_the_file_already_has_and_uninstall_puts_it_back() {
    let s = Scratch::new("keep");
    let claude_code =
        "{\n  \"numStartups\": 12,\n  \"mcpServers\": {\n    \"github\": { \"type\": \"http\", \"url\": \"https://example.com/mcp\" }\n  },\n  \"projects\": { \"/a\": { \"allowedTools\": [] } }\n}\n";
    let desktop = "{\n    \"globalShortcut\": \"Cmd+Space\",\n    \"mcpServers\": {\n        \"fs\": { \"command\": \"npx\", \"args\": [\"-y\", \"x\"] }\n    }\n}\n";
    let codex = "# Codex\nmodel = \"gpt\"\n\n[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs\"]\n\n[profiles.fast]\nmodel = \"mini\"\n";
    s.write(Client::ClaudeCode, claude_code);
    s.write(Client::ClaudeDesktop, desktop);
    s.write(Client::Codex, codex);

    for (client, before) in [(Client::ClaudeCode, claude_code), (Client::ClaudeDesktop, desktop), (Client::Codex, codex)] {
        let report = install(client, &s.env(), &s.server, false).unwrap();
        assert_eq!(report.change, Change::Added, "{client:?}");
        assert!(report.backup.is_none() && !report.message().contains("copy"), "{client:?}: a plain install keeps no copy: {}", report.message());
        assert!(beside(&s, client).iter().all(|n| n.ends_with(".flowship-record")), "{client:?}: only the note beside the file: {:?}", beside(&s, client));
        let after = s.read(client);
        assert_ne!(after, before);
        if client == Client::Codex {
            assert!(after.starts_with("# Codex\nmodel = \"gpt\"\n\n[mcp_servers.docs]"), "comments and order kept: {after}");
            assert!(after.contains("[profiles.fast]\nmodel = \"mini\""), "{after}");
        } else {
            let (old, new) = (json_of(before), json_of(&after));
            for key in old.as_object().unwrap().keys().filter(|k| *k != "mcpServers") {
                assert_eq!(old[key], new[key], "{client:?}: {key} changed");
            }
            let (old_servers, new_servers) = (old["mcpServers"].as_object().unwrap(), new["mcpServers"].as_object().unwrap());
            for (name, entry) in old_servers {
                assert_eq!(&new_servers[name], entry, "{client:?}: {name} changed");
            }
            assert!(new_servers.contains_key("flow"));
            // The user's own key order survives.
            let first_key = before.lines().nth(1).unwrap().trim().split('"').nth(1).unwrap();
            assert!(after.find(first_key).unwrap() < after.find("mcpServers").unwrap());
        }

        let removed = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(removed.change, Change::Removed, "{client:?}");
        assert_eq!(s.read(client), before, "{client:?}: uninstall gives the file back exactly, without a copy");
        assert!(beside(&s, client).is_empty(), "{client:?}: {:?}", beside(&s, client));
        assert!(!status(client, &s.env(), &s.server).unwrap().configured);
        assert_eq!(uninstall(client, &s.env(), &s.server).unwrap().change, Change::NotThere);
    }
}

#[test]
fn install_points_its_own_old_entry_at_the_new_server() {
    // An entry that FlowShip wrote earlier (the app moved) is followed to the new place. The old copy of
    // this test wrote the old entry by hand; a hand-made entry is now left alone (see the hand_made tests).
    let s = Scratch::new("move");
    let old_server = s.home.join("Old").join("flowship-mcp");
    std::fs::create_dir_all(old_server.parent().unwrap()).unwrap();
    std::fs::write(&old_server, "#!/bin/sh\n").unwrap();
    s.write(Client::ClaudeDesktop, "{\"mcpServers\": {\"b\": {\"command\": \"b\"}}}");
    s.write(Client::Codex, "[mcp_servers.b]\ncommand = \"b\"\n");
    for client in [Client::ClaudeDesktop, Client::Codex] {
        assert_eq!(install(client, &s.env(), &old_server, false).unwrap().change, Change::Added, "{client:?}");
        assert_eq!(install(client, &s.env(), &s.server, false).unwrap().change, Change::Updated, "{client:?}");
        assert_eq!(status(client, &s.env(), &s.server).unwrap().command.as_deref(), s.server.to_str());
        assert!(status(client, &s.env(), &s.server).unwrap().own);
    }
    assert_eq!(json_of(&s.read(Client::ClaudeDesktop))["mcpServers"]["b"]["command"], "b");
    assert!(s.read(Client::Codex).contains("[mcp_servers.b]\ncommand = \"b\""));
}

#[test]
fn install_leaves_a_broken_or_missing_server_alone() {
    let s = Scratch::new("broken");
    s.write(Client::ClaudeDesktop, "{ not json");
    let error = install(Client::ClaudeDesktop, &s.env(), &s.server, false).unwrap_err();
    assert!(error.contains("not valid JSON") && error.contains("left alone"), "{error}");
    assert_eq!(s.read(Client::ClaudeDesktop), "{ not json", "a file that does not parse is never rewritten");

    let missing = s.home.join("nowhere").join("flowship-mcp");
    let error = install(Client::Codex, &s.env(), &missing, false).unwrap_err();
    assert!(error.contains("There is no server"), "{error}");
    assert!(!s.path(Client::Codex).exists());
    let error = install(Client::Codex, &s.env(), Path::new("relative/flowship-mcp"), false).unwrap_err();
    assert!(error.contains("must be absolute"), "{error}");

    // A Codex file that is not valid TOML is left alone, and the lines to add are printed.
    s.write(Client::Codex, "mcp_servers = [\n");
    let error = install(Client::Codex, &s.env(), &s.server, false).unwrap_err();
    assert!(error.contains("not valid TOML") && error.contains("Nothing was changed") && error.contains("[mcp_servers.flow]") && error.contains("command ="), "{error}");
    assert_eq!(s.read(Client::Codex), "mcp_servers = [\n");
    // So is a JSON file that is not an object.
    s.write(Client::ClaudeDesktop, "[1, 2]");
    let error = install(Client::ClaudeDesktop, &s.env(), &s.server, false).unwrap_err();
    assert!(error.contains("Add these lines") && error.contains("\"mcpServers\""), "{error}");
}

#[test]
fn install_keeps_a_codex_file_valid_whatever_shape_its_servers_have() {
    let s = Scratch::new("shapes");
    // Files with no flow entry: it is added, left alone the second time, and removed to leave the file as it was.
    let without =
        ["mcp_servers = { github = { command = \"gh\" } }\n", "model = \"m\"\n[mcp_servers]\n# the servers\n[mcp_servers.github]\ncommand = \"gh\"\n", "[mcp_servers.github]\ncommand = \"gh\"\n", ""];
    for before in without {
        s.write(Client::Codex, before);
        install(Client::Codex, &s.env(), &s.server, false).unwrap();
        let after = s.read(Client::Codex);
        assert!(after.parse::<toml_edit::DocumentMut>().is_ok(), "valid TOML after install of {before:?}: {after}");
        assert_eq!(status(Client::Codex, &s.env(), &s.server).unwrap().command.as_deref(), s.server.to_str(), "{before:?}");
        for line in before.lines().filter(|l| (l.contains('#') || l.contains("github")) && !l.starts_with("mcp_servers = {")) {
            assert!(after.contains(line), "{line:?} was kept in {after}");
        }
        assert_eq!(install(Client::Codex, &s.env(), &s.server, false).unwrap().change, Change::Unchanged, "twice: {before:?}");
        let gone = uninstall(Client::Codex, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::Removed);
        let left = s.read(Client::Codex);
        assert!(left.parse::<toml_edit::DocumentMut>().is_ok(), "valid TOML after uninstall: {left}");
        assert!(!status(Client::Codex, &s.env(), &s.server).unwrap().configured);
    }
    // Files that already have a flow entry, written by hand in the different shapes TOML allows: left alone,
    // replaced only on request, and put back exactly.
    let with = [
        "mcp_servers.github.command = \"gh\"\nmcp_servers.flow.command = \"/old\"\n",
        "[mcp_servers.flow]\ncommand = \"/old\"\n\n# needs GITHUB_TOKEN\n[mcp_servers.github]\ncommand = \"gh\"\n",
        "mcp_servers = { github = { command = \"gh\" }, flow = { command = \"/old\", args = [\"--x\"] } }\nmodel = \"m\"\n",
        "[mcp_servers]\nflow = { command = \"/old\" } # mine\ngithub = { command = \"gh\" }\n",
    ];
    for before in with {
        s.write(Client::Codex, before);
        let left = install(Client::Codex, &s.env(), &s.server, false).unwrap();
        assert_eq!(left.change, Change::LeftAlone, "{before:?}");
        assert_eq!(s.read(Client::Codex), before, "a hand-made entry is not touched");
        let replaced = install(Client::Codex, &s.env(), &s.server, true).unwrap();
        assert_eq!(replaced.change, Change::Replaced, "{before:?}");
        let after = s.read(Client::Codex);
        assert!(after.parse::<toml_edit::DocumentMut>().is_ok(), "valid TOML after a replace of {before:?}: {after}");
        assert_eq!(status(Client::Codex, &s.env(), &s.server).unwrap().command.as_deref(), s.server.to_str(), "{before:?}");
        assert!(after.contains("github") && after.lines().filter(|l| l.contains("command = \"/old\"")).count() == 0, "{after}");
        let back = uninstall(Client::Codex, &s.env(), &s.server).unwrap();
        assert_eq!(back.change, Change::Restored, "{before:?}");
        assert_eq!(s.read(Client::Codex), before, "the person's file is back, byte for byte");
    }
}

#[test]
fn install_keeps_the_layout_of_a_json_file() {
    let s = Scratch::new("layout");
    let before = "{\n    \"theme\": \"dark\",\n    \"mcpServers\": {\n        \"fs\": {\n            \"command\": \"npx\"\n        }\n    },\n    \"last\": true\n}\n";
    s.write(Client::ClaudeDesktop, before);
    install(Client::ClaudeDesktop, &s.env(), &s.server, false).unwrap();
    let after = s.read(Client::ClaudeDesktop);
    assert!(after.lines().count() > before.lines().count(), "not collapsed: {after}");
    for line in before.lines() {
        assert!(after.lines().any(|l| l == line || l == format!("{line},")), "{line:?} kept in {after}");
    }
}

#[cfg(unix)]
#[test]
fn install_writes_through_a_symlinked_config_and_keeps_its_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let s = Scratch::new("link");
    let dotfiles = s.home.join("dotfiles");
    std::fs::create_dir_all(&dotfiles).unwrap();
    let real = dotfiles.join("codex.toml");
    std::fs::write(&real, "model = \"m\"\n").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
    let link = s.path(Client::Codex);
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(&real, &link).unwrap();

    install(Client::Codex, &s.env(), &s.server, false).unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link is still a link");
    assert!(std::fs::read_to_string(&real).unwrap().contains("[mcp_servers.flow]"), "the target got the change");
    assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600, "its permissions are kept");
    assert!(status(Client::Codex, &s.env(), &s.server).unwrap().configured);
    uninstall(Client::Codex, &s.env(), &s.server).unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "model = \"m\"\n");
    assert!(!dotfiles.join("codex.toml.flowship-backup").exists(), "the copy went with a clean uninstall");
}

#[cfg(unix)]
#[test]
fn install_creates_the_claude_config_private_from_the_first_byte() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("mode");
    install(Client::ClaudeCode, &s.env(), &s.server, false).unwrap();
    assert_eq!(std::fs::metadata(s.path(Client::ClaudeCode)).unwrap().permissions().mode() & 0o777, 0o600);
    install(Client::Codex, &s.env(), &s.server, false).unwrap();
    assert_eq!(std::fs::metadata(s.path(Client::Codex)).unwrap().permissions().mode() & 0o777, 0o644);
}

#[test]
fn install_keeps_no_copy_and_an_uninstall_after_a_change_takes_out_only_the_entry() {
    // Was: install kept a copy and said where; a clean uninstall deleted it; after a change the copy was kept
    // and named. Now no copy is made at all, and the uninstall takes out exactly FlowShip's entry.
    let s = Scratch::new("backup");
    s.write(Client::ClaudeDesktop, "{\"a\": 1}\n");
    let report = install(Client::ClaudeDesktop, &s.env(), &s.server, false).unwrap();
    assert!(report.backup.is_none() && !report.message().contains("copy"), "{}", report.message());
    let gone = uninstall(Client::ClaudeDesktop, &s.env(), &s.server).unwrap();
    assert!(gone.kept.is_empty() && !gone.message().contains("copy"), "{}", gone.message());
    assert_eq!(s.read(Client::ClaudeDesktop), "{\"a\": 1}\n");
    assert!(beside(&s, Client::ClaudeDesktop).is_empty());

    install(Client::ClaudeDesktop, &s.env(), &s.server, false).unwrap();
    // The client changed other things meanwhile.
    let changed = s.read(Client::ClaudeDesktop).replace("\"a\": 1", "\"a\": 2");
    s.write(Client::ClaudeDesktop, &changed);
    let gone = uninstall(Client::ClaudeDesktop, &s.env(), &s.server).unwrap();
    assert_eq!(gone.change, Change::Removed);
    assert_eq!(s.read(Client::ClaudeDesktop), "{\"a\": 2}\n", "the entry and the servers table FlowShip made are gone; every other byte is the client's");
    assert!(beside(&s, Client::ClaudeDesktop).is_empty() && !gone.message().contains("copy"), "{}", gone.message());

    // Claude Code rewrites its whole file all the time, in its own layout and with new settings: the uninstall
    // still takes out only the entry, and keeps nothing.
    s.write(Client::ClaudeCode, "{\n  \"numStartups\": 1\n}\n");
    install(Client::ClaudeCode, &s.env(), &s.server, false).unwrap();
    let entry = json_of(&s.read(Client::ClaudeCode))["mcpServers"]["flow"].to_string();
    let rewritten = format!("{{\"numStartups\":9,\"tipsHistory\":{{\"a\":1}},\"mcpServers\":{{\"flow\":{entry}}},\"projects\":{{}}}}");
    s.write(Client::ClaudeCode, &rewritten);
    let gone = uninstall(Client::ClaudeCode, &s.env(), &s.server).unwrap();
    assert_eq!(gone.change, Change::Removed);
    assert_eq!(s.read(Client::ClaudeCode), "{\"numStartups\":9,\"tipsHistory\":{\"a\":1},\"projects\":{}}");
    assert!(beside(&s, Client::ClaudeCode).is_empty() && !gone.message().contains("copy"), "{}", gone.message());
}

/// A stand-in for the `claude` command: `mcp add` and `mcp remove` edit `$HOME/.claude.json`, and every
/// call is logged with the HOME it saw. With `fail`, it does nothing and exits 1.
fn fake_claude(s: &Scratch, fail: bool) -> PathBuf {
    let script = s.home.join("bin").join("claude");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    let body = if fail {
        "#!/bin/sh\necho \"$HOME $*\" >> \"$HOME/claude.log\"\npwd -P >> \"$HOME/claude.cwd\"\nexit 1\n".to_string()
    } else {
        "#!/bin/sh\necho \"$HOME $*\" >> \"$HOME/claude.log\"\npwd -P >> \"$HOME/claude.cwd\"\ncase \"$2\" in\n  add) for last; do :; done; printf '{\"mcpServers\":{\"flow\":{\"type\":\"stdio\",\"command\":\"%s\",\"args\":[],\"env\":{}}}}' \"$last\" > \"$HOME/.claude.json\" ;;\n  remove) printf '{\"mcpServers\":{}}' > \"$HOME/.claude.json\" ;;\nesac\n".to_string()
    };
    std::fs::write(&script, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    script
}

#[test]
fn install_prefers_claude_codes_own_command_and_says_so() {
    let s = Scratch::new("cli");
    let env = s.env().with_claude_stand_in(fake_claude(&s, false)).unwrap();
    let report = install(Client::ClaudeCode, &env, &s.server, false).unwrap();
    assert_eq!(report.method, Method::Command);
    assert!(report.message().contains("Claude Code's own command"), "{}", report.message());
    assert_eq!(status(Client::ClaudeCode, &env, &s.server).unwrap().command.as_deref(), s.server.to_str());
    let log = std::fs::read_to_string(s.home.join("claude.log")).unwrap();
    assert!(log.starts_with(s.home.to_str().unwrap()), "the command ran with the scratch HOME, never the real one: {log}");
    assert!(log.contains("mcp add --transport stdio --scope user flow -- "), "{log}");
    // Twice: already there, the command is not run again.
    let again = install(Client::ClaudeCode, &env, &s.server, false).unwrap();
    assert_eq!(again.change, Change::Unchanged);
    assert_eq!(std::fs::read_to_string(s.home.join("claude.log")).unwrap().lines().count(), 1);
    let gone = uninstall(Client::ClaudeCode, &env, &s.server).unwrap();
    assert_eq!((gone.change, gone.method), (Change::Removed, Method::Command));
    assert!(!status(Client::ClaudeCode, &env, &s.server).unwrap().configured);
}

#[test]
fn install_falls_back_to_the_file_when_claude_codes_command_fails() {
    let s = Scratch::new("clifail");
    s.write(Client::ClaudeCode, "{\"numStartups\": 3}\n");
    let env = s.env().with_claude_stand_in(fake_claude(&s, true)).unwrap();
    let report = install(Client::ClaudeCode, &env, &s.server, false).unwrap();
    assert_eq!(report.method, Method::File);
    assert!(!report.message().contains("own command"));
    assert_eq!(status(Client::ClaudeCode, &env, &s.server).unwrap().command.as_deref(), s.server.to_str());
    assert!(s.read(Client::ClaudeCode).contains("numStartups"));
}

#[test]
fn install_honors_the_clients_own_folder_variables_only_outside_a_scratch_home() {
    let s = Scratch::new("vars");
    let env = Env::with_folders(&s.home, Some(s.home.join("cc")), Some(s.home.join("cx")));
    assert_eq!(env.config_path(Client::ClaudeCode), s.home.join("cc").join(".claude.json"));
    assert_eq!(env.config_path(Client::Codex), s.home.join("cx").join("config.toml"));
    assert_eq!(s.env().config_path(Client::ClaudeCode), s.home.join(".claude.json"));
    assert_eq!(s.env().config_path(Client::Codex), s.home.join(".codex").join("config.toml"));
}

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(BIN).args(args).env_remove("CLAUDE_CONFIG_DIR").env_remove("CODEX_HOME").output().expect("run flowship-mcp");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn install_command_line_works_end_to_end_in_a_scratch_home() {
    let s = Scratch::new("cli");
    let home = s.home.to_str().unwrap();
    let server = s.server.to_str().unwrap();
    for client in ["claude-code", "claude-desktop", "codex"] {
        let (code, out, err) = run(&["install", "--client", client, "--home", home, "--path", server]);
        assert_eq!(code, 0, "{client}: {err}");
        assert!(out.contains("Added flow to"), "{out}");
        let (code, out, _) = run(&["install", "--client", client, "--home", home, "--path", server]);
        assert_eq!(code, 0);
        assert!(out.contains("Nothing changed"), "{out}");
        let (_, out, _) = run(&["status", &format!("--client={client}"), "--home", home]);
        assert!(out.contains("set up, starts"), "{out}");
        let (code, out, _) = run(&["uninstall", "--client", client, "--home", home]);
        assert_eq!(code, 0);
        assert!(out.contains("Removed flow from"), "{out}");
    }
    let (code, out, _) = run(&["install", "--client", "all", "--home", home, "--path", server]);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 3, "{out}");
    let (code, _, err) = run(&["install", "--client", "nope", "--home", home]);
    assert_eq!(code, 2);
    assert!(err.contains("Unknown client"), "{err}");
    let (code, _, err) = run(&["install", "--home", home]);
    assert_eq!(code, 2);
    assert!(err.contains("--client"), "{err}");
    let (code, _, _) = run(&["install", "--client", "codex", "--home", home, "--path", "/nowhere/flowship-mcp"]);
    assert_eq!(code, 1);
}

/* ---------------------------------------------------- hand-made entries (the second check's failure) */

/// A `flow` entry the person wrote themselves, inside a file with other content, for each client.
fn hand_made(client: Client) -> &'static str {
    match client {
        Client::Codex => "# my Codex\nmodel = \"gpt\"\n\n[mcp_servers.flow]\ncommand = \"/custom/path/flowship-mcp\"\nstartup_timeout_sec = 99\n\n[mcp_servers.docs]\ncommand = \"npx\" # keep me\n",
        Client::ClaudeDesktop => {
            "{\n    \"globalShortcut\": \"Cmd+Space\",\n    \"mcpServers\": {\n        \"flow\": {\n            \"command\": \"/custom/path/flowship-mcp\",\n            \"args\": [\"--verbose\"]\n        },\n        \"fs\": { \"command\": \"npx\" }\n    }\n}\n"
        }
        Client::ClaudeCode => {
            "{\n  \"numStartups\": 12,\n  \"mcpServers\": {\n    \"flow\": { \"type\": \"stdio\", \"command\": \"/custom/path/flowship-mcp\", \"args\": [], \"env\": { \"FLOW_DEBUG\": \"1\" } }\n  }\n}\n"
        }
    }
}

/// A setting in `hand_made(client)` that a client may change on its own, and what it may change to.
fn other_setting(client: Client) -> (&'static str, &'static str) {
    match client {
        Client::Codex => ("model = \"gpt\"", "model = \"gpt-6\""),
        Client::ClaudeDesktop => ("\"globalShortcut\": \"Cmd+Space\"", "\"globalShortcut\": \"Cmd+K\""),
        Client::ClaudeCode => ("\"numStartups\": 12", "\"numStartups\": 13"),
    }
}

/// The names of the copies and notes FlowShip keeps beside a client's file (never the file itself). None when
/// the folder is not there (an uninstall takes away a folder that the install made and that is empty).
fn beside(s: &Scratch, client: Client) -> Vec<String> {
    let path = s.path(client);
    let prefix = format!("{}.flowship-", path.file_name().unwrap().to_string_lossy());
    let Ok(dir) = std::fs::read_dir(path.parent().unwrap()) else { return Vec::new() };
    let mut names: Vec<String> = dir.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(&prefix)).collect();
    names.sort();
    names
}

#[test]
fn install_and_uninstall_leave_a_hand_made_entry_untouched_for_every_client() {
    for client in Client::ALL {
        let s = Scratch::new("hand");
        let before = hand_made(client);
        s.write(client, before);

        let report = install(client, &s.env(), &s.server, false).unwrap();
        assert_eq!(report.change, Change::LeftAlone, "{client:?}");
        let message = report.message();
        assert!(message.contains("already has a flow entry that you set up yourself") && message.contains("It was left as it is"), "{message}");
        let would = report.would_write.as_deref().expect("it prints what it would have written");
        assert!(would.contains(s.server.to_str().unwrap()), "{would}");
        assert_eq!(s.read(client), before, "{client:?}: install changed a hand-made entry");
        assert!(beside(&s, client).is_empty(), "{client:?}: nothing was copied or noted: {:?}", beside(&s, client));
        let seen = status(client, &s.env(), &s.server).unwrap();
        assert!(seen.configured && !seen.own, "{client:?}: the entry is there and it is not FlowShip's");
        assert_eq!(seen.command.as_deref(), Some("/custom/path/flowship-mcp"));

        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::LeftAlone, "{client:?}");
        assert!(gone.would_write.is_none() && gone.message().contains("did not set up") && gone.message().contains("left as it is"), "{}", gone.message());
        assert_eq!(s.read(client), before, "{client:?}: uninstall changed a hand-made entry");
        assert!(beside(&s, client).is_empty(), "{client:?}: still nothing beside the file");
    }
}

#[test]
fn install_replace_keeps_the_hand_made_entry_and_uninstall_puts_it_back_byte_for_byte() {
    for client in Client::ALL {
        let s = Scratch::new("replace");
        let before = hand_made(client);
        s.write(client, before);

        let report = install(client, &s.env(), &s.server, true).unwrap();
        assert_eq!(report.change, Change::Replaced, "{client:?}");
        let copy = report.backup.clone().expect("the person's entry is kept in a copy");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), before, "{client:?}: the copy is the person's file");
        assert!(report.message().contains("kept in a copy") && report.message().contains("uninstall puts it back"), "{}", report.message());
        let seen = status(client, &s.env(), &s.server).unwrap();
        assert!(seen.own, "{client:?}: the entry is FlowShip's now");
        assert_eq!(seen.command.as_deref(), s.server.to_str());
        let after = s.read(client);
        assert!(!after.contains("/custom/path/flowship-mcp"), "{client:?}: {after}");
        match client {
            Client::Codex => assert!(after.contains("# my Codex\nmodel = \"gpt\"") && after.contains("[mcp_servers.docs]\ncommand = \"npx\" # keep me"), "{after}"),
            _ => {
                let (old, new) = (json_of(before), json_of(&after));
                for key in old.as_object().unwrap().keys().filter(|k| *k != "mcpServers") {
                    assert_eq!(old[key], new[key], "{client:?}: {key}");
                }
            }
        }
        if client == Client::ClaudeDesktop {
            assert_eq!(json_of(&after)["mcpServers"]["fs"], json!({ "command": "npx" }), "the other servers stay");
        }
        // It is FlowShip's own now, so a second install has nothing to do and no longer needs --replace.
        assert_eq!(install(client, &s.env(), &s.server, false).unwrap().change, Change::Unchanged, "{client:?}");

        let back = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(back.change, Change::Restored, "{client:?}");
        assert!(back.message().contains("Put the flow entry you set up yourself back"), "{}", back.message());
        assert_eq!(s.read(client), before, "{client:?}: the person's file is back, byte for byte");
        assert!(back.backup.is_none() && !copy.exists(), "{client:?}: the copy says nothing the file does not, so it is gone");
        assert!(beside(&s, client).is_empty(), "{client:?}: no copy and no note left: {:?}", beside(&s, client));
        // And it is the person's again.
        assert_eq!(install(client, &s.env(), &s.server, false).unwrap().change, Change::LeftAlone, "{client:?}");
    }
}

#[test]
fn uninstall_after_a_replace_puts_the_hand_made_entry_back_in_place_when_the_file_changed_meanwhile() {
    for client in Client::ALL {
        let s = Scratch::new("changed");
        let before = hand_made(client);
        s.write(client, before);
        let report = install(client, &s.env(), &s.server, true).unwrap();
        let copy = report.backup.unwrap();
        // The client changes another setting in its own file.
        let (from, to) = other_setting(client);
        assert!(s.read(client).contains(from));
        s.write(client, &s.read(client).replace(from, to));

        let back = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(back.change, Change::Restored, "{client:?}");
        assert_eq!(s.read(client), before.replace(from, to), "{client:?}: the person's entry is back as written, and the other change is kept");
        // Was: the copy was kept and named, because it still had the old value of the other setting. The copy
        // exists only for the hand-made entry, which is back in the file, so it goes with the note.
        assert!(!copy.exists() && back.kept.is_empty() && !back.message().contains("copy"), "{client:?}: {}", back.message());
        assert!(beside(&s, client).is_empty(), "{client:?}: {:?}", beside(&s, client));
    }
}

#[test]
fn install_updates_its_own_entry_in_place_and_uninstall_removes_it_cleanly() {
    for client in Client::ALL {
        let s = Scratch::new("own");
        let before = match client {
            Client::Codex => "# mine\nmodel = \"gpt\"\n\n[mcp_servers.docs]\ncommand = \"npx\" # keep me\n",
            Client::ClaudeDesktop => "{\n    \"globalShortcut\": \"Cmd+Space\",\n    \"mcpServers\": {\n        \"fs\": { \"command\": \"npx\" }\n    }\n}\n",
            Client::ClaudeCode => "{\n  \"numStartups\": 12,\n  \"mcpServers\": {\n    \"github\": { \"type\": \"http\", \"url\": \"https://example.test/mcp\" }\n  }\n}\n",
        };
        s.write(client, before);
        let older = s.home.join("Old").join("flowship-mcp");
        std::fs::create_dir_all(older.parent().unwrap()).unwrap();
        std::fs::write(&older, "#!/bin/sh\n").unwrap();

        assert_eq!(install(client, &s.env(), &older, false).unwrap().change, Change::Added, "{client:?}");
        let moved = install(client, &s.env(), &s.server, false).unwrap();
        assert_eq!(moved.change, Change::Updated, "{client:?}: its own entry follows the app to its new place");
        let seen = status(client, &s.env(), &s.server).unwrap();
        assert!(seen.own && seen.command.as_deref() == s.server.to_str(), "{client:?}");
        let after = s.read(client);
        assert_eq!(after.matches("flowship-mcp").count(), 1, "{client:?}: one entry, no stray copy: {after}");
        if client == Client::Codex {
            assert!(after.contains("# mine\nmodel = \"gpt\"") && after.contains("command = \"npx\" # keep me"), "{after}");
        }

        // Removed by a run that would install somewhere else: the entry is FlowShip's own because it wrote it.
        let gone = uninstall(client, &s.env(), &older).unwrap();
        assert_eq!(gone.change, Change::Removed, "{client:?}");
        assert!(!status(client, &s.env(), &s.server).unwrap().configured, "{client:?}");
        match client {
            Client::Codex => assert_eq!(s.read(client), before, "Codex file is back exactly"),
            _ => {
                let (was, now) = (json_of(before), json_of(&s.read(client)));
                for key in was.as_object().unwrap().keys().filter(|k| *k != "mcpServers") {
                    assert_eq!(was[key], now[key], "{client:?}: {key}");
                }
                for (name, entry) in was["mcpServers"].as_object().unwrap() {
                    assert_eq!(now["mcpServers"][name], *entry, "{client:?}: {name}");
                }
                assert!(now["mcpServers"].get("flow").is_none());
            }
        }
        assert!(beside(&s, client).is_empty(), "{client:?}: the copy and the note went with a clean uninstall: {:?}", beside(&s, client));
    }
}

#[test]
fn uninstall_never_deletes_a_copy_that_holds_a_hand_made_entry_the_file_does_not() {
    // The second check's case: the copy holds the person's own entry, and the note that says whose entry it is has gone.
    let s = Scratch::new("copy");
    let before = hand_made(Client::Codex);
    s.write(Client::Codex, before);
    let copy = install(Client::Codex, &s.env(), &s.server, true).unwrap().backup.unwrap();
    for name in beside(&s, Client::Codex).into_iter().filter(|n| n.ends_with(".flowship-record")) {
        std::fs::remove_file(s.path(Client::Codex).with_file_name(name)).unwrap();
    }
    // The entry is exactly what this run would write, so it is FlowShip's own and goes. The copy stays.
    let gone = uninstall(Client::Codex, &s.env(), &s.server).unwrap();
    assert_eq!(gone.change, Change::Removed);
    assert!(copy.exists(), "the copy holds the person's entry, which the file does not");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), before);
    assert_eq!(gone.kept, vec![copy.clone()], "named as kept (it was `backup` before the copies were split by why they stay)");
    assert!(gone.message().contains(copy.to_str().unwrap()) && gone.message().contains("entry you set up yourself is kept in a copy"), "{}", gone.message());

    // The person removed FlowShip's entry by hand after a replace: there is nothing to remove, and nothing is lost.
    let s = Scratch::new("copy2");
    s.write(Client::ClaudeDesktop, hand_made(Client::ClaudeDesktop));
    let copy = install(Client::ClaudeDesktop, &s.env(), &s.server, true).unwrap().backup.unwrap();
    s.write(Client::ClaudeDesktop, "{\"mcpServers\": {}}\n");
    let gone = uninstall(Client::ClaudeDesktop, &s.env(), &s.server).unwrap();
    assert_eq!(gone.change, Change::NotThere);
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), hand_made(Client::ClaudeDesktop));
    assert_eq!(gone.kept, vec![copy.clone()]);
    assert!(gone.message().contains(copy.to_str().unwrap()), "{}", gone.message());

    // A second replace never overwrites the first copy.
    let s = Scratch::new("copy3");
    s.write(Client::Codex, hand_made(Client::Codex));
    let first = install(Client::Codex, &s.env(), &s.server, true).unwrap().backup.unwrap();
    let mine = "[mcp_servers.flow]\ncommand = \"/another/flowship-mcp\"\n";
    s.write(Client::Codex, mine);
    let second = install(Client::Codex, &s.env(), &s.server, true).unwrap().backup.unwrap();
    assert_ne!(first, second);
    assert_eq!(std::fs::read_to_string(&first).unwrap(), hand_made(Client::Codex), "the first copy is as it was");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), mine);
    // The uninstall puts back the entry the last replace took; the first copy holds another entry of theirs that
    // the file does not have, so it stays and is named.
    let back = uninstall(Client::Codex, &s.env(), &s.server).unwrap();
    assert_eq!(back.change, Change::Restored);
    assert_eq!(s.read(Client::Codex), mine);
    assert!(!second.exists(), "the second copy did its job");
    assert_eq!(back.kept, vec![first.clone()]);
    assert!(back.message().contains(first.to_str().unwrap()), "{}", back.message());
}

#[test]
fn uninstall_names_both_copies_when_two_are_kept() {
    // Two replaces, each over another hand-made entry; then the person took FlowShip's entry out by hand.
    // Neither of their entries is in the file, so both copies stay, and one message names both.
    for client in [Client::ClaudeDesktop, Client::Codex] {
        let s = Scratch::new("two");
        s.write(client, hand_made(client));
        let first = install(client, &s.env(), &s.server, true).unwrap().backup.unwrap();
        let other = match client {
            Client::Codex => "[mcp_servers.flow]\ncommand = \"/another/flowship-mcp\"\n".to_string(),
            _ => "{\"mcpServers\": {\"flow\": {\"command\": \"/another/flowship-mcp\"}}}\n".to_string(),
        };
        s.write(client, &other);
        let second = install(client, &s.env(), &s.server, true).unwrap().backup.unwrap();
        let empty = if client == Client::Codex { "model = \"m\"\n" } else { "{\"theme\": \"dark\"}\n" };
        s.write(client, empty);
        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::NotThere, "{client:?}");
        assert_eq!(gone.kept, vec![first.clone(), second.clone()], "{client:?}");
        let message = gone.message();
        assert!(message.contains(first.to_str().unwrap()) && message.contains(second.to_str().unwrap()) && message.contains(" and "), "{client:?}: {message}");
        assert!(message.contains("entries you set up yourself are kept in copies"), "{client:?}: {message}");
        assert_message_is_true(&s, &gone, &format!("{client:?} / two copies"));
        assert_eq!(s.read(client), empty, "{client:?}: the file is not touched");
    }
}

#[test]
fn install_replace_then_a_later_update_still_lets_uninstall_restore_the_hand_made_entry() {
    let s = Scratch::new("later");
    let before = hand_made(Client::ClaudeDesktop);
    s.write(Client::ClaudeDesktop, before);
    install(Client::ClaudeDesktop, &s.env(), &s.server, true).unwrap();
    // The person's own settings change, then the app moves.
    let (from, to) = other_setting(Client::ClaudeDesktop);
    s.write(Client::ClaudeDesktop, &s.read(Client::ClaudeDesktop).replace(from, to));
    let moved = s.home.join("Moved").join("flowship-mcp");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::write(&moved, "#!/bin/sh\n").unwrap();
    assert_eq!(install(Client::ClaudeDesktop, &s.env(), &moved, false).unwrap().change, Change::Updated);
    let back = uninstall(Client::ClaudeDesktop, &s.env(), &moved).unwrap();
    assert_eq!(back.change, Change::Restored);
    assert_eq!(s.read(Client::ClaudeDesktop), before.replace(from, to), "their entry is back, and their later change was not undone");
}

/// Every file the installer leaves beside a client's config reads again with the parser the client uses:
/// the config itself (JSON through serde_json, Codex's TOML through toml_edit), its copies, and the note.
fn assert_everything_parses(s: &Scratch, client: Client, step: &str) {
    let path = s.path(client);
    let check = |file: &Path, as_json: bool| {
        let Ok(text) = std::fs::read_to_string(file) else { return };
        if as_json {
            serde_json::from_str::<Value>(&text).unwrap_or_else(|e| panic!("{step}: {} does not parse as JSON ({e}):\n{text}", file.display()));
        } else {
            text.parse::<toml_edit::DocumentMut>().unwrap_or_else(|e| panic!("{step}: {} does not parse as TOML ({e}):\n{text}", file.display()));
        }
    };
    let own_format_is_json = client != Client::Codex;
    check(&path, own_format_is_json);
    for name in beside(s, client) {
        let file = path.with_file_name(&name);
        // The note is always JSON; the copies are in the client's own format.
        check(&file, own_format_is_json || name.ends_with(".flowship-record"));
    }
}

#[test]
fn every_file_the_installer_writes_parses_again_with_the_clients_own_parser() {
    let plain = |client: Client| match client {
        Client::Codex => "# mine\nmcp_servers = { github = { command = \"gh\", args = [\"x\"] } }\nmodel = \"m\"\n",
        _ => "{\"theme\": \"dark\", \"mcpServers\": {\"fs\": {\"command\": \"npx\"}}}",
    };
    for client in Client::ALL {
        for (shape, start) in [("none", None), ("plain", Some(plain(client))), ("hand-made", Some(hand_made(client)))] {
            let s = Scratch::new("parse");
            if let Some(text) = start {
                s.write(client, text);
            }
            let other = s.home.join("Other").join("flowship-mcp");
            std::fs::create_dir_all(other.parent().unwrap()).unwrap();
            std::fs::write(&other, "#!/bin/sh\n").unwrap();
            let step = |what: &str| format!("{client:?} / {shape} / {what}");
            install(client, &s.env(), &s.server, false).unwrap();
            assert_everything_parses(&s, client, &step("install"));
            install(client, &s.env(), &s.server, true).unwrap();
            assert_everything_parses(&s, client, &step("install --replace"));
            install(client, &s.env(), &other, false).unwrap();
            assert_everything_parses(&s, client, &step("install, another server"));
            uninstall(client, &s.env(), &other).unwrap();
            assert_everything_parses(&s, client, &step("uninstall"));
            // The same again, with the file changed in between, so the copy is kept and the entry is put back in place.
            if let Some(text) = start {
                s.write(client, text);
                install(client, &s.env(), &s.server, true).unwrap();
                let edited = s.read(client) + if client == Client::Codex { "\n[extra]\nk = 1\n" } else { "" };
                s.write(client, &edited);
                assert_everything_parses(&s, client, &step("edited"));
                uninstall(client, &s.env(), &s.server).unwrap();
                assert_everything_parses(&s, client, &step("uninstall after an edit"));
            }
        }
    }
}

#[test]
fn install_keeps_the_inline_servers_table_of_a_codex_file_clean() {
    let s = Scratch::new("inline");
    s.write(Client::Codex, "mcp_servers = { github = { command = \"gh\", args = [\"x\"] } }\nmodel = \"m\"\n");
    install(Client::Codex, &s.env(), &s.server, false).unwrap();
    let after = s.read(Client::Codex);
    let server = s.server.to_str().unwrap();
    assert_eq!(
        after,
        format!("mcp_servers = {{ github = {{ command = \"gh\", args = [\"x\"] }}, flow = {{ command = \"{server}\", startup_timeout_sec = 20, tool_timeout_sec = 180 }} }}\nmodel = \"m\"\n"),
        "one space after each comma and none before it"
    );
    assert!(!after.contains(" ,"), "{after}");
    uninstall(Client::Codex, &s.env(), &s.server).unwrap();
    assert_eq!(s.read(Client::Codex), "mcp_servers = { github = { command = \"gh\", args = [\"x\"] } }\nmodel = \"m\"\n", "and it goes back the way it was");
}

#[test]
fn install_command_line_tells_a_hand_made_entry_from_success_and_from_an_error() {
    let s = Scratch::new("exit");
    let home = s.home.to_str().unwrap();
    let server = s.server.to_str().unwrap();
    // The second check's case, word for word.
    let before = "[mcp_servers.flow]\ncommand = \"/custom/path/flowship-mcp\"\nstartup_timeout_sec = 99\n";
    s.write(Client::Codex, before);

    let (code, out, err) = run(&["install", "--client", "codex", "--home", home, "--path", server]);
    assert_eq!(code, 3, "left as it is: a code of its own, not 0 and not 1: {out} {err}");
    assert!(err.is_empty(), "it is not an error: {err}");
    assert!(out.contains("already has a flow entry that you set up yourself") && out.contains("It was left as it is"), "{out}");
    assert!(out.contains("--replace") && out.contains("This is what install would write:") && out.contains("[mcp_servers.flow]") && out.contains(&format!("command = \"{server}\"")), "{out}");
    assert_eq!(s.read(Client::Codex), before);

    let (code, out, err) = run(&["install", "--client", "codex", "--home", home, "--path", server, "--replace"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("Replaced the flow entry you set up yourself"), "{out}");
    assert!(s.read(Client::Codex).contains("startup_timeout_sec = 20") && !s.read(Client::Codex).contains("startup_timeout_sec = 99"));
    let (_, out, _) = run(&["status", "--client", "codex", "--home", home, "--path", server]);
    assert!(out.contains("set up, starts"), "{out}");

    let (code, out, err) = run(&["uninstall", "--client", "codex", "--home", home, "--path", server]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("Put the flow entry you set up yourself back"), "{out}");
    assert_eq!(s.read(Client::Codex), before, "byte for byte");
    let (_, out, _) = run(&["status", "--client", "codex", "--home", home, "--path", server]);
    assert!(out.contains("entry that you set up yourself"), "{out}");
    let (code, out, _) = run(&["uninstall", "--client", "codex", "--home", home, "--path", server]);
    assert_eq!(code, 3, "uninstall leaves it too: {out}");
    assert!(out.contains("did not set up") && out.contains("left as it is"), "{out}");
    assert_eq!(s.read(Client::Codex), before);

    // All three: the other two are set up, and the exit code still says one entry was left.
    let (code, out, _) = run(&["install", "--client", "all", "--home", home, "--path", server]);
    assert_eq!(code, 3, "{out}");
    assert!(out.contains("Added flow to Claude Code") && out.contains("Added flow to Claude Desktop") && out.contains("already has a flow entry"), "{out}");
    // A failure outranks it.
    let (code, _, _) = run(&["install", "--client", "all", "--home", home, "--path", "/nowhere/flowship-mcp"]);
    assert_eq!(code, 1);
    // The flag belongs to install.
    let (code, _, err) = run(&["uninstall", "--client", "codex", "--home", home, "--replace"]);
    assert_eq!(code, 2);
    assert!(err.contains("--replace goes with install only"), "{err}");
}

#[test]
fn install_runs_claudes_command_from_the_home_folder_and_never_for_a_hand_made_entry() {
    let s = Scratch::new("clireplace");
    let before = hand_made(Client::ClaudeCode);
    s.write(Client::ClaudeCode, before);
    let env = s.env().with_claude_stand_in(fake_claude(&s, false)).unwrap();
    let log = s.home.join("claude.log");

    let left = install(Client::ClaudeCode, &env, &s.server, false).unwrap();
    assert_eq!(left.change, Change::LeftAlone);
    assert!(!log.exists(), "the command was not run: a hand-made entry is left alone");
    assert_eq!(s.read(Client::ClaudeCode), before);

    let replaced = install(Client::ClaudeCode, &env, &s.server, true).unwrap();
    assert_eq!((replaced.change, replaced.method), (Change::Replaced, Method::Command));
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(calls.contains("mcp remove flow --scope user") && calls.contains("mcp add --transport stdio --scope user flow -- "), "{calls}");
    let home = std::fs::canonicalize(&s.home).unwrap();
    for cwd in std::fs::read_to_string(s.home.join("claude.cwd")).unwrap().lines() {
        assert_eq!(std::fs::canonicalize(cwd).unwrap(), home, "the command always runs in the home folder");
    }
    assert_eq!(std::fs::read_to_string(replaced.backup.unwrap()).unwrap(), before, "the person's file was copied first");

    // Putting the entry back is a file edit, not another run of the command, and the entry is the person's own text.
    let runs = calls.lines().count();
    let back = uninstall(Client::ClaudeCode, &env, &s.server).unwrap();
    assert_eq!((back.change, back.method), (Change::Restored, Method::File));
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), runs, "claude was not run to put it back");
    let now = s.read(Client::ClaudeCode);
    assert!(now.contains("{ \"type\": \"stdio\", \"command\": \"/custom/path/flowship-mcp\", \"args\": [], \"env\": { \"FLOW_DEBUG\": \"1\" } }"), "{now}");
    assert_eq!(json_of(&now)["mcpServers"]["flow"], json_of(before)["mcpServers"]["flow"]);
}

#[test]
fn install_cannot_reach_the_real_claude_command_from_a_test() {
    let s = Scratch::new("guard");
    assert!(!s.env().has_claude_command(), "a scratch home never has the claude command");
    assert!(!Env::with_folders(&s.home, Some(s.home.join("cc")), None).has_claude_command());
    // A stand-in has to sit inside the scratch home, so it cannot be the real program.
    assert!(s.env().with_claude_stand_in("/usr/local/bin/claude").is_err());
    assert!(s.env().with_claude_stand_in(s.home.join("bin").join("claude")).is_ok());

    // Only `Env::real()` finds the program, and only the command line (without --home) and the app's
    // click handlers call `Env::real()`.
    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("../../apps/desktop/src-tauri/src"), &mut files);
    let mut callers = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        // Tests may mention the names; only code before a test module counts.
        let code: String = text.split("#[cfg(test)]").next().unwrap_or("").lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        if code.contains("Env::real()") {
            callers.push(name.clone());
        }
        if name != "install.rs" {
            assert!(!code.contains("find_command("), "{name} must not look for the claude program itself");
        }
    }
    callers.sort();
    assert_eq!(callers, ["cli.rs", "connect.rs"], "only the command line and the app's connect handlers reach the real home folder and program");
}

#[test]
fn install_treats_an_entry_the_person_edited_after_the_install_as_theirs() {
    let s = Scratch::new("edited");
    for client in Client::ALL {
        install(client, &s.env(), &s.server, false).unwrap();
        // The person adds a setting of their own to FlowShip's entry.
        let edited = match client {
            Client::Codex => s.read(client).replace("startup_timeout_sec = 20", "startup_timeout_sec = 60"),
            Client::ClaudeDesktop => s.read(client).replace("\"command\":", "\"args\": [\"--debug\"], \"command\":"),
            Client::ClaudeCode => s.read(client).replace("\"args\": []", "\"args\": [\"--debug\"]"),
        };
        assert_ne!(edited, s.read(client), "{client:?}: the edit applied");
        s.write(client, &edited);
        let seen = status(client, &s.env(), &s.server).unwrap();
        assert!(seen.configured && !seen.own, "{client:?}: it is no longer what FlowShip wrote");
        assert_eq!(install(client, &s.env(), &s.server, false).unwrap().change, Change::LeftAlone, "{client:?}");
        assert_eq!(uninstall(client, &s.env(), &s.server).unwrap().change, Change::LeftAlone, "{client:?}");
        assert_eq!(s.read(client), edited, "{client:?}: their edit is untouched");
    }
}

#[test]
fn install_recognises_an_entry_that_is_exactly_what_it_would_write_and_follows_it_after_a_move() {
    let s = Scratch::new("exact");
    let server = s.server.to_str().unwrap();
    // Written by hand, but word for word what install writes: FlowShip's own entry, so nothing needs asking.
    s.write(Client::ClaudeDesktop, &format!("{{\"mcpServers\": {{\"flow\": {{\"command\": \"{server}\"}}}}}}\n"));
    assert_eq!(install(Client::ClaudeDesktop, &s.env(), &s.server, false).unwrap().change, Change::Unchanged);
    assert!(status(Client::ClaudeDesktop, &s.env(), &s.server).unwrap().own);
    // After that it is noted as FlowShip's, so a later move of the app is followed.
    let moved = s.home.join("Moved").join("flowship-mcp");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::write(&moved, "#!/bin/sh\n").unwrap();
    assert_eq!(install(Client::ClaudeDesktop, &s.env(), &moved, false).unwrap().change, Change::Updated);
    assert_eq!(uninstall(Client::ClaudeDesktop, &s.env(), &moved).unwrap().change, Change::Removed);
}

#[test]
fn install_replace_then_a_move_of_the_app_alone_still_restores_the_hand_made_file_exactly() {
    for client in Client::ALL {
        let s = Scratch::new("move-exact");
        let before = hand_made(client);
        s.write(client, before);
        install(client, &s.env(), &s.server, true).unwrap();
        let moved = s.home.join("Moved").join("flowship-mcp");
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::write(&moved, "#!/bin/sh\n").unwrap();
        assert_eq!(install(client, &s.env(), &moved, false).unwrap().change, Change::Updated, "{client:?}");
        let back = uninstall(client, &s.env(), &moved).unwrap();
        assert_eq!(back.change, Change::Restored, "{client:?}");
        assert_eq!(s.read(client), before, "{client:?}: nothing else changed, so the person's file is back exactly");
        assert!(beside(&s, client).is_empty(), "{client:?}: {:?}", beside(&s, client));
    }
}

/* ------------------------- the third check's case: an install and an uninstall leave the home exactly as it was */

/// One thing in a scratch home: a folder, a file with its bytes, or a link with where it points. Modes are kept.
#[derive(Debug, PartialEq, Eq)]
enum Node {
    Dir { mode: u32 },
    File { mode: u32, bytes: Vec<u8> },
    Link { to: PathBuf },
}

/// Everything in a scratch home, by path inside it: every folder, every file with its bytes and mode, every link.
#[derive(Debug, PartialEq, Eq)]
struct Snapshot(std::collections::BTreeMap<PathBuf, Node>);

fn mode_of(meta: &std::fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        u32::from(meta.permissions().readonly())
    }
}

/// Takes a snapshot of the whole scratch home, to say "exactly as it was" by comparing two of them.
fn snapshot(home: &Path) -> Snapshot {
    fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<PathBuf, Node>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let at = path.strip_prefix(root).unwrap().to_path_buf();
            if meta.file_type().is_symlink() {
                out.insert(at, Node::Link { to: std::fs::read_link(&path).unwrap() });
            } else if meta.is_dir() {
                out.insert(at, Node::Dir { mode: mode_of(&meta) });
                walk(root, &path, out);
            } else {
                out.insert(at, Node::File { mode: mode_of(&meta), bytes: std::fs::read(&path).unwrap() });
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(home, home, &mut out);
    Snapshot(out)
}

impl Snapshot {
    /// Each difference from a later snapshot, in words; empty when the two are the same.
    fn diff(&self, later: &Snapshot) -> Vec<String> {
        let show = |n: &Node| match n {
            Node::Dir { mode } => format!("folder, mode {mode:o}"),
            Node::File { mode, bytes } => format!("file, mode {mode:o}, {} bytes: {:?}", bytes.len(), String::from_utf8_lossy(bytes)),
            Node::Link { to } => format!("link to {}", to.display()),
        };
        let mut out = Vec::new();
        for (path, node) in &self.0 {
            match later.0.get(path) {
                None => out.push(format!("gone: {} (was {})", path.display(), show(node))),
                Some(now) if now != node => out.push(format!("changed: {}\n  was {}\n  now {}", path.display(), show(node), show(now))),
                Some(_) => {}
            }
        }
        for (path, node) in &later.0 {
            if !self.0.contains_key(path) {
                out.push(format!("new: {} ({})", path.display(), show(node)));
            }
        }
        out
    }
}

fn assert_same_home(before: &Snapshot, after: &Snapshot, what: &str) {
    let diff = before.diff(after);
    assert!(diff.is_empty(), "{what}: the home is not exactly as it was:\n{}", diff.join("\n"));
}

/// Every file FlowShip keeps in the home (copies, never the note) holds no entry of FlowShip's: a copy is
/// only ever a state from before FlowShip's first change.
fn assert_no_copy_holds_ours(s: &Scratch, step: &str) {
    let server = s.server.to_str().unwrap();
    for (path, node) in &snapshot(&s.home).0 {
        let name = path.file_name().unwrap().to_string_lossy();
        if let Node::File { bytes, .. } = node
            && name.contains(".flowship-")
            && !name.ends_with(".flowship-record")
        {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains(server), "{step}: the copy {} holds FlowShip's own entry:\n{text}", path.display());
        }
    }
}

/// What a report says, checked against what is on disk after it: the entry is as it says, every copy it
/// names is there, it names no copy when there is none, it names every copy left beside the file, a copy
/// it calls "from before" holds no entry of FlowShip's, and it says the file was deleted exactly when it was.
fn assert_message_is_true(s: &Scratch, report: &flowship_mcp::install::Report, step: &str) {
    let client = report.client;
    let message = report.message();
    let seen = status(client, &s.env(), &s.server).unwrap();
    let ours = seen.own && seen.command.as_deref() == s.server.to_str();
    match report.change {
        Change::Added | Change::Updated | Change::Unchanged | Change::Replaced => assert!(ours, "{step}: \"{message}\" but the entry is not FlowShip's: {seen:?}"),
        Change::Removed | Change::NotThere => assert!(!seen.own, "{step}: \"{message}\" but FlowShip's entry is there: {seen:?}"),
        Change::Restored | Change::LeftAlone => assert!(seen.configured && !seen.own, "{step}: \"{message}\" but: {seen:?}"),
    }
    // Every copy the report speaks of is there and named; with none, the message speaks of no copy.
    for copy in report.backup.iter().chain(&report.kept).chain(&report.older) {
        assert!(copy.is_file(), "{step}: \"{message}\" names a copy that is not there: {}", copy.display());
        assert!(message.contains(copy.to_str().unwrap()), "{step}: the copy is not named: {message}");
    }
    if report.backup.is_none() && report.kept.is_empty() && report.older.is_empty() {
        assert!(!message.contains("copy") && !message.contains("Copies"), "{step}: speaks of a copy, and there is none: {message}");
    }
    // After an uninstall, whatever FlowShip leaves beside the file is named (while installed, the install named its copy).
    if matches!(report.change, Change::Removed | Change::Restored | Change::NotThere) {
        for name in beside(s, client) {
            assert!(!name.ends_with(".flowship-record"), "{step}: the note is left after an uninstall");
            assert!(message.contains(&name), "{step}: {name} is beside the file, and the message does not say so: {message}");
        }
    }
    // A copy said to hold the person's entry does, and the file does not have it.
    for copy in &report.kept {
        let text = std::fs::read_to_string(copy).unwrap();
        assert!(!text.contains(s.server.to_str().unwrap()), "{step}: a copy kept for the person's entry holds FlowShip's: {text}");
    }
    let file_there = s.path(client).exists();
    if message.contains("deleted") {
        assert!(!file_there, "{step}: says the file was deleted, and it is there: {message}");
    }
    if report.change == Change::Removed && !file_there {
        assert!(message.contains("deleted"), "{step}: the file is gone, and the message does not say so: {message}");
    }
}

/// For each client, files with no flow entry, of different shapes: the install adds the entry and the
/// uninstall must give back exactly these bytes.
fn without_flow(client: Client) -> Vec<&'static str> {
    match client {
        Client::Codex => vec!["# Codex\nmodel = \"gpt\"\n\n[mcp_servers.docs]\ncommand = \"npx\"\n", "mcp_servers = { github = { command = \"gh\" } }\nmodel = \"m\"\n", "model = \"m\"", ""],
        Client::ClaudeDesktop => vec!["{\n    \"globalShortcut\": \"Cmd+Space\"\n}\n", "{\"mcpServers\": {\"fs\": {\"command\": \"npx\"}}}", "{\n  \"mcpServers\": {}\n}\n", "{}"],
        Client::ClaudeCode => vec![
            "{\n  \"numStartups\": 12,\n  \"projects\": { \"/a\": { \"allowedTools\": [] } }\n}\n",
            "{\n  \"numStartups\": 12,\n  \"mcpServers\": {\n    \"github\": { \"type\": \"http\", \"url\": \"https://example.test/mcp\" }\n  }\n}\n",
            "{ }\n",
        ],
    }
}

#[test]
fn install_then_uninstall_from_a_home_with_no_config_leaves_no_file_and_nothing_beside_it() {
    for client in Client::ALL {
        let s = Scratch::new("bare");
        let before = snapshot(&s.home);
        let step = |what: &str| format!("{client:?} / {what}");

        let added = install(client, &s.env(), &s.server, false).unwrap();
        assert_eq!(added.change, Change::Added, "{client:?}");
        assert_message_is_true(&s, &added, &step("install"));
        assert!(added.backup.is_none(), "{client:?}: there was no file, so there is nothing to copy");
        assert_no_copy_holds_ours(&s, &step("install"));

        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::Removed, "{client:?}");
        assert_message_is_true(&s, &gone, &step("uninstall"));
        assert!(!s.path(client).exists(), "{client:?}: the install made the file, so the uninstall takes it away");
        assert!(beside(&s, client).is_empty(), "{client:?}: {:?}", beside(&s, client));
        assert_same_home(&before, &snapshot(&s.home), &step("install, uninstall"));
    }
}

#[test]
fn install_then_uninstall_gives_back_a_file_without_a_flow_entry_byte_for_byte() {
    for client in Client::ALL {
        for start in without_flow(client) {
            let s = Scratch::new("bytes");
            s.write(client, start);
            let before = snapshot(&s.home);
            let step = |what: &str| format!("{client:?} / {start:?} / {what}");

            let added = install(client, &s.env(), &s.server, false).unwrap();
            assert_eq!(added.change, Change::Added, "{}", step("install"));
            assert_message_is_true(&s, &added, &step("install"));
            // Was: a copy of the file as it was. A plain install keeps none; the note is all that is beside it.
            assert!(added.backup.is_none(), "{}", step("no copy"));
            assert!(beside(&s, client).iter().all(|n| n.ends_with(".flowship-record")), "{}: {:?}", step("only the note"), beside(&s, client));
            assert_no_copy_holds_ours(&s, &step("install"));

            let gone = uninstall(client, &s.env(), &s.server).unwrap();
            assert_eq!(gone.change, Change::Removed, "{}", step("uninstall"));
            assert_message_is_true(&s, &gone, &step("uninstall"));
            assert_eq!(s.read(client), start, "{}", step("byte for byte"));
            assert_same_home(&before, &snapshot(&s.home), &step("install, uninstall"));
        }
    }
}

#[cfg(unix)]
#[test]
fn install_then_uninstall_keeps_a_private_file_private_and_folders_that_were_there() {
    use std::os::unix::fs::PermissionsExt;
    for client in Client::ALL {
        // The file is private, and its folder is there already: both stay exactly as they are.
        let s = Scratch::new("private");
        s.write(client, without_flow(client)[0]);
        std::fs::set_permissions(s.path(client), std::fs::Permissions::from_mode(0o600)).unwrap();
        let before = snapshot(&s.home);
        install(client, &s.env(), &s.server, false).unwrap();
        uninstall(client, &s.env(), &s.server).unwrap();
        assert_same_home(&before, &snapshot(&s.home), &format!("{client:?} / private file"));

        // No file, but its folder is there and empty: the folder stays.
        let s = Scratch::new("folder");
        std::fs::create_dir_all(s.path(client).parent().unwrap()).unwrap();
        let before = snapshot(&s.home);
        install(client, &s.env(), &s.server, false).unwrap();
        uninstall(client, &s.env(), &s.server).unwrap();
        assert_same_home(&before, &snapshot(&s.home), &format!("{client:?} / an empty folder that was there"));
    }
}

#[test]
fn install_then_uninstall_keeps_a_folder_the_install_made_when_something_else_is_in_it() {
    for client in [Client::ClaudeDesktop, Client::Codex] {
        let s = Scratch::new("shared");
        install(client, &s.env(), &s.server, false).unwrap();
        // The client puts a file of its own beside its config.
        let other = s.path(client).with_file_name("history.jsonl");
        std::fs::write(&other, "{}\n").unwrap();
        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_message_is_true(&s, &gone, &format!("{client:?}"));
        assert!(!s.path(client).exists(), "{client:?}");
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "{}\n", "{client:?}: the folder and what is in it stay");
        assert!(beside(&s, client).is_empty(), "{client:?}: {:?}", beside(&s, client));
    }
}

#[test]
fn install_twice_then_uninstall_is_the_same_as_install_once_then_uninstall() {
    for client in Client::ALL {
        for start in std::iter::once(None).chain(without_flow(client).into_iter().map(Some)) {
            let (once, twice) = (Scratch::new("once"), Scratch::new("twice"));
            for s in [&once, &twice] {
                if let Some(text) = start {
                    s.write(client, text);
                }
            }
            let before = snapshot(&once.home);
            let step = |what: &str| format!("{client:?} / {start:?} / {what}");

            install(client, &once.env(), &once.server, false).unwrap();
            let gone = uninstall(client, &once.env(), &once.server).unwrap();
            assert_message_is_true(&once, &gone, &step("once, uninstall"));

            let first = install(client, &twice.env(), &twice.server, false).unwrap();
            assert_message_is_true(&twice, &first, &step("twice, first install"));
            let second = install(client, &twice.env(), &twice.server, false).unwrap();
            assert_eq!(second.change, Change::Unchanged, "{}", step("second install"));
            assert_message_is_true(&twice, &second, &step("twice, second install"));
            assert_no_copy_holds_ours(&twice, &step("twice"));
            let gone = uninstall(client, &twice.env(), &twice.server).unwrap();
            assert_message_is_true(&twice, &gone, &step("twice, uninstall"));

            assert_same_home(&before, &snapshot(&once.home), &step("once"));
            // The two homes have different names, but everything inside them is the same.
            assert_same_home(&snapshot(&once.home), &snapshot(&twice.home), &step("once against twice"));
        }
    }
}

#[test]
fn install_and_uninstall_three_times_in_a_row_end_clean_each_time() {
    for client in Client::ALL {
        for start in [None, Some(without_flow(client)[0])] {
            let s = Scratch::new("cycles");
            if let Some(text) = start {
                s.write(client, text);
            }
            let before = snapshot(&s.home);
            for round in 1..=3 {
                let step = |what: &str| format!("{client:?} / {start:?} / round {round} / {what}");
                let added = install(client, &s.env(), &s.server, false).unwrap();
                assert_eq!(added.change, Change::Added, "{}", step("install"));
                assert_message_is_true(&s, &added, &step("install"));
                assert_no_copy_holds_ours(&s, &step("install"));
                let gone = uninstall(client, &s.env(), &s.server).unwrap();
                assert_eq!(gone.change, Change::Removed, "{}", step("uninstall"));
                assert_message_is_true(&s, &gone, &step("uninstall"));
                assert_no_copy_holds_ours(&s, &step("uninstall"));
                assert_same_home(&before, &snapshot(&s.home), &step("after the uninstall"));
            }
        }
    }
}

#[test]
fn install_then_uninstall_after_the_person_changed_the_file_keeps_their_change_and_leaves_nothing_of_flowships() {
    for client in Client::ALL {
        // No file before; the person adds a setting of their own: the file stays, with their setting, without the
        // entry, and without the servers table FlowShip made (it used to stay behind as an empty "mcpServers": {}).
        let s = Scratch::new("added");
        install(client, &s.env(), &s.server, false).unwrap();
        let mine = match client {
            Client::Codex => format!("model = \"mine\"\n{}", s.read(client)),
            _ => s.read(client).replacen('{', "{\n  \"mine\": true,", 1),
        };
        s.write(client, &mine);
        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::Removed, "{client:?}");
        assert_message_is_true(&s, &gone, &format!("{client:?} / the person added a setting"));
        let left = s.read(client);
        let expected = if client == Client::Codex { "model = \"mine\"\n" } else { "{\n  \"mine\": true\n}\n" };
        assert_eq!(left, expected, "{client:?}: their setting, and nothing of FlowShip's");
        assert!(gone.backup.is_none() && beside(&s, client).is_empty(), "{client:?}: there was no file before, so there is no copy: {:?}", beside(&s, client));

        // A file before; the person changes one of its settings. Was: the copy from before the install was kept
        // and the message listed the changed setting. Now there is no copy: only the entry goes, and their
        // change is kept, every byte of it.
        let s = Scratch::new("valued");
        let (start, from, to) = match client {
            Client::Codex => ("model = \"gpt\"\n", "model = \"gpt\"", "model = \"gpt-6\""),
            _ => ("{\n  \"theme\": \"dark\"\n}\n", "\"theme\": \"dark\"", "\"theme\": \"light\""),
        };
        s.write(client, start);
        install(client, &s.env(), &s.server, false).unwrap();
        s.write(client, &s.read(client).replace(from, to));
        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::Removed, "{client:?}");
        assert_message_is_true(&s, &gone, &format!("{client:?} / the person changed a setting"));
        assert_eq!(s.read(client), start.replace(from, to), "{client:?}: their change, and nothing of FlowShip's");
        assert!(gone.backup.is_none() && gone.kept.is_empty() && beside(&s, client).is_empty(), "{client:?}: {:?}", beside(&s, client));
        assert_no_copy_holds_ours(&s, &format!("{client:?} / changed"));

        // A servers table the person had, now empty, is theirs and stays.
        if client != Client::Codex {
            let s = Scratch::new("theirs");
            s.write(client, "{\n  \"mcpServers\": {}\n}\n");
            install(client, &s.env(), &s.server, false).unwrap();
            s.write(client, &s.read(client).replacen('{', "{\n  \"mine\": true,", 1));
            uninstall(client, &s.env(), &s.server).unwrap();
            assert_eq!(json_of(&s.read(client)), json!({ "mine": true, "mcpServers": {} }), "{client:?}");
        }
    }
}

#[test]
fn install_then_uninstall_with_the_built_command_leaves_an_empty_home_empty() {
    // The third check's steps, with the built binary, for each client.
    for client in Client::ALL {
        let s = Scratch::new("bin");
        let (home, server) = (s.home.to_str().unwrap(), s.server.to_str().unwrap());
        let before = snapshot(&s.home);
        let args = |command: &'static str| vec![command, "--client", client.id(), "--home", home, "--path", server];

        let (code, out, err) = run(&args("install"));
        assert_eq!(code, 0, "{client:?}: {out} {err}");
        assert!(out.contains("Added flow") && !out.contains("copy"), "{client:?}: {out}");
        let (code, out, _) = run(&args("install"));
        assert_eq!(code, 0);
        assert!(out.contains("Nothing changed") && !out.contains("copy"), "{client:?}: {out}");
        let (_, out, _) = run(&args("status"));
        assert!(out.contains("set up"), "{client:?}: {out}");
        let (code, out, err) = run(&args("uninstall"));
        assert_eq!(code, 0, "{client:?}: {out} {err}");
        assert!(out.contains("Removed flow") && !out.contains("copy") && !out.contains("flowship-backup"), "{client:?}: {out}");
        assert!(out.contains("deleted"), "{client:?}: the file the install made is gone, and it says so: {out}");
        assert_same_home(&before, &snapshot(&s.home), &format!("{client:?} / install, install, uninstall"));
    }
}

#[test]
fn uninstall_leaves_a_copy_an_older_flowship_made_and_says_so_in_one_line() {
    // What the third check found on disk: a note without `before` (an older FlowShip) and a "backup" that holds
    // nothing but FlowShip's own entry. Was: deleted, as nobody's. Now a copy that the note does not name is
    // never deleted or changed: it is left as it is, and one plain line of the message says so.
    for client in Client::ALL {
        let s = Scratch::new("legacy");
        install(client, &s.env(), &s.server, false).unwrap();
        let path = s.path(client);
        let note = path.with_file_name(format!("{}.flowship-record", path.file_name().unwrap().to_string_lossy()));
        let mut record: Value = json_of(&std::fs::read_to_string(&note).unwrap());
        record.as_object_mut().unwrap().remove("before");
        std::fs::write(&note, record.to_string()).unwrap();
        let old_copy = path.with_file_name(format!("{}.flowship-backup", path.file_name().unwrap().to_string_lossy()));
        std::fs::copy(&path, &old_copy).unwrap();
        let bytes = std::fs::read(&old_copy).unwrap();

        let gone = uninstall(client, &s.env(), &s.server).unwrap();
        assert_eq!(gone.change, Change::Removed, "{client:?}");
        assert_message_is_true(&s, &gone, &format!("{client:?} / older note"));
        assert_eq!(std::fs::read(&old_copy).unwrap(), bytes, "{client:?}: left exactly as it is");
        assert_eq!(gone.older, vec![old_copy.clone()], "{client:?}");
        assert!(gone.kept.is_empty(), "{client:?}: it holds FlowShip's own entry, not one of the person's");
        let message = gone.message();
        assert_eq!(message.matches("earlier FlowShip").count(), 1, "{client:?}: {message}");
        assert!(message.contains(&format!("A copy from an earlier FlowShip, {}, was left as it is.", old_copy.display())), "{client:?}: {message}");
        assert_eq!(beside(&s, client), vec![old_copy.file_name().unwrap().to_string_lossy().into_owned()], "{client:?}");
    }
}
