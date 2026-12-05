# Open speech models (D74)

Machine: this build Mac (Apple M6, 16 GB, macOS 27.2.1), 2026-12-02. Other agents were running builds and headless browsers the whole time; the load average is given with each run (the machine has 12 cores). Treat the latency figures as conservative and the accuracy figures as exact.

Models, all pinned in `apps/desktop/src-tauri/src/models.rs` (repository revision, size, SHA-256, checked after download) and run by transcribe-cpp 0.5.2 with Metal (`backend MTL0`):

| Model | File | Size | Languages | License |
|---|---|---|---|---|
| NVIDIA Parakeet TDT 0.6B v2 (Sounder) | `parakeet-tdt-0.6b-v2-Q4_K_M.gguf` from handy-computer/parakeet-tdt-0.6b-v2-gguf at 58239cf6 | 475,491,840 bytes | English | CC-BY-4.0 |
| NVIDIA Parakeet TDT 0.6B v3 (Sounder Europe) | `parakeet-tdt-0.6b-v3-Q4_K_M.gguf` from handy-computer/parakeet-tdt-0.6b-v3-gguf at d8d8c32c | 485,425,504 bytes | 25 European languages | CC-BY-4.0 |
| OpenAI Whisper large-v3-turbo (Sounder World) | `whisper-large-v3-turbo-Q4_K_M.gguf` from handy-computer/whisper-large-v3-turbo-gguf at 18ada752 | 536,069,696 bytes | about 100 | MIT |
| Silero VAD v6.2 (the gate) | `silero-vad-v6.2-F32.gguf` from handy-computer/silero-vad-v6.2-gguf at a9b2d61c | 1,241,056 bytes | any | MIT |

Q4_K_M was chosen for all three: the converter's own LibriSpeech test-clean figures put it within 0.03 WER points of Q8_0 (v2 1.72% against 1.69%; Whisper turbo 2.04% against 2.01%) at about two thirds of the size.

How: `cargo run -p flowship --example asr_bench -- <model.gguf> <fixtures dir> --vad <silero.gguf> [--warmup] [--unload]` (`apps/desktop/src-tauri/examples/asr_bench.rs`), one process per model, and the ignored test `open_model_key_release_to_text` in `speech.rs` for the app's own path. Scoring is the engine's: lowercase words, punctuation ignored, number style counted ("3" against "three" is an error); the second figure in brackets ignores number style (zero to twenty written as digits on both sides). With context, each clip's `.context` terms (the names it says plus five distractors) go to the model as vocabulary, the way FlowShip passes names from context and dictionary terms.

## Accuracy

Two sets: the eight English fixtures in `apps/desktop/engine/Tests/fixtures` (124 words, synthetic `say` speech) and, because 124 words cannot separate two models this close, 30 more dictation sentences in seven English voices from five regions (338 words, 114.6 s), made by `apps/desktop/engine/Tests/make-extra-fixtures.sh` (the audio is not kept in the repository).

| Errors (WER) | Parakeet v2 | Parakeet v3 | Whisper turbo |
|---|---|---|---|
| Fixtures, no context | 17 of 124 (13.7%) [14] | 14 (11.3%) [14] | 13 (10.5%) [10] |
| Fixtures, with context | 14 (11.3%) [11] | 12 (9.7%) [12] | 10 (8.1%) [7] |
| 30 more sentences, no context | 6 of 338 (1.8%) [4] | 9 (2.7%) [7] | not run |
| 30 more sentences, with context | 6 (1.8%) [4] | 5 (1.5%) [3] | not run |
| Both sets, no context | 23 of 462 (5.0%) [18] | 23 (5.0%) [21] | |
| Both sets, with context | 20 (4.3%) [15] | 17 (3.7%) [15] | |
| Spanish fixture (es) | not supported (English only) | 0 of 11 | 0 of 11 |

Where they differ: v2 writes small numbers as digits ("3, actually 4", "10", "15", "1st"), which the references spell out; that is 6 of its errors. Names not in context: v2 missed 3 in the 30 sentences (Aoife, Thandiwe, Wojciech), v3 missed 6 (PostgreSQL, Priyanka, Okafor and the same three). Vocabulary fixed fetchProfile for both, Zettelkasten for v2, and PostgreSQL, Priyanka, and Okafor for v3; it cannot fix a name whose first sound the model heard differently (Priya as "pre" or "Kriya", Ashlee as "Ashley", Nguyen as "Wynne").

## Speed and memory

`asr_bench` on the eight fixtures, the gate on, one session kept open. Load average 20 to 21 for these three runs. "Cold pass" is the first run of each fixture after loading (no warm-up), "warm" is three more passes (24 runs).

| | Parakeet v2 | Parakeet v3 | Whisper turbo |
|---|---|---|---|
| Load | 346 ms | 379 ms | 359 ms |
| First run after loading | 134 ms | 101 ms | 481 ms (after warm-up) |
| Stop to text, cold pass (mean, max) | 128 ms, 288 ms | 89 ms, 159 ms | 501 ms, 543 ms |
| Stop to text, warm (mean, median, max) | 87 ms, 77 ms, 295 ms | 86 ms, 76 ms, 173 ms | 507 ms, 499 ms, 572 ms |
| Peak resident memory | 164 MB | 231 MB | 162 MB |
| Footprint after loading, peak | 124 MB, 174 MB | 184 MB, 233 MB | 72 MB, 187 MB |
| Footprint given back when the model is dropped | 41 MB | 50 MB | not measured |
| Loading again after that, plus a first run | 30 + 85 ms | 39 + 94 ms | |

Earlier runs of the same two Parakeet models under a load average of 50 to 97 gave the same accuracy and warm means of 134 to 161 ms (max 191 to 5,298 ms in stalls). The footprint is the figure that matters for memory: the weights are memory-mapped, so the system can drop them, while the footprint stays. Dropping the model gives back only 30 to 50 MB of it (the rest is the GPU and runtime set-up the process keeps), so FlowShip keeps the model loaded and has no idle unload.

The first run of a new build is the expensive one: macOS compiles the GPU kernels once and caches them. Under a load average of 90, v2's first fixture took 7,405 ms and the second 3,582 ms before runs settled near 150 ms; later processes found the kernels cached (first runs of 94 to 236 ms). FlowShip's warm-up after loading (a 1 s and an 8 s clip of quiet noise, 151 to 918 ms in these runs, 1,446 ms for Whisper) absorbs this before the first dictation.

## Key release to text (the app's path)

`cargo test -p flowship open_model_key_release_to_text -- --ignored --nocapture`, Parakeet v2, load average 11 to 14. The real Swift engine records a clip made with `say` at 1x speed through its test feed (`testInputPath`, see docs/engine-protocol.md) in place of the microphone; the stop goes out the way Fn key-up sends it, about 0.1 s after the last word; FlowShip reads the WAV, gates it, and runs the kept session. Six dictations per clip, after the model was loaded and warmed up (283 ms) as at app start.

| Utterance | First | Warm mean | Warm max | All six |
|---|---|---|---|---|
| 1.9 s ("Send the draft to Marcus tonight.") | 59 ms | 54 ms | 61 ms | 46 to 61 ms |
| 10.8 s (a three-sentence message) | 119 ms | 127 ms | 164 ms | 113 to 164 ms |

Where the time goes: the recorder stopping 0 to 1 ms, reading the WAV 0 to 3 ms, the gate 0 to 17 ms, the model 43 to 141 ms. With the model not loaded when the key went down, it loaded during the 1.9 s utterance and the text came 71 ms after the release. The target was under 250 ms for 2 s. Not included: the test feed stands in for the microphone, so AVAudioEngine's own stop is not timed, and the text pipeline and insertion that follow (rules only by default) are not part of these figures. An earlier run under load 12 to 17 gave 50 to 71 ms and 90 to 267 ms.

## The voice-activity gate

Silero VAD v6.2 through transcribe-cpp, threshold 0.5, speech of 90 ms or more, a quarter second kept around the speech. On 2 s of digital silence and of noise at -60, -40, and -30 dBFS it found no speech every time, in 1 to 21 ms, so the model never ran. Without the gate, Whisper turbo heard "Thank you." in the silence and "." in each noise (the classic silence artifact); the Parakeet models returned nothing. On the fixtures it found speech in every clip, the whisper-quiet one (-47.8 dBFS) included, in 4.5 to 8.2 ms on average, and kept all of the audio (these clips have no long silences to trim).

## Decision (D74)

English: Parakeet v2. Over 462 words the two Parakeet models tie on accuracy (23 errors each without context; with context v3 is 3 words ahead and the tie returns when number style is ignored), v2 heard names better when they were not in context, both are equally fast, and v2 needs about 65 MB less memory. Parakeet v3 stays the default for its 25 European languages (Spanish 0 of 11 wrong), and Whisper large-v3-turbo is the download for the rest: about five times slower than Parakeet, so not an English default. Per the brief, the losing download (v3) and the Whisper check file were deleted from `~/Library/Application Support/FlowShip/models` after these runs; their pinned download code stays, so either downloads again when chosen. Parakeet v2 and the gate stay (454 MB).

## Earlier: Apple speech as the default (D20, superseded by D74)

The first comparison, same machine and fixtures (scoring then kept apostrophes, which these references do not use):

| Model and runtime | WER | Stop to text (mean, max) | Memory | Disk | Context biasing |
|---|---|---|---|---|---|
| Apple on-device speech, hybrid Speech plus Dictation transcribers, contextual strings on (the default then) | 8.9% to 9.7% | 89 ms, 223 ms | outside the app (system service) | 0 MB, already installed | yes (DictationTranscriber honors contextual strings) |
| Apple SpeechTranscriber alone, no context | 17.7% | about 70 ms | outside the app | 0 MB | no (ignores contextual strings) |
| Apple DictationTranscriber alone, no context | 16.1% | about 95 ms | outside the app | 0 MB | yes |
| Parakeet TDT 0.6B v3 Q4_K_M via transcribe.cpp (Metal), no context | 11.3% | 90 ms, 502 ms (first run warms Metal) | 278 MB peak RSS in process | 485 MB download | no |

Apple rows from `apps/desktop/engine/BENCHMARK.md` (`flowship-engine bench`). That comparison made Apple speech the default for its names and zero download; D74 reversed it at the user's request after the measurements above.

# Phonon 31M voices, Hailer (spoken Agent replies, D70)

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

## The one-time check of a model file (idea 11)

When a model file is not vouched for (after an update from a version without the signed record, after it changed on the disk, or in a launch where the vault is not open so the record cannot be checked), FlowShip hashes it again before it counts, one file at a time, the speech model in use first. Until then the model counts as missing, and dictation says "... is being checked on this computer. Try again in a moment." This is how long that moment is.

Machine: this build Mac (Apple M6, 16 GB), 2026-12-04, other agents' builds running the whole time (12 cores), so the figures are conservative. How: the hashing loop of `hash_file` in `apps/desktop/src-tauri/src/models.rs` (a 1 MB buffer), built alone with the workspace's release profile (opt-level 3, thin LTO, one codegen unit), over files of random bytes made with `head -c N /dev/urandom` in the session's scratch folder, never a real download, deleted afterwards. Three runs each; the files had just been written, so they were read from memory: a read from the SSD adds little beside the hash. Both versions gave the same digest for each file.

First measurement, sha2 0.10.9 only (load average 16.1 before, 13.2 after):

| File | sha2 0.10.9 | Throughput |
|---|---|---|
| 500,000,000 bytes (about Parakeet v2, 476 MB) | 1.28 s, 1.11 s, 1.02 s | 390 to 490 MB/s |
| 2,500,000,000 bytes (about Helm, which runs on Qwen3 4B Instruct, 2.50 GB) | 7.10 s, 7.26 s, 6.54 s | 345 to 380 MB/s |

sha2 0.10.9 hashes in software on Apple silicon: its ARM SHA backend needs the `asm` feature and the `sha2-asm` crate, which is not available offline. sha2 0.11.3 (already in Cargo.lock as another crate's dependency) uses the chip's SHA instructions without it, so model files are now hashed with it (lead decision L50; the rest of the app keeps 0.10, and a test compares the two and known SHA-256 values: `file_hashing_uses_the_chips_sha256_and_gives_the_same_digests`).

Second measurement, both versions on the same new files (load average 15.1 before, 12.5 after):

| File | sha2 0.10.9 (before) | sha2 0.11.3 (now) |
|---|---|---|
| 500,000,000 bytes | 0.95 s, 0.94 s, 1.04 s (480 to 530 MB/s) | 0.18 s, 0.18 s, 0.18 s (2,800 MB/s) |
| 2,500,000,000 bytes | 4.74 s, 4.09 s, 4.12 s (530 to 610 MB/s) | 0.83 s, 0.92 s, 1.07 s (2,330 to 3,020 MB/s) |

So with the hashing the app now uses, the moment is a fifth to a third of a second for the speech model, which the launch checks first, and one to two seconds for the 4B language model (Medium cleanup works like Light until it passes): about five times shorter than with sha2 0.10.9 in this run, three to four times in a run of 0.11.3 alone a few minutes earlier (0.28, 0.36, 0.36 s and 2.08, 1.95, 1.55 s, load average 12.2 before and 12.9 after). On a Mac whose vault is not opened at launch (no saved API keys), this is the cost of each launch for the models in use, in the background.
