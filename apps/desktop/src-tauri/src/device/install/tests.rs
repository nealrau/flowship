use super::*;
use crate::updater::test_server::{Reply, Server};
use flowship_core::device::{Preference, SpeechNeed, fixtures, profile};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// A fresh, empty models folder.
fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flowship-install-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The bytes the stand-in serves for a path: small, and different for every path.
fn content(path: &str) -> Vec<u8> {
    let mut out = Vec::new();
    while out.len() < 3_000 + path.len() * 7 {
        out.extend_from_slice(path.as_bytes());
        out.push(b'\n');
    }
    out
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The same download as the real one (its id, its files' paths and the function that waits), with small files the
/// stand-in serves, pinned by their own size and SHA-256. No real model is fetched.
fn small(item: &Item) -> Item {
    let files: Vec<ModelFile> = item
        .files
        .iter()
        .map(|f| {
            let body = content(f.path);
            ModelFile { path: f.path, url: leak(format!("https://example.invalid/{}", f.path)), size_bytes: body.len() as u64, sha256: leak(hex::encode(Sha256::digest(&body))) }
        })
        .collect();
    Item { files: Box::leak(files.into_boxed_slice()), ..item.clone() }
}

/// A stand-in that serves every file, honoring `Range`.
fn serves_everything() -> Server {
    Server::start(|request, _| {
        let path = request.path.trim_start_matches('/').to_string();
        Reply::file(&content(&path), request)
    })
}

fn fetch(server: &Server) -> Fetch {
    // The tests' rule: the stand-in is a plain server on this computer, which the app's rule refuses.
    Fetch { client: reqwest::Client::new(), addresses: crate::models::Addresses::ThisComputerToo, base: Some(server.base.clone()), backoff: Duration::from_millis(10) }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tauri::async_runtime::block_on(f)
}

fn pass(dir: &Path, items: &[Item], fetch: &Fetch, free: Option<u64>) -> (Status, Vec<Status>) {
    let seen = Mutex::new(Vec::new());
    let status = block_on(run(dir, items, fetch, free, Arc::new(AtomicBool::new(false)), &|s| lock(&seen).push(s.clone())));
    (status, seen.into_inner().unwrap())
}

#[test]
fn install_pass_every_fixture_and_preference_ends_with_everything_on_the_disk_and_every_function() {
    let server = serves_everything();
    let mut passes = 0;
    for (name, specs) in fixtures::devices() {
        for pref in Preference::ALL {
            for need in [SpeechNeed::English, SpeechNeed::European, SpeechNeed::Other] {
                let p = profile(&specs, pref, need);
                let real = items(&p.downloads(specs.system));
                assert_eq!(real.len(), p.downloads(specs.system).len(), "{name} {pref:?}: every download of the profile is in the list");
                let small: Vec<Item> = real.iter().map(small).collect();
                let dir = folder("all");
                let on_disk = |id: &str| small.iter().find(|i| i.id == id).is_some_and(|i| i.files.iter().all(|f| complete(&dir, f)));
                // Before: the functions that wait for a download say so.
                assert!(!p.functions_with(&specs, need, &on_disk).iter().all(|(_, on)| *on), "{name} {pref:?}");
                let (status, seen) = pass(&dir, &small, &fetch(&server), Some(u64::MAX / 2));
                assert_eq!(status.phase, Phase::Done, "{name} {pref:?} {need:?}: {:?}", status.failed);
                assert!(status.failed.is_empty() && status.left.is_empty() && status.done_bytes == status.total_bytes);
                assert_eq!(status.installed.len(), small.len());
                // After: every file the profile needs is on the disk, and every function works.
                for item in &small {
                    for f in item.files {
                        assert!(complete(&dir, f), "{name} {pref:?}: {}", f.path);
                    }
                }
                assert!(p.functions_with(&specs, need, &on_disk).iter().all(|(_, on)| *on), "{name} {pref:?} {need:?}");
                // The one view saw the total first, then the work.
                assert_eq!(seen.first().map(|s| s.phase), Some(Phase::Running));
                assert!(seen.iter().all(|s| s.total_bytes == status.total_bytes));
                std::fs::remove_dir_all(&dir).ok();
                passes += 1;
            }
        }
    }
    assert_eq!(passes, fixtures::devices().len() * 3 * 3);
}

#[test]
fn install_pass_fetches_several_files_at_once_and_each_shared_file_once() {
    let server = Server::start(|request, _| {
        // Slow enough that the files overlap.
        std::thread::sleep(Duration::from_millis(150));
        Reply::file(&content(request.path.trim_start_matches('/')), request)
    });
    let specs = &fixtures::devices()[2].1;
    let p = profile(specs, Preference::Quality, SpeechNeed::English);
    let small: Vec<Item> = items(&p.downloads(specs.system)).iter().map(small).collect();
    let dir = folder("parallel");
    let (status, seen) = pass(&dir, &small, &fetch(&server), None);
    assert_eq!(status.phase, Phase::Done);
    assert!(seen.iter().any(|s| s.now.len() >= 2), "two or more fetched at the same time: {:?}", seen.iter().map(|s| s.now.clone()).collect::<Vec<_>>());
    // Each file was asked for once, the voice gate too.
    let paths: Vec<String> = server.requests().iter().map(|r| r.path.clone()).collect();
    let mut unique = paths.clone();
    unique.dedup();
    unique.sort();
    unique.dedup();
    assert_eq!(paths.len(), unique.len(), "{paths:?}");
    // A second pass finds everything and fetches nothing.
    let before = server.requests().len();
    let (again, _) = pass(&dir, &small, &fetch(&server), None);
    assert_eq!((again.phase, again.total_bytes, server.requests().len()), (Phase::Done, 0, before));
    std::fs::remove_dir_all(&dir).ok();
}

/// One item of one file, for the failure cases.
fn one(id: &'static str, path: &'static str, function: Function) -> Item {
    small(&Item { id, name: leak(format!("Model {id}")), function, files: Box::leak(vec![ModelFile { path, url: "", size_bytes: 1, sha256: "" }].into_boxed_slice()), stop: Arc::default() })
}

#[test]
fn install_pass_a_dropped_connection_resumes_where_it_stopped() {
    let server = Server::start(|request, nth| {
        let body = content(request.path.trim_start_matches('/'));
        if nth == 0 { Reply::file_cut(&body, request, 1_000) } else { Reply::file(&body, request) }
    });
    let item = one("speech", "speech.gguf", Function::Dictation);
    let dir = folder("resume");
    let (status, _) = pass(&dir, std::slice::from_ref(&item), &fetch(&server), None);
    assert_eq!(status.phase, Phase::Done, "{:?}", status.failed);
    let asked: Vec<Option<u64>> = server.requests().iter().map(|r| r.range_from).collect();
    assert_eq!(asked, vec![None, Some(1_000)], "the second try asked only for the rest");
    assert!(complete(&dir, &item.files[0]));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn install_pass_a_wrong_file_is_refused_and_fetched_again() {
    let server = Server::start(|request, nth| {
        let body = content(request.path.trim_start_matches('/'));
        if nth == 0 {
            // The right size, the wrong bytes.
            Reply::ok(&vec![b'x'; body.len()])
        } else {
            Reply::file(&body, request)
        }
    });
    let item = one("voice", "voices/one.safetensors", Function::SpokenReplies);
    let dir = folder("checksum");
    let (status, _) = pass(&dir, std::slice::from_ref(&item), &fetch(&server), None);
    assert_eq!(status.phase, Phase::Done);
    assert_eq!(server.hits("/voices/one.safetensors"), 2, "refused once, fetched again");
    assert_eq!(std::fs::read(dir.join("voices/one.safetensors")).unwrap(), content("voices/one.safetensors"), "the right bytes, nothing of the wrong ones");
    assert!(!dir.join("voices/one.safetensors.part").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn install_pass_a_failed_file_leaves_the_others_installed_and_names_the_function_that_waits() {
    let server = Server::start(|request, _| if request.path == "/language.gguf" { Reply::status(503) } else { Reply::file(&content(request.path.trim_start_matches('/')), request) });
    let items = vec![one("speech", "speech.gguf", Function::Dictation), one("language", "language.gguf", Function::OnDeviceModel), one("voice", "voice.gguf", Function::SpokenReplies)];
    let dir = folder("partial");
    let (status, _) = pass(&dir, &items, &fetch(&server), None);
    assert_eq!(status.phase, Phase::Failed);
    assert_eq!(status.installed, vec!["speech".to_string(), "voice".to_string()], "the others are installed");
    assert_eq!(status.failed.len(), 1);
    let w = &status.failed[0];
    assert_eq!((w.id.as_str(), w.waits.as_str()), ("language", "Medium cleanup, voice edits and Agent without a key wait for it."));
    assert_eq!(w.reason, "The connection dropped and did not come back.");
    assert_eq!(server.hits("/language.gguf"), ATTEMPTS as usize, "tried again before giving up");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn install_pass_offline_says_so_plainly_and_can_continue_later() {
    // Nothing listens at this address.
    let unreachable = Fetch { client: reqwest::Client::new(), addresses: crate::models::Addresses::ThisComputerToo, base: Some("http://127.0.0.1:9".into()), backoff: Duration::from_millis(1) };
    let items = vec![one("speech", "speech.gguf", Function::Dictation)];
    let dir = folder("offline");
    let (status, _) = pass(&dir, &items, &unreachable, None);
    assert_eq!(status.phase, Phase::Offline);
    assert_eq!(status.message.as_deref(), Some(OFFLINE));
    assert!(OFFLINE.contains("later in Settings, Performance"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn install_pass_checks_the_free_space_first_and_says_the_total() {
    let server = serves_everything();
    let items = vec![one("speech", "speech.gguf", Function::Dictation)];
    let dir = folder("space");
    let (status, seen) = pass(&dir, &items, &fetch(&server), Some(10_000_000));
    assert_eq!(status.phase, Phase::NoSpace);
    assert_eq!(server.requests().len(), 0, "nothing was fetched");
    let message = status.message.unwrap();
    assert!(message.contains("This needs") && message.contains("The disk has 10 MB"), "{message}");
    assert_eq!(seen.len(), 1);
    assert_eq!(
        space_problem(5_000_000_000, Some(4_000_000_000)).unwrap(),
        "This needs 5.0 GB of free space, and 1.1 GB more to leave room for your files. The disk has 4.0 GB. Free some space, then try again."
    );
    assert_eq!(space_problem(1_000, Some(u64::MAX)), None);
    assert_eq!(space_problem(1_000, None), None, "unread: the pass goes ahead");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn install_pass_the_totals_of_an_8_gb_and_a_16_gb_mac() {
    // The real sizes the summary quotes: Balanced, English, nothing on the disk yet.
    for (index, want) in [(0usize, 1_650_218_001u64), (2, 3_040_089_649)] {
        let specs = &fixtures::devices()[index].1;
        let p = profile(specs, Preference::Balanced, SpeechNeed::English);
        let items = items(&p.downloads(specs.system));
        let dir = folder("totals");
        println!("{}: {} ({})", fixtures::devices()[index].0, bytes_to_fetch(&dir, &items), size_words(bytes_to_fetch(&dir, &items)));
        assert_eq!(bytes_to_fetch(&dir, &items), want, "{}", fixtures::devices()[index].0);
        assert_eq!(size_words(want), if index == 0 { "1.7 GB" } else { "3.0 GB" }, "the words on the screen");
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn install_pass_after_an_update_is_offered_once_and_only_when_something_is_missing() {
    // Settings saved by a version without the pass have no flag: it reads as not offered.
    let old: crate::settings::device::DeviceSettings = serde_json::from_value(json!({ "preference": "balanced", "applied": {} })).unwrap();
    assert!(!old.pass_offered);
    // After the setup: something missing, offered once and remembered; nothing missing, never shown, and remembered.
    assert_eq!(offer(true, false, 2), (true, true));
    assert_eq!(offer(true, false, 0), (false, true));
    assert_eq!(offer(true, true, 2), (false, false), "once");
    // A new install gets the pass in the setup, not as an offer.
    assert_eq!(offer(false, false, 2), (false, false));
    // The flag is saved under its name.
    let saved = serde_json::to_value(crate::settings::device::DeviceSettings { pass_offered: true, ..old }).unwrap();
    assert_eq!(saved["passOffered"], true);
}

/// A file the pass installed: at its pinned size (sparse, nothing is fetched) and recorded as verified, as the pass
/// records each file whose hash matched.
fn installed(dir: &Path, file: &ModelFile) {
    let path = dir.join(file.path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::File::create(path).unwrap().set_len(file.size_bytes).unwrap();
    crate::models::record_verified(dir, file);
}

/// Every file of every download, as empty (sparse) files of the pinned sizes, as the pass leaves them.
fn after_the_pass() -> PathBuf {
    let dir = folder("after");
    for spec in DOWNLOADS {
        for file in spec.files {
            installed(&dir, file);
        }
    }
    dir
}

#[test]
fn nothing_later_no_function_starts_a_download_by_itself() {
    // Any download that starts in this process now goes to this stand-in, which counts what it is asked.
    let counting = serves_everything();
    *lock(&crate::models::TEST_MIRROR) = Some(counting.base.clone());
    let restore = scopeguard(|| *lock(&crate::models::TEST_MIRROR) = None);
    let wait = Duration::from_secs(2);

    // A file that is missing (a pass that could not finish): each function says so, and fetches nothing.
    let empty = folder("later-missing");
    let dictation = crate::speech::pick_backend(crate::settings::PARAKEET_V2, &empty, None);
    if cfg!(feature = "open-asr") {
        let Err(e) = dictation else { panic!("dictation needs its model") };
        assert_eq!(e.to_string(), "Sounder is not downloaded yet.", "said plainly, with our name; the bubble adds the Download button");
        let crate::speech::SpeechError::ModelMissing { name, .. } = &e else { panic!("missing, not {e}") };
        assert_eq!(crate::dictation::being_checked(name), "Sounder is being checked on this computer. Try again in a moment.");
    }
    let edit = block_on(crate::llm::request(&empty, "llm.edit", json!({ "instruction": "shorter", "selection": "Team, thanks." }), wait));
    assert_eq!(edit.unwrap_err(), "Flow's on-device model is not downloaded yet.");
    let plan = block_on(crate::llm::request(&empty, "llm.plan", json!({ "request": "open youtube", "tools": [] }), wait));
    assert!(plan.is_err());
    // A spoken reply without the Phonon voices uses the Mac voice, or none: it never fetches them.
    assert_eq!(crate::voice::effective_voice(crate::settings::DEFAULT_VOICE, false, true), Some(crate::voice::APPLE_VOICE));
    assert_eq!(crate::voice::effective_voice(crate::settings::DEFAULT_VOICE, false, false), None);
    assert!(crate::dictation::voice_edit_missing(crate::llm::QWEN3_1_7B).contains("not on this computer yet"));
    assert_eq!(crate::dictation::voice_edit_missing(crate::llm::QWEN3_4B), "Voice edits need Helm, Flow's on-device model, and it is not on this computer yet.");
    assert!(crate::dictation::voice_edit_missing(crate::llm::QWEN3_1_7B).starts_with("Voice edits need Tiller,"));

    // After the pass: each one finds its file.
    let full = after_the_pass();
    if cfg!(feature = "open-asr") {
        assert!(crate::speech::pick_backend(crate::settings::PARAKEET_V2, &full, None).is_ok(), "dictation finds its model");
    }
    assert!(crate::llm::model_path(&full).is_some(), "the voice edit and the Agent plan find Flow's model");
    assert_eq!(crate::voice::effective_voice(crate::settings::DEFAULT_VOICE, true, true), Some(crate::settings::DEFAULT_VOICE), "the spoken reply finds its voice");

    assert_eq!(counting.requests().len(), 0, "nothing was fetched: {:?}", counting.requests().iter().map(|r| r.path.clone()).collect::<Vec<_>>());
    drop(restore);
    std::fs::remove_dir_all(&empty).ok();
    std::fs::remove_dir_all(&full).ok();
}

#[test]
fn nothing_later_a_new_choice_fetches_only_the_difference() {
    // On a 16 GB Mac with Balanced installed, the battery choice needs only the small model; going back needs nothing.
    let specs = &fixtures::devices()[2].1;
    let full = folder("difference");
    let balanced = profile(specs, Preference::Balanced, SpeechNeed::English);
    for item in items(&balanced.downloads(specs.system)) {
        for file in item.files {
            installed(&full, file);
        }
    }
    let battery = profile(specs, Preference::Battery, SpeechNeed::English);
    let difference: Vec<&str> = items(&battery.downloads(specs.system)).into_iter().filter(|i| i.files.iter().any(|f| !complete(&full, f))).map(|i| i.id).collect();
    assert_eq!(difference, vec![crate::llm::QWEN3_1_7B]);
    assert_eq!(bytes_to_fetch(&full, &items(&battery.downloads(specs.system))), 1_107_409_472);
    assert_eq!(bytes_to_fetch(&full, &items(&balanced.downloads(specs.system))), 0);
    std::fs::remove_dir_all(&full).ok();
}

/// Runs `f` when dropped, so a failing test still puts the global back.
fn scopeguard(f: impl FnOnce()) -> impl Drop {
    struct Guard<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for Guard<F> {
        fn drop(&mut self) {
            if let Some(f) = self.0.take() {
                f();
            }
        }
    }
    Guard(Some(f))
}

#[test]
fn install_pass_stop_keeps_what_arrived_and_the_next_start_resumes() {
    // A file big enough to arrive in many pieces.
    let body: Vec<u8> = (0..8_000_000u32).map(|i| (i % 251) as u8).collect();
    let served = body.clone();
    let server = Server::start(move |request, _| Reply::file(&served, request));
    let file: &'static [ModelFile] = Box::leak(vec![ModelFile { path: "big/model.gguf", url: "", size_bytes: body.len() as u64, sha256: leak(hex::encode(Sha256::digest(&body))) }].into_boxed_slice());
    let item = Item { id: "big", name: "Big model", function: Function::OnDeviceModel, files: file, stop: Arc::default() };
    let dir = folder("stop");
    let fetch = fetch(&server);

    // Stop as soon as the first bytes are on the disk, the way the Stop button does (the pass's cancel flag).
    let cancel = AtomicBool::new(false);
    let mut arrived = 0u64;
    let url = crate::models::address(&file[0], fetch.base.as_deref());
    let stopped = block_on(crate::models::fetch_file(&fetch.client, fetch.addresses, &url, &dir, &file[0], &|| cancel.load(Ordering::SeqCst), &mut |have| {
        arrived = have;
        if have > 0 {
            cancel.store(true, Ordering::SeqCst);
        }
    }));
    assert!(matches!(stopped, Err(DownloadError::Cancelled)), "{stopped:?}");
    let part = dir.join("big/model.gguf.part");
    let kept = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    assert!(kept > 0 && kept < body.len() as u64, "the .part keeps what arrived ({kept} bytes)");
    assert_eq!(kept, arrived);
    assert!(!dir.join("big/model.gguf").exists(), "a .part is never the model");

    // The next start asks only for the rest, from that byte, and the file ends with its hash.
    let (status, _) = pass(&dir, std::slice::from_ref(&item), &fetch, None);
    assert_eq!(status.phase, Phase::Done, "{:?}", status.failed);
    assert_eq!(server.requests().last().and_then(|r| r.range_from), Some(kept));
    assert_eq!(std::fs::read(dir.join("big/model.gguf")).unwrap(), body);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn install_pass_the_plan_shows_each_entry_of_the_list_with_its_own_size() {
    // The speech model and its voice gate are two lines, each with the list's size; together they are the download.
    let specs = &fixtures::devices()[0].1;
    let p = profile(specs, Preference::Balanced, SpeechNeed::English);
    let items = items(&p.downloads(specs.system));
    let shown: Vec<(&str, u64)> = entries(&items).iter().map(|d| (d.id, d.size_bytes())).collect();
    assert_eq!(shown, vec![(crate::settings::PARAKEET_V2, 475_491_840), ("silero-vad-v6.2", 1_241_056), (crate::llm::QWEN3_1_7B, 1_107_409_472), (crate::voice::VOICE_MODEL_ID, 66_075_633)]);
    let dir = folder("entries");
    assert_eq!(shown.iter().map(|(_, b)| b).sum::<u64>(), bytes_to_fetch(&dir, &items), "the lines add up to the total");
    std::fs::remove_dir_all(&dir).ok();
}

/* ------------------------------------------------ a file changed on the disk */

#[test]
fn trust_a_changed_file_is_in_the_plan_as_changed_and_the_pass_fetches_it_again() {
    let server = serves_everything();
    let item = one("speech", "trust/speech.gguf", Function::Dictation);
    let dir = folder("changed");
    let (first, _) = pass(&dir, std::slice::from_ref(&item), &fetch(&server), None);
    assert_eq!(first.phase, Phase::Done);
    let entry = Dependency {
        id: "speech",
        name: "Model speech",
        role: "Hears dictation.",
        function: Some(Function::Dictation),
        origin: deps::Origin::Download,
        from: "the stand-in",
        files: item.files,
        systems: &[flowship_core::device::System::MacOs],
        needed_by: deps::NeededBy::None,
    };
    assert_eq!(entry_json(&entry, &dir, false)["status"], "installed");

    // Another program writes over the model: the same size, other bytes, a later modification time.
    let path = dir.join(item.files[0].path);
    std::fs::write(&path, vec![b'x'; item.files[0].size_bytes as usize]).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap();
    assert!(!complete(&dir, &item.files[0]), "not used once it changed");
    let start = Instant::now();
    while !crate::models::changed_copy(&path).exists() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    // The plan says so, counts it in the total, and the pass fetches it again.
    assert_eq!(entry_json(&entry, &dir, false)["status"], "changed", "listed as changed on disk, to download again");
    assert_eq!(bytes_to_fetch(&dir, std::slice::from_ref(&item)), item.size_bytes());
    let asked = server.requests().len();
    let (again, _) = pass(&dir, std::slice::from_ref(&item), &fetch(&server), None);
    assert_eq!(again.phase, Phase::Done, "{:?}", again.failed);
    assert_eq!(server.requests().len(), asked + 1);
    assert_eq!(std::fs::read(&path).unwrap(), content("trust/speech.gguf"));
    assert_eq!(entry_json(&entry, &dir, false)["status"], "installed");
    std::fs::remove_dir_all(&dir).ok();
}

/* --------------------------------------- a part nothing needs does not stay */

#[test]
fn sweep_a_part_the_plan_no_longer_needs_goes_when_the_choice_changes_or_a_pass_ends() {
    use crate::device::deps::{PARAKEET_V2_FILES, QWEN3_1_7B_FILES, QWEN3_4B_FILES};
    // A 16 GB Mac. The setup's pass for Balanced (the 4B model) was stopped with part of the model on the disk; then the
    // person chose Longest battery, which uses the 1.7B model. Both models had a stopped download.
    let specs = &fixtures::devices()[2].1;
    let dir = folder("sweep");
    let part = |path: &str| {
        let p = dir.join(format!("{path}.part"));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"what arrived before Stop").unwrap();
        p
    };
    let (large, small, speech) = (part(QWEN3_4B_FILES[0].path), part(QWEN3_1_7B_FILES[0].path), part(PARAKEET_V2_FILES[0].path));
    let mut battery = crate::settings::Settings { speech_engine: crate::settings::PARAKEET_V2.into(), polish_model: crate::llm::QWEN3_1_7B.into(), language: "en".into(), ..Default::default() };
    battery.device.preference = Some(crate::settings::device::Preference::Battery);
    let removed = tidy(&dir, &battery, specs);
    assert!(!large.exists(), "the 4B model's part is removed: the plan no longer needs it");
    assert_eq!(removed, vec![large.clone()]);
    assert!(speech.exists(), "the speech model's part stays, to resume");
    if crate::models::supported(crate::llm::QWEN3_1_7B) {
        assert!(small.exists(), "the 1.7B model's part stays: the plan needs it");
    }
    // The same through the sweep itself: the plan's files keep their parts, and a file being fetched now is never touched.
    let large = part(QWEN3_4B_FILES[0].path);
    let keep = items(&[(crate::settings::PARAKEET_V2, Function::Dictation), (crate::llm::QWEN3_1_7B, Function::OnDeviceModel)]);
    assert!(sweep(&dir, &keep, &[QWEN3_4B_FILES[0].path]).is_empty() && large.exists(), "busy: kept");
    assert_eq!(sweep(&dir, &keep, &[]), vec![large.clone()]);
    assert!(!large.exists() && small.exists() && speech.exists());
    std::fs::remove_dir_all(&dir).ok();
}

/* ------------------------------- the model list's Cancel and Download buttons */

#[test]
fn list_cancel_stops_only_that_file_and_the_pass_goes_on() {
    let dir = folder("list-cancel");
    let models = Arc::new(crate::models::Models::new(dir.clone()));
    let a = one("model-a", "list/a.gguf", Function::OnDeviceModel);
    let b = one("model-b", "list/b.gguf", Function::SpokenReplies);
    let pass_flag = Arc::new(AtomicBool::new(false));
    assert_eq!(claim(&models, &[a.clone(), b.clone()]), vec!["model-a", "model-b"]);
    // The person presses Cancel on A's row in the model list while A arrives; B is still on its way.
    let in_list = models.clone();
    let server = Server::start(move |request, _| {
        let path = request.path.trim_start_matches('/').to_string();
        let slow = if path == "list/a.gguf" {
            in_list.cancel("model-a");
            50
        } else {
            400
        };
        std::thread::sleep(Duration::from_millis(slow));
        Reply::file(&content(&path), request)
    });
    let status = block_on(run(&dir, &[a.clone(), b.clone()], &fetch(&server), None, pass_flag.clone(), &|_| {}));
    assert!(!pass_flag.load(Ordering::SeqCst), "the pass itself was not stopped");
    assert_eq!(status.installed, vec!["model-b".to_string()], "the pass went on: B is installed");
    assert!(complete(&dir, &b.files[0]) && !complete(&dir, &a.files[0]));
    assert_eq!(status.phase, Phase::Failed, "and it reports A as not finished");
    assert_eq!(status.failed.iter().map(|w| (w.id.as_str(), w.reason.as_str())).collect::<Vec<_>>(), vec![("model-a", "Stopped.")]);
    // A's row is no longer shown as downloading; B stays the pass's until it ends.
    assert!(models.progress("model-a").is_none() && models.progress("model-b").is_some());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn list_downloads_run_through_the_pass_for_that_one_file() {
    // The model list's Download (settings and voice settings) calls models_download, which runs this pass for that one
    // file: one download engine, one kind of progress. The list keeps no engine of its own.
    let commands = include_str!("../../commands.rs");
    let body = commands.split("pub async fn models_download").nth(1).and_then(|rest| rest.split("\n}\n").next()).expect("models_download");
    assert!(body.contains("crate::device::install::start_only("), "{body}");
    let models = include_str!("../../models.rs");
    let engine = models.split("#[cfg(test)]\nmod tests").next().unwrap();
    assert!(!engine.contains("fn run_download") && !engine.contains("pub fn download("), "the list has no second engine");
    // The one engine is called by the pass only.
    let install = include_str!("../install.rs");
    assert_eq!(engine.matches("fetch_file(").count(), 1, "defined once in models.rs and called nowhere else there");
    assert!(install.contains("crate::models::fetch_file("));
}

/* ------------------------- a download the person started from the model list */

/// Settings that use Parakeet v2 and Longest battery: Whisper is not something these settings need.
fn parakeet_battery() -> crate::settings::Settings {
    let mut s = crate::settings::Settings { speech_engine: crate::settings::PARAKEET_V2.into(), polish_model: crate::llm::QWEN3_1_7B.into(), language: "en".into(), ..Default::default() };
    s.device.preference = Some(crate::settings::device::Preference::Battery);
    s
}

#[test]
fn list_a_download_the_person_started_keeps_its_part_until_installed_or_removed() {
    use crate::device::deps::{QWEN3_4B_FILES, WHISPER_TURBO_FILES};
    let specs = &fixtures::devices()[2].1;
    let dir = folder("asked");
    let part = |path: &str| {
        let p = dir.join(format!("{path}.part"));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"what arrived before it stopped").unwrap();
        p
    };
    // The person started Whisper from the model list and it was interrupted; nobody asked for the 4B model's part.
    let whisper = part(WHISPER_TURBO_FILES[0].path);
    let large = part(QWEN3_4B_FILES[0].path);
    asked_for(&dir, crate::settings::WHISPER_TURBO);
    tidy(&dir, &parakeet_battery(), specs);
    assert!(whisper.exists(), "kept: the person asked for it, so the next Download resumes");
    assert!(!large.exists(), "nobody asked for this one: removed");
    // Removed from the list, it is no longer kept: what is left of it goes at the next sweep.
    crate::models::Models::new(dir.clone()).remove(crate::settings::WHISPER_TURBO).unwrap();
    let whisper = part(WHISPER_TURBO_FILES[0].path);
    tidy(&dir, &parakeet_battery(), specs);
    assert!(!whisper.exists(), "removed by the person: nothing of it is kept");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn list_stop_on_a_model_the_settings_do_not_use_keeps_its_part_and_the_next_download_resumes() {
    use crate::device::deps::WHISPER_TURBO_FILES;
    // Whisper from the model list, in small: the real path, bytes the stand-in serves.
    let body: Vec<u8> = (0..6_000_000u32).map(|i| (i % 249) as u8).collect();
    let served = body.clone();
    let server = Server::start(move |request, _| Reply::file(&served, request));
    let file: &'static [ModelFile] =
        Box::leak(vec![ModelFile { path: WHISPER_TURBO_FILES[0].path, url: "", size_bytes: body.len() as u64, sha256: leak(hex::encode(Sha256::digest(&body))) }].into_boxed_slice());
    let item = Item { id: crate::settings::WHISPER_TURBO, name: "Whisper", function: Function::Dictation, files: file, stop: Arc::default() };
    let dir = folder("list-stop");
    let fetch = fetch(&server);
    asked_for(&dir, crate::settings::WHISPER_TURBO);
    // Stop as soon as the first bytes are on the disk.
    let stop = AtomicBool::new(false);
    let url = crate::models::address(&file[0], fetch.base.as_deref());
    let stopped = block_on(crate::models::fetch_file(&fetch.client, fetch.addresses, &url, &dir, &file[0], &|| stop.load(Ordering::SeqCst), &mut |have| {
        if have > 0 {
            stop.store(true, Ordering::SeqCst);
        }
    }));
    assert!(matches!(stopped, Err(DownloadError::Cancelled)), "{stopped:?}");
    let part = dir.join(format!("{}.part", WHISPER_TURBO_FILES[0].path));
    let kept = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    assert!(kept > 0);
    // The pass ends: the sweep runs for settings that do not use Whisper, and the part stays.
    tidy(&dir, &parakeet_battery(), &fixtures::devices()[2].1);
    assert_eq!(std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0), kept, "the part of a download the person started stays");
    // Download again: it resumes from there and ends with the right file.
    let (status, _) = pass(&dir, std::slice::from_ref(&item), &fetch, None);
    assert_eq!(status.phase, Phase::Done, "{:?}", status.failed);
    assert_eq!(server.requests().last().and_then(|r| r.range_from), Some(kept), "resumed, not started over");
    assert_eq!(std::fs::read(dir.join(WHISPER_TURBO_FILES[0].path)).unwrap(), body);
    std::fs::remove_dir_all(&dir).ok();
}

/* --------------------------------------------- a refused address is not retried */

#[test]
fn install_pass_a_refused_address_is_not_tried_again() {
    // A host that redirects the file to a plain address that is not this computer.
    let server = Server::start(|_, _| Reply::Full { status: 302, headers: vec![("Location".into(), "http://models.example.invalid/speech.gguf".into())], body: Vec::new() });
    let item = one("speech", "refused/speech.gguf", Function::Dictation);
    let dir = folder("refused");
    let policy = Fetch { client: crate::models::secure_client("FlowShip/test".into(), crate::models::Addresses::ThisComputerToo).no_proxy().build().unwrap(), ..fetch(&server) };
    let (status, _) = pass(&dir, std::slice::from_ref(&item), &policy, None);
    assert_eq!(status.phase, Phase::Failed);
    assert_eq!(server.hits("/refused/speech.gguf"), 1, "asked once: a refused redirect is not tried again");
    assert_eq!(status.failed.iter().map(|w| w.reason.as_str()).collect::<Vec<_>>(), vec!["Its address was not a secure (https) one, so nothing was fetched."]);
    // A plain first address under the app's rule (the stand-in is plain http on this computer): refused before anything
    // is sent, and not tried again.
    let serving = serves_everything();
    let app_rule = Fetch { addresses: crate::models::Addresses::Https, ..fetch(&serving) };
    let (plain, _) = pass(&dir, std::slice::from_ref(&item), &app_rule, None);
    assert_eq!(plain.phase, Phase::Failed);
    assert_eq!(serving.requests().len(), 0, "nothing was sent");
    assert_eq!(plain.failed[0].reason, "Its address was not a secure (https) one, so nothing was fetched.");
    std::fs::remove_dir_all(&dir).ok();
}

/* ------------------------------------------- no folder under the home folder in a log */

#[test]
fn logs_name_the_file_never_the_folder_under_the_home_folder() {
    use crate::device::deps::QWEN3_4B_FILES;
    let _ = crate::code::premium::tests::captured_logs();
    // A models folder whose path holds a user name, as ~/Library/Application Support/FlowShip/models does.
    let dir = std::env::temp_dir().join(format!("flowship-logs-{}", uuid::Uuid::new_v4())).join("Users").join("home-canary-5e1b").join("models");
    std::fs::create_dir_all(&dir).unwrap();
    // The sweep removes what nobody needs, and says so.
    let part = dir.join(format!("{}.part", QWEN3_4B_FILES[0].path));
    std::fs::write(&part, b"left by a stop").unwrap();
    assert_eq!(sweep(&dir, &[], &[]), vec![part]);
    // The record cannot be saved (its temporary file's name is taken by a folder), and says so.
    let item = one("speech", "logs/speech.gguf", Function::Dictation);
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    std::fs::write(dir.join(item.files[0].path), content("logs/speech.gguf")).unwrap();
    std::fs::create_dir_all(dir.join(".verified.json.tmp")).unwrap();
    crate::models::record_verified(&dir, &item.files[0]);
    // A canary line proves the capture is the logger in use: without it this test could not fail.
    log::info!("device-logs-canary-3c9e: the lines ran");
    let logged = crate::code::premium::tests::captured_logs().join("\n");
    assert!(logged.contains("device-logs-canary-3c9e"), "the capture records the lines logged now");
    assert!(logged.contains("which the plan no longer needs") && logged.contains("could not save the record of verified files"), "both lines ran");
    assert!(!logged.contains("home-canary-5e1b"), "no folder under the home folder in a log");
    std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap().parent().unwrap()).ok();
}
