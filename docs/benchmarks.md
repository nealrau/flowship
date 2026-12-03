# Speech benchmark (Stage 1 requirement: at most two models, delete the loser)

Machine: this build Mac (Apple Silicon, reported as "Apple M6", 16 GB, macOS 27.2.1), 2026-12-02.
Fixtures: `apps/desktop/engine/Tests/fixtures`, 8 English clips (3 to 8 s, 124 words) synthesized with macOS `say` at 16 kHz, plus one Spanish clip that was skipped (es-ES speech assets are not installed and were not downloaded). Synthetic speech is cleaner than a real microphone, so absolute error rates here are optimistic; the comparison between models is the useful part. Word error rate counts lowercase words with punctuation ignored.

| Model and runtime | WER | Stop to text (mean, max) | Memory | Disk | Context biasing |
|---|---|---|---|---|---|
| Apple on-device speech, hybrid Speech plus Dictation transcribers, contextual strings on (FlowShip default) | 8.9% to 9.7% | 89 ms, 223 ms | outside the app (system service) | 0 MB, already installed | yes (DictationTranscriber honors contextual strings) |
| Apple SpeechTranscriber alone, no context | 17.7% | about 70 ms | outside the app | 0 MB | no (ignores contextual strings) |
| Apple DictationTranscriber alone, no context | 16.1% | about 95 ms | outside the app | 0 MB | yes |
| Parakeet TDT 0.6B v3 Q4_K_M via transcribe.cpp (Metal), no context | 11.3% | 90 ms, 502 ms (first run warms Metal) | 278 MB peak RSS in process | 485 MB download | no |

Sources: Apple rows from `apps/desktop/engine/BENCHMARK.md` (`flowship-engine bench`); Parakeet row from `cargo run -p flowship --example asr_bench -- <model> apps/desktop/engine/Tests/fixtures` (example in `apps/desktop/src-tauri/examples/asr_bench.rs`).

## Decision

Apple's on-device speech stays the default on macOS: with contextual strings it is the most accurate on names (Ashlee, Priya, Siobhan), it costs no download, and it does not hold model weights in FlowShip's memory. Parakeet without context is better than Apple without context, so it remains the open engine for Windows, for Macs without Apple's speech assets, and for anyone who prefers open weights; FlowShip's Smart mode names-from-context step also corrects some of its name spellings after recognition.

Per the brief, the losing download was deleted from `~/Library/Application Support/FlowShip/models` after this run. The download code, its pinned URL, size, and SHA-256 stay, so the model downloads again on first use if chosen.

# Phonon 31M voices (spoken Agent replies, D70)

Machine: the same Mac (Apple M6, 12 cores, 16 GB, macOS 27.2.1), 2026-12-02, while other builds were running (load average 8 to 14), so treat these as conservative. Build: dev profile with the voice runtime crates (`ptts` 0.8.0, `xn` 0.2.15 and its gemm crates) at opt-level 3, the same as release. CPU only, q8_0 weights (`model.q8.gguf`), the five stock voices from `gradium/phonon-voices`, all pinned in `apps/desktop/src-tauri/src/models.rs` (66 MB in all, every file checked against its SHA-256 after download).

| Measure | Result |
|---|---|
| Model load (config, weights, tokenizer, five voices) | 21 to 72 ms |
| Time to first audio from the model, a voice's first reply | 23 to 57 ms (includes conditioning on the voice once) |
| Time to first audio from the model, later replies | 9 to 27 ms |
| Real-time factor (time to make the audio / its length) | 0.085 to 0.130 (a 6.9 s reply is made in 0.6 to 0.9 s) |
| Speaking rate at pace 1 | 14.2 to 16.1 characters per second (FlowShip's caption estimate uses 15) |
| End to end in FlowShip's path, helper just started, model not loaded | 240 to 480 ms from the request to sound playing (two runs) |
| End to end, warm | 75 to 105 ms from the request to sound playing |
| Stop (as Esc does it) | `voiceStopped` within a few ms; generation stops at its next piece of audio |
| Memory, resident, model inside FlowShip (first version) | 135 MB once loaded; about 290 MB after the first reply, 345 MB after a second; each further voice used adds 45 to 100 MB (580 MB peak with all five). None of it came back (see below) |

How it was measured, all for real on this Mac:

- `cargo test -p flowship-voice phonon_benchmark -- --ignored --nocapture` (it lived in the app crate then) with `FLOWSHIP_PHONON_DIR` set to the downloaded model folder: two replies in each of the five voices (the ad blocker plan line and the preview line), timing the first piece of audio and the whole reply, and checking the audio is not silent.
- Intelligibility: the same run wrote WAV files (`FLOWSHIP_PHONON_WAV_DIR`), and `flowship-engine selftest` (Apple's on-device recognizer) transcribed five of them word for word, except "Flow" heard as "Flo".
- Tokenizer: FlowShip reads Phonon's tokenizer.json itself (SentencePiece Unigram with byte fallback) instead of pulling in the `tokenizers` crate. `unigram::tests::matches_hugging_face_on_the_real_tokenizer` (now in `crates/flowship-voice`) matches Hugging Face `tokenizers` 0.22.2 on seven cases, including byte fallback (Chinese, emoji), accents, repeated spaces, and the empty string.
- End to end: `cargo test -p flowship phonon_plays_through_the_helper -- --ignored --nocapture` with `FLOWSHIP_ENGINE_PATH` set to a built `flowship-engine`. It starts the real helper, streams a reply through `voice.begin` and `voice.chunk`, plays it on the default output, follows the caption estimate (19 moves, always forward), then plays a second reply at pace 1.2 and stops it 1.5 s in.
- Memory: `phonon_memory` (resident size from `ps`) and `/usr/bin/time -l`.

## Giving the memory back (D73)

Target: within about two minutes of the last spoken reply, FlowShip's resident memory is back within about 30 MB of where it was before Flow spoke, and the next reply is not noticeably slower than the cold numbers above. Measured the same day on the same Mac, under heavier load (load average 7 to 35).

**Inside FlowShip's process (the first version): nothing came back.** `phonon_memory`, resident size of the test process:

| Step | Default build | xn's packed-weight cache off (`GEMM_PACKED_LHS_CACHE_MB=0`) |
|---|---|---|
| Before loading | 10 MB | 10 MB |
| Model loaded | 135 MB | 134 MB |
| After two replies (one voice) | 364 MB | 283 MB |
| Model dropped | 364 MB | 283 MB |
| After `malloc_zone_pressure_relief(NULL, 0)` | 364 MB (0 MB released) | 283 MB (0 MB released) |
| Loaded again, one reply | 418 MB | 287 MB |

The allocator had nothing free to return, so the memory is still held: xn keeps packed copies of weights per thread in its permanent worker pool, never evicts them, and lets them grow to 256 MB (in a separate worker, ten replies in one voice took it from about 300 MB to 570 to 600 MB), and the rest stays allocated in the runtime. xn has no call to clear another thread's copies, so the cheap route could not meet the target.

**In the `flowship-voice` worker process (now):** FlowShip starts the worker on the first Phonon reply, streams the audio from it, and closes it 90 s after the last reply. The worker caps xn's packed-weight cache at 32 MB.

| Measure | Result |
|---|---|
| FlowShip (the app process) before any speech | 11 MB |
| After 4 replies in 3 voices | app 13 MB; worker 315 to 336 MB |
| After the idle close (3 s in the test; 90 s in the app) | worker process gone; app 13 MB, 2 MB above where it started (every run) |
| Worker memory over 10 replies in one voice, by cache budget | 541 to 596 MB with xn's default 256 MB; 344 MB at 32 MB; 317 MB with the cache off. Speed differences between budgets were within the noise of this loaded machine (median real-time factor 0.11 to 0.18) |
| Next reply after the worker closed: request to first audio from the worker (start, load, first piece) | 66 to 204 ms (three runs; 66 and 71 ms in two) |
| Next reply after the worker closed, end to end to sound playing | 76 to 85 ms (a warm reply: 75 to 105 ms) |
| First reply of a session (first start of the worker binary) | 131 to 187 ms to first audio; 194 to 314 ms to sound playing, inside the earlier cold range of 240 to 480 ms |
| The worker built with the release profile | 2.7 MB binary; model loaded 34 ms after the request; a 6.9 s reply made in 0.38 to 0.45 s; 322 MB after three replies in two voices |

How: `cargo test -p flowship phonon_memory -- --ignored --nocapture` (app and worker resident size from `ps`, idle close shortened to 3 s) and `phonon_plays_through_the_helper` (the real Swift helper, playback, the caption, a stop, the idle close, and a reply after it), with `FLOWSHIP_PHONON_DIR` and `FLOWSHIP_ENGINE_PATH` set. The worker is a dev build with the runtime crates at opt-level 3, as above.

Getting the runtime: static.crates.io resolved to a blocked address for most of the session. `cargo fetch` was retried and succeeded on the 29th attempt; nothing was fetched through a mirror. `ptts` is built with default features off (no `hf`, no `hub`): FlowShip downloads and verifies the files itself, and tokenizes with its own reader.
