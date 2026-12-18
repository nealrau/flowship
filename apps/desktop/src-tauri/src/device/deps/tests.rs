use super::*;
use std::path::{Path, PathBuf};

/// The repository's root, from the app crate.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("the repository")
}

/// What marks a place that fetches a file: a body streamed or read whole from a response, a command-line fetcher,
/// a system asset installer, or a model file's address.
const FETCH_MARKS: &[&str] = &[
    "bytes_stream(",
    ".bytes().await",
    "reqwest::get(",
    "\"curl\"",
    "\"wget\"",
    "Invoke-WebRequest",
    "Start-BitsTransfer",
    "DownloadFile(",
    "downloadAndInstall",
    "URLSession",
    "chrome.downloads",
    // A model host's file address (Hugging Face serves files under /resolve/; its API is not a download).
    "/resolve/",
];

/// The same in JavaScript and TypeScript: a call of `fetch(` (not `prefetch(` or a name that ends in fetch).
const SCRIPT_MARK: &str = "fetch(";

/// Where the code lives: the app, the crates, the Swift helper, the Chrome extension, the scripts, the interface,
/// the shared packages, the site and the cloud service.
const CODE: &[&str] = &["apps/desktop/src-tauri/src", "crates", "apps/desktop/engine/Sources", "extensions/chrome", "scripts", "apps/desktop/src", "packages", "services", "apps/site/src"];

/// Places that call `fetch(` for a request that is not a download of a file, by name: the cloud service's own
/// requests (Google sign-in, Stripe, the model provider) and its tests and scripts, the site asking the service,
/// the interface's preview text, and a check that looks for the word.
const NOT_DOWNLOADS: &[(&str, &str)] = &[
    ("apps/desktop/src-tauri/src/account.rs", "The account's profile photo through FlowShip's service, at most 256 KB, kept in memory only."),
    ("apps/desktop/src-tauri/src/agent/music.rs", "Obvious mode's music recipe asks Apple's public search for the best match: a short answer read in memory, no file."),
    ("apps/site/src/sections/pricing.tsx", "The site asks the cloud service for the account and checkout."),
    ("apps/desktop/src/bridge/areas/lesson.ts", "The browser preview plays a recorded lesson from its own dev server; the app never calls it."),
    ("apps/desktop/src/bridge/mock.ts", "A sample of code shown in the browser preview's Code mode, not a call."),
    ("scripts/check-extension.mjs", "The extension check searches for the word fetch."),
    ("services/cloud/scripts/snapshot-prices.mjs", "The cloud service reads the model provider's price list."),
    ("services/cloud/scripts/stripe-test-mode.mjs", "The owner's Stripe test-mode run against the cloud service."),
    ("services/cloud/test/auth.test.mjs", "Cloud service test: sign-in requests."),
    ("services/cloud/test/billing.test.mjs", "Cloud service test: Stripe requests."),
    ("services/cloud/test/bound.test.mjs", "Cloud service test: the model provider."),
    ("services/cloud/test/browser.test.mjs", "Cloud service test: the site's requests."),
    ("services/cloud/test/fakes.mjs", "Cloud service test stand-ins for Google, Stripe and the model provider."),
    ("services/cloud/test/forward.test.mjs", "Cloud service test: forwarding to the model provider."),
    ("services/cloud/test/grants.test.mjs", "Cloud service test: the account answer and the models for a granted account."),
    ("services/cloud/test/hotpath.test.mjs", "Cloud service test: the storage calls of a model request."),
    ("services/cloud/test/live.test.mjs", "Cloud service test: its own health and pages."),
    ("services/cloud/test/names.test.mjs", "Cloud service test: the Premium names and route, and running without brand.json."),
    ("services/cloud/test/pace.test.mjs", "Cloud service test: request pacing."),
    ("services/cloud/test/profile.test.mjs", "Cloud service test: the username, the picture address and the photo route."),
    ("services/cloud/test/providers.test.mjs", "Cloud service test: the three model providers, through local stand-ins."),
    ("services/cloud/test/store.test.mjs", "Cloud service test: the remote store through a local stand-in of the database's door."),
    ("services/cloud/test/tax.test.mjs", "Cloud service test: checkout and tax against the Stripe stand-in."),
    ("services/cloud/test/tiers.test.mjs", "Cloud service test: the fast and strong tiers."),
    ("services/cloud/test/vercel.test.mjs", "Cloud service test: the Vercel handler."),
];

/// A call of `fetch(` in a script file.
fn calls_fetch(text: &str) -> bool {
    text.match_indices(SCRIPT_MARK).any(|(at, _)| !text[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$'))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if path.is_dir() {
            if !["target", "node_modules", ".build", "dist"].contains(&name) {
                walk(&path, out);
            }
        } else if ["rs", "swift", "js", "mjs", "ts", "tsx", "sh"].iter().any(|ext| name.ends_with(&format!(".{ext}"))) {
            out.push(path);
        }
    }
}

/// Files under `root` that carry a fetch mark, by their path from the root, with the first mark found. This file
/// names the marks, so it is left out.
fn fetch_sites(files: &[(String, String)]) -> Vec<(String, &'static str)> {
    files
        .iter()
        .filter(|(path, _)| !path.ends_with("device/deps/tests.rs"))
        .filter_map(|(path, text)| {
            let script = [".js", ".mjs", ".ts", ".tsx"].iter().any(|ext| path.ends_with(ext));
            FETCH_MARKS.iter().find(|m| text.contains(**m)).copied().or_else(|| (script && calls_fetch(text)).then_some(SCRIPT_MARK)).map(|m| (path.clone(), m))
        })
        .collect()
}

fn code_files() -> Vec<(String, String)> {
    let root = root();
    let mut paths = Vec::new();
    for dir in CODE {
        walk(&root.join(dir), &mut paths);
    }
    paths
        .into_iter()
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            let rel = p.strip_prefix(&root).ok()?.to_string_lossy().replace('\\', "/");
            Some((rel, text))
        })
        .collect()
}

/// The sites not in `DOWNLOAD_SITES` and not named as requests that download nothing.
fn unlisted(sites: &[(String, &'static str)]) -> Vec<String> {
    sites
        .iter()
        .filter(|(path, _)| !DOWNLOAD_SITES.iter().any(|(listed, _)| listed == path) && !NOT_DOWNLOADS.iter().any(|(named, _)| named == path))
        .map(|(path, mark)| format!("{path} ({mark})"))
        .collect()
}

#[test]
fn deps_list_names_every_download_call_site() {
    let files = code_files();
    assert!(files.len() > 200, "the source check reads the code ({} files)", files.len());
    let sites = fetch_sites(&files);
    // The one place outside the list that downloads is FlowShip's own update (idea 15), by name.
    assert_eq!(APP_UPDATES.0, "apps/desktop/src-tauri/src/updater/engine.rs");
    let outside = unlisted(&sites);
    let outside_paths: Vec<&str> = outside.iter().map(|o| o.split(" (").next().unwrap_or_default()).collect();
    assert_eq!(outside_paths, vec![APP_UPDATES.0], "a place that fetches a file is not in device/deps.rs (add it to LIST and DOWNLOAD_SITES): {outside:?}");
    // Each listed site, and each request named as no download, is still there, so neither list keeps stale entries.
    for (path, _) in DOWNLOAD_SITES.iter().chain(NOT_DOWNLOADS).chain([&APP_UPDATES]) {
        assert!(sites.iter().any(|(p, _)| p == path), "{path} is listed but fetches nothing");
    }
    // Every pinned model address anywhere in the code is a file of this list.
    let urls: Vec<&str> = LIST.iter().flat_map(|d| d.files.iter().map(|f| f.url)).collect();
    for (path, text) in &files {
        for (at, _) in text.match_indices("https://huggingface.co/") {
            let url: String = text[at..].chars().take_while(|c| !matches!(c, '"' | '\'' | ' ' | ')' | '\n')).collect();
            if url.contains("/resolve/") {
                assert!(urls.contains(&url.as_str()), "{path}: {url} is not a file of the list");
            }
        }
    }
}

#[test]
fn deps_list_the_source_check_can_fail() {
    // A new download in some other file is caught: here, a made-up helper that streams a model to disk.
    let files = vec![
        ("apps/desktop/src-tauri/src/models.rs".to_string(), "response.bytes_stream()".to_string()),
        ("apps/desktop/src-tauri/src/wake.rs".to_string(), "let body = client.get(url).send().await?.bytes().await?;".to_string()),
        ("scripts/fetch-model.sh".to_string(), "\"curl\" -L https://example.com/model.gguf".to_string()),
        ("apps/desktop/src-tauri/src/agent.rs".to_string(), "let reply = client.post(url).json(&body).send().await?.json().await?;".to_string()),
        // A fetch in a script is caught too, unless it is a request named as no download; a name that ends in fetch is not one.
        ("packages/ui/src/model-loader.ts".to_string(), "const weights = await (await fetch(url)).arrayBuffer();".to_string()),
        ("apps/site/src/sections/pricing.tsx".to_string(), "await fetch(`${CLOUD}/account`)".to_string()),
        ("apps/desktop/src/lib/cache.ts".to_string(), "await prefetch(route); await this.refetch();".to_string()),
    ];
    let missing = unlisted(&fetch_sites(&files));
    assert_eq!(
        missing,
        vec!["apps/desktop/src-tauri/src/wake.rs (.bytes().await)".to_string(), "scripts/fetch-model.sh (\"curl\")".to_string(), "packages/ui/src/model-loader.ts (fetch()".to_string()],
        "an API call is not a download"
    );
}

#[test]
fn deps_list_every_download_is_pinned_and_in_the_list_once() {
    for d in LIST {
        assert!(!d.systems.is_empty(), "{}", d.id);
        if d.origin == Origin::Download {
            assert!(!d.files.is_empty(), "{}: a download has pinned files", d.id);
            assert!(d.function.is_some(), "{}: says which function waits for it", d.id);
        } else {
            assert!(d.files.is_empty(), "{}: only a download has files", d.id);
        }
        for f in d.files {
            assert!(f.size_bytes > 0, "{}", f.path);
            assert!(f.sha256.len() == 64 && f.sha256.chars().all(|c| c.is_ascii_hexdigit()), "{}: SHA-256", f.path);
            // Pinned to a revision: a 40-character commit in the address.
            let rev = f.url.split("/resolve/").nth(1).and_then(|r| r.split('/').next()).unwrap_or_default();
            assert!(f.url.starts_with("https://") && rev.len() == 40, "{}: pinned revision", f.url);
        }
    }
    // Every file the engine can fetch belongs to exactly one entry, and every entry's files can be fetched.
    for spec in DOWNLOADS {
        for file in spec.files {
            let owners = LIST.iter().filter(|d| d.files.iter().any(|f| f.path == file.path)).count();
            assert_eq!(owners, 1, "{}", file.path);
        }
        assert!(find(spec.id).is_some(), "{} is in the list", spec.id);
    }
    for d in LIST.iter().filter(|d| d.origin == Origin::Download) {
        for f in d.files {
            assert!(DOWNLOADS.iter().any(|s| s.files.iter().any(|x| x.path == f.path)), "{}", f.path);
        }
    }
    let ids: Vec<&str> = LIST.iter().map(|d| d.id).collect();
    assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len(), "ids are unique");
}

/// The `externalBin` names of a Tauri config file.
fn external_bins(file: &str) -> Vec<String> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut out: Vec<String> = v["bundle"]["externalBin"].as_array().unwrap().iter().map(|b| b.as_str().unwrap().trim_start_matches("binaries/").to_string()).collect();
    out.sort();
    out
}

#[test]
fn deps_list_the_helper_programs_ship_inside_the_app() {
    for (system, file) in [(System::MacOs, "tauri.macos.conf.json"), (System::Windows, "tauri.windows.conf.json")] {
        let mut bundled: Vec<String> = LIST.iter().filter(|d| d.origin == Origin::Bundled && d.on(system)).map(|d| d.id.to_string()).collect();
        bundled.sort();
        assert_eq!(bundled, external_bins(file), "{system:?}: the list's helpers are exactly the ones in the bundle");
    }
    // The base config bundles nothing of its own and fetches nothing at run time.
    let base: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json")).unwrap()).unwrap();
    assert!(base["bundle"]["externalBin"].is_null(), "helpers are set per system");
    // WebView2 is the installer's on Windows.
    let windows: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.windows.conf.json")).unwrap()).unwrap();
    assert_eq!(windows["bundle"]["windows"]["webviewInstallMode"]["type"], "downloadBootstrapper");
    assert_eq!(find("webview2").map(|d| d.origin), Some(Origin::Installer));
}

#[test]
fn deps_list_never_asks_for_apple_speech_assets() {
    // The helper can install Apple's speech assets; the app never asks, so nothing is fetched later that way.
    for (path, text) in code_files().iter().filter(|(p, _)| p.starts_with("apps/desktop/src-tauri/src") || p.starts_with("apps/desktop/src/")) {
        if path.ends_with("device/deps/tests.rs") || path.ends_with("device/deps.rs") {
            continue;
        }
        assert!(!text.contains("\"speech.install\""), "{path} asks the helper to install Apple speech assets");
    }
    assert_eq!(find("apple-speech-assets").map(|d| d.origin), Some(Origin::Never));
}

#[test]
fn deps_list_names_what_each_profile_needs_and_not_the_language_model_on_windows() {
    use flowship_core::device::{Preference, SpeechNeed, fixtures, profile};
    for (name, specs) in fixtures::devices() {
        for pref in Preference::ALL {
            let p = profile(&specs, pref, SpeechNeed::English);
            for (id, function) in p.downloads(specs.system) {
                let d = find(id).unwrap_or_else(|| panic!("{name} {pref:?}: {id} is in the list"));
                assert!(d.on(specs.system) && d.origin == Origin::Download && d.function == Some(function), "{name} {pref:?}: {id}");
            }
            if specs.system == System::Windows {
                let mut settings = Settings::default();
                settings.device.preference = Some(crate::settings::device::Preference::from_core(pref));
                let needed = needed(&p, &settings, System::Windows);
                assert!(needed.iter().all(|(id, _)| find(id).is_some_and(|d| !matches!(d.needed_by, NeededBy::Language(_)))), "{name} {pref:?}: {needed:?}");
            }
        }
    }
    // The voice gate comes with every speech model.
    for id in [settings::PARAKEET_V2, settings::PARAKEET_V3, settings::WHISPER_TURBO] {
        assert!(crate::models::download_spec(id).unwrap().files.iter().any(|f| f.path == VAD_PATH), "{id}");
    }
}

/// `name: number` pairs of the preview's sizes (`MOCK_SIZES` in bridge/areas/device.ts).
fn preview_sizes() -> Vec<(String, u64)> {
    let text = std::fs::read_to_string(root().join("apps/desktop/src/bridge/areas/device.ts")).unwrap();
    let start = text.find("export const MOCK_SIZES").expect("the preview's sizes");
    let body = &text[start..start + text[start..].find("};").unwrap()];
    body.lines()
        .filter_map(|line| {
            let (key, value) = line.trim().trim_end_matches(',').split_once(':')?;
            let key = key.trim().trim_matches('\'').to_string();
            let value: u64 = value.trim().replace('_', "").parse().ok()?;
            Some((key, value))
        })
        .collect()
}

#[test]
fn deps_list_the_preview_shows_the_lists_sizes() {
    // The browser preview has no list of its own: each size it shows is the list's, or this fails.
    let sizes = preview_sizes();
    assert!(sizes.len() >= 5, "{sizes:?}");
    for (id, size) in &sizes {
        let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
        assert_eq!(*size, entry.size_bytes(), "{id}");
    }
    for id in [settings::PARAKEET_V2, "silero-vad-v6.2", crate::llm::QWEN3_4B, crate::llm::QWEN3_1_7B, crate::voice::VOICE_MODEL_ID] {
        assert!(sizes.iter().any(|(s, _)| s == id), "the preview names {id}");
    }
}
