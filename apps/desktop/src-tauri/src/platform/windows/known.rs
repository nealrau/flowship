//! Names from this PC for what Flow knows (D83) on Windows (idea 9; not
//! verified on hardware). The same rules as macOS: only names are kept.
//!
//! - Apps: the Start menu's shortcuts (all users and this user), by name.
//!   Uninstallers, help files, read-me files and web links are left out.
//! - Browser history: Chrome, Edge, Brave, Vivaldi, Opera, Chromium and
//!   Firefox profiles under `%LOCALAPPDATA%` and `%APPDATA%`. The shared reader
//!   in `knowledge/scan.rs` copies each file aside before reading it.
//! - Contacts: the Windows Contacts folder (`%USERPROFILE%\Contacts\*.contact`,
//!   the XML files Windows Contacts and Outlook exports write): first, last
//!   and nick names and company. Never numbers, emails or addresses. Windows
//!   gives desktop apps no other contacts store without an app package.

use std::collections::HashSet;
use std::path::PathBuf;

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where the Start menu keeps shortcuts.
pub(crate) fn app_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data) = env_dir("ProgramData") {
        roots.push(data.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(roaming) = env_dir("APPDATA") {
        roots.push(roaming.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    roots.into_iter().filter(|p| p.is_dir()).collect()
}

/// A Start menu shortcut's name, when it names an app.
pub(crate) fn app_name_from_shortcut(file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".lnk").or_else(|| file_name.strip_suffix(".LNK"))?.trim();
    let lower = stem.to_lowercase();
    let skip = ["uninstall", "installer", "help", "readme", "read me", "documentation", "website", "release notes", "license", "updater", "setup"];
    if stem.chars().count() < 2 || skip.iter().any(|w| lower.contains(w)) {
        return None;
    }
    Some(stem.to_string())
}

/// Installed apps by name, with the shortcut's path as the detail. Two
/// folder levels deep, which is where installers put them.
pub(crate) fn apps() -> Vec<(String, Option<String>)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in app_roots() {
        let mut stack = vec![(root, 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    if depth < 2 {
                        stack.push((path, depth + 1));
                    }
                } else if let Some(name) = path.file_name().and_then(|n| n.to_str()).and_then(app_name_from_shortcut)
                    && seen.insert(name.to_lowercase())
                {
                    out.push((name, Some(path.display().to_string())));
                }
            }
        }
    }
    out
}

/// Browser history files: (browser, Chromium (true) or Firefox (false), file).
pub(crate) fn history_files() -> Vec<(&'static str, bool, PathBuf)> {
    let mut out = Vec::new();
    if let Some(local) = env_dir("LOCALAPPDATA") {
        for (browser, dir) in [
            ("Google Chrome", r"Google\Chrome\User Data"),
            ("Microsoft Edge", r"Microsoft\Edge\User Data"),
            ("Brave Browser", r"BraveSoftware\Brave-Browser\User Data"),
            ("Vivaldi", r"Vivaldi\User Data"),
            ("Chromium", r"Chromium\User Data"),
        ] {
            let Ok(entries) = std::fs::read_dir(local.join(dir)) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name == "Default" || name.starts_with("Profile ") {
                    out.push((browser, true, entry.path().join("History")));
                }
            }
        }
    }
    if let Some(roaming) = env_dir("APPDATA") {
        // Opera keeps one profile in its own folder.
        out.push(("Opera", true, roaming.join(r"Opera Software\Opera Stable\History")));
        out.push(("Opera", true, roaming.join(r"Opera Software\Opera Stable\Default\History")));
        if let Ok(entries) = std::fs::read_dir(roaming.join(r"Mozilla\Firefox\Profiles")) {
            for entry in entries.flatten() {
                out.push(("Firefox", false, entry.path().join("places.sqlite")));
            }
        }
    }
    out.retain(|(_, _, f)| f.is_file());
    out
}

/// One contact's names: (given, family, nickname, company).
pub(crate) type ContactNames = (String, String, String, String);

/// The text of the first `<c:tag>` element (any namespace prefix) in a `.contact` file.
pub(crate) fn element(xml: &str, tag: &str) -> String {
    let mut from = 0;
    while let Some(at) = xml[from..].find('<') {
        let start = from + at + 1;
        let Some(end) = xml[start..].find('>') else { break };
        let head = &xml[start..start + end];
        from = start + end + 1;
        let name = head.split_whitespace().next().unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or(name);
        if local != tag || head.ends_with('/') || name.starts_with('/') {
            continue;
        }
        let Some(close) = xml[from..].find("</") else { break };
        return unescape(xml[from..from + close].trim());
    }
    String::new()
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Names from the Windows Contacts folder. Ok and empty when there is none.
pub(crate) fn contact_names() -> Result<Vec<ContactNames>, String> {
    let Some(folder) = env_dir("USERPROFILE").map(|home| home.join("Contacts")) else { return Ok(Vec::new()) };
    let Ok(entries) = std::fs::read_dir(&folder) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for path in entries.flatten().map(|e| e.path()) {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("contact")) {
            continue;
        }
        // .contact files are small XML; skip anything that is not.
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if bytes.len() > 4 * 1024 * 1024 {
            continue;
        }
        let xml = decode(&bytes);
        out.push((element(&xml, "GivenName"), element(&xml, "FamilyName"), element(&xml, "NickName"), element(&xml, "Company")));
    }
    Ok(out)
}

/// UTF-8, or UTF-16 with a byte order mark (Windows Contacts writes either).
fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_names() {
        assert_eq!(app_name_from_shortcut("Visual Studio Code.lnk").as_deref(), Some("Visual Studio Code"));
        assert_eq!(app_name_from_shortcut("Uninstall Zoom.lnk"), None);
        assert_eq!(app_name_from_shortcut("Python 3.13 Documentation.lnk"), None);
        assert_eq!(app_name_from_shortcut("notes.txt"), None);
    }

    #[test]
    fn contact_elements() {
        let xml = r#"<?xml version="1.0"?><c:contact xmlns:c="http://schemas.microsoft.com/Contact"><c:NameCollection><c:Name><c:GivenName>Ada</c:GivenName><c:FamilyName>Lovelace &amp; Co</c:FamilyName><c:NickName/></c:Name></c:NameCollection><c:PositionCollection><c:Position><c:Company>Analytical</c:Company></c:Position></c:PositionCollection><c:EmailAddressCollection><c:EmailAddress><c:Address>ada@example.com</c:Address></c:EmailAddress></c:EmailAddressCollection></c:contact>"#;
        assert_eq!(element(xml, "GivenName"), "Ada");
        assert_eq!(element(xml, "FamilyName"), "Lovelace & Co");
        assert_eq!(element(xml, "NickName"), "");
        assert_eq!(element(xml, "Company"), "Analytical");
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("<c:GivenName>Bo</c:GivenName>".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(element(&decode(&utf16), "GivenName"), "Bo");
    }
}
