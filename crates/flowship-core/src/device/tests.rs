use super::*;

use fixtures::{below_minimum, devices as fixtures, mac, windows};

const NEEDS: [SpeechNeed; 3] = [SpeechNeed::English, SpeechNeed::European, SpeechNeed::Other];

#[test]
fn every_function_works_on_every_device_and_preference() {
    for (name, specs) in fixtures().into_iter().chain([("below the minimum", below_minimum())]) {
        for pref in Preference::ALL {
            for need in NEEDS {
                let p = profile(&specs, pref, need);
                let working = p.functions(&specs, need);
                assert_eq!(working.iter().map(|(f, _)| *f).collect::<Vec<_>>(), Function::ALL.to_vec());
                assert!(p.keeps_every_function(&specs, need), "{name}, {pref:?}, {need:?}: {working:?}");
                assert!(p.speech.covers(need), "{name}: the speech model understands the language");
                assert!(p.voice.exists_on(specs.system), "{name}: the voice exists on the system");
                assert!(p.language.base_mb() + p.speech.loaded_mb() < specs.memory_mb(), "{name}: the weights fit in memory");
            }
        }
    }
}

#[test]
fn the_functions_check_can_fail() {
    let specs = mac("Apple M6", 16, 12, Power::Plugged);
    let good = profile(&specs, Preference::Balanced, SpeechNeed::English);
    // A speech model that does not cover the language.
    assert!(!Profile { speech: SpeechModel::ParakeetV2, ..good.clone() }.keeps_every_function(&specs, SpeechNeed::Other));
    assert!(Profile { speech: SpeechModel::WhisperTurbo, ..good.clone() }.keeps_every_function(&specs, SpeechNeed::Other));
    // A voice that the system does not have.
    let win = windows(16, 8, Graphics::Dedicated, 12);
    assert!(!Profile { voice: VoiceEngine::System, ..good.clone() }.keeps_every_function(&win, SpeechNeed::English));
    // Weights that do not fit.
    let small = Specs { memory_gb: 2, ..specs.clone() };
    assert!(!good.keeps_every_function(&small, SpeechNeed::English));
    // A listener that is off, no Buddies, a context too small for the polish instructions, a worker that closes at once.
    assert!(!Profile { wake: WakeListening::Off, ..good.clone() }.keeps_every_function(&specs, SpeechNeed::English));
    assert!(!Profile { buddy_limit: 0, ..good.clone() }.keeps_every_function(&specs, SpeechNeed::English));
    assert!(!Profile { context_start: 512, ..good.clone() }.keeps_every_function(&specs, SpeechNeed::English));
    assert!(!Profile { language_idle: Duration::ZERO, ..good.clone() }.keeps_every_function(&specs, SpeechNeed::English));
    assert!(good.keeps_every_function(&specs, SpeechNeed::English));
}

#[test]
fn the_memory_is_counted_part_by_part_with_the_second_context() {
    // Fixed numbers, worked by hand (MB): app 400, speech v2 629 (174 measured + 455 weights), voice worker 340 (D73),
    // wake 30; the large model 2,382 + 130 (D86) and its contexts at 158 KB per token (D86), the small one 1,056 + 130 and 123 KB.
    let m3 = mac("Apple M3", 16, 8, Power::Plugged);
    let balanced = profile(&m3, Preference::Balanced, SpeechNeed::English);
    assert_eq!(balanced.language, LanguageModel::Qwen3Large);
    assert_eq!((balanced.context_max, balanced.request_max, balanced.release_kept), (4_096, 12_288, false));
    let p = balanced.memory_parts();
    assert_eq!((p.app, p.speech, p.language, p.voice, p.wake), (400, 629, 2_512, 340, 30));
    assert_eq!(p.kept, 632, "4,096 tokens at 158 KB");
    assert_eq!(p.request, 1_896, "a request of 12,288 tokens at 158 KB, on top of the kept context");
    assert_eq!(balanced.peak_mb, 6_439);
    assert_eq!(balanced.budget_mb, 6_553, "two fifths of 16 GB");
    // A request over 12,288 tokens is not refused: the kept context goes first, and the request runs alone, up to 16,384.
    assert_eq!(balanced.long_peak_mb, 400 + 629 + 2_512 + 2_528 + 340 + 30, "16,384 tokens at 158 KB, with the kept context let go");
    assert_eq!(balanced.long_peak_mb, 6_439, "the same room as the kept context and a request of 12,288 tokens: 4,096 and 12,288 make 16,384");
    assert_eq!(balanced.long_budget_mb, 9_830, "three fifths of 16 GB");
    assert_eq!(balanced.request_mb(12_288), balanced.peak_mb, "a request at the limit runs beside the kept context");
    assert_eq!(balanced.request_mb(13_000), 400 + 629 + 2_512 + 2_005 + 340 + 30, "above it, alone, in a context of its own size: 13,000 tokens at 158 KB");
    // Quality has room for the worker's own limit beside the kept context.
    let quality = profile(&m3, Preference::Quality, SpeechNeed::English);
    assert_eq!(quality.request_max, 16_384);
    assert_eq!((quality.peak_mb, quality.budget_mb), (7_071, 8_192));
    assert_eq!(quality.long_peak_mb, 6_439, "nothing is over its limit, so this is only the figure for a request let go of the kept context");
    // On a light device the kept context is let go while a request runs, so the two share the room of the larger.
    let neo = mac("Apple A18 Pro", 8, 6, Power::Battery);
    let light = profile(&neo, Preference::Balanced, SpeechNeed::English);
    assert!(light.release_kept);
    let p = light.memory_parts();
    assert_eq!((p.language, p.kept, p.request), (1_186, 492, 0), "4,096 tokens at 123 KB, the larger of 3,072 and 4,096");
    assert_eq!((light.peak_mb, light.budget_mb), (3_077, 3_276));
    // And its longest request: 16,384 tokens at 123 KB is 1,968 MB, alone.
    assert_eq!((light.long_peak_mb, light.long_budget_mb), (400 + 629 + 1_186 + 1_968 + 340 + 30, 4_915));
    assert_eq!(light.request_mb(4_096), light.peak_mb);
    assert_eq!(light.request_mb(9_000), 400 + 629 + 1_186 + 1_081 + 340 + 30, "9,000 tokens at 123 KB");
    assert_eq!((light.budget_for(4_096), light.budget_for(4_097)), (3_276, 4_915));
}

#[test]
fn every_device_fits_its_budget_with_a_request_of_the_largest_size_running() {
    // Fixed numbers, in MB: (device, preference, peak, budget, long peak, long budget). The peak is a request of the
    // profile's limit beside the kept context; the long peak a request of 16,384 tokens alone. Worked from the parts
    // above; a change to a figure or a rule has to change this table, which is the point.
    let table: [(usize, Preference, u32, u32, u32, u32); 30] = [
        (0, Preference::Quality, 4_061, 4_096, 4_553, 4_915),
        (0, Preference::Balanced, 3_077, 3_276, 4_553, 4_915),
        (0, Preference::Battery, 2_737, 2_867, 4_213, 4_915),
        (1, Preference::Quality, 4_061, 4_096, 4_553, 4_915),
        (1, Preference::Balanced, 3_077, 3_276, 4_553, 4_915),
        (1, Preference::Battery, 2_737, 2_867, 4_213, 4_915),
        (2, Preference::Quality, 7_071, 8_192, 6_439, 9_830),
        (2, Preference::Balanced, 6_439, 6_553, 6_439, 9_830),
        (2, Preference::Battery, 4_213, 5_734, 4_213, 9_830),
        (3, Preference::Quality, 7_071, 8_192, 6_439, 9_830),
        (3, Preference::Balanced, 6_439, 6_553, 6_439, 9_830),
        (3, Preference::Battery, 4_213, 5_734, 4_213, 9_830),
        (4, Preference::Quality, 4_061, 4_096, 4_553, 4_915),
        (4, Preference::Balanced, 3_077, 3_276, 4_553, 4_915),
        (4, Preference::Battery, 2_831, 2_867, 4_553, 4_915),
        (5, Preference::Quality, 7_071, 16_384, 6_439, 19_660),
        (5, Preference::Balanced, 7_071, 13_107, 6_439, 19_660),
        (5, Preference::Battery, 4_553, 11_468, 4_553, 19_660),
        (6, Preference::Quality, 5_807, 6_144, 6_439, 7_372),
        (6, Preference::Balanced, 4_859, 4_915, 6_439, 7_372),
        (6, Preference::Battery, 4_213, 4_300, 4_213, 7_372),
        (7, Preference::Quality, 7_071, 8_192, 6_439, 9_830),
        (7, Preference::Balanced, 6_439, 6_553, 6_439, 9_830),
        (7, Preference::Battery, 4_213, 5_734, 4_213, 9_830),
        (8, Preference::Quality, 5_045, 8_192, 4_553, 9_830),
        (8, Preference::Balanced, 5_045, 6_553, 4_553, 9_830),
        (8, Preference::Battery, 4_553, 5_734, 4_553, 9_830),
        (9, Preference::Quality, 5_045, 8_192, 4_553, 9_830),
        (9, Preference::Balanced, 5_045, 6_553, 4_553, 9_830),
        (9, Preference::Battery, 4_553, 5_734, 4_553, 9_830),
    ];
    let all = fixtures();
    for (index, pref, peak, budget, long_peak, long_budget) in table {
        let (name, specs) = &all[index];
        let p = profile(specs, pref, SpeechNeed::English);
        assert_eq!((p.peak_mb, p.budget_mb, p.long_peak_mb, p.long_budget_mb), (peak, budget, long_peak, long_budget), "{name}, {pref:?}");
        assert!(peak <= budget && long_peak <= long_budget, "{name}, {pref:?}: the table itself stays inside both budgets");
        assert!(p.fits, "{name}, {pref:?}");
    }
    // Every supported device, every choice: the memory with a request of each size, up to the worker's limit, is inside the
    // share that size is held to (the share for the moment a long request runs alone is larger).
    for (name, specs) in &all {
        for pref in Preference::ALL {
            let p = profile(specs, pref, SpeechNeed::English);
            for tokens in [1_024, 2_048, p.request_max, p.request_max + 1, 8_192, 12_288, MAX_REQUEST_TOKENS] {
                assert!(p.request_mb(tokens) <= p.budget_for(tokens), "{name}, {pref:?}: a request of {tokens} tokens takes {} MB, over {} MB", p.request_mb(tokens), p.budget_for(tokens));
            }
        }
    }
}

#[test]
fn a_profile_that_does_not_fit_says_so_and_still_keeps_every_function() {
    // Below the 8 GB FlowShip is built for, the models do not fit the shares, and the profile does not pretend they do.
    let t = below_minimum();
    for pref in Preference::ALL {
        let p = profile(&t, pref, SpeechNeed::English);
        assert!(!p.fits, "{pref:?}: 4 GB cannot hold the models within the budget, and the profile does not pretend it can");
        assert_eq!(p.language, LanguageModel::Qwen3Small);
        assert_eq!((p.context_start, p.context_max), (MIN_CONTEXT_TOKENS, 2_048));
        assert!(p.long_peak_mb > p.long_budget_mb, "{pref:?}: the long request is what does not fit");
        assert!(p.keeps_every_function(&t, SpeechNeed::English), "{pref:?}");
    }
    // Every supported device fits, in both shares.
    for (name, specs) in fixtures() {
        for pref in Preference::ALL {
            assert!(profile(&specs, pref, SpeechNeed::English).fits, "{name}, {pref:?}");
        }
    }
}

#[test]
fn before_the_user_chooses_everything_is_as_it_was_before_the_setup() {
    for (name, specs) in fixtures() {
        let p = unchosen(&specs, SpeechNeed::English);
        assert!(!p.chosen, "{name}");
        // D86's kept context, D80's five minutes and model by memory, D73's 90 seconds.
        assert_eq!((p.context_start, p.context_max, p.request_max, p.release_kept), (2_048, 4_096, 16_384, false), "{name}");
        assert_eq!((p.language_idle, p.voice_idle), (Duration::from_secs(300), Duration::from_secs(90)), "{name}");
        assert_eq!(p.language, language_model_by_memory(&specs), "{name}");
        assert_eq!((p.voice, p.animation, p.wake, p.buddy_limit), (VoiceEngine::Phonon, Animation::Full, WakeListening::Continuous, 3), "{name}");
        assert!(p.warm_language_at_launch && p.warm_speech_at_launch, "{name}");
    }
    // The 8 GB Macs keep the small model and the old numbers.
    let neo = mac("Apple A18 Pro", 8, 6, Power::Battery);
    assert_eq!(unchosen(&neo, SpeechNeed::English).language, LanguageModel::Qwen3Small);
    assert_eq!(unchosen(&mac("Apple M6", 0, 12, Power::Plugged), SpeechNeed::English).language, LanguageModel::Qwen3Large, "D80: unknown memory gets the better model");
}

#[test]
fn eight_gigabytes_runs_the_small_model_with_a_smaller_cache_and_a_gated_listener() {
    let all = fixtures();
    let big = profile(&all[2].1, Preference::Balanced, SpeechNeed::English);
    for index in [0, 1] {
        for pref in Preference::ALL {
            let p = profile(&all[index].1, pref, SpeechNeed::English);
            assert_eq!(p.language, LanguageModel::Qwen3Small, "{pref:?}");
            assert!(p.context_max < big.context_max && p.context_start < big.context_start, "{pref:?}: a smaller prompt cache");
            assert_eq!(p.wake, WakeListening::Gated, "{pref:?}");
            assert!(p.language_idle <= Duration::from_secs(180), "{pref:?}: the model closes sooner");
        }
    }
}

#[test]
fn the_large_model_needs_memory_graphics_that_hold_it_and_not_the_battery_choice() {
    for (name, specs) in fixtures() {
        let large_ok = !specs.is_small() && specs.gpu_runs_large_model();
        for pref in [Preference::Quality, Preference::Balanced] {
            let expected = if large_ok { LanguageModel::Qwen3Large } else { LanguageModel::Qwen3Small };
            assert_eq!(profile(&specs, pref, SpeechNeed::English).language, expected, "{name}, {pref:?}");
        }
        assert_eq!(profile(&specs, Preference::Battery, SpeechNeed::English).language, LanguageModel::Qwen3Small, "{name}");
    }
}

#[test]
fn graphics_decide_what_runs_on_them() {
    let all = fixtures();
    // Integrated graphics and no adapter at all: the processor does the work.
    for index in [4, 8] {
        let p = profile(&all[index].1, Preference::Balanced, SpeechNeed::English);
        assert!(p.processor_only, "{}", all[index].0);
        assert_eq!(p.animation, Animation::Reduced);
        assert_eq!(p.wake, WakeListening::Gated);
        assert_eq!(p.language, LanguageModel::Qwen3Small);
    }
    // A 2 GB card runs the small model on the graphics but not the large one.
    let card = &all[9].1;
    assert!(card.gpu_runs_small_model() && !card.gpu_runs_large_model());
    let p = profile(card, Preference::Quality, SpeechNeed::English);
    assert_eq!(p.language, LanguageModel::Qwen3Small);
    assert!(!p.processor_only);
    // The system voice is not wired on Windows, so the voice stays Phonon there.
    assert_eq!(profile(card, Preference::Battery, SpeechNeed::English).voice, VoiceEngine::Phonon);
    // Unknown video memory does not count against a card.
    assert!(windows(16, 8, Graphics::Dedicated, 0).gpu_runs_large_model());
    assert!(!windows(16, 8, Graphics::Dedicated, 3).gpu_runs_large_model());
}

#[test]
fn the_lighter_the_preference_the_lighter_the_profile() {
    for (name, specs) in fixtures().into_iter().take(6) {
        let q = profile(&specs, Preference::Quality, SpeechNeed::English);
        let b = profile(&specs, Preference::Balanced, SpeechNeed::English);
        let l = profile(&specs, Preference::Battery, SpeechNeed::English);
        assert!(q.language_idle >= b.language_idle && b.language_idle >= l.language_idle, "{name}");
        assert!(q.voice_idle >= b.voice_idle && b.voice_idle >= l.voice_idle, "{name}");
        assert!(q.buddy_limit >= b.buddy_limit && b.buddy_limit >= l.buddy_limit, "{name}");
        assert!(q.download_mb >= l.download_mb, "{name}");
        assert!(q.request_max >= b.request_max, "{name}");
        assert!(!l.warm_language_at_launch && q.warm_language_at_launch && b.warm_language_at_launch, "{name}");
        assert!(l.warm_speech_at_launch, "{name}: the first dictation is never slow");
        assert_eq!(l.speech_idle, None, "{name}: D74, the speech model stays loaded");
        assert_eq!(l.animation, Animation::Reduced, "{name}");
    }
}

#[test]
fn battery_on_a_mac_speaks_with_the_system_voice() {
    let all = fixtures();
    let m6 = &all[3].1;
    assert_eq!(profile(m6, Preference::Battery, SpeechNeed::English).voice, VoiceEngine::System);
    assert_eq!(profile(m6, Preference::Balanced, SpeechNeed::English).voice, VoiceEngine::Phonon);
    assert_eq!(profile(m6, Preference::Quality, SpeechNeed::English).voice, VoiceEngine::Phonon);
}

#[test]
fn the_speech_model_follows_the_language() {
    assert_eq!(speech_model_for(SpeechNeed::English).id(), "parakeet-tdt-0.6b-v2");
    assert_eq!(speech_model_for(SpeechNeed::European).id(), "parakeet-tdt-0.6b-v3");
    assert_eq!(speech_model_for(SpeechNeed::Other).id(), "whisper-large-v3-turbo");
    for model in [SpeechModel::ParakeetV2, SpeechModel::ParakeetV3, SpeechModel::WhisperTurbo] {
        assert_eq!(SpeechModel::from_id(model.id()), Some(model));
        assert_eq!(speech_model_for(model.need()), model);
    }
    assert!(!SpeechModel::ParakeetV2.covers(SpeechNeed::European) && SpeechModel::ParakeetV3.covers(SpeechNeed::English));
}

#[test]
fn little_free_disk_picks_the_smaller_downloads() {
    let mut m6 = mac("Apple M6", 16, 12, Power::Plugged);
    m6.free_disk_gb = 4;
    let p = profile(&m6, Preference::Balanced, SpeechNeed::English);
    assert_eq!(p.language, LanguageModel::Qwen3Small, "2.9 GB of downloads plus 2 GB left free do not fit in 4 GB");
    assert!(p.keeps_every_function(&m6, SpeechNeed::English));
    m6.free_disk_gb = 0;
    assert_eq!(profile(&m6, Preference::Balanced, SpeechNeed::English).language, LanguageModel::Qwen3Large, "unknown disk space does not count against the large model");
}

#[test]
fn unknown_memory_is_treated_like_sixteen_gigabytes() {
    let specs = mac("Apple M6", 0, 12, Power::Plugged);
    assert_eq!(specs.memory_mb(), 16_384);
    assert_eq!(profile(&specs, Preference::Balanced, SpeechNeed::English).language, LanguageModel::Qwen3Large, "D80");
}

#[test]
fn the_recommendation_follows_the_device() {
    let f = fixtures();
    assert_eq!(recommended_preference(&f[0].1), Preference::Balanced);
    assert_eq!(recommended_preference(&f[3].1), Preference::Balanced);
    assert_eq!(recommended_preference(&f[4].1), Preference::Battery);
    assert_eq!(recommended_preference(&f[5].1), Preference::Quality);
    assert_eq!(recommended_preference(&f[8].1), Preference::Battery);
}

#[test]
fn preference_ids_round_trip() {
    for p in Preference::ALL {
        assert_eq!(Preference::from_id(p.id()), Some(p));
    }
    assert_eq!(Preference::from_id("turbo"), None);
}

#[test]
fn graphics_adapters_are_sorted_into_the_four_kinds() {
    assert_eq!(Graphics::from_adapters(&["NVIDIA GeForce RTX 4060 Laptop GPU"]), Graphics::Dedicated);
    assert_eq!(Graphics::from_adapters(&["Intel(R) UHD Graphics", "NVIDIA GeForce GTX 1650"]), Graphics::Dedicated);
    assert_eq!(Graphics::from_adapters(&["AMD Radeon RX 7600"]), Graphics::Dedicated);
    assert_eq!(Graphics::from_adapters(&["AMD Radeon RX 6600 XT"]), Graphics::Dedicated);
    assert_eq!(Graphics::from_adapters(&["AMD Radeon RX Vega 10 Graphics"]), Graphics::Integrated, "a Vega chip built into the processor");
    assert_eq!(Graphics::from_adapters(&["AMD Radeon(TM) RX Vega 11 Graphics"]), Graphics::Integrated);
    assert_eq!(Graphics::from_adapters(&["AMD Radeon 780M Graphics"]), Graphics::Integrated);
    assert_eq!(Graphics::from_adapters(&["Intel(R) Arc(TM) A770 Graphics"]), Graphics::Dedicated);
    assert_eq!(Graphics::from_adapters(&["Intel(R) Arc(TM) Graphics"]), Graphics::Integrated);
    assert_eq!(Graphics::from_adapters(&["Intel(R) Iris(R) Xe Graphics"]), Graphics::Integrated);
    assert_eq!(Graphics::from_adapters(&["AMD Radeon(TM) Graphics"]), Graphics::Integrated);
    assert_eq!(Graphics::from_adapters(&["Microsoft Basic Render Driver"]), Graphics::None);
    assert_eq!(Graphics::from_adapters(&[]), Graphics::None);
    assert!(Graphics::Apple.runs_models() && Graphics::Dedicated.runs_models());
    assert!(!Graphics::Integrated.runs_models() && !Graphics::None.runs_models());
}

#[test]
fn the_power_source_is_read_from_both_systems() {
    assert_eq!(Power::from_pmset("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1) 87%; discharging"), Power::Battery);
    assert_eq!(Power::from_pmset("Now drawing from 'AC Power'\n -InternalBattery-0 (id=1) 100%; charged"), Power::Plugged);
    assert_eq!(Power::from_pmset(""), Power::Unknown);
    assert_eq!(Power::from_line_status("Online\r\n"), Power::Plugged);
    assert_eq!(Power::from_line_status("Offline"), Power::Battery);
    assert_eq!(Power::from_line_status("Unknown"), Power::Unknown);
}

#[test]
fn the_fixtures_table() {
    // Prints the table the summary quotes: cargo test -p flowship-core device::tests::the_fixtures_table -- --nocapture
    for (name, specs) in fixtures() {
        for pref in Preference::ALL {
            let p = profile(&specs, pref, SpeechNeed::English);
            println!(
                "{name} | {} | {} | {} ctx {}/{} req {} | {:?} | warm llm {} | idle {}s/{}s | {:?} | {:?} | buddies {} | {} MB of {} MB | long {} MB of {} MB | {} MB down",
                pref.id(),
                p.speech.id(),
                p.language.id(),
                p.context_start,
                p.context_max,
                p.request_max,
                p.voice,
                p.warm_language_at_launch,
                p.language_idle.as_secs(),
                p.voice_idle.as_secs(),
                p.wake,
                p.animation,
                p.buddy_limit,
                p.peak_mb,
                p.budget_mb,
                p.long_peak_mb,
                p.long_budget_mb,
                p.download_mb
            );
        }
    }
}

#[test]
fn device_downloads_each_profile_names_what_it_fetches_and_never_the_language_model_on_windows() {
    for (name, specs) in fixtures() {
        for pref in Preference::ALL {
            for need in NEEDS {
                let p = profile(&specs, pref, need);
                let ids: Vec<&str> = p.downloads(specs.system).iter().map(|(id, _)| *id).collect();
                assert_eq!(ids[0], speech_model_for(need).id(), "{name} {pref:?}: the speech model for the language comes first");
                // Flow's language model runs on macOS only for now: the list must not name it on Windows.
                let language = ids.contains(&p.language.id());
                assert_eq!(language, specs.system == System::MacOs, "{name} {pref:?}");
                // The Phonon voices are fetched exactly when they are the voice.
                assert_eq!(ids.contains(&VOICE_MODEL_ID), p.voice == VoiceEngine::Phonon, "{name} {pref:?}");
            }
        }
    }
}

#[test]
fn device_downloads_a_function_waits_while_its_download_is_missing_and_none_does_after() {
    let (_, neo) = fixtures().into_iter().next().unwrap();
    let p = profile(&neo, Preference::Balanced, SpeechNeed::English);
    // Nothing on the disk: dictation, the wake word (it listens with the dictation model) and the on-device model wait.
    let none = p.functions_with(&neo, SpeechNeed::English, &|_| false);
    for (function, on) in none {
        let downloads = p.downloads(neo.system);
        let waits =
            matches!(function, Function::Dictation | Function::WakeWord | Function::OnDeviceModel) || (function == Function::SpokenReplies && downloads.iter().any(|(id, _)| *id == VOICE_MODEL_ID));
        assert_eq!(on, !waits, "{function:?}");
    }
    // Everything the profile downloads is there: every function works, the same as `functions`.
    for (name, specs) in fixtures() {
        for pref in Preference::ALL {
            let p = profile(&specs, pref, SpeechNeed::English);
            let have: Vec<&str> = p.downloads(specs.system).iter().map(|(id, _)| *id).collect();
            assert_eq!(p.functions_with(&specs, SpeechNeed::English, &|id| have.contains(&id)), p.functions(&specs, SpeechNeed::English), "{name} {pref:?}");
            assert!(p.functions_with(&specs, SpeechNeed::English, &|id| have.contains(&id)).iter().all(|(_, on)| *on), "{name} {pref:?}");
        }
    }
}
