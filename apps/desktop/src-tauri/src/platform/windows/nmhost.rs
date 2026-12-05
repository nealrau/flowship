//! Where Chrome finds FlowShip's native messaging host on Windows, and who may
//! start it (idea 12 on Windows; not verified on hardware). Standard library
//! only, so check 9.1 runs these tests on the Mac; `mcp/chrome_pipe.rs` does
//! the registry and process calls.
//!
//! - The manifest is a file in FlowShip's local folder,
//!   `%LOCALAPPDATA%\FlowShip\<host>.json`, never the roaming `%APPDATA%`.
//! - Chrome finds it through one registry key per user,
//!   `HKCU\Software\Google\Chrome\NativeMessagingHosts\<host>`, whose default
//!   value is the manifest's full path. No administrator rights are needed.
//! - The manifest names the host program by its absolute path.
//! - The program on the other end of FlowShip's Chrome pipe must be that host,
//!   started by Chrome: its parent is Chrome, or the command prompt Chrome
//!   starts hosts through (cmd.exe), whose parent is Chrome.

use std::path::{Path, PathBuf};

/// Chrome's per-user list of native messaging hosts, under HKEY_CURRENT_USER.
pub const HOSTS_KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts";

/// A host name Chrome accepts: lowercase letters, digits, underscores and dots, with no dot first, last or
/// twice in a row. Anything else could not be a key of its own under `HOSTS_KEY`.
pub fn valid_host_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.') && !name.starts_with('.') && !name.ends_with('.') && !name.contains("..")
}

/// The registry key (under HKEY_CURRENT_USER) that tells Chrome where the host's manifest is.
pub fn registry_key(host: &str) -> Result<String, String> {
    if !valid_host_name(host) {
        return Err(format!("\"{host}\" is not a name Chrome accepts for a native messaging host."));
    }
    Ok(format!(r"{HOSTS_KEY}\{host}"))
}

/// The manifest's file: `<LOCALAPPDATA>\<app>\<host>.json`.
pub fn manifest_file(local_app_data: Option<PathBuf>, app: &str, host: &str) -> Result<PathBuf, String> {
    if !valid_host_name(host) {
        return Err(format!("\"{host}\" is not a name Chrome accepts for a native messaging host."));
    }
    match local_app_data {
        Some(base) if !base.as_os_str().is_empty() => Ok(base.join(app).join(format!("{host}.json"))),
        _ => Err("FlowShip cannot find this PC's local app data folder (LOCALAPPDATA), so Chrome cannot be connected.".into()),
    }
}

/// A Windows path as text, compared the way Windows does: without case, either slash, no trailing one.
fn key(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// The same file on Windows.
pub fn same_path(a: &str, b: &str) -> bool {
    !a.is_empty() && key(a) == key(b)
}

/// An absolute Windows path: a drive and a backslash, or a share.
pub fn absolute(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || path.starts_with(r"\\")
}

/// The registry's default value names this manifest.
pub fn points_at(value: Option<&str>, manifest: &Path) -> bool {
    value.is_some_and(|v| same_path(v, &manifest.to_string_lossy()))
}

fn file_name(path: &str) -> String {
    key(path).rsplit('\\').next().unwrap_or_default().to_string()
}

/// Google Chrome's program, in any of its channels' folders ("Google\Chrome", "Google\Chrome Beta", and so on).
pub fn is_chrome(path: &str) -> bool {
    file_name(path) == "chrome.exe" && key(path).contains(r"\google\chrome")
}

/// The command prompt, which Chrome starts a host through on Windows.
pub fn is_command_prompt(path: &str) -> bool {
    file_name(path) == "cmd.exe"
}

/// The program on the other end of the pipe is FlowShip's host (`server`), started by Chrome: `exe` is its
/// program, `parent` its parent's, `grandparent` the one above. A host started by anything else is refused,
/// and so is anything that cannot be read.
pub fn started_by_chrome(exe: Option<&str>, server: &str, parent: Option<&str>, grandparent: Option<&str>) -> bool {
    let Some(exe) = exe else { return false };
    if !absolute(server) || !same_path(exe, server) {
        return false;
    }
    match parent {
        Some(parent) if is_chrome(parent) => true,
        Some(parent) if is_command_prompt(parent) => grandparent.is_some_and(is_chrome),
        _ => false,
    }
}

/// Where Chrome is installed for every user or for this one: `<base>\Google\Chrome\Application\chrome.exe`.
pub fn chrome_candidates(bases: &[Option<PathBuf>]) -> Vec<PathBuf> {
    bases.iter().flatten().filter(|b| !b.as_os_str().is_empty()).map(|b| b.join("Google").join("Chrome").join("Application").join("chrome.exe")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "io.github.nealrau.flowship";
    const SERVER: &str = r"C:\Users\Zoë Ångström\AppData\Local\Programs\FlowShip\flowship-mcp.exe";
    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";

    #[test]
    fn nmhost_registry_key_is_per_user_under_chromes_hosts() {
        assert_eq!(registry_key(HOST).unwrap(), r"Software\Google\Chrome\NativeMessagingHosts\io.github.nealrau.flowship");
        for bad in ["", "Io.github", ".flowship", "flowship.", "a..b", r"a\b", "a/b", "a b", "flow-ship"] {
            assert!(registry_key(bad).is_err(), "{bad:?} must not become a registry key");
        }
    }

    #[test]
    fn nmhost_manifest_lives_in_local_app_data() {
        let file = manifest_file(Some(PathBuf::from(r"C:\Users\Zoë Ångström\AppData\Local")), "FlowShip", HOST).unwrap();
        assert_eq!(file, PathBuf::from(r"C:\Users\Zoë Ångström\AppData\Local").join("FlowShip").join("io.github.nealrau.flowship.json"));
        assert!(!file.to_string_lossy().contains("Roaming"));
        assert!(manifest_file(None, "FlowShip", HOST).is_err());
        assert!(manifest_file(Some(PathBuf::new()), "FlowShip", HOST).is_err());
        assert!(manifest_file(Some(PathBuf::from(r"C:\x")), "FlowShip", r"..\evil").is_err());
    }

    #[test]
    fn nmhost_registry_value_must_name_this_manifest() {
        let manifest = Path::new(r"C:\Users\zoe\AppData\Local\FlowShip\io.github.nealrau.flowship.json");
        assert!(points_at(Some(r"C:\Users\zoe\AppData\Local\FlowShip\io.github.nealrau.flowship.json"), manifest));
        assert!(points_at(Some(r"c:\users\ZOE\appdata\local\flowship\IO.GITHUB.NEALRAU.FLOWSHIP.JSON"), manifest), "Windows paths ignore case");
        assert!(!points_at(Some(r"C:\Users\zoe\AppData\Roaming\FlowShip\io.github.nealrau.flowship.json"), manifest));
        assert!(!points_at(Some(""), manifest));
        assert!(!points_at(None, manifest));
    }

    #[test]
    fn nmhost_only_the_host_started_by_chrome_may_connect() {
        // Chrome starts the host itself, or through cmd.exe.
        assert!(started_by_chrome(Some(SERVER), SERVER, Some(CHROME), None));
        assert!(started_by_chrome(Some(SERVER), SERVER, Some(r"C:\Windows\System32\cmd.exe"), Some(CHROME)));
        assert!(started_by_chrome(Some(&SERVER.to_uppercase()), SERVER, Some(r"C:\Users\zoe\AppData\Local\Google\Chrome Beta\Application\chrome.exe"), None));
        // Another program, or the host started by something else.
        assert!(!started_by_chrome(Some(r"C:\Temp\flowship-mcp.exe"), SERVER, Some(CHROME), None), "a copy elsewhere");
        assert!(!started_by_chrome(Some(SERVER), SERVER, Some(r"C:\Windows\explorer.exe"), None));
        assert!(!started_by_chrome(Some(SERVER), SERVER, Some(r"C:\Windows\System32\cmd.exe"), Some(r"C:\Windows\explorer.exe")), "a command prompt someone opened");
        assert!(!started_by_chrome(Some(SERVER), SERVER, Some(r"C:\Windows\System32\cmd.exe"), None));
        assert!(!started_by_chrome(Some(SERVER), SERVER, Some(r"C:\Tools\chrome.exe"), None), "a program merely called chrome.exe");
        assert!(!started_by_chrome(Some(SERVER), SERVER, Some(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"), None));
        // Nothing that cannot be read passes.
        assert!(!started_by_chrome(None, SERVER, Some(CHROME), None));
        assert!(!started_by_chrome(Some(SERVER), SERVER, None, None));
        assert!(!started_by_chrome(Some("flowship-mcp.exe"), "flowship-mcp.exe", Some(CHROME), None), "the host's path is absolute");
    }

    #[test]
    fn nmhost_chrome_is_looked_for_in_its_install_folders() {
        let found = chrome_candidates(&[Some(PathBuf::from(r"C:\Program Files")), None, Some(PathBuf::new()), Some(PathBuf::from(r"C:\Users\zoe\AppData\Local"))]);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|p| is_chrome(&p.to_string_lossy())));
        assert!(found[0].ends_with("chrome.exe") && found[1].starts_with(r"C:\Users\zoe\AppData\Local"));
        assert!(absolute(SERVER) && absolute(r"\\server\share\x.exe") && !absolute("x.exe") && !absolute(r"\x.exe"));
    }
}
