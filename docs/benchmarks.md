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
| Memory, resident | 135 MB once loaded; about 290 MB after the first reply, 345 MB after a second; each further voice used adds 45 to 100 MB (580 MB peak with all five) |

How it was measured, all for real on this Mac:

- `cargo test -p flowship phonon_benchmark -- --ignored --nocapture` with `FLOWSHIP_PHONON_DIR` set to the downloaded model folder: two replies in each of the five voices (the ad blocker plan line and the preview line), timing the first piece of audio and the whole reply, and checking the audio is not silent.
- Intelligibility: the same run wrote WAV files (`FLOWSHIP_PHONON_WAV_DIR`), and `flowship-engine selftest` (Apple's on-device recognizer) transcribed five of them word for word, except "Flow" heard as "Flo".
- Tokenizer: FlowShip reads Phonon's tokenizer.json itself (SentencePiece Unigram with byte fallback) instead of pulling in the `tokenizers` crate. `voice::unigram::tests::matches_hugging_face_on_the_real_tokenizer` matches Hugging Face `tokenizers` 0.22.2 on seven cases, including byte fallback (Chinese, emoji), accents, repeated spaces, and the empty string.
- End to end: `cargo test -p flowship phonon_plays_through_the_helper -- --ignored --nocapture` with `FLOWSHIP_ENGINE_PATH` set to a built `flowship-engine`. It starts the real helper, streams a reply through `voice.begin` and `voice.chunk`, plays it on the default output, follows the caption estimate (19 moves, always forward), then plays a second reply at pace 1.2 and stops it 1.5 s in.
- Memory: `phonon_memory` (resident size from `ps`) and `/usr/bin/time -l`. Dropping the model does not give the memory back to the system: about 50 MB of it is xn's cache of packed weights (capping it with `GEMM_PACKED_LHS_CACHE_MB=0` saved that much and made generation about 40% slower), and the rest stays with the allocator. The model therefore loads only when a Phonon voice first speaks; someone who never hears a Phonon reply pays nothing. If the resident cost matters, the next step is running the voice in a child process that exits when idle.

Getting the runtime: static.crates.io resolved to a blocked address for most of the session. `cargo fetch` was retried and succeeded on the 29th attempt; nothing was fetched through a mirror. `ptts` is built with default features off (no `hf`, no `hub`): FlowShip downloads and verifies the files itself, and tokenizes with its own reader.
