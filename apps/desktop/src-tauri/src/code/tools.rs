//! Code mode's tools. Reads (`read_file`, `list_dir`, `glob`, `grep`) run on
//! their own; `write_file`, `edit_file`, and `run_command` are prepared first
//! (the exact diff or command) and run only after the user allows them.
//!
//! Every path is confined to the project folder: paths are resolved with
//! symlinks followed and must stay inside it, new files must be created under
//! a folder inside it, and links that point elsewhere are refused. `.git` is
//! never written, and files that usually hold secrets (`.env`, keys) are never
//! read, so they are never sent to the model.

use flowship_core::diff::{stats, unified_diff};
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const READ_LINES: usize = 2000;
const READ_BYTES: usize = 256 * 1024;
const MAX_FILE: u64 = 5 * 1024 * 1024;
const MAX_WRITE: usize = 2 * 1024 * 1024;
const LIST_LIMIT: usize = 500;
const GLOB_LIMIT: usize = 500;
const GREP_MATCHES: usize = 200;
const GREP_MAX_FILE: u64 = 2 * 1024 * 1024;
const WALK_LIMIT: usize = 20_000;
const OUTPUT_HEAD: usize = 10_000;
const OUTPUT_TAIL: usize = 20_000;
/// Folders that searches skip: version control, dependencies, build output.
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "venv", "__pycache__", ".next", ".turbo", ".cache", ".gradle", ".pytest_cache", ".mypy_cache"];

pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

/// The tools offered to every provider. Schemas stay simple (no
/// `additionalProperties` or number ranges) so every OpenAI-compatible
/// service accepts them.
pub fn specs() -> Vec<ToolSpec> {
    let path = json!({"type": "string", "description": "Path relative to the project folder."});
    vec![
        ToolSpec {
            name: "read_file",
            description: "Read a text file in the project. Read a file before editing it so edits match its exact text. Long files come back in parts: use offset (first line, starting at 1) and limit (number of lines) to read more.",
            schema: json!({"type": "object", "properties": {"path": path, "offset": {"type": "integer", "description": "First line to read, starting at 1."}, "limit": {"type": "integer", "description": "How many lines to read (at most 2000)."}}, "required": ["path"]}),
        },
        ToolSpec {
            name: "list_dir",
            description: "List the files and folders in a project folder. Folder names end with /. Leave path out to list the project folder itself.",
            schema: json!({"type": "object", "properties": {"path": path}}),
        },
        ToolSpec {
            name: "glob",
            description: "Find files by path pattern, such as src/**/*.ts or *.md. * matches within one folder name, ** matches any number of folders, ? matches one character. A pattern without a slash matches file names in any folder. Returns paths relative to the project folder.",
            schema: json!({"type": "object", "properties": {"pattern": {"type": "string", "description": "The path pattern."}}, "required": ["pattern"]}),
        },
        ToolSpec {
            name: "grep",
            description: "Search file contents for plain text (not a regular expression). Returns matching lines as path:line: text. Use path to search one file or folder, and case_insensitive to ignore case.",
            schema: json!({"type": "object", "properties": {"pattern": {"type": "string", "description": "The exact text to find."}, "path": path, "case_insensitive": {"type": "boolean"}}, "required": ["pattern"]}),
        },
        ToolSpec {
            name: "write_file",
            description: "Create a new file, or replace a whole file, with the given content. The user sees the change as a diff and must allow it. Prefer edit_file for changes to an existing file.",
            schema: json!({"type": "object", "properties": {"path": path, "content": {"type": "string", "description": "The complete file content."}}, "required": ["path", "content"]}),
        },
        ToolSpec {
            name: "edit_file",
            description: "Replace one exact piece of text in an existing file. old_string must match the file's current text exactly, including spaces and indentation, and must appear exactly once; include enough nearby lines to make it unique. The user sees a diff and must allow it.",
            schema: json!({"type": "object", "properties": {"path": path, "old_string": {"type": "string", "description": "The exact text to replace."}, "new_string": {"type": "string", "description": "The text to put in its place."}}, "required": ["path", "old_string", "new_string"]}),
        },
        ToolSpec {
            name: "run_command",
            description: "Run a shell command in the project folder (sh on macOS, cmd on Windows), for example to run tests or a build. The user sees the exact command and must allow it. Commands cannot read input, stop after 120 seconds, and long output is shortened.",
            schema: json!({"type": "object", "properties": {"command": {"type": "string", "description": "The exact command line."}}, "required": ["command"]}),
        },
    ]
}

/* ------------------------------------------------------------------ paths */

/// A project-relative path for people and the model, with `/` separators.
pub fn rel(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(r) if r.as_os_str().is_empty() => ".".into(),
        Ok(r) => r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

fn absolute(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("The tool call did not name a path.".into());
    }
    if raw.contains('\0') || raw.starts_with('~') {
        return Err(format!("{raw} is not a path inside the project."));
    }
    let path = Path::new(raw);
    Ok(if path.is_absolute() { path.to_path_buf() } else { root.join(path) })
}

/// An existing file or folder, symlinks followed, inside the project.
pub fn resolve_existing(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let path = absolute(root, raw)?;
    let resolved = std::fs::canonicalize(&path).map_err(|_| format!("{} does not exist in the project.", raw.trim()))?;
    if !resolved.starts_with(root) {
        return Err(format!("{} is outside the project folder.", raw.trim()));
    }
    Ok(resolved)
}

/// A file to write: an existing one inside the project, or a new one whose
/// nearest existing folder is inside the project. Never inside `.git`, and
/// never through a link (a link could point outside).
pub fn resolve_writable(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let path = absolute(root, raw)?;
    let shown = raw.trim();
    let target = match std::fs::canonicalize(&path) {
        Ok(existing) => existing,
        Err(_) => {
            let mut tail: Vec<std::ffi::OsString> = Vec::new();
            let mut cursor = path.clone();
            let base = loop {
                match cursor.components().next_back() {
                    Some(Component::Normal(name)) => tail.push(name.to_os_string()),
                    _ => return Err(format!("{shown} is not a plain path inside the project.")),
                }
                if !cursor.pop() {
                    return Err(format!("{shown} is outside the project folder."));
                }
                if let Ok(base) = std::fs::canonicalize(&cursor) {
                    break base;
                }
            };
            if !base.is_dir() {
                return Err(format!("{} is a file, so nothing can be created inside it.", rel(root, &base)));
            }
            let mut full = base;
            for name in tail.iter().rev() {
                full.push(name);
                // These parts did not resolve, so anything here now is a dangling link.
                if std::fs::symlink_metadata(&full).is_ok() {
                    return Err(format!("{shown} goes through a link that points outside the project."));
                }
            }
            full
        }
    };
    if !target.starts_with(root) {
        return Err(format!("{shown} is outside the project folder."));
    }
    if target.strip_prefix(root).ok().and_then(|r| r.components().next()).is_some_and(|c| c.as_os_str() == ".git") {
        return Err("Code mode does not change files inside .git.".into());
    }
    Ok(target)
}

/// Files that usually hold secrets. They are never read, so never sent to a provider.
pub fn is_secret(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { return false };
    let env_example = ["example", "sample", "template", "dist"].iter().any(|s| name.ends_with(&format!(".{s}")));
    (name == ".env" || (name.starts_with(".env.") && !env_example))
        || [".pem", ".key", ".p12", ".pfx", ".keystore"].iter().any(|ext| name.ends_with(ext))
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|k| name.starts_with(k))
        || [".netrc", ".npmrc", ".pypirc", "credentials.json"].contains(&name.as_str())
}

fn secret_refusal(root: &Path, path: &Path) -> String {
    format!("{} may hold secrets such as API keys, so {} does not send it to the model.", rel(root, path), crate::brand::app_name())
}

/* ------------------------------------------------------------ preparing */

pub enum ReadOp {
    File { path: PathBuf, offset: usize, limit: usize },
    List { path: PathBuf },
    Glob { pattern: String },
    Grep { pattern: String, path: PathBuf, case_insensitive: bool },
}

pub enum WriteOp {
    /// `before` is the file's content when the diff was made (None: a new file).
    Write {
        path: PathBuf,
        content: String,
        before: Option<String>,
    },
    Edit {
        path: PathBuf,
        before: String,
        after: String,
    },
    Command {
        command: String,
    },
}

pub enum Prepared {
    /// Runs without asking.
    Read { summary: String, path: Option<String>, op: ReadOp },
    /// Waits for the user's answer.
    Ask { summary: String, path: Option<String>, command: Option<String>, diff: Option<String>, op: WriteOp },
    /// Nothing to run or ask: the message goes straight back to the model.
    Answer { message: String, is_error: bool },
}

fn text_field<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    input.get(name).and_then(Value::as_str)
}

fn number_field(input: &Value, name: &str) -> Option<usize> {
    let v = input.get(name)?;
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).and_then(|n| usize::try_from(n).ok())
}

/// The current text of a file, None when it does not exist.
fn read_text(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            if bytes.iter().take(8192).any(|b| *b == 0) {
                return Err("is not a text file".into());
            }
            String::from_utf8(bytes).map(Some).map_err(|_| "is not UTF-8 text".into())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("could not be read ({e})")),
    }
}

fn counts(old: &str, new: &str) -> String {
    let s = stats(old, new);
    format!("+{} -{}", s.added, s.removed)
}

pub fn prepare(root: &Path, name: &str, input: &Value) -> Prepared {
    match prepare_inner(root, name, input) {
        Ok(prepared) => prepared,
        Err(message) => Prepared::Answer { message, is_error: true },
    }
}

fn prepare_inner(root: &Path, name: &str, input: &Value) -> Result<Prepared, String> {
    let required = |field: &str| text_field(input, field).ok_or_else(|| format!("The {field} field is missing."));
    match name {
        "read_file" => {
            let path = resolve_existing(root, required("path")?)?;
            if path.is_dir() {
                return Err(format!("{} is a folder; use list_dir for folders.", rel(root, &path)));
            }
            if is_secret(&path) {
                return Err(secret_refusal(root, &path));
            }
            let offset = number_field(input, "offset").unwrap_or(1).max(1);
            let limit = number_field(input, "limit").unwrap_or(READ_LINES).clamp(1, READ_LINES);
            let shown = rel(root, &path);
            Ok(Prepared::Read { summary: format!("Read {shown}"), path: Some(shown), op: ReadOp::File { path, offset, limit } })
        }
        "list_dir" => {
            let path = resolve_existing(root, text_field(input, "path").filter(|p| !p.trim().is_empty()).unwrap_or("."))?;
            if !path.is_dir() {
                return Err(format!("{} is a file; use read_file for files.", rel(root, &path)));
            }
            let shown = rel(root, &path);
            Ok(Prepared::Read { summary: format!("List {shown}"), path: Some(shown), op: ReadOp::List { path } })
        }
        "glob" => {
            let pattern = required("pattern")?.trim().to_string();
            if pattern.is_empty() || pattern.len() > 300 || pattern.starts_with('/') || pattern.split(['/', '\\']).any(|part| part == "..") {
                return Err("Use a pattern relative to the project folder, such as src/**/*.rs.".into());
            }
            Ok(Prepared::Read { summary: format!("Find files matching {pattern}"), path: None, op: ReadOp::Glob { pattern } })
        }
        "grep" => {
            let pattern = required("pattern")?.to_string();
            if pattern.is_empty() || pattern.len() > 500 {
                return Err("Give grep a short piece of text to find.".into());
            }
            let path = resolve_existing(root, text_field(input, "path").filter(|p| !p.trim().is_empty()).unwrap_or("."))?;
            let case_insensitive = input.get("case_insensitive").and_then(Value::as_bool).unwrap_or(false);
            let place = if path == root { String::new() } else { format!(" in {}", rel(root, &path)) };
            let shown = (path != root).then(|| rel(root, &path));
            Ok(Prepared::Read { summary: format!("Search for \"{pattern}\"{place}"), path: shown, op: ReadOp::Grep { pattern, path, case_insensitive } })
        }
        "write_file" => {
            let path = resolve_writable(root, required("path")?)?;
            let content = required("content")?.to_string();
            if content.len() > MAX_WRITE {
                return Err("That content is larger than 2 MB; write smaller files.".into());
            }
            if path.is_dir() {
                return Err(format!("{} is a folder.", rel(root, &path)));
            }
            let shown = rel(root, &path);
            let before = read_text(&path).map_err(|why| format!("{shown} {why}, so it was not replaced."))?;
            if before.as_deref() == Some(content.as_str()) {
                return Ok(Prepared::Answer { message: format!("No change: {shown} already has exactly that content."), is_error: false });
            }
            let old_name = if before.is_some() { format!("a/{shown}") } else { "/dev/null".into() };
            let diff = unified_diff(before.as_deref().unwrap_or(""), &content, &old_name, &format!("b/{shown}"), 3);
            let summary = match &before {
                Some(old) => format!("Replace {shown} ({})", counts(old, &content)),
                None => format!("Create {shown} ({} lines)", content.lines().count()),
            };
            Ok(Prepared::Ask { summary, path: Some(shown), command: None, diff: Some(diff), op: WriteOp::Write { path, content, before } })
        }
        "edit_file" => {
            let path = resolve_writable(root, required("path")?)?;
            let shown = rel(root, &path);
            let before = read_text(&path).map_err(|why| format!("{shown} {why}, so it was not edited."))?.ok_or_else(|| format!("{shown} does not exist; use write_file to create it."))?;
            let old = required("old_string")?;
            let new = required("new_string")?;
            if old.is_empty() {
                return Err("old_string is empty. Copy the exact text to replace from the file.".into());
            }
            if old == new {
                return Err("old_string and new_string are the same, so nothing would change.".into());
            }
            let (mut old, mut new) = (old.to_string(), new.to_string());
            let mut found = before.matches(old.as_str()).count();
            // A file with Windows line endings, an edit written with \n.
            if found == 0 && before.contains("\r\n") && !old.contains('\r') {
                let (crlf_old, crlf_new) = (old.replace('\n', "\r\n"), new.replace('\n', "\r\n"));
                let crlf_found = before.matches(crlf_old.as_str()).count();
                if crlf_found > 0 {
                    (old, new, found) = (crlf_old, crlf_new, crlf_found);
                }
            }
            match found {
                0 => return Err(format!("old_string was not found in {shown}. Read the file again and copy the exact text, including spaces.")),
                1 => {}
                n => return Err(format!("old_string appears {n} times in {shown}. Include more surrounding lines so it matches exactly once.")),
            }
            let after = before.replacen(old.as_str(), &new, 1);
            let diff = unified_diff(&before, &after, &format!("a/{shown}"), &format!("b/{shown}"), 3);
            let summary = format!("Edit {shown} ({})", counts(&before, &after));
            Ok(Prepared::Ask { summary, path: Some(shown), command: None, diff: Some(diff), op: WriteOp::Edit { path, before, after } })
        }
        "run_command" => {
            let command = required("command")?.trim().to_string();
            if command.is_empty() || command.len() > 8000 {
                return Err("Give run_command one command line.".into());
            }
            Ok(Prepared::Ask { summary: "Run a command in the project".into(), path: None, command: Some(command.clone()), diff: None, op: WriteOp::Command { command } })
        }
        other => Err(format!("There is no tool called {other}.")),
    }
}

/* -------------------------------------------------------------- reading */

/// Runs a read. Blocking: call it from a blocking task.
pub fn run_read(root: &Path, op: &ReadOp) -> Result<String, String> {
    match op {
        ReadOp::File { path, offset, limit } => read_file(root, path, *offset, *limit),
        ReadOp::List { path } => list_dir(root, path),
        ReadOp::Glob { pattern } => glob(root, pattern),
        ReadOp::Grep { pattern, path, case_insensitive } => grep(root, path, pattern, *case_insensitive),
    }
}

fn read_file(root: &Path, path: &Path, offset: usize, limit: usize) -> Result<String, String> {
    let shown = rel(root, path);
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_FILE {
        return Err(format!("{shown} is {:.1} MB, too large to read.", size as f64 / 1_048_576.0));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{shown} could not be read: {e}."))?;
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return Err(format!("{shown} looks like a binary file, so it was not read."));
    }
    let text = String::from_utf8_lossy(&bytes);
    if text.is_empty() {
        return Ok("(empty file)".into());
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let total = lines.len();
    let start = offset - 1;
    if start >= total {
        return Err(format!("{shown} has only {total} lines."));
    }
    let mut out = String::new();
    let mut end = start;
    for line in lines.iter().skip(start).take(limit) {
        if out.len() + line.len() > READ_BYTES && end > start {
            break;
        }
        out.push_str(line);
        end += 1;
    }
    if start > 0 || end < total {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("\n[Lines {}-{} of {total}. Use offset and limit to read the rest.]", start + 1, end));
    }
    Ok(out)
}

fn list_dir(root: &Path, dir: &Path) -> Result<String, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{} could not be listed: {e}.", rel(root, dir)))?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_name() != ".DS_Store")
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { format!("{name}/") } else { name }
        })
        .collect();
    if names.is_empty() {
        return Ok("(empty folder)".into());
    }
    names.sort_by_key(|n| n.to_lowercase());
    let total = names.len();
    let mut out = names.into_iter().take(LIST_LIMIT).collect::<Vec<_>>().join("\n");
    if total > LIST_LIMIT {
        out.push_str(&format!("\n[...and {} more]", total - LIST_LIMIT));
    }
    Ok(out)
}

/// Walks files under `dir` (links and the usual build folders skipped),
/// calling `visit` with each file. Stops when `visit` returns false.
fn walk(dir: &Path, mut visit: impl FnMut(&Path) -> bool) {
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0usize;
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        // Reverse so the stack visits folders in name order.
        for entry in entries.into_iter().rev() {
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                if !SKIP_DIRS.iter().any(|s| entry.file_name() == *s) {
                    stack.push(path);
                }
            } else if kind.is_file() {
                seen += 1;
                if seen > WALK_LIMIT || !visit(&path) {
                    return;
                }
            }
        }
    }
}

/// `*` and `?` within one name; `**` across folders.
fn glob_match(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|i| glob_match(rest, &path[i..])),
        Some((first, rest)) => !path.is_empty() && wildcard(first, path[0]) && glob_match(rest, &path[1..]),
    }
}

fn wildcard(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    // can[j]: the pattern so far matches t[..j].
    let mut can = vec![false; t.len() + 1];
    can[0] = true;
    for pc in &p {
        let mut next = vec![false; t.len() + 1];
        match pc {
            '*' => {
                let mut any = false;
                for j in 0..=t.len() {
                    any |= can[j];
                    next[j] = any;
                }
            }
            c => {
                for j in 0..t.len() {
                    next[j + 1] = can[j] && (*c == '?' || *c == t[j]);
                }
            }
        }
        can = next;
    }
    can[t.len()]
}

fn glob(root: &Path, pattern: &str) -> Result<String, String> {
    let anywhere = !pattern.contains('/');
    let parts: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    let mut found = Vec::new();
    walk(root, |path| {
        let shown = rel(root, path);
        let segments: Vec<&str> = shown.split('/').collect();
        let hit = if anywhere { segments.last().is_some_and(|name| wildcard(pattern, name)) } else { glob_match(&parts, &segments) };
        if hit {
            found.push(shown);
        }
        found.len() <= GLOB_LIMIT
    });
    if found.is_empty() {
        return Ok(format!("No files match {pattern}."));
    }
    found.sort();
    let more = found.len() > GLOB_LIMIT;
    found.truncate(GLOB_LIMIT);
    let mut out = found.join("\n");
    if more {
        out.push_str(&format!("\n[Stopped at {GLOB_LIMIT} files. Use a narrower pattern.]"));
    }
    Ok(out)
}

fn grep(root: &Path, place: &Path, pattern: &str, case_insensitive: bool) -> Result<String, String> {
    let needle = if case_insensitive { pattern.to_lowercase() } else { pattern.to_string() };
    let mut out: Vec<String> = Vec::new();
    let mut full = false;
    let mut search = |path: &Path| -> bool {
        if is_secret(path) || std::fs::metadata(path).map(|m| m.len() > GREP_MAX_FILE).unwrap_or(true) {
            return true;
        }
        let Ok(bytes) = std::fs::read(path) else { return true };
        if bytes.iter().take(8192).any(|b| *b == 0) {
            return true;
        }
        let text = String::from_utf8_lossy(&bytes);
        for (n, line) in text.lines().enumerate() {
            let hay = if case_insensitive { line.to_lowercase() } else { line.to_string() };
            if hay.contains(&needle) {
                let line: String = line.trim().chars().take(300).collect();
                out.push(format!("{}:{}: {line}", rel(root, path), n + 1));
                if out.len() >= GREP_MATCHES {
                    full = true;
                    return false;
                }
            }
        }
        true
    };
    if place.is_file() {
        search(place);
    } else {
        walk(place, &mut search);
    }
    if out.is_empty() {
        return Ok(format!("No matches for \"{pattern}\"."));
    }
    let mut text = out.join("\n");
    if full {
        text.push_str(&format!("\n[Stopped after {GREP_MATCHES} matches. Narrow the search with path or a longer pattern.]"));
    }
    Ok(text)
}

/* -------------------------------------------------------------- writing */

/// Applies an allowed write or edit, if the file is still as it was when the
/// user saw the diff. Blocking: call it from a blocking task.
pub fn apply_write(root: &Path, op: &WriteOp) -> Result<String, String> {
    match op {
        WriteOp::Write { path, content, before } => {
            let shown = rel(root, path);
            let now = read_text(path).map_err(|why| format!("{shown} {why}."))?;
            if now != *before {
                return Err(format!("{shown} changed while waiting for your OK. Read it again first."));
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Could not create the folder for {shown}: {e}."))?;
            }
            std::fs::write(path, content).map_err(|e| format!("Could not write {shown}: {e}."))?;
            Ok(match before {
                Some(old) => format!("Replaced {shown} ({}).", counts(old, content)),
                None => format!("Created {shown} ({} lines).", content.lines().count()),
            })
        }
        WriteOp::Edit { path, before, after } => {
            let shown = rel(root, path);
            let now = read_text(path).map_err(|why| format!("{shown} {why}."))?;
            if now.as_deref() != Some(before.as_str()) {
                return Err(format!("{shown} changed while waiting for your OK. Read it again first."));
            }
            std::fs::write(path, after).map_err(|e| format!("Could not write {shown}: {e}."))?;
            Ok(format!("Edited {shown} ({}).", counts(before, after)))
        }
        WriteOp::Command { .. } => Err("A command is not a file change.".into()),
    }
}

/* ------------------------------------------------------------- commands */

/// Long output keeps its start and its end, where errors usually are.
pub fn cap_output(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= OUTPUT_HEAD + OUTPUT_TAIL {
        return text.to_string();
    }
    let head: String = chars[..OUTPUT_HEAD].iter().collect();
    let tail: String = chars[chars.len() - OUTPUT_TAIL..].iter().collect();
    format!("{head}\n[... {} characters cut ...]\n{tail}", chars.len() - OUTPUT_HEAD - OUTPUT_TAIL)
}

/// Kills the command's whole process group if the command is dropped (a
/// stopped session) or runs out of time.
struct GroupKill(Option<u32>);

impl GroupKill {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for GroupKill {
    fn drop(&mut self) {
        let Some(pid) = self.0.take() else { return };
        // No console window on Windows (`flowship_mcp::process`): taskkill is a console program.
        let result = if cfg!(target_os = "windows") {
            flowship_mcp::process::command("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).output()
        } else {
            flowship_mcp::process::command("kill").args(["-s", "KILL", "--", &format!("-{pid}")]).output()
        };
        if let Err(e) = result {
            log::warn!("code: could not stop a command's processes: {e}");
        }
    }
}

pub struct CommandOutcome {
    pub ok: bool,
    pub output: String,
}

/// Runs a command line in the project folder with no input and a time limit.
pub async fn run_command(root: &Path, command: &str, windows: bool, timeout: Duration) -> CommandOutcome {
    // No console window on Windows (`flowship_mcp::process`): cmd.exe would open one in front of the person's work.
    let mut cmd = if windows {
        let mut c = tokio::process::Command::from(flowship_mcp::process::command("cmd"));
        c.arg("/C").arg(command);
        c
    } else {
        let mut c = tokio::process::Command::from(flowship_mcp::process::command("sh"));
        c.arg("-c").arg(command);
        c
    };
    cmd.current_dir(root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return CommandOutcome { ok: false, output: format!("The command could not start: {e}.") },
    };
    let mut guard = GroupKill(child.id());
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(out)) => {
            guard.disarm();
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.trim().is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&err);
            }
            let code = out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "none (stopped by a signal)".into());
            let body = if text.trim().is_empty() { "(no output)".to_string() } else { cap_output(text.trim_end()) };
            CommandOutcome { ok: out.status.success(), output: format!("Exit code {code}\n{body}") }
        }
        Ok(Err(e)) => CommandOutcome { ok: false, output: format!("The command failed to run: {e}.") },
        Err(_) => CommandOutcome { ok: false, output: format!("The command ran longer than {} seconds and was stopped.", timeout.as_secs()) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Project {
        root: PathBuf,
        outside: PathBuf,
    }

    impl Project {
        fn new() -> Project {
            let base = std::env::temp_dir().join(format!("flowship-code-tools-{}", crate::db::new_id()));
            std::fs::create_dir_all(base.join("project/src")).unwrap();
            std::fs::create_dir_all(base.join("outside")).unwrap();
            let base = std::fs::canonicalize(&base).unwrap();
            std::fs::write(base.join("outside/secret.txt"), "outside").unwrap();
            std::fs::write(base.join("project/src/main.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
            Project { root: base.join("project"), outside: base.join("outside") }
        }

        fn write(&self, rel: &str, text: &str) {
            let p = self.root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            if let Some(base) = self.root.parent() {
                let _ = std::fs::remove_dir_all(base);
            }
        }
    }

    fn answer(p: Prepared) -> (String, bool) {
        match p {
            Prepared::Answer { message, is_error } => (message, is_error),
            _ => panic!("expected an answer"),
        }
    }

    #[test]
    fn paths_stay_inside_the_project() {
        let p = Project::new();
        let root = &p.root;
        assert!(resolve_existing(root, "src/main.rs").is_ok());
        assert!(resolve_existing(root, "../outside/secret.txt").unwrap_err().contains("outside the project"));
        assert!(resolve_existing(root, &p.outside.join("secret.txt").to_string_lossy()).unwrap_err().contains("outside the project"));
        assert!(resolve_existing(root, "~/.ssh/id_rsa").is_err());
        assert!(resolve_writable(root, "../outside/new.txt").unwrap_err().contains("outside"));
        assert!(resolve_writable(root, "src/../../outside/new.txt").is_err());
        assert!(resolve_writable(root, "new/dir/file.txt").unwrap().starts_with(root));
        assert!(resolve_writable(root, ".git/config").unwrap_err().contains(".git"));
        assert!(resolve_writable(root, "src/main.rs/inner").is_err(), "nothing goes inside a file");
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_escape() {
        let p = Project::new();
        std::os::unix::fs::symlink(&p.outside, p.root.join("out")).unwrap();
        std::os::unix::fs::symlink(p.outside.join("missing.txt"), p.root.join("dangling.txt")).unwrap();
        assert!(resolve_existing(&p.root, "out/secret.txt").unwrap_err().contains("outside"));
        assert!(resolve_writable(&p.root, "out/new.txt").unwrap_err().contains("outside"));
        assert!(resolve_writable(&p.root, "dangling.txt").unwrap_err().contains("link"));
        let (message, is_error) = answer(prepare(&p.root, "read_file", &json!({"path": "out/secret.txt"})));
        assert!(is_error && message.contains("outside"));
        assert!(!p.outside.join("missing.txt").exists());
        assert!(grep(&p.root, &p.root, "outside", false).unwrap().starts_with("No matches"), "searches do not follow links");
    }

    #[test]
    fn edit_file_must_match_exactly_once() {
        let p = Project::new();
        p.write("a.txt", "one\ntwo\ntwo\nthree\n");
        let missing = answer(prepare(&p.root, "edit_file", &json!({"path": "a.txt", "old_string": "four", "new_string": "4"})));
        assert!(missing.1 && missing.0.contains("not found"), "{}", missing.0);
        let twice = answer(prepare(&p.root, "edit_file", &json!({"path": "a.txt", "old_string": "two", "new_string": "2"})));
        assert!(twice.1 && twice.0.contains("2 times"), "{}", twice.0);
        let same = answer(prepare(&p.root, "edit_file", &json!({"path": "a.txt", "old_string": "one", "new_string": "one"})));
        assert!(same.1);
        let Prepared::Ask { summary, diff, op, .. } = prepare(&p.root, "edit_file", &json!({"path": "a.txt", "old_string": "one\ntwo", "new_string": "1\ntwo"})) else {
            panic!("a unique match is prepared");
        };
        assert_eq!(summary, "Edit a.txt (+1 -1)");
        assert_eq!(diff.unwrap(), "--- a/a.txt\n+++ b/a.txt\n@@ -1,4 +1,4 @@\n-one\n+1\n two\n two\n three\n");
        assert_eq!(std::fs::read_to_string(p.root.join("a.txt")).unwrap(), "one\ntwo\ntwo\nthree\n", "nothing changes before the OK");
        assert_eq!(apply_write(&p.root, &op).unwrap(), "Edited a.txt (+1 -1).");
        assert_eq!(std::fs::read_to_string(p.root.join("a.txt")).unwrap(), "1\ntwo\ntwo\nthree\n");
        // The diff the user saw is stale once the file changes.
        assert!(apply_write(&p.root, &op).unwrap_err().contains("changed while waiting"));
    }

    #[test]
    fn edits_work_on_windows_line_endings() {
        let p = Project::new();
        p.write("w.txt", "a\r\nb\r\n");
        let Prepared::Ask { op, .. } = prepare(&p.root, "edit_file", &json!({"path": "w.txt", "old_string": "a\nb", "new_string": "a\nc"})) else {
            panic!("expected an edit");
        };
        apply_write(&p.root, &op).unwrap();
        assert_eq!(std::fs::read_to_string(p.root.join("w.txt")).unwrap(), "a\r\nc\r\n");
    }

    #[test]
    fn write_file_shows_a_diff_and_creates_folders() {
        let p = Project::new();
        let Prepared::Ask { summary, diff, op, path, .. } = prepare(&p.root, "write_file", &json!({"path": "docs/notes.md", "content": "# Notes\n"})) else {
            panic!("expected a write");
        };
        assert_eq!(summary, "Create docs/notes.md (1 lines)");
        assert_eq!(path.as_deref(), Some("docs/notes.md"));
        assert_eq!(diff.unwrap(), "--- /dev/null\n+++ b/docs/notes.md\n@@ -0,0 +1 @@\n+# Notes\n");
        assert!(!p.root.join("docs").exists());
        apply_write(&p.root, &op).unwrap();
        assert_eq!(std::fs::read_to_string(p.root.join("docs/notes.md")).unwrap(), "# Notes\n");
        let (message, is_error) = answer(prepare(&p.root, "write_file", &json!({"path": "docs/notes.md", "content": "# Notes\n"})));
        assert!(!is_error && message.starts_with("No change"));
    }

    #[test]
    fn reads_and_searches() {
        let p = Project::new();
        p.write("src/lib.rs", "pub fn add() {}\n// TODO: tests\n");
        p.write(".env", "API_KEY=sk-secret\n");
        p.write("node_modules/x/index.js", "TODO in a dependency\n");
        p.write("long.txt", &(1..=10).map(|i| format!("line {i}\n")).collect::<String>());
        let part = read_file(&p.root, &p.root.join("long.txt"), 3, 2).unwrap();
        assert_eq!(part, "line 3\nline 4\n\n[Lines 3-4 of 10. Use offset and limit to read the rest.]");
        assert!(read_file(&p.root, &p.root.join("long.txt"), 11, 2).is_err());
        let (message, is_error) = answer(prepare(&p.root, "read_file", &json!({"path": ".env"})));
        assert!(is_error && message.contains("secrets"));
        assert!(!grep(&p.root, &p.root, "sk-secret", false).unwrap().contains("API_KEY"), "secret files are never searched");
        let todo = grep(&p.root, &p.root, "todo", true).unwrap();
        assert_eq!(todo, "src/lib.rs:2: // TODO: tests", "dependency folders are skipped");
        assert_eq!(glob(&p.root, "*.rs").unwrap(), "src/lib.rs\nsrc/main.rs");
        assert_eq!(glob(&p.root, "src/**/*.rs").unwrap(), "src/lib.rs\nsrc/main.rs");
        assert_eq!(glob(&p.root, "src/m?in.rs").unwrap(), "src/main.rs");
        assert!(glob(&p.root, "*.py").unwrap().starts_with("No files"));
        let listing = list_dir(&p.root, &p.root).unwrap();
        assert!(listing.lines().any(|l| l == "src/") && listing.lines().any(|l| l == "long.txt"), "{listing}");
        assert!(matches!(prepare(&p.root, "glob", &json!({"pattern": "../*"})), Prepared::Answer { is_error: true, .. }));
        assert!(matches!(prepare(&p.root, "list_dir", &json!({})), Prepared::Read { .. }));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard("*.rs", "main.rs"));
        assert!(!wildcard("*.rs", "main.rsx"));
        assert!(wildcard("a*b*c", "aXXbYYc"));
        assert!(wildcard("?", "x") && !wildcard("?", "xy"));
        assert!(glob_match(&["**", "*.md"], &["README.md"]));
        assert!(glob_match(&["docs", "**"], &["docs", "a", "b.md"]));
        assert!(!glob_match(&["src", "*.rs"], &["src", "a", "b.rs"]));
    }

    #[test]
    fn secret_names() {
        for name in [".env", ".env.local", "server.pem", "id_ed25519", ".npmrc"] {
            assert!(is_secret(Path::new(name)), "{name}");
        }
        for name in [".env.example", "main.rs", "keys.rs", "environment.ts"] {
            assert!(!is_secret(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn commands_run_in_the_project_with_a_time_limit() {
        if cfg!(target_os = "windows") {
            return;
        }
        let p = Project::new();
        let out = tauri::async_runtime::block_on(run_command(&p.root, "pwd; echo oops 1>&2; exit 3", false, Duration::from_secs(10)));
        assert!(!out.ok);
        assert!(out.output.starts_with("Exit code 3\n"), "{}", out.output);
        assert!(out.output.contains(&*p.root.to_string_lossy()) && out.output.contains("oops"), "{}", out.output);
        let slow = tauri::async_runtime::block_on(run_command(&p.root, "sleep 5", false, Duration::from_millis(300)));
        assert!(!slow.ok && slow.output.contains("stopped"), "{}", slow.output);
        let capped = cap_output(&"x".repeat(OUTPUT_HEAD + OUTPUT_TAIL + 5));
        assert!(capped.contains("[... 5 characters cut ...]"));
    }
}
