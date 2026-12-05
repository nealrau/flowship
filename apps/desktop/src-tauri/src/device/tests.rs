use super::*;
use rules::{Graphics, Power, System};
use std::path::PathBuf;

fn mac(chip: &str, memory_gb: u32, cores: u32) -> rules::Specs {
    rules::Specs { system: System::MacOs, chip: chip.into(), memory_gb, cores, graphics: Graphics::Apple, video_memory_gb: 0, power: Power::Battery, free_disk_gb: 120 }
}

/// The devices of the end-to-end tests: the supported devices of check 10.1, the same list the rules and the worker are tested with.
fn devices() -> Vec<(&'static str, rules::Specs)> {
    rules::fixtures::devices()
}

fn with_preference(p: Preference) -> Settings {
    let mut s = Settings::default();
    s.device.preference = Some(p);
    s
}

/// Settings of a fresh install on a computer of this size, whatever Mac the test runs on.
fn fresh(specs: &rules::Specs) -> Settings {
    Settings { speech_engine: settings::PARAKEET_V2.into(), polish_model: crate::llm::model_for(specs.memory_gb).into(), language: "en".into(), ..Settings::default() }
}

fn context(specs: &rules::Specs) -> Context<'_> {
    Context { specs, llm_available: specs.system == System::MacOs, polish_default: crate::llm::model_for(specs.memory_gb), owns_defaults: true }
}

/// A folder with empty (sparse) files of the pinned sizes for these models, recorded as verified the way the download
/// records each file whose hash matched, so `ready_path` finds them.
struct FakeModels(PathBuf);

impl FakeModels {
    fn new(label: &str, ids: &[&str]) -> FakeModels {
        let dir = std::env::temp_dir().join(format!("flowship-device-test-{}-{}", std::process::id(), label.replace(|c: char| !c.is_ascii_alphanumeric(), "-")));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for id in ids {
            for file in crate::models::download_spec(id).unwrap().files {
                std::fs::File::create(dir.join(file.path)).unwrap().set_len(file.size_bytes).unwrap();
                crate::models::record_verified(&dir, file);
            }
        }
        FakeModels(dir)
    }
}

impl Drop for FakeModels {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------- 11.1: this device is read

#[test]
fn device_specs_are_read_from_this_computer() {
    let specs = fresh_specs();
    assert!(!specs.chip.is_empty(), "the chip");
    assert!(specs.memory_gb >= 1, "the memory");
    assert!(specs.cores >= 1, "the cores");
    if cfg!(target_os = "macos") {
        assert_eq!(specs.system, System::MacOs);
        assert_eq!(specs.graphics, Graphics::Apple, "this build runs on Apple silicon");
        assert!(specs.free_disk_gb > 0, "free disk space where the models go");
        assert_ne!(specs.power, Power::Unknown, "pmset names the power source");
    }
    assert_eq!(current_specs(), specs, "the cached read is the one just made");
}

#[test]
fn device_specs_free_disk_comes_from_the_available_column_of_df() {
    let df = "Filesystem   1024-blocks      Used Available Capacity  Mounted on\n/dev/disk3s5   494384795 301239000 150994944    67%    /System/Volumes/Data\n";
    assert_eq!(free_disk_gb_from_df(df), Some(144));
    assert_eq!(free_disk_gb_from_df("Filesystem 1024-blocks Used Available Capacity Mounted on\n"), None);
    assert_eq!(free_disk_gb_from_df(""), None);
    assert_eq!(free_disk_gb_from_df("a\nb c d notanumber"), None);
}

#[test]
fn device_specs_join_the_machine_with_graphics_power_and_disk() {
    let machine = crate::commands::Machine { os_version: "27.2".into(), chip: "Apple A18 Pro".into(), memory_gb: 8, cores: 6 };
    let specs = specs_from(&machine, Graphics::Apple, 0, Power::Battery, 90);
    assert_eq!((specs.chip.as_str(), specs.memory_gb, specs.cores, specs.graphics, specs.power, specs.free_disk_gb), ("Apple A18 Pro", 8, 6, Graphics::Apple, Power::Battery, 90));
}

#[test]
fn device_specs_windows_adapters_give_the_graphics_and_the_video_memory() {
    // The system's list stops at 4 GB (AdapterRAM); the driver's own 64-bit figure is the one kept.
    let text = "NVIDIA GeForce RTX 3060|4293918720\nIntel(R) UHD Graphics|1073741824\nNVIDIA GeForce RTX 3060|6442450944\n";
    assert_eq!(parse_adapters(text), (Graphics::Dedicated, 6));
    assert_eq!(parse_adapters("NVIDIA GeForce GT 1030|2147483648"), (Graphics::Dedicated, 2));
    // A chip built into the processor has no card memory of its own.
    assert_eq!(parse_adapters("AMD Radeon RX Vega 10 Graphics|536870912"), (Graphics::Integrated, 0));
    assert_eq!(parse_adapters("Microsoft Basic Render Driver|0"), (Graphics::None, 0));
    assert_eq!(parse_adapters("not a table\n|\n"), (Graphics::None, 0));
    assert_eq!(parse_adapters(""), (Graphics::None, 0));
}

#[test]
fn device_specs_a_command_that_hangs_is_stopped_and_gives_nothing() {
    if !cfg!(unix) {
        return;
    }
    let started = Instant::now();
    assert_eq!(crate::commands::run_for("/bin/sleep", &["30"], Duration::from_millis(300)), None);
    assert!(started.elapsed() < Duration::from_secs(5), "stopped at the timeout, not at the end of the sleep");
    assert_eq!(crate::commands::run_for("/bin/echo", &["hello"], Duration::from_secs(5)).as_deref(), Some("hello"));
    assert_eq!(crate::commands::run_for("/usr/bin/false", &[], Duration::from_secs(5)), None);
    assert_eq!(crate::commands::run_for("/nonexistent/program", &[], Duration::from_secs(5)), None);
}

#[test]
fn device_specs_reach_the_screen_in_the_shape_the_interface_expects() {
    let specs = mac("Apple M6", 16, 12);
    let dir = std::env::temp_dir().join("flowship-device-specs-test-empty");
    let info = info_json(&specs, &Settings::default(), &dir, None, &[]);
    assert_eq!(info["specs"], json!({ "system": "macos", "chip": "Apple M6", "memoryGb": 16, "cores": 12, "graphics": "apple", "videoMemoryGb": 0, "power": "battery", "freeDiskGb": 120 }));
    assert_eq!(info["preference"], Value::Null);
    assert_eq!(info["recommended"], json!("balanced"));
    let profiles = info["profiles"].as_array().unwrap();
    assert_eq!(profiles.iter().map(|p| p["preference"].clone()).collect::<Vec<_>>(), vec![json!("quality"), json!("balanced"), json!("battery")]);
    assert_eq!(info["current"]["chosen"], json!(false), "before the setup asked, the profile is the one from before it");
    assert_eq!(info["running"], Value::Null);
}

#[test]
fn device_specs_downloads_match_the_pinned_models() {
    // The rules count megabytes; the downloads are pinned in models.rs. They must not drift apart.
    let mb = |id: &str| crate::models::download_spec(id).unwrap().size_bytes().div_ceil(1_048_576) as u32;
    for model in [rules::SpeechModel::ParakeetV2, rules::SpeechModel::ParakeetV3, rules::SpeechModel::WhisperTurbo] {
        assert!(model.download_mb().abs_diff(mb(model.id())) <= 2, "{}: {} against {}", model.id(), model.download_mb(), mb(model.id()));
    }
    for model in [rules::LanguageModel::Qwen3Small, rules::LanguageModel::Qwen3Large] {
        assert!(model.download_mb().abs_diff(mb(model.id())) <= 2, "{}", model.id());
        assert_eq!(model.id(), crate::llm::known_model(model.id()), "the ids are the ones llm.rs uses");
    }
    assert!(rules::VoiceEngine::Phonon.download_mb().abs_diff(mb(crate::voice::VOICE_MODEL_ID)) <= 2);
    for model in crate::models::SPEECH_MODELS {
        assert!(rules::SpeechModel::from_id(model.id).is_some(), "{} is known to the rules", model.id);
    }
}

#[test]
fn device_specs_the_measure_script_expects_the_pinned_files() {
    // scripts/measure-light-profile.sh prints the file names, sizes and checksums it expects; they come from models.rs.
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../scripts/measure-light-profile.sh")).unwrap();
    for id in [settings::PARAKEET_V2, crate::llm::QWEN3_1_7B] {
        for file in crate::models::download_spec(id).unwrap().files {
            assert!(script.contains(file.path), "{}", file.path);
            assert!(script.contains(&file.size_bytes.to_string()), "{}: size", file.path);
            assert!(script.contains(file.sha256), "{}: checksum", file.path);
        }
    }
}

// ------------------------------------------------ 11.2: a preference is applied

#[test]
fn device_apply_sets_models_and_settings_and_applies_again_on_a_change() {
    let m6 = mac("Apple M6", 16, 12);
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    let (battery, moved) = apply(&s, &context(&m6));
    assert_eq!(battery.polish_model, crate::llm::QWEN3_1_7B, "battery picks the small model on a 16 GB Mac");
    assert_eq!(battery.agent_voice, crate::voice::APPLE_VOICE, "and the system voice");
    assert_eq!(moved.changed, vec!["Flow's on-device model", "Flow's voice"]);
    assert!(moved.kept.is_empty());
    assert_eq!(battery.device.applied.polish_model.as_deref(), Some(crate::llm::QWEN3_1_7B));

    // The user changes the preference: it applies again, and everything the setup chose moves back.
    let mut back = battery.clone();
    back.device.preference = Some(Preference::Balanced);
    let upgrade_like = Context { owns_defaults: false, ..context(&m6) };
    let (balanced, moved) = apply(&back, &upgrade_like);
    assert_eq!(balanced.polish_model, crate::llm::QWEN3_4B);
    assert_eq!(balanced.agent_voice, settings::DEFAULT_VOICE);
    assert_eq!(moved.changed, vec!["Flow's on-device model", "Flow's voice"]);

    // The same preference twice changes nothing.
    let (again, moved) = apply(&balanced, &context(&m6));
    assert_eq!(again, balanced);
    assert!(moved.changed.is_empty() && moved.kept.is_empty());
}

#[test]
fn device_apply_does_nothing_before_the_setup_asked() {
    let m6 = mac("Apple M6", 16, 12);
    let s = fresh(&m6);
    let (next, moved) = apply(&s, &context(&m6));
    assert_eq!(next, s);
    assert_eq!(moved, Moved::default());
}

#[test]
fn device_apply_after_an_upgrade_treats_nothing_as_the_setups_until_it_has_chosen() {
    // An existing user's settings: the model equals the default, but they may have picked it. Before the first apply it is theirs.
    let m6 = mac("Apple M6", 16, 12);
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    let upgraded = Context { owns_defaults: false, ..context(&m6) };
    let (next, moved) = apply(&s, &upgraded);
    assert_eq!((next.polish_model.as_str(), next.agent_voice.as_str()), (crate::llm::QWEN3_4B, settings::DEFAULT_VOICE), "nothing moved");
    assert_eq!(moved.kept, vec!["Flow's on-device model", "Flow's voice"], "both are reported as left alone");
    assert_eq!(next.device.applied, settings::device::Applied::default(), "and nothing is remembered as chosen");
    // On a fresh install the same values are the setup's to move.
    let (next, moved) = apply(&s, &context(&m6));
    assert_eq!(next.polish_model, crate::llm::QWEN3_1_7B);
    assert_eq!(moved.changed, vec!["Flow's on-device model", "Flow's voice"]);
}

#[test]
fn device_apply_keeps_a_model_the_user_picked_by_hand() {
    let m6 = mac("Apple M6", 16, 12);
    // The user picked a voice Zoey, the small language model and Whisper by hand before choosing a preference.
    let mut s = fresh(&m6);
    s.agent_voice = "phonon-zoey".into();
    s.polish_model = crate::llm::QWEN3_1_7B.into();
    s.speech_engine = settings::WHISPER_TURBO.into();
    s.device.preference = Some(Preference::Quality);
    let (next, moved) = apply(&s, &context(&m6));
    assert_eq!((next.agent_voice.as_str(), next.polish_model.as_str(), next.speech_engine.as_str()), ("phonon-zoey", crate::llm::QWEN3_1_7B, settings::WHISPER_TURBO));
    assert_eq!(moved.kept, vec!["the speech model", "Flow's on-device model"], "the voice already is made the way quality says (Phonon), so only the other two are reported");
    assert!(moved.changed.is_empty());

    // After the setup chose, a later hand pick is kept too.
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    let (chosen, _) = apply(&s, &context(&m6));
    let mut handpicked = chosen.clone();
    handpicked.polish_model = crate::llm::QWEN3_4B.into();
    handpicked.device.preference = Some(Preference::Balanced);
    let (next, moved) = apply(&handpicked, &context(&m6));
    assert_eq!(next.polish_model, crate::llm::QWEN3_4B);
    assert!(moved.kept.is_empty(), "the hand pick equals what balanced picks, nothing to report");
    handpicked.device.preference = Some(Preference::Battery);
    let (next, moved) = apply(&handpicked, &context(&m6));
    assert_eq!(next.polish_model, crate::llm::QWEN3_4B, "battery would pick the small model, but the user chose the large one");
    assert_eq!(moved.kept, vec!["Flow's on-device model"]);
}

#[test]
fn device_apply_leaves_the_model_alone_when_polish_is_off_or_the_worker_is_missing() {
    let m6 = mac("Apple M6", 16, 12);
    let mut s = fresh(&m6);
    s.polish_model = "off".into();
    s.device.preference = Some(Preference::Battery);
    let (next, _) = apply(&s, &context(&m6));
    assert_eq!(next.polish_model, "off", "off is the user's choice");
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    let (next, moved) = apply(&s, &Context { llm_available: false, ..context(&m6) });
    assert_eq!(next.polish_model, s.polish_model, "no worker, nothing to switch");
    assert!(!moved.changed.contains(&"Flow's on-device model"));
}

#[test]
fn device_apply_follows_the_language_for_the_speech_model() {
    let m6 = mac("Apple M6", 16, 12);
    let mut s = fresh(&m6);
    s.language = "fr".into();
    s.speech_engine = settings::PARAKEET_V3.into();
    s.device.preference = Some(Preference::Balanced);
    let (next, moved) = apply(&s, &context(&m6));
    assert_eq!(next.speech_engine, settings::PARAKEET_V3);
    assert!(moved.changed.is_empty());
    s.language = "ja".into();
    s.speech_engine = settings::WHISPER_TURBO.into();
    let (next, _) = apply(&s, &context(&m6));
    assert_eq!(next.speech_engine, settings::WHISPER_TURBO);
}

#[test]
fn device_apply_patch_holds_only_what_moved() {
    let m6 = mac("Apple M6", 16, 12);
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    let (next, _) = apply(&s, &context(&m6));
    let patch = patch_between(&s, &next);
    let mut keys: Vec<&str> = patch.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["agentVoice", "device", "polishModel"]);
    // The merge the settings store does accepts it and keeps the rest.
    let merged = settings::merge_patch(&s, &patch).unwrap();
    assert_eq!(merged.polish_model, crate::llm::QWEN3_1_7B);
    assert_eq!(merged.agent_voice, crate::voice::APPLE_VOICE);
    assert_eq!(merged.device.preference, Some(Preference::Battery));
    assert_eq!(merged.device.applied.polish_model.as_deref(), Some(crate::llm::QWEN3_1_7B));
    assert_eq!(merged.speech_engine, s.speech_engine);
}

#[test]
fn device_apply_the_budget_and_the_downloads_follow_the_speech_model_the_user_picked() {
    let m6 = mac("Apple M6", 16, 12);
    let mut s = fresh(&m6);
    s.speech_engine = settings::WHISPER_TURBO.into();
    s.device.preference = Some(Preference::Balanced);
    let profile = profile_on(&m6, &s);
    assert_eq!(profile.speech, rules::SpeechModel::WhisperTurbo, "the memory counts the model that is in use");
    let default = profile_on(&m6, &Settings { speech_engine: settings::PARAKEET_V2.into(), ..s.clone() });
    assert!(profile.peak_mb > default.peak_mb && profile.download_mb > default.download_mb);
    // And an engine that is not an open model (an old setting) falls back to the one for the language.
    assert_eq!(need_now(&Settings { speech_engine: settings::APPLE_SPEECH.into(), language: "en".into(), ..s }), rules::SpeechNeed::English);
}

// ----------------------------------------------- upgrading changes nothing

#[test]
fn low_power_an_upgrade_without_a_choice_keeps_the_old_tuning_on_8_gigabytes() {
    for (name, specs) in devices() {
        let s = fresh(&specs);
        assert_eq!(s.device.preference, None);
        let (tuning, voice_idle) = tuning_for(&specs, &s);
        assert_eq!(tuning, crate::llm::Tuning::DEFAULT, "{name}");
        assert_eq!((tuning.context, tuning.request_max, tuning.release_kept, tuning.idle), ((2_048, 4_096), 16_384, false, Duration::from_secs(300)), "{name}: D86 and D80 as they were");
        assert_eq!(voice_idle, Duration::from_secs(90), "{name}: D73");
        let p = profile_on(&specs, &s);
        assert!(!p.chosen && p.warm_language_at_launch, "{name}");
        assert_eq!((p.wake, p.buddy_limit, p.animation), (rules::WakeListening::Continuous, 3, rules::Animation::Full), "{name}");
    }
    // And the choice, once made, does tune.
    let neo = mac("Apple A18 Pro", 8, 6);
    let mut s = fresh(&neo);
    s.device.preference = Some(Preference::Balanced);
    assert_ne!(tuning_for(&neo, &s).0, crate::llm::Tuning::DEFAULT);
}

// --------------------------------------------- 10.2: the 8 GB profile (MacBook Neo)

#[test]
fn low_power_eight_gigabytes_gets_the_small_model_a_smaller_cache_and_a_gated_listener() {
    let neo = mac("Apple A18 Pro", 8, 6);
    let big = mac("Apple M3", 16, 8);
    for p in [Preference::Quality, Preference::Balanced, Preference::Battery] {
        let mut s = fresh(&neo);
        s.device.preference = Some(p);
        let profile = profile_on(&neo, &s);
        let mut b = fresh(&big);
        b.device.preference = Some(Preference::Balanced);
        let reference = profile_on(&big, &b);
        assert_eq!(profile.language, rules::LanguageModel::Qwen3Small, "{p:?}");
        assert!(profile.context_max < reference.context_max && profile.context_start < reference.context_start, "{p:?}: a smaller prompt cache");
        assert_eq!(profile.wake, rules::WakeListening::Gated, "{p:?}");
        assert!(profile.keeps_every_function(&neo, need_now(&s)), "{p:?}: no function switched off");
        assert!(profile.release_kept, "{p:?}: the kept context is let go while a long request runs");
    }
}

#[test]
fn low_power_the_eight_gigabyte_settings_and_the_worker_follow_the_profile() {
    let neo = mac("Apple A18 Pro", 8, 6);
    let mut s = fresh(&neo);
    s.device.preference = Some(Preference::Battery);
    let (next, _) = apply(&s, &context(&neo));
    assert_eq!(next.polish_model, crate::llm::QWEN3_1_7B, "the same small model D80 gives below 12 GB");
    assert!(next.polish_enabled() && next.wake_enabled && next.speak_replies, "polish, the wake word and spoken replies stay on");
    let (tuning, voice_idle) = tuning_for(&neo, &next);
    assert_eq!(tuning.model, Some(crate::llm::QWEN3_1_7B));
    assert_eq!(tuning.context, (1_536, 3_072), "smaller than the 2,048 and 4,096 of D86");
    assert!(tuning.release_kept && tuning.request_max <= 4_096);
    assert!(tuning.idle < Duration::from_secs(300) && voice_idle < Duration::from_secs(90), "both close sooner than the measured defaults");
}

#[test]
fn low_power_the_questions_other_areas_ask_answer_for_this_device() {
    let s = with_preference(Preference::Battery);
    assert!(allows_wake_listening(&s));
    assert!(buddy_limit(&s) >= rules::MIN_BUDDIES && buddy_limit(&s) <= rules::MAX_BUDDIES);
}

// ------------------------------------------- 10.4: the product follows the profile

/// The Buddies half of check 10.4. The wake listener's half is in `listen.rs`
/// (`profile_is_followed_the_listener_runs_gated_on_the_8_gb_profile`).
#[test]
fn profile_is_followed_buddies_work_at_most_as_many_at_once_as_the_profile_allows() {
    use flowship_core::buddies::{Verdict, plan};
    let parts: Vec<String> = (1..=6).map(|n| format!("Solve problem {n}")).collect();
    // The 8 GB profile allows two Buddies at a time, whatever the user chose.
    let neo = mac("Apple A18 Pro", 8, 6);
    for p in [Preference::Quality, Preference::Balanced, Preference::Battery] {
        let mut s = fresh(&neo);
        s.device.preference = Some(p);
        let limit = profile_on(&neo, &s).buddy_limit;
        assert_eq!(limit, 2, "{p:?}");
        match plan(&parts, limit, true, None) {
            Verdict::Split(split) => assert_eq!((split.at_once, split.parts.len()), (2, 6), "{p:?}: six parts, two at a time"),
            other => panic!("{p:?}: expected a split, got {other:?}"),
        }
    }
    // A larger Mac gets more, so the limit really comes from the device.
    let big = mac("Apple M3", 16, 8);
    let mut s = fresh(&big);
    s.device.preference = Some(Preference::Balanced);
    let roomy = profile_on(&big, &s).buddy_limit;
    assert!(roomy > 2, "a 16 GB Mac on Balanced runs more than two at once, got {roomy}");
    match plan(&parts, roomy, true, None) {
        Verdict::Split(split) => assert_eq!(split.at_once, roomy.min(flowship_core::buddies::MAX_AT_ONCE)),
        other => panic!("expected a split, got {other:?}"),
    }
    // The task loop hands the planner this device's limit, not a number of its own.
    let task: String = include_str!("../agent/task.rs").split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(task.contains("flowship_core::buddies::plan(&parts, crate::device::buddy_limit(&settings),"), "the Buddies step must take its limit from the device profile");
}

// ------------------------------------- the model in use and what the screen says agree

#[test]
fn device_end_to_end_every_device_and_choice_keeps_every_function_and_the_screen_matches_what_runs() {
    let mut cases = 0;
    for (name, specs) in devices() {
        for pref in [Preference::Quality, Preference::Balanced, Preference::Battery] {
            let mut s = fresh(&specs);
            s.device.preference = Some(pref);
            let (next, _) = apply(&s, &context(&specs));
            let need = need_now(&next);
            let profile = profile_on(&specs, &next);

            // Every function still works: the settings that switch them on are untouched, the speech model covers the language,
            // the voice exists on the system, and the weights fit in memory.
            assert!(next.wake_enabled && next.speak_replies && next.polish_enabled(), "{name}, {pref:?}");
            assert!(next.speech_engine == profile.speech.id() && profile.speech.covers(need), "{name}, {pref:?}");
            assert!(crate::models::speech_model(&next.speech_engine).is_some(), "{name}, {pref:?}: a real model of the list");
            assert!(profile.keeps_every_function(&specs, need), "{name}, {pref:?}");
            assert!(next.agent_voice != crate::voice::APPLE_VOICE || specs.system == System::MacOs, "{name}, {pref:?}: the system voice only where it exists");
            if specs.system == System::MacOs {
                assert_eq!(next.polish_model, profile.language.id(), "{name}, {pref:?}");
            }

            // What the worker is told is what the profile says.
            let (tuning, _) = tuning_for(&specs, &next);
            assert_eq!(tuning.model, Some(crate::llm::known_model(&next.polish_model)), "{name}, {pref:?}");
            assert_eq!((tuning.context, tuning.request_max, tuning.release_kept), ((profile.context_start, profile.context_max), profile.request_max, profile.release_kept), "{name}, {pref:?}");

            // The model in use, for each set of downloaded models, and the screen's words about it.
            let chosen = crate::llm::known_model(&next.polish_model);
            let other = if chosen == crate::llm::QWEN3_4B { crate::llm::QWEN3_1_7B } else { crate::llm::QWEN3_4B };
            let large_ok = crate::llm::model_for(specs.memory_gb) == crate::llm::QWEN3_4B;
            for (label, downloaded) in [("both", vec![chosen, other]), ("chosen", vec![chosen]), ("other", vec![other]), ("none", vec![])] {
                let dir = FakeModels::new(&format!("{name}-{pref:?}-{label}"), &downloaded);
                let running = crate::llm::resolve(&dir.0, chosen, large_ok).map(|(id, _)| id);
                let expected = if downloaded.contains(&chosen) {
                    Some(chosen)
                } else if downloaded.contains(&other) && (other == crate::llm::QWEN3_1_7B || large_ok) {
                    Some(other)
                } else {
                    None
                };
                assert_eq!(running, expected, "{name}, {pref:?}, {label}");
                let info = info_json(&specs, &next, &dir.0, running, &[]);
                let says = info["running"]["id"].as_str();
                assert_eq!(says, running, "{name}, {pref:?}, {label}: the screen says what runs");
                if specs.system == System::MacOs {
                    assert_eq!(profile.language.id(), chosen, "{name}, {pref:?}, {label}: the choice is the model in the settings");
                    assert_eq!(info["current"]["languageModel"]["id"], json!(chosen), "{name}, {pref:?}, {label}: and the screen says it");
                }
                let missing: Vec<&str> = info["current"]["missing"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
                // The model the person has (on a Mac it is the profile's; Windows has no worker, so the setup leaves the setting alone,
                // and the screen never asks to download a model that does not run there, whatever this test runs on: W38).
                let wanted = chosen;
                let supported = crate::models::supported(wanted) && language_model_runs(&specs);
                assert_eq!(missing.contains(&wanted), supported && !downloaded.contains(&wanted), "{name}, {pref:?}, {label}: the screen lists what is still to download");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, devices().len() * 3 * 4);
}

#[test]
fn device_end_to_end_a_mac_below_12_gigabytes_never_runs_the_large_model() {
    let only_large = FakeModels::new("neo-only-large", &[crate::llm::QWEN3_4B]);
    assert_eq!(crate::llm::resolve(&only_large.0, crate::llm::QWEN3_1_7B, false), None, "D80: the large model is not for 8 GB");
    assert_eq!(crate::llm::resolve(&only_large.0, crate::llm::QWEN3_4B, false).map(|(id, _)| id), Some(crate::llm::QWEN3_4B), "unless it is the one chosen");
    // A 16 GB Mac that chose battery and only has the large model keeps running it while the small one downloads.
    assert_eq!(crate::llm::resolve(&only_large.0, crate::llm::QWEN3_1_7B, true).map(|(id, _)| id), Some(crate::llm::QWEN3_4B));
    let only_small = FakeModels::new("neo-only-small", &[crate::llm::QWEN3_1_7B]);
    assert_eq!(crate::llm::resolve(&only_small.0, crate::llm::QWEN3_4B, true).map(|(id, _)| id), Some(crate::llm::QWEN3_1_7B), "a smaller model stands in while the chosen one downloads");
}

#[test]
fn device_end_to_end_the_choice_hands_the_missing_model_to_the_downloader() {
    // A 16 GB Mac with only the large model chooses battery: the small model is the choice, it is missing, and the screen says so.
    let m6 = mac("Apple M6", 16, 12);
    let dir = FakeModels::new("m6-battery", &[crate::llm::QWEN3_4B]);
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    let (next, _) = apply(&s, &context(&m6));
    assert_eq!(next.polish_model, crate::llm::QWEN3_1_7B);
    let running = crate::llm::resolve(&dir.0, &next.polish_model, true).map(|(id, _)| id);
    let info = info_json(&m6, &next, &dir.0, running, &[crate::llm::QWEN3_1_7B]);
    assert_eq!(info["running"]["id"], json!(crate::llm::QWEN3_4B), "the large model keeps running meanwhile, and the screen says which");
    assert_eq!(info["downloading"], json!([crate::llm::QWEN3_1_7B]));
    if crate::models::supported(crate::llm::QWEN3_1_7B) {
        assert!(info["current"]["missing"].as_array().unwrap().iter().any(|m| m["id"] == json!(crate::llm::QWEN3_1_7B)));
    }
}

// ------------------------------------- the screen says what the user's own choice is

#[test]
fn device_apply_a_model_kept_by_hand_is_what_the_screen_says_and_asks_to_download() {
    // A 16 GB Mac on "Longest battery" (the small model) whose user kept the large model by hand.
    let m6 = mac("Apple M6", 16, 12);
    let have_large = FakeModels::new("hand-kept", &[crate::llm::QWEN3_4B]);
    let mut s = fresh(&m6);
    s.device.preference = Some(Preference::Battery);
    s.polish_model = crate::llm::QWEN3_4B.into();
    s.device.applied.polish_model = Some(crate::llm::QWEN3_1_7B.into()); // what the setup chose last; the user changed it since
    let (next, moved) = apply(&s, &context(&m6));
    assert_eq!(next.polish_model, crate::llm::QWEN3_4B, "kept");
    assert_eq!(moved.kept, vec!["Flow's on-device model"]);
    let running = running_model_for(&next, &have_large.0);
    assert_eq!(running, Some(crate::llm::QWEN3_4B));
    let info = info_json(&m6, &next, &have_large.0, running, &[]);
    // The profile in use says what the user has: the large model, running, with nothing missing for it.
    assert_eq!(info["current"]["languageModel"]["id"], json!(crate::llm::QWEN3_4B));
    let missing: Vec<&str> = info["current"]["missing"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert!(!missing.contains(&crate::llm::QWEN3_1_7B), "the model the battery choice would pick is not what this person uses, so it is not asked for: {missing:?}");
    assert!(!missing.contains(&crate::llm::QWEN3_4B));
    // The choices still describe what each would pick: the battery choice is the small model.
    let battery = info["profiles"].as_array().unwrap().iter().find(|p| p["preference"] == "battery").unwrap();
    assert_eq!(battery["languageModel"]["id"], json!(crate::llm::QWEN3_1_7B));
    // With polish turned off there is no language model to download for this choice.
    let off = Settings { polish_model: "off".into(), ..next.clone() };
    let info = info_json(&m6, &off, &have_large.0, None, &[]);
    let missing: Vec<&str> = info["current"]["missing"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert!(!missing.contains(&crate::llm::QWEN3_1_7B) && !missing.contains(&crate::llm::QWEN3_4B), "{missing:?}");
    // Before the user chooses, the Mac's own model counts, whatever `polishModel` says.
    let before = Settings { polish_model: crate::llm::QWEN3_1_7B.into(), ..fresh(&m6) };
    assert_eq!(info_json(&m6, &before, &have_large.0, None, &[])["current"]["languageModel"]["id"], json!(crate::llm::QWEN3_4B));
}

#[test]
fn low_power_the_screen_tells_the_memory_of_a_very_long_text() {
    let neo = mac("Apple A18 Pro", 8, 6);
    let mut s = fresh(&neo);
    s.device.preference = Some(Preference::Balanced);
    let dir = std::env::temp_dir().join("flowship-device-long-test-empty");
    let info = info_json(&neo, &s, &dir, None, &[]);
    let current = &info["current"];
    assert_eq!((current["peakMb"].as_u64(), current["budgetMb"].as_u64()), (Some(3_077), Some(3_276)));
    assert_eq!((current["longPeakMb"].as_u64(), current["longBudgetMb"].as_u64()), (Some(4_553), Some(4_915)));
    assert_eq!(current["requestMax"], json!(4_096));
    for profile in info["profiles"].as_array().unwrap() {
        assert_eq!(profile["fits"], json!(true), "every choice fits on a supported 8 GB computer, in both shares");
    }
    // A computer below the minimum says it does not fit, where Flow's language model runs: its memory is what such a
    // computer is short of. (The fixture is a Windows PC; on Windows today the model does not run, so the same PC holds
    // what does run there, and the screen says so: `windows_the_screen_leaves_out_the_language_model_that_does_not_run_there`.)
    let tiny = rules::Specs { system: System::MacOs, ..rules::fixtures::below_minimum() };
    let info = info_json(&tiny, &Settings::default(), &dir, None, &[]);
    assert!(info["profiles"].as_array().unwrap().iter().all(|p| p["fits"] == json!(false)));
}

// ------------------------------------ Windows: the model that does not run there is not shown (W38)

#[test]
fn windows_the_screen_leaves_out_the_language_model_that_does_not_run_there() {
    let dir = std::env::temp_dir().join("flowship-device-windows-test-empty");
    let laptop = devices().into_iter().find(|(name, _)| name.starts_with("Windows laptop")).unwrap().1;
    for preference in [None, Some(Preference::Quality), Some(Preference::Balanced), Some(Preference::Battery)] {
        let mut s = fresh(&laptop);
        s.polish_model = "off".into(); // what `normalized()` keeps on Windows (W30)
        s.device.preference = preference;
        let info = info_json(&laptop, &s, &dir, None, &[]);
        assert_eq!(info["languageModelRuns"], json!(false), "{preference:?}");
        assert_eq!(info["running"], Value::Null);
        let shown: Vec<&Value> = info["profiles"].as_array().unwrap().iter().chain([&info["current"]]).collect();
        for p in shown {
            let profile = match p["preference"].as_str().and_then(rules::Preference::from_id) {
                Some(pref) if p["chosen"] == json!(true) => rules::profile(&laptop, pref, need_now(&s)),
                _ => rules::unchosen(&laptop, need_now(&s)),
            };
            let parts = profile.memory_parts();
            let runs = u64::from(parts.app + parts.speech + parts.voice + parts.wake);
            // What runs on Windows: the app, the speech model, the voices and the wake listener. Nothing of the language model.
            assert_eq!(p["peakMb"].as_u64(), Some(runs), "{preference:?}: {p}");
            assert_eq!(p["longPeakMb"].as_u64(), Some(runs), "{preference:?}: no very long text for a model that does not run");
            assert_eq!(p["downloadMb"].as_u64(), Some(u64::from(profile.speech.download_mb() + profile.voice.download_mb())));
            assert_eq!(p["fits"], json!(true), "{preference:?}: an 8 GB PC holds what runs on it, in every choice");
            let missing: Vec<&str> = p["missing"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
            assert!(!missing.contains(&crate::llm::QWEN3_1_7B) && !missing.contains(&crate::llm::QWEN3_4B), "{preference:?}: {missing:?}");
            // And what the profile promises that does run there: the voices of Phonon (the system voice is the Mac's), the speech model at launch.
            assert_eq!(p["voice"], json!("phonon"));
            assert!(profile.warm_speech_at_launch && profile.speech_idle.is_none());
        }
    }
    // The same PC where the model runs counts it: the check above can fail.
    let mac_like = rules::Specs { system: System::MacOs, ..laptop.clone() };
    let info = info_json(&mac_like, &with_preference(Preference::Balanced), &dir, None, &[]);
    assert_eq!(info["languageModelRuns"], json!(true));
    let profile = rules::profile(&mac_like, rules::Preference::Balanced, need_now(&with_preference(Preference::Balanced)));
    assert_eq!(info["current"]["peakMb"].as_u64(), Some(u64::from(profile.peak_mb)));
    assert!(profile.peak_mb > profile.memory_parts().app + profile.memory_parts().speech + profile.memory_parts().voice + profile.memory_parts().wake);
    // On this build, the specs FlowShip reads say the same as the build itself.
    assert_eq!(language_model_runs(&current_specs()), crate::llm::RUNS_HERE);
}

#[test]
fn windows_below_the_minimum_says_what_is_true_and_offers_nothing_that_will_not_run() {
    let dir = std::env::temp_dir().join("flowship-device-windows-small-test-empty");
    // The 4 GB PC below the minimum, and a 2 GB one that is short even for the speech model, the voices and the app.
    let four = rules::fixtures::below_minimum();
    let two = rules::Specs { memory_gb: 2, ..rules::fixtures::below_minimum() };
    for (specs, fits) in [(four, true), (two, false)] {
        let info = info_json(&specs, &Settings::default(), &dir, None, &[]);
        assert_eq!(info["languageModelRuns"], json!(false));
        assert_eq!(info["running"], Value::Null);
        for p in info["profiles"].as_array().unwrap().iter().chain([&info["current"]]) {
            // What runs on Windows fits in 4 GB in every choice, and in 2 GB in none: the screen says which (`fits`).
            assert_eq!(p["fits"], json!(fits), "{} GB: {p}", specs.memory_gb);
            assert_eq!(p["voice"], json!("phonon"));
            let missing: Vec<&str> = p["missing"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
            assert!(missing.iter().all(|id| !id.starts_with("qwen")), "{missing:?}");
            assert_eq!(p["longPeakMb"], p["peakMb"], "no very long text for a model that does not run");
            let mb = |id: rules::SpeechModel| u64::from(id.download_mb() + rules::VoiceEngine::Phonon.download_mb());
            assert_eq!(p["downloadMb"].as_u64(), Some(mb(rules::SpeechModel::ParakeetV2)), "only the speech model and the voices");
        }
        // Every function is still on: nothing is switched off for a small PC.
        for pref in rules::Preference::ALL {
            assert!(rules::profile(&specs, pref, rules::SpeechNeed::English).keeps_every_function(&specs, rules::SpeechNeed::English));
        }
    }
}

// ------------------------------------------ the workers follow the settings at the moment

#[test]
fn device_apply_the_workers_follow_the_settings_current_when_the_computer_has_been_read() {
    // The first read of the computer is slow. While it runs, the person chooses the lightest setting.
    let neo = mac("Apple A18 Pro", 8, 6);
    let before = with_preference(Preference::Quality);
    let after = with_preference(Preference::Battery);
    let current = Mutex::new(before.clone());
    let (specs, used, tuning, voice_idle) = tuning_at_the_moment(
        || {
            *current.lock().unwrap() = after.clone();
            neo.clone()
        },
        || current.lock().unwrap().clone(),
    );
    assert_eq!(specs, neo);
    assert_eq!(used.device.preference, Some(Preference::Battery), "the settings are read after the computer, so the change made meanwhile is not lost");
    assert_eq!((tuning, voice_idle), tuning_for(&neo, &after), "and the workers are told for them");
    assert_ne!(tuning_for(&neo, &before), tuning_for(&neo, &after), "the two settings really differ, so the check can fail");
}

#[test]
fn device_apply_a_change_of_choice_downloads_only_when_asked() {
    // A caller that forgets the flag cannot download: the pass starts only from a button that said how much.
    assert!(!starts_pass(None, 2), "no flag: never");
    assert!(!starts_pass(Some(false), 2));
    assert!(starts_pass(Some(true), 2), "the Download button");
    assert!(!starts_pass(Some(true), 0), "nothing missing: nothing to fetch");
}

// ------------------------------------------ a function turned off asks for nothing

#[test]
fn device_apply_polish_off_asks_for_no_language_model_before_a_choice_too() {
    // A 16 GB Mac after an update: no device choice saved yet, and the Polish model set to Off. The 2.5 GB model is for a
    // function the person turned off, so nothing asks for it: not the needs, not the pass, not the screen.
    let m6 = mac("Apple M6", 16, 12);
    let off = Settings { polish_model: "off".into(), ..fresh(&m6) };
    assert!(off.device.preference.is_none() && !off.polish_enabled());
    let profile = profile_on(&m6, &off);
    assert_eq!(needs(&profile, Some(&off)).language, None, "no choice yet, Polish off: no language model");
    let needed: Vec<&str> = deps::needed(&profile, &off, System::MacOs).iter().map(|(id, _)| *id).collect();
    assert!(!needed.contains(&crate::llm::QWEN3_4B) && !needed.contains(&crate::llm::QWEN3_1_7B), "{needed:?}");
    let empty = FakeModels::new("polish-off-unchosen", &[]);
    let info = info_json(&m6, &off, &empty.0, None, &[]);
    let missing: Vec<&str> = info["current"]["missing"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert!(!missing.contains(&crate::llm::QWEN3_4B), "{missing:?}");
    // The same Mac with Polish on still needs the Mac's own model, so the check can fail.
    let on = fresh(&m6);
    assert_eq!(needs(&profile_on(&m6, &on), Some(&on)).language, Some(crate::llm::QWEN3_4B));
    if crate::models::supported(crate::llm::QWEN3_4B) {
        assert!(deps::needed(&profile_on(&m6, &on), &on, System::MacOs).iter().any(|(id, _)| *id == crate::llm::QWEN3_4B));
    }
    // After a choice, Off asks for nothing either (as before).
    let chosen = Settings { device: settings::device::DeviceSettings { preference: Some(Preference::Balanced), ..off.device.clone() }, ..off.clone() };
    assert_eq!(needs(&profile_on(&m6, &chosen), Some(&chosen)).language, None);
}

// ------------------------------------- the setup's one pass lists what was chosen

/// What the pass's plan lists for these settings on a computer with nothing downloaded: the ids of its lines.
fn plan_ids(specs: &rules::Specs, s: &Settings, dir: &Path) -> Vec<String> {
    install::plan_json(s, specs, dir, None)["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn setup_pass_lists_exactly_what_the_person_chose_in_the_setup() {
    // Every computer and every choice of the This Mac (This PC) step, applied the way the step saves it: the pass's plan
    // lists the speech model of the person's language with its voice gate, the language model of that choice (where it
    // runs), and the Phonon voices only when that choice speaks with them. Nothing else, nothing missing.
    let empty = FakeModels::new("plan-lists-choice", &[]);
    let mut cases = 0;
    for (name, specs) in devices() {
        for pref in [Preference::Quality, Preference::Balanced, Preference::Battery] {
            let mut s = fresh(&specs);
            s.device.preference = Some(pref);
            let (next, _) = apply(&s, &context(&specs));
            let profile = profile_on(&specs, &next);
            let mut want: Vec<String> = Vec::new();
            if crate::models::supported(profile.speech.id()) {
                want.extend([profile.speech.id().to_string(), "silero-vad-v6.2".to_string()]);
            }
            if specs.system == System::MacOs && crate::models::supported(profile.language.id()) {
                want.push(profile.language.id().to_string());
            }
            if profile.voice == rules::VoiceEngine::Phonon && crate::models::supported(crate::voice::VOICE_MODEL_ID) {
                want.push(crate::voice::VOICE_MODEL_ID.to_string());
            }
            assert_eq!(plan_ids(&specs, &next, &empty.0), want, "{name}, {pref:?}");
            cases += 1;
        }
    }
    assert_eq!(cases, devices().len() * 3);
}

#[test]
fn setup_pass_a_mac_on_longest_battery_needs_no_phonon_and_ends_with_nothing_missing() {
    // Longest battery on a Mac speaks with the system voice, so the pass never asks for the Phonon voices, and once the
    // pass has put its files on the disk the plan has nothing missing: the setup marks nothing "needs attention".
    for (name, specs) in devices().into_iter().filter(|(_, s)| s.system == System::MacOs) {
        let mut s = fresh(&specs);
        s.device.preference = Some(Preference::Battery);
        let (next, _) = apply(&s, &context(&specs));
        assert_eq!(next.agent_voice, crate::voice::APPLE_VOICE, "{name}");
        let empty = FakeModels::new(&format!("battery-empty-{name}"), &[]);
        let before = plan_ids(&specs, &next, &empty.0);
        assert!(!before.iter().any(|id| id == crate::voice::VOICE_MODEL_ID), "{name}: {before:?}");
        let ids: Vec<&str> = deps::needed(&profile_on(&specs, &next), &next, specs.system).iter().map(|(id, _)| *id).collect();
        assert!(!ids.contains(&crate::voice::VOICE_MODEL_ID), "{name}: {ids:?}");
        let after = FakeModels::new(&format!("battery-after-{name}"), &ids);
        let plan = install::plan_json(&next, &specs, &after.0, None);
        assert!(plan["items"].as_array().unwrap().iter().all(|i| i["status"] == "installed"), "{name}: {plan}");
        assert_eq!(plan["totalBytes"], json!(0), "{name}");
    }
}
