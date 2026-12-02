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
