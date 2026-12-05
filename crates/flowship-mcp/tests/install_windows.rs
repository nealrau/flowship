//! Flow MCP client setup with Windows' rules (idea 9, part B), run on any system: the home folder from
//! USERPROFILE, the `claude` command found on a fake PATH with PATHEXT, a batch file given only arguments it
//! receives unchanged, the same file names under the home folder, and Claude Desktop left alone. Every path is
//! inside a temporary folder; nothing here reads the real environment's home folder or PATH, and the real
//! `claude` program is never found or run (`Env::real()` is not called).

use flowship_mcp::install::{Change, Client, Env, Method, batch_safe, find_in, home_from, install, is_absolute_on_windows, is_batch, runnable_extensions, status, uninstall, windows_search_dirs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch {
    home: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let home = std::env::temp_dir().join(format!("fmcp-win-{}-{tag}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        Scratch { home }
    }

    /// The server where FlowShip installs it on a PC, under this scratch folder.
    fn server_in(&self, folder: &str) -> PathBuf {
        let server = self.home.join(folder).join("flowship-mcp.exe");
        std::fs::create_dir_all(server.parent().unwrap()).unwrap();
        std::fs::write(&server, "#!/bin/sh\n").unwrap();
        server
    }

    fn file(&self, relative: &str) -> PathBuf {
        let path = self.home.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[test]
fn windows_setup_home_folder_falls_back_to_userprofile() {
    let profile = PathBuf::from(r"C:\Users\Zoë Ångström");
    // Windows usually sets no HOME: USERPROFILE is the home folder.
    assert_eq!(home_from(true, None, Some(profile.clone())).unwrap(), profile);
    // HOME alone, or HOME naming the same folder in another spelling.
    assert_eq!(home_from(true, Some(profile.clone()), None).unwrap(), profile);
    assert_eq!(home_from(true, Some(PathBuf::from("c:/users/zoë ångström/")), Some(profile.clone())).unwrap(), profile);
    // Two different folders: which one Claude Code and Codex read cannot be told here, so nothing is guessed.
    let err = home_from(true, Some(PathBuf::from(r"C:\cygwin64\home\zoe")), Some(profile.clone())).unwrap_err();
    assert!(err.contains("HOME") && err.contains("USERPROFILE") && err.contains("--home") && err.contains("Nothing was changed"), "{err}");
    assert!(home_from(true, None, None).is_err());
    // The Mac keeps HOME and never reads USERPROFILE.
    assert_eq!(home_from(false, Some(PathBuf::from("/Users/zoe")), Some(profile.clone())).unwrap(), PathBuf::from("/Users/zoe"));
    assert!(home_from(false, None, Some(profile)).is_err());
}

#[test]
fn windows_setup_runnable_extensions_follow_pathext() {
    assert_eq!(runnable_extensions(None), [".com", ".exe", ".bat", ".cmd"]);
    assert_eq!(runnable_extensions(Some(".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC;.PS1")), [".com", ".exe", ".bat", ".cmd"]);
    assert_eq!(runnable_extensions(Some(".CMD; .exe;;.CMD;.PS1")), [".cmd", ".exe"], "PATHEXT's order, each once, scripts that need another program left out");
    assert!(runnable_extensions(Some(".PS1;.JS")).is_empty());
}

#[test]
fn windows_setup_finds_claude_with_its_extension_on_a_fake_path() {
    let s = Scratch::new("path");
    // npm's folder: a shell script called claude (no program on Windows), claude.ps1 and claude.cmd.
    s.file("npm/claude");
    s.file("npm/claude.ps1");
    s.file("npm/claude.cmd");
    // The native installer's folder, later on PATH.
    s.file("local-bin/claude.exe");
    let dirs = vec![s.home.join("empty"), s.home.join("npm"), s.home.join("local-bin")];
    let is_file = |p: &Path| p.is_file();
    assert_eq!(find_in("claude", &dirs, true, Some(".COM;.EXE;.BAT;.CMD;.PS1"), &is_file), Some(s.home.join("npm").join("claude.cmd")), "the first folder that has a program wins");
    let dirs = vec![s.home.join("local-bin"), s.home.join("npm")];
    assert_eq!(find_in("claude", &dirs, true, None, &is_file), Some(s.home.join("local-bin").join("claude.exe")));
    // In one folder, PATHEXT's order decides.
    s.file("both/claude.exe");
    s.file("both/claude.cmd");
    assert_eq!(find_in("claude", &[s.home.join("both")], true, Some(".CMD;.EXE"), &is_file), Some(s.home.join("both").join("claude.cmd")));
    assert_eq!(find_in("claude", &[s.home.join("both")], true, Some(".EXE;.CMD"), &is_file), Some(s.home.join("both").join("claude.exe")));
    // A bare name is never taken on Windows, and a relative PATH entry is skipped.
    s.file("bare/claude");
    assert_eq!(find_in("claude", &[s.home.join("bare")], true, None, &is_file), None);
    assert_eq!(find_in("claude", &[PathBuf::from("npm")], true, None, &|_| true), None, "a relative folder would follow the current folder");
    // The Mac's rule is unchanged: the bare name.
    assert_eq!(find_in("claude", &[s.home.join("npm")], false, None, &is_file), Some(s.home.join("npm").join("claude")));
}

/// A fake Windows machine under the scratch folder: the person's profile, their roaming folder, the program
/// folders, and a folder any user could write to.
struct FakePc {
    home: PathBuf,
    appdata: PathBuf,
    roots: Vec<PathBuf>,
    open: PathBuf,
}

fn fake_pc(s: &Scratch) -> FakePc {
    let home = s.home.join("Users").join("Zoë Ångström");
    FakePc { appdata: home.join("AppData").join("Roaming"), home, roots: vec![s.home.join("Program Files"), s.home.join("Program Files (x86)"), s.home.join("Windows")], open: s.home.join("tools") }
}

#[test]
fn windows_setup_searches_the_persons_own_install_folders_before_the_path() {
    let s = Scratch::new("order");
    let pc = fake_pc(&s);
    // npm's claude.cmd in the person's roaming folder, and a planted one in a folder early on the PATH that any
    // user can write to.
    s.file("Users/Zoë Ångström/AppData/Roaming/npm/claude.cmd");
    s.file("tools/claude.cmd");
    let path = vec![pc.open.clone(), pc.roots[2].join("System32")];
    let dirs = windows_search_dirs(&path, &pc.home, Some(&pc.appdata), &pc.roots);
    assert_eq!(dirs[0], pc.appdata.join("npm"), "npm's folder first");
    assert_eq!(dirs[1], pc.home.join(".local").join("bin"));
    assert_eq!(dirs[2], pc.home.join(".claude").join("local"));
    let is_file = |p: &Path| p.is_file();
    assert_eq!(find_in("claude", &dirs, true, None, &is_file), Some(pc.appdata.join("npm").join("claude.cmd")));
    // The native installer's claude.exe in the profile is found the same way.
    let s2 = Scratch::new("native");
    let pc2 = fake_pc(&s2);
    s2.file("Users/Zoë Ångström/.local/bin/claude.exe");
    let dirs = windows_search_dirs(&[], &pc2.home, Some(&pc2.appdata), &pc2.roots);
    assert_eq!(find_in("claude", &dirs, true, None, &is_file), Some(pc2.home.join(".local").join("bin").join("claude.exe")));
}

#[test]
fn windows_setup_skips_path_folders_anyone_could_write_to() {
    let s = Scratch::new("planted");
    let pc = fake_pc(&s);
    s.file("tools/claude.cmd");
    let path = vec![
        pc.open.clone(),
        PathBuf::from("relative"),
        pc.roots[0].join("..").join("tools"),
        PathBuf::from(format!("{}\\..\\tools", pc.roots[0].display())),
        pc.roots[0].join("nodejs"),
        pc.roots[1].join("Git").join("cmd"),
        pc.roots[2].join("System32"),
        pc.home.join("AppData").join("Local").join("Programs").join("bin"),
        PathBuf::from(pc.roots[0].to_string_lossy().to_uppercase()).join("Other"),
    ];
    let dirs = windows_search_dirs(&path, &pc.home, Some(&pc.appdata), &pc.roots);
    let is_file = |p: &Path| p.is_file();
    assert_eq!(find_in("claude", &dirs, true, None, &is_file), None, "the planted claude.cmd is never found");
    assert!(!dirs.contains(&pc.open), "a folder outside the profile and the program folders");
    assert!(!dirs.iter().any(|d| d.to_string_lossy().contains("..")), "nothing that climbs out of a trusted folder");
    assert!(!dirs.contains(&PathBuf::from("relative")));
    for kept in [pc.roots[0].join("nodejs"), pc.roots[1].join("Git").join("cmd"), pc.roots[2].join("System32"), pc.home.join("AppData").join("Local").join("Programs").join("bin")] {
        assert!(dirs.contains(&kept), "{} is in the profile or a program folder", kept.display());
    }
    assert!(dirs.iter().any(|d| d.to_string_lossy().ends_with("Other")), "Windows paths ignore case");
    // A folder whose name only starts like a trusted one is not inside it.
    let lookalike = PathBuf::from(format!("{} Evil", pc.roots[0].display()));
    assert!(!windows_search_dirs(std::slice::from_ref(&lookalike), &pc.home, None, &pc.roots).contains(&lookalike));
    // A program in a program folder on the PATH is still found.
    s.file("Program Files/nodejs/claude.cmd");
    assert_eq!(find_in("claude", &dirs, true, None, &is_file), Some(pc.roots[0].join("nodejs").join("claude.cmd")));
    // Without APPDATA, the known places in the profile remain.
    let dirs = windows_search_dirs(&[], &pc.home, None, &pc.roots);
    assert_eq!(dirs, vec![pc.home.join(".local").join("bin"), pc.home.join(".claude").join("local")]);
}

#[test]
fn windows_setup_absolute_paths_by_their_text() {
    for path in [r"C:\Users\zoe\AppData\Roaming\npm", "c:/tools", r"\\server\share\bin", "//server/share"] {
        assert!(is_absolute_on_windows(Path::new(path)), "{path}");
    }
    for path in [r"\tools", "tools", "C:tools", "", "C:"] {
        assert!(!is_absolute_on_windows(Path::new(path)), "{path}");
    }
}

#[test]
fn windows_setup_passes_a_batch_file_only_arguments_it_receives_unchanged() {
    assert!(is_batch(Path::new(r"C:\Users\zoe\AppData\Roaming\npm\claude.cmd")));
    assert!(is_batch(Path::new("claude.BAT")));
    assert!(!is_batch(Path::new("claude.exe")) && !is_batch(Path::new("claude")) && !is_batch(Path::new("claude.cmd.exe")));
    // What the setup passes: plain words and the server's path, spaces and letters of any language included.
    for arg in ["mcp", "add", "--transport", "stdio", "--scope", "user", "flow", "--", r"C:\Users\Zoë Ångström\AppData\Local\Programs\FlowShip\flowship-mcp.exe"] {
        assert!(batch_safe(arg), "{arg}");
    }
    // What cmd.exe would read as something else at one of the two steps, or a line break Rust refuses.
    for arg in ["", "50%", "a\"b", "a!b", "a^b", "Tom & Jerry", "a|b", "a<b", "a>b", r"C:\Program Files (x86)\x", "a`b", "a\nb", "a\rb", "a\0b", "a\tb"] {
        assert!(!batch_safe(arg), "{arg:?}");
    }
}

#[test]
fn windows_setup_writes_the_same_file_names_under_the_home_folder() {
    let s = Scratch::new("files");
    let server = s.server_in(r"Programs\FlowShip");
    let env = Env::scratch(&s.home).on_windows();
    assert_eq!(env.config_path(Client::ClaudeCode), s.home.join(".claude.json"));
    assert_eq!(env.config_path(Client::Codex), s.home.join(".codex").join("config.toml"));
    for client in [Client::ClaudeCode, Client::Codex] {
        let report = install(client, &env, &server, false).unwrap();
        assert_eq!((report.change, report.method), (Change::Added, Method::File), "{client:?}");
        let seen = status(client, &env, &server).unwrap();
        assert!(seen.configured && seen.own && seen.command.as_deref() == server.to_str(), "{client:?}: {seen:?}");
        assert!(will_edit(&env, client), "{client:?}: {}", env.will_do(client));
        let gone = uninstall(client, &env, &server).unwrap();
        assert_eq!(gone.change, Change::Removed, "{client:?}");
    }
    // The clients' own folder variables still win on Windows.
    let env = Env::with_folders(&s.home, Some(s.home.join("cc")), Some(s.home.join("cx"))).on_windows();
    assert_eq!(env.config_path(Client::ClaudeCode), s.home.join("cc").join(".claude.json"));
    assert_eq!(env.config_path(Client::Codex), s.home.join("cx").join("config.toml"));
}

fn will_edit(env: &Env, client: Client) -> bool {
    env.will_do(client).contains("will edit") && env.will_do(client).contains(&env.config_path(client).display().to_string())
}

#[test]
fn windows_setup_leaves_claude_desktop_alone() {
    let s = Scratch::new("desktop");
    let server = s.server_in("FlowShip");
    let env = Env::scratch(&s.home).on_windows();
    let err = install(Client::ClaudeDesktop, &env, &server, false).unwrap_err();
    assert!(err.contains("cannot connect Claude Desktop on Windows yet") && err.contains("Nothing was changed") && err.contains("mcpServers"), "the lines to add by hand: {err}");
    assert!(uninstall(Client::ClaudeDesktop, &env, &server).unwrap_err().contains("Nothing was changed"));
    let seen = status(Client::ClaudeDesktop, &env, &server).unwrap();
    assert!(!seen.configured && !seen.own && seen.command.is_none());
    assert!(env.will_do(Client::ClaudeDesktop).contains("Settings, Developer, Edit Config"), "{}", env.will_do(Client::ClaudeDesktop));
    // Nothing was written anywhere under the home folder.
    let made: Vec<_> = std::fs::read_dir(&s.home).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(made, vec![std::ffi::OsString::from("FlowShip")], "only the server's own folder is there");
    // The Mac's rules still set Claude Desktop up.
    assert!(Env::scratch(&s.home).cannot_set_up(Client::ClaudeDesktop).is_none());
}

/// A stand-in for npm's `claude.cmd`: it logs each call. On Windows a batch file; here a shell script with the
/// same name, so the rule about its arguments is tested where it is decided.
#[cfg(unix)]
fn fake_claude_cmd(s: &Scratch) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = s.home.join("npm").join("claude.cmd");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "#!/bin/sh\necho \"$USERPROFILE $*\" >> \"$HOME/claude.log\"\nexit 1\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn windows_setup_runs_claude_cmd_only_with_arguments_it_receives_unchanged() {
    let s = Scratch::new("batch");
    let env = Env::scratch(&s.home).on_windows().with_claude_stand_in(fake_claude_cmd(&s)).unwrap();
    // A plain server path: claude.cmd runs, with the home folder as USERPROFILE (here it fails, so the file is edited).
    let plain = s.server_in(r"Programs\FlowShip");
    let report = install(Client::ClaudeCode, &env, &plain, false).unwrap();
    assert_eq!(report.method, Method::File, "the stand-in refuses, so the file edit took over");
    let log = std::fs::read_to_string(s.home.join("claude.log")).unwrap();
    assert!(log.starts_with(s.home.to_str().unwrap()), "USERPROFILE is the scratch home: {log}");
    assert!(log.contains("mcp add --transport stdio --scope user flow -- "), "{log}");
    uninstall(Client::ClaudeCode, &env, &plain).unwrap();
    // A server path cmd.exe would read differently (a user folder named "Tom & Jerry"): claude.cmd is not run.
    let _ = std::fs::remove_file(s.home.join("claude.log"));
    let odd = s.server_in("Tom & Jerry");
    let report = install(Client::ClaudeCode, &env, &odd, false).unwrap();
    assert_eq!((report.change, report.method), (Change::Added, Method::File));
    assert!(!s.home.join("claude.log").exists(), "the batch file was never started");
    assert_eq!(status(Client::ClaudeCode, &env, &odd).unwrap().command.as_deref(), odd.to_str(), "the file edit wrote the path exactly");
}
