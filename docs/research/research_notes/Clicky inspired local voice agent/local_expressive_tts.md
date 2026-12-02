# Local, lightweight, expressive text-to-speech for FlowShip Agent replies (Apple Silicon first, Windows second)

*Research date: 2026-12-02. Tags: **[verified]** means I read it in a primary source during this session: a model card, Hugging Face (HF) API metadata, an official repo README or build file, vendor docs, Apple docs, or FlowShip's own repo files. Numbers that a vendor reports about its own model, or about a rival's, are still [verified] but labeled "vendor-reported". **[secondary]** means a third-party article, forum post or search-result summary that I did not check against a primary source. **[inferred]** means my own deduction, with the reason given. "(older)" flags data from before 2025. HF sizes are decimal MB from the HF API (`/api/models/<repo>?blobs=true`). "RT" means real time. "TTFA" and "TTFB" both mean time to first audio. FTTS is Picovoice's "first token to speech" metric, defined in 1c.*

## 1. Which single lightweight model (ideally under ~350 MB) gives five distinct, expressive, pleasant English voices with low latency on an 8 GB M1, and what is its license?

### Takeaway
**Phonon 31M English** from Gradium (published on HF 2026-10-19) is the best single fit, with three caveats below. It is Apache-2.0 for weights, tokenizer and voices, and its runtime is MIT OR Apache-2.0. The download is a 64.5 MB Q8 file plus about 0.25 MB per voice. It has 25 described English catalogue voices (US and UK, female and male) and streams frame by frame. Gradium reports 5–9 ms to first audio and 20–40x real time on Apple devices (M5 and iPhone 16 Pro). Its independent arena score (Artificial Analysis Elo 1108) is the highest of any small open model, ahead of Kokoro's 1060.

The caveats:
- It is six weeks old.
- It has no emotion or non-verbal tags. Expressiveness comes from voice choice, speaking rate and sampling temperature.
- No M1 benchmark has been published.

**Kokoro-82M** is the mature fallback: Apache-2.0, 86–163 MB as quantized ONNX, Elo 1060. Only four of its 28 English voices grade B- or better, and its best male voices grade C+.

### Cited Findings

#### 1a. Shortlist: small candidates (download about 400 MB or less)

| Model (date) | Size: download / RAM | Speed and time to first audio (hardware) | Quality evidence | Expressiveness controls | English voices | Languages / streaming | License | Runtime without Xcode or MLX | Sources |
|---|---|---|---|---|---|---|---|---|---|
| **Phonon 31M en** (HF created 2026-10-19) | 31M params excluding audio tokenizer (HF metadata 41.1M). `model.q8.gguf` 64.5 MB, `model.q4k.gguf` 55.1 MB, safetensors 102.8 MB [verified]. Each voice is a 1×512×125 fp32 embedding, about 0.25 MB [inferred from the tensor shape]. About 95 MB of memory to speak on iPhone (vendor-reported) [verified] | MacBook Air M5 CPU with KleidiAI: 26x RT and 5 ms TTFB on 1 core; 41x and 6 ms on 4 cores. iPhone 16 Pro Neural Engine: 22x and 9 ms. "TTFB stays under 20 ms on Apple devices." Raspberry Pi 5, 1 core: 2.3x and 68 ms. All vendor-reported; no M1 figure [verified] | Artificial Analysis (AA) open-weights Elo **1108**, rank 5–7, 2,182 samples [verified]. Gradium's own arena: 2098, vs Kokoro 2043, NeuTTS 2034, Magpie 1939; hard-set WER 1.5% vs Kokoro 3.5% (vendor-reported) [verified] | Speaking rate (`duration_delta`), `temperature`, `seed`. No emotion or non-verbal tags, no word timestamps [verified] | **25 catalogue voices** (US 6F/6M, UK 7F/6M) plus 12 fantasy "character" voices, each with a text description [verified] | English only. The 40m models cover fr/de/es/pt but are CC BY-NC [verified]. Streams frame by frame; the C and Android APIs stop when a callback returns false [verified] | Weights, tokenizer and voices **Apache-2.0**; runtime MIT OR Apache-2.0; HF repo not gated [verified] | Rust crate `ptts` on a pure-Rust `xn` tensor runtime (CPU by default; optional `accelerate`, `metal`, `kai` features). C library `ptts-ffi`. Swift `PhononTTS` (Core ML, macOS 15+). CLI for macOS, Windows x64 and Linux [verified] | [HF card](https://huggingface.co/gradium/phonon-31m-en); [HF API](https://huggingface.co/api/models/gradium/phonon-31m-en?blobs=true); [voices](https://huggingface.co/gradium/phonon-voices); [xn-ptts README](https://github.com/gradium-ai/xn-ptts); [ptts README](https://github.com/gradium-ai/xn-ptts/blob/main/ptts/README.md); [ptts Cargo.toml](https://github.com/gradium-ai/xn-ptts/blob/main/ptts/Cargo.toml); [AA](https://artificialanalysis.ai/text-to-speech/leaderboard/open-weights) |
| **Kokoro-82M v1.0** (Jan 2025) | 82M params. ONNX: fp32 325.5 MB, fp16 163.2 MB, int8 "quantized" 92.4 MB, q8f16 86 MB; PyTorch `.pth` 327.2 MB [verified]. kokoro-onnx says "~300MB (quantized: ~80MB)" plus a voices file [verified]. Picovoice measured 2.0 GB peak memory on x86, excluding Python (vendor-reported) [verified] | Core ML port on an **M1 Mac mini** (warm, whole utterance): 95 ms for 3 s of audio, 124 ms for 10 s, 309 ms for 30 s [verified, third-party port]. ONNX "near real-time on macOS M1" (early-2025 claim) [verified]. Gradium: PyTorch on one MacBook Air core, 7.3x RT with 776 ms TTFB (vendor-reported) [verified]. Picovoice FTTS 3,658 ms on a Ryzen 7 5700X [verified] | AA Elo **1060**, rank 9–11, 5,714 samples [verified] | None beyond voice choice. The Kokoros runtime can mix voice styles, e.g. `af_sky.4+af_nicole.5`. Works best on 100–200-token inputs, is weaker on very short ones, and may rush past 400 tokens [verified] | 28 voices: US 11F/9M, UK 4F/4M. Grades: af_heart A, af_bella A-, af_nicole B-, bf_emma B-. Best male C+ (am_fenrir, am_michael, am_puck); bm_george and bm_fable C [verified] | 54 voices across en-US, en-GB, ja, zh, es, fr, hi, it, pt-BR [verified]. No streaming inside the model; runtimes stream sentence by sentence (Kokoros CLI `--stream`; its server reaches 1–2 s TTFA) [verified] | **Apache-2.0** [verified]. The reference G2P is `misaki`; the example setup installs espeak-ng, which is GPL-3.0 [verified] | sherpa-onnx Rust (lexicon or piper-phonemize front ends); `ort`-based Kokoros crate; FluidAudio Core ML (Swift, with `fluidaudio-rs`) [verified] | [card](https://huggingface.co/hexgrad/Kokoro-82M); [VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md); [ONNX files](https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/tree/main/onnx); [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx); [Core ML port](https://huggingface.co/mattmireles/kokoro-coreml); [Kokoros](https://github.com/lucasjinreal/Kokoros); [espeak-ng](https://github.com/espeak-ng/espeak-ng); [Picovoice](https://picovoice.ai/blog/on-device-tts/) |
| **Kitten TTS 2 Mini** (HF 2026-11-13) | 82M params. int8 ONNX 82.7 MB or int4 47.5 MB, plus about 6.8 MB of voice pack per language [verified]. RAM: no data | No figures for Mini. The KittenML README says only "several times realtime" on Apple silicon, for the family [verified] | None independent; not on AA [verified] | `speed`, plus voices written as characters. Emotion, event and emphasis tags appear in the README for the Kitten-TTS 2 family but are not on the Mini card [verified] | **11 voices (7F/4M)**: Eleanor (somber historian), Martha (radio journalist), Serena (gentle yoga instructor), Iris (hushed museum guide), Grace (soothing nurse), Edith (soft elderly grandmother), Diana (stern officer), Otis (rumbling blues musician), Vincent (hushed museum guide, M), Max (energetic sports announcer), Danny (cheerful podcast host) [verified] | 16 languages and 118 voices [verified]. `generate_stream()` yields whole chunks, with rougher seams than `generate()` [verified] | Mini card: **Apache-2.0** "(the models, voice packs and the bundled G2P files)". **This conflicts with** the GitHub README line "Kitten-TTS 2 weights: Stellon Labs Community License" [verified] | ONNX Runtime on CPU; int4 needs `onnxruntime>=1.20` [verified] | [Mini card](https://huggingface.co/KittenML/kitten-tts-2-mini); [KittenTTS README](https://github.com/KittenML/KittenTTS) |
| **Kitten TTS 0.8** nano / micro / mini (HF 2026-02-19) | 15M / 40M / 80M params. 24.4 MB (int8 nano; 56 MB fp32) / 41 MB / 78.3 MB, plus 3.3 MB of voices [verified]. Nano: 320 MB peak memory (Picovoice) [verified] | Nano: Picovoice FTTS 10,483 ms with no streaming; 3.1 CPU-core-hours per hour of audio (vendor-reported, x86) [verified] | No arena data | Voice choice only; based on StyleTTS 2 [verified] | 8: Bella, Jasper, Luna, Bruno, Rosie, Hugo, Kiki, Leo (genders not stated) [verified] | English [inferred: the card lists no other language]. Synthesizes the whole text before playback [verified] | **Apache-2.0** [verified] | ONNX; sherpa-onnx Rust examples [verified] | [mini card](https://huggingface.co/KittenML/kitten-tts-mini-0.8); [nano int8](https://huggingface.co/KittenML/kitten-tts-nano-0.8-int8); [sherpa Rust examples](https://github.com/k2-fsa/sherpa-onnx/tree/master/rust-api-examples); [Picovoice](https://picovoice.ai/blog/on-device-tts/) |
| **Pocket TTS** (Kyutai; tech report 2026-01-13, updated to 2026-10) | 100M params; English variants down to 1.9M [verified]. Picovoice lists a 242 MB model and 610 MB peak memory [verified]. The HF repo holds many variants; each English 24-layer checkpoint is 1,304 MB [verified] | **~200 ms to the first chunk; ~6x RT on a MacBook Air M4 CPU using 2 cores; no GPU speedup on Apple silicon** [verified]. Picovoice FTTS 1,713 ms [verified] | No metrics on the card; not on AA [verified] | None documented; style follows the voice prompt [inferred] | About 20 built-in English voices (e.g. alba, anna, charles, eve, george, jane, mary, michael, paul, vera) [verified] | en, fr, de, pt, it, es; the GitHub README adds nl [verified]. Streams audio [verified] | Weights **CC-BY-4.0**. The main repo is gated with prohibited-use terms; the separate `pocket-tts-without-voice-cloning` repo is not gated. Voice licenses vary: VCTK is CC-BY-4.0, **Expresso is CC-BY-NC-4.0**, donated voices are CC0 [verified] | Rust binaries (xn), sherpa-onnx (Rust example), PocketTTS.cpp (ONNX Runtime with a C API), a candle port, FluidAudio (Core ML / ANE) [verified] | [GitHub README](https://github.com/kyutai-labs/pocket-tts); [HF](https://huggingface.co/kyutai/pocket-tts); [no-cloning repo](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning); [tts-voices](https://huggingface.co/kyutai/tts-voices); [Picovoice](https://picovoice.ai/blog/on-device-tts/) |
| **Supertonic 3** (2026-04-29; **archived**) | About 99M params. ONNX about 398 MB: vector estimator 256.5 + vocoder 101.4 + text encoder 36.4 + duration predictor 3.7 MB [verified sizes; sum inferred]. Supertonic 2 is 268 MB, with 450 MB peak memory (Picovoice) [verified] | Supertonic 2: Picovoice FTTS 2,612 ms [verified]. FluidAudio demo: Supertonic-3 generated 2 minutes of audio in 3 s on the iPhone 17 Pro ANE (vendor demo) [verified] | Not on AA | **10 inline tags** such as `<laugh>`, `<breath>`, `<sigh>` [verified] | 10 preset styles, F1–F5 and M1–M5 [inferred from README release notes] | 31 languages [verified] | Weights **OpenRAIL-M** with use restrictions; sample code MIT [verified] | ONNX Runtime SDKs including Rust and Swift; sherpa-onnx Rust example [verified]. The repo is archived: "Development and support have ended" [verified] | [HF](https://huggingface.co/Supertone/supertonic-3); [GitHub](https://github.com/supertone-inc/supertonic); [LICENSE](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE); [FluidAudio](https://github.com/FluidInference/FluidAudio) |
| **Magpie TTS Multilingual 357M** v2607 (2026-07-21) | 364M params. q8_0 GGUF 331.8 MB, plus a NanoCodec decoder (size not checked); f16 568.7 MB [verified]. RAM: no data | NeMo-Speech.cpp, Q8_0, CPU: TTFA **203 ms**, 64 ms between chunks, 2.7x RT. Vendor-reported; the CPU is not named [verified] | AA Elo **1063**, rank 9–10, 2,660 samples [verified] | Voices described as having "emotional tones"; I saw no tag API [verified] | **Exactly 5 English voices**: Aria, Jason, Leo, Sofia, John Van Stan [verified] | 12 languages; streams [verified] | **NVIDIA Open Model License**, "ready for commercial use"; zero-shot cloning removed [verified] | NeMo-Speech.cpp: built on ggml through a llama.cpp submodule; C API and shared libraries [verified] | [card](https://huggingface.co/nvidia/magpie_tts_multilingual_357m); [NeMo-Speech.cpp](https://github.com/NVIDIA/NeMo-Speech.cpp) |
| **NeuTTS-2E** (2026-07-21) / **NeuTTS-Nano** (2025-11) | 2E: ~125M active / ~236M with embeddings. Nano: ~120M / ~229M. 2E Q4_0 GGUF 300.7 MB; Nano Q4_0 194.6 MB; plus a NeuCodec decoder [verified]. Nano Q4: 2.1 GB peak memory (Picovoice) [verified] | llama-bench on an iMac M4 16 GB, CPU only: 111 and 195 tokens/s [verified numbers]. That the two columns are Air and Nano is my reading [inferred]. Picovoice Nano FTTS 2,952 ms [verified] | Gradium arena "NeuTTS" 2034 (vendor-reported) [verified] | **2E: 6 emotions plus neutral**; seed control [verified] | 2E: 4 fixed speakers (emily, paul, sophie, steven). Nano: cloning only [verified] | English, plus Nano fr/de/es variants. Streaming only with the GGUF backbones [verified] | README: NeuTTS Open License 1.0 for Nano and 2E. **This conflicts with** the HF `apache-2.0` tag on 2E. Repos are gated; outputs carry a Perth watermark by default [verified] | llama.cpp (ggml) backbone plus NeuCodec (ONNX decoder) [verified] | [NeuTTS README](https://github.com/neuphonic/neutts); [2E](https://huggingface.co/neuphonic/neutts-2e); [2E Q4](https://huggingface.co/neuphonic/neutts-2e-q4-gguf); [Nano Q4](https://huggingface.co/neuphonic/neutts-nano-q4-gguf) |
| **Soprano-1.1-80M** (2026-01-14) | 79.7M params; 284 MB (159.4 MB model + 121.4 MB decoder) [verified]. Claims under 1 GB of memory; Picovoice measured 700 MB [verified] | Claims 20x RT on CPU and under 250 ms CPU streaming latency (vendor-reported). Picovoice FTTS 1,702 ms [verified] | Not on AA | No controls documented | English only, no cloning [verified]; one voice [inferred: no voice parameter is documented] | English; streams [verified] | **Apache-2.0** [verified] | PyTorch (CPU or MPS); community GGUF [verified] | [card](https://huggingface.co/ekwek/Soprano-1.1-80M) |
| **MeloTTS English** (2024, older) | 207.9 MB checkpoint [verified] | "Fast enough for CPU real-time inference" [verified] | Not on AA | No controls documented | 5 accents: US, British, Indian, Australian, Default [verified] | Multilingual library [verified] | **MIT** [verified] | PyTorch reference [verified] | [GitHub](https://github.com/myshell-ai/MeloTTS); [HF](https://huggingface.co/myshell-ai/MeloTTS-English) |
| **Piper** (VITS voices) | About 61 MB per voice (Picovoice); "high" voices 114–137 MB [verified]. Picovoice measured 2.6 GB peak memory [verified] | Picovoice FTTS 1,720 ms; 0.35 CPU-core-hours per hour of audio [verified] | Not on AA | Little beyond voice choice [inferred] | Many; licenses differ per voice [verified] | 100+ voices [verified] | The piper1-gpl runtime embeds espeak-ng, so it is **GPL-3.0**; the voices repo is tagged MIT, but each voice has its own license [verified] | sherpa-onnx Rust VITS examples [verified] | [piper1-gpl](https://github.com/OHF-Voice/piper1-gpl); [voices](https://huggingface.co/rhasspy/piper-voices); [Picovoice](https://picovoice.ai/blog/on-device-tts/) |
| **Chatterbox-Nano** (HF 2026-04-14) | 110M params, but the official files total about 3.0 GB: `t3_nano_v1` 869.9 MB plus two s3gen files of about 1.06 GB each [verified]. Community Core ML and ONNX int4 ports exist [verified] | "3x faster than realtime on 8 CPU cores" [verified] | Not on AA | Paralinguistic tags such as `[laugh]` [verified] | Voices come from reference clips; a small `conds.pt` default exists [inferred from the file list and the Turbo docs] | English [verified] | **MIT** [verified] | PyTorch; community ONNX and Core ML ports [verified] | [GitHub](https://github.com/resemble-ai/chatterbox); [HF API](https://huggingface.co/api/models/ResembleAI/chatterbox-nano?blobs=true) |

#### 1b. Heavier, older or license-restricted candidates (not recommended as FlowShip's default)

| Model | Params / download | Key facts | Why not the default | Sources |
|---|---|---|---|---|
| Chatterbox-Turbo (2025-12) | 350M params. HF files 4.0 GB. ONNX fp32 about 3.1 GB (language model 1,269.7 + speech encoder 1,044.7 + decoder 768.6 MB data files); language-model "quantized" data file 368 MB [verified] | Tags `[cough]`, `[laugh]`, `[chuckle]` and more; English; "requires a reference clip"; MIT; Perth watermark on every output [verified]. Picovoice on CPU: FTTS 48,281 ms, 13.4 CPU-core-hours per hour of audio, 7.5 GB peak memory [verified]. The GitHub README now says the repo "is not a Resemble AI product" and stays "as an archive … with no support, updates" [verified] | Too large and slow on CPU; voices need cloned reference clips; unmaintained | [HF](https://huggingface.co/ResembleAI/chatterbox-turbo); [ONNX](https://huggingface.co/ResembleAI/chatterbox-turbo-ONNX); [GitHub](https://github.com/resemble-ai/chatterbox); [Picovoice](https://picovoice.ai/blog/on-device-tts/) |
| Chatterbox (original, HF 2025-04) / Multilingual V3 | 500M params each [verified] | `exaggeration` and `cfg_weight` controls, defaults 0.5/0.5; higher exaggeration speeds speech up. AA Elo 1023. MIT. Multilingual covers 23+ languages [verified] | Size; reference clips needed | [GitHub](https://github.com/resemble-ai/chatterbox); [AA](https://artificialanalysis.ai/text-to-speech/leaderboard/open-weights) |
| Sesame CSM-1B (2025-03) | 1.55B params (HF API); 6.2 GB checkpoint [verified] | Apache-2.0, gated. Needs Llama-3.2-1B access, and the reference code needs a CUDA GPU. Without context "this will use a random speaker identity" [verified] | No fixed voices; CUDA reference code; size | [GitHub](https://github.com/SesameAILabs/csm); [HF API](https://huggingface.co/api/models/sesame/csm-1b) |
| Orpheus 3B (2025-03) | 3.78B params; about 15 GB of safetensors [verified] | Llama-3b backbone; Apache-2.0 tag; gated. 8 English voices: tara, leah, jess, leo, dan, mia, zac, zoe. Emotion tags. About 200 ms streaming latency on GPU. **The 1B, 400M and 150M sizes are still an unchecked TODO in the README.** Community GGUF and a llama.cpp no-GPU path exist [verified] | Far too large; the small variants were never released | [GitHub](https://github.com/canopyai/Orpheus-TTS); [HF API](https://huggingface.co/api/models/canopylabs/orpheus-3b-0.1-ft) |
| Dia-1.6B (0626 checkpoint, 2025-06) / Dia2 1B and 2B (2025-11) | 1.6B params / 6.4 GB; Dia2 4.3 / 7.7 GB [verified] | Apache-2.0; English dialogue; non-verbal tags such as "(laughs)"; Dia2 streams. "Quality and voices vary per generation" unless you supply a prefix [verified] | Size; voices are not fixed | [Dia](https://github.com/nari-labs/dia); [Dia2](https://github.com/nari-labs/dia2); [HF](https://huggingface.co/nari-labs/Dia2-2B) |
| Kyutai TTS 1.6B (2025-06) | "Actually 1.8B parameters"; 4.07 GB [verified] | CC-BY-4.0; English and French; streaming. Voices are precomputed embeddings from tts-voices. No watermark: Kyutai restricts cloning to precomputed embeddings instead. Mac path is MLX [verified] | Size; the Mac path needs MLX | [HF](https://huggingface.co/kyutai/tts-1.6b-en_fr); [GitHub](https://github.com/kyutai-labs/delayed-streams-modeling) |
| NeuTTS Air (2025-09) | ~552M with embeddings (HF 748M); Q4 527 MB, Q8 803 MB [verified] | Apache-2.0; clones from 3 s of audio; Perth watermark; gated [verified] | Over the size budget; voices come only from cloning | [README](https://github.com/neuphonic/neutts); [Q4](https://huggingface.co/neuphonic/neutts-air-q4-gguf) |
| Spark-TTS 0.5B (2025-02) | 3.9 GB of files [verified] | Controls for gender, pitch and speaking rate. **Weights CC-BY-NC-SA-4.0** (the code badge says Apache-2.0) [verified] | Non-commercial; size | [HF API](https://huggingface.co/api/models/SparkAudio/Spark-TTS-0.5B); [GitHub](https://github.com/SparkAudio/Spark-TTS) |
| Zonos v0.1 (2025-02) | 1.62B params; 3.25 GB [verified] | Apache-2.0. Emotions (happiness, anger, sadness, fear…), speaking rate, pitch; uses eSpeak. Needs 6 GB+ VRAM; about 2x RT on an RTX 4090; on CPU "likely won't be sufficient for interactive use". AA Elo 1000 [verified] | Too slow without an NVIDIA GPU | [GitHub](https://github.com/Zyphra/Zonos); [HF API](https://huggingface.co/api/models/Zyphra/Zonos-v0.1-transformer) |
| StyleTTS 2 (2023, older) | LibriTTS model 771 MB [verified] | Code MIT. Pre-trained models require informing listeners the speech is synthesized unless you have permission. Inference depends on a GPL phonemizer. AA Elo 887 [verified] | Dated quality; disclosure clause; GPL dependency | [GitHub](https://github.com/yl4579/StyleTTS2) |
| F5-TTS (2024-10, older) | About 1.35 GB per checkpoint [verified] | Code MIT; **weights CC-BY-NC** because of the Emilia training data [verified] | Non-commercial | [GitHub](https://github.com/SWivid/F5-TTS) |
| Parler-TTS Mini v1 / v1.1 (2024, older) | 880M params (v1.1: 938M per the HF API); 3.75 GB [verified] | Apache-2.0. Controlled by a text description. 34 named speakers (Laura, Gary, Jon, Lea…) [verified] | Size | [GitHub](https://github.com/huggingface/parler-tts); [HF API](https://huggingface.co/api/models/parler-tts/parler-tts-mini-v1.1) |
| OuteTTS 1.0 0.6B / Llama-OuteTTS 1.0 1B (2025) | 602M / 1.2 GB; 1.25B / 2.5 GB [verified] | 0.6B is Apache-2.0; **1B is CC-BY-NC-SA-4.0**. Runs on llama.cpp backends [verified] | Size; ggml in the same process (see Q3) | [GitHub](https://github.com/edwko/OuteTTS); [0.6B](https://huggingface.co/OuteAI/OuteTTS-1.0-0.6B); [1B](https://huggingface.co/OuteAI/Llama-OuteTTS-1.0-1B) |
| Llasa-1B (2025-01) | 1.37B params; 2.74 GB [verified] | **CC-BY-NC-4.0** [verified] | Non-commercial | [HF API](https://huggingface.co/api/models/HKUSTAudio/Llasa-1B) |
| Qwen3-TTS 0.6B (2026-01-22) | 0.6B-CustomVoice: 906M params (HF); 2.5 GB including the 682 MB speech tokenizer [verified] | Apache-2.0; 10 languages; 9 timbres, of which only Ryan and Aiden are native English, both male; streaming, first packet "as low as 97ms". The GitHub table shows **no instruction control for 0.6B**, but the HF card claims natural-language style control (conflict) [verified] | Size; too few English voices | [GitHub](https://github.com/QwenLM/Qwen3-TTS); [card](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-0.6B-CustomVoice) |
| KaniTTS-2 en (2026-02) | 370M (HF) / "400M" [verified] | LFM 1.0 license (Liquid AI); English; RTF about 0.2 with 3 GB of GPU VRAM [verified] | Custom license; GPU figures only | [card](https://huggingface.co/nineninesix/kani-tts-2-en) |
| VibeVoice-Realtime-0.5B (2025-12) | About 1.02B params in total; 2.04 GB [verified] | MIT [verified]; not researched further | Size | [HF API](https://huggingface.co/api/models/microsoft/VibeVoice-Realtime-0.5B) |
| Maya1; Breeze TTS 2 | 3.3B / 3.47B params [verified] | Maya1: Apache-2.0, AA Elo 1050. Breeze 2: research and non-commercial license, AA Elo 1230 [verified] | Size; Breeze is non-commercial | [Maya1](https://huggingface.co/maya-research/maya1); [Breeze](https://huggingface.co/BreezeBlue/Breeze-TTS-2); [AA](https://artificialanalysis.ai/text-to-speech/leaderboard/open-weights) |
| Marvis TTS 100M/250M v0.2; VoxCPM2 | Not checked | Marvis: Apache-2.0, MLX-focused. VoxCPM2: Apache-2.0; ggml-org published a GGUF on 2026-11-21 [verified, HF search metadata only] | MLX not available here (Marvis); not evaluated | [Marvis](https://huggingface.co/Marvis-AI/marvis-tts-250m-v0.2); [VoxCPM2 GGUF](https://huggingface.co/ggml-org/VoxCPM2-GGUF) |

#### 1c. Leaderboards and benchmarks
- **AA Speech Arena, open-weights board (fetched 2026-12-02)** [verified] — [AA](https://artificialanalysis.ai/text-to-speech/leaderboard/open-weights). Elo with sample counts in brackets:
  - Fish Audio Drama 3: 1282 [2,235]
  - Breeze TTS 2: 1230
  - Ming-3.0-tts (0.5B): 1180
  - **Phonon 31M (English): 1108 [2,182]**
  - Fish Audio S2 Pro: 1106
  - Step Audio EditX: 1100
  - Voxtral TTS (4B): 1094
  - **Magpie-Multilingual 357M: 1063**
  - **Kokoro 82M v1.0: 1060 [5,714]**
  - Maya1: 1050
  - OpenAudio S1 Mini: 1044
  - Higgs Audio V3 (4B): 1034
  - Chatterbox: 1023
  - Zonos: 1000 (the scale's anchor)
  - VibeVoice 1.5B: 956
  - XTTS v2: 917
  - StyleTTS 2: 887

  Not on this board: Kitten, Pocket TTS, Supertonic, NeuTTS, Orpheus, Dia, Kyutai, CSM, Spark, Melo, F5, Parler, OuteTTS, Llasa, Qwen3-TTS, Soprano and Piper.
- **Different snapshots disagree.** One search-result summary of the same board cited Fish Audio S2 Pro at 1117 and Kokoro at 1066. Elo moves week to week [secondary] — [AA via search](https://artificialanalysis.ai/text-to-speech/leaderboard/open-weights). Third-party blogs give Kokoro other ranks entirely [secondary] — [offlinetts](https://offlinetts.com/blog/tts-arena-leaderboard-2026/).
- **Gradium's own arena** (468 raters, 8,290 votes) puts phonon-31m-en at 2098 and phonon-40m-en at 2117, ahead of Kokoro 2043, NeuTTS 2034 and Magpie 1939. Gradium makes Phonon, so this is vendor-reported [verified] — [Phonon card](https://huggingface.co/gradium/phonon-31m-en).
- **Picovoice benchmark** (published 2026-07-14, updated 2026-08-18) [verified, vendor-reported] — [Picovoice](https://picovoice.ai/blog/on-device-tts/):
  - Ran on an AMD Ryzen 7 5700X, not Apple hardware.
  - FTTS ("First Token to Speech") holds the LLM constant, so engines that need whole sentences pay for waiting on LLM text.
  - Results: Pocket 1,713 ms; Piper 1,720 ms; Soprano 1,702 ms; Supertonic 2 2,612 ms; NeuTTS-Nano Q4 2,952 ms; Kokoro 3,658 ms; Kitten Nano 10,483 ms; Chatterbox-Turbo 48,281 ms. Picovoice's own Orca: 106 ms.
  - Picovoice sells a competing product (Orca). It lists Pocket TTS and Supertonic as "MIT", which conflicts with their HF weight licenses (CC-BY-4.0 and OpenRAIL-M). It probably means the code licenses [inferred].

#### 1d. Picking five distinct voices
- **Phonon catalogue descriptions** (calm or warm examples) [verified] — [voices.jsonl](https://huggingface.co/gradium/phonon-voices/blob/main/voices.jsonl):
  - Everly (US F): "soft-edged tone … easy, relaxed delivery"
  - Hadley (US F): "settled, even-toned and genuinely kind"
  - Delia (US F): "low, grounded"
  - Preston (US M): "steady, low-set core"
  - Miles (US M): "resonant and decisive"
  - Hugh (UK M): "soft and close … attentive, sincere"
  - Spencer (UK M): "slow, patient delivery"
  - Bryony (UK F): "full, rich mid-range tones, softly relaxed"

  High-energy options include Zoey, Micah and Russell (US) and Pippa and Freya (UK).
- **Kokoro**: by grade, the five best distinct English voices are af_heart (A), af_bella (A-), bf_emma (B-), am_michael or am_fenrir (C+), and bm_george (C). That set spans two genders and two accents, but the male slots are mediocre [verified] — [VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md).
- **Magpie** ships exactly five English voices; **Kitten TTS 2 Mini** ships 11 English character voices; **NeuTTS-2E** ships 4 [verified] — [Magpie](https://huggingface.co/nvidia/magpie_tts_multilingual_357m); [Kitten 2 Mini](https://huggingface.co/KittenML/kitten-tts-2-mini); [NeuTTS](https://github.com/neuphonic/neutts).

### Inferences
- **Recommendation: Phonon 31M English (`ptts`) as the default engine, with Kokoro-82M as a tested fallback behind the same engine interface.** Reasons:
  - Licenses are clean: Apache-2.0 weights and voices, MIT/Apache runtime.
  - The download is about 65 MB for the model plus about 1.3 MB for five voices, roughly 2% of the 4 GB headroom.
  - It has the best independent arena score of any model under 100M.
  - Streaming and stop are built into the API.
  - It is pure Rust, with no ggml and no ONNX Runtime (see Q3).
  - It runs on Windows x64.

  [inferred from 1a and 1c]
- **Candidate five-voice set for "calm but distinct"** (to confirm by listening): Hadley (US F), Everly (US F), Preston (US M), Hugh (UK M) and Bryony (UK F). Spencer (UK M, slow) or Miles (US M, resonant) are alternates. These cover both genders, both accents and different textures. The descriptions are vendor marketing copy, not measurements [inferred from voices.jsonl].
- **Phonon's speed on an M1 is unproven.** Gradium's 26x RT figure was measured on an M5 with KleidiAI. The `kai` feature is documented as "SME2 kernels for the q8_0 linears … A no-op elsewhere", and M1–M3 chips lack SME2 (general knowledge, not checked this session). Even a several-fold slowdown would leave Phonon faster than real time, but this must be measured on an 8 GB M1 [inferred from the ptts Cargo.toml comment and the vendor table].
- **On an 8 GB M1, small models matter because ASR and a local LLM may be resident too.** Phonon (about 95 MB on iPhone) and Kokoro (int8 92 MB on disk; the 2 GB peak Picovoice measured was on x86 with an unknown precision) are both workable. Chatterbox-family, NeuTTS-Air, Qwen3-TTS and anything at 1B or more would compete with the LLM for memory [inferred from the memory figures above].
- **If emotion tags become a hard requirement**, no single option is clean:
  - NeuTTS-2E: 4 speakers × 6 emotions, 301 MB, but it runs on llama.cpp/ggml and its license is unclear.
  - Supertonic 3: 10 tags, but archived, OpenRAIL-M, and about 398 MB.
  - Chatterbox-Turbo/Nano: tags, but large downloads, slow on CPU, unmaintained, and voices need clips.

  Treat tags as a later add-on, not a v1 requirement [inferred].
- **Kitten TTS 2 Mini is worth a listening test as an "expressive characters" engine.** Its voices are written as styles: gentle, soothing, cheerful, energetic. Do not adopt it until KittenML confirms the license conflict in writing and there is some quality evidence [inferred].

### Gaps
- No published M1, M2 or M3 benchmarks for Phonon, Kitten 2 Mini, Pocket TTS, Supertonic 3, Magpie or NeuTTS-2E. The only M1 numbers I found are for the Kokoro Core ML port and the early-2025 kokoro-onnx claim.
- No independent MOS for any small model. AA Elo covers Phonon, Kokoro and Magpie but not Kitten, Pocket, Supertonic, Soprano or NeuTTS.
- Phonon's voice descriptions are marketing text. No per-voice quality ratings exist. Its AA entry used 8 voices; which 8 is not stated.
- The Kitten TTS 2 Mini license conflict (HF card vs GitHub README) is unresolved. Secondary sources describe the Stellon Labs Community License as having a USD 1M revenue/funding ceiling, a registration step and a "Powered by Stellon Labs" attribution requirement, but I did not read the license text [secondary] — [Better Stack](https://betterstack.com/community/guides/ai/kitten-tts-2/).
- The NeuTTS-2E license conflict (README "NeuTTS Open License 1.0" vs HF tag `apache-2.0`) is unresolved, and I did not read the NeuTTS Open License terms because the repos are gated.
- Not researched: Ming-3.0-tts, Fish Audio Drama 3, Step Audio EditX and Voxtral TTS (licenses and sizes). They rank high on AA but look large.
- Kokoro's `speed` parameter and the exact size of its voices file were not verified this session.

## 2. How do Apple's built-in voices compare (zero download, Premium quality, expressiveness limits, SSML), and should FlowShip offer them as a fallback or default?

### Takeaway
Apple's AVSpeechSynthesizer is free, instant and already reachable from FlowShip's Swift helper, so it is the right **zero-download fallback** and **first-run voice while a neural model downloads**. It should not be the default "expressive" voice, for four reasons:
- Enhanced and Premium voices must be downloaded by the user.
- Siri voices are not available to third-party apps.
- SSML support is partial.
- There are no emotion controls, and no published quality scores.

Personal Voice can be an opt-in accessibility feature. It works only on Apple silicon, only with the user's permission, and only for personal, noncommercial use.

### Cited Findings
- **Quality tiers.** `AVSpeechSynthesisVoiceQuality` has `default` ("available on the device by default"), `enhanced` ("you must download to use") and `premium` ("you must download to use"); the enum is available from macOS 10.14 [verified] — [Apple docs](https://developer.apple.com/documentation/avfaudio/avspeechsynthesisvoicequality).
- **No download API.** A developer-forum thread asks for an API to list voices available to download but not yet downloaded, which suggests apps cannot trigger the download themselves [secondary] — [forum 758460](https://developer.apple.com/forums/thread/758460).
- **Siri voices are off-limits.** Forum answers say Apple does not vend the Siri voice to third-party developers, and a downloaded Siri voice can be missing from `speechVoices()` [secondary] — [forum 682438](https://developer.apple.com/forums/thread/682438); [forum 676726](https://developer.apple.com/forums/thread/676726).
- **Voice lists can be unreliable.** `speechVoices()` can list voices that are no longer present after an OS upgrade. An iOS 26 thread reports a regression where user-selected voices are ignored [secondary] — [forum 735893](https://developer.apple.com/forums/thread/735893); [forum 804648](https://developer.apple.com/forums/thread/804648).
- **SSML.** `AVSpeechUtterance(ssmlRepresentation:)` is available from macOS 13. It returns nil for invalid SSML. The system "may split a single utterance into multiple parts" across synthesizers. `rate` and `pitchMultiplier` "don't apply to an utterance that uses an SSML representation" [verified] — [Apple docs](https://developer.apple.com/documentation/avfaudio/avspeechutterance/init(ssmlrepresentation:)-8zam9).
- **SSML quirks.** Developers report that `<sub>` adds pauses before and after, `<phoneme>` behaves similarly, and `<prosody contour>` did not change pitch. WWDC23 session 10033 demonstrates a `<prosody rate="200%">` example [secondary] — [forum 712411](https://developer.apple.com/forums/thread/712411); [forum 750568](https://developer.apple.com/forums/thread/750568); [WWDC23 10033](https://developer.apple.com/videos/play/wwdc2023/10033/).
- **Personal Voice terms.** It is "available only on Mac computers with Apple silicon", "can be used only with Live Speech and with third-party apps that you allow", and is only "to create a voice that sounds like you on device … for your own personal, noncommercial use". Users can view and revoke app access [verified] — [Apple Mac User Guide](https://support.apple.com/guide/mac-help/mchl4b5f02ec/mac).
- **Personal Voice API.** The authorization API and the `isPersonalVoice` trait arrived at WWDC23. Authorization states are authorized, denied and unsupported (macOS 14+) [secondary: search summary of Apple docs] — [Apple docs](https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer/personalvoiceauthorizationstatus-swift.enum/authorized). Without authorization the log shows "Caller does not have kTCCServiceVoiceBanking access to personal voices". One report says the app must be restarted if the synthesizer was used before authorization [secondary] — [forum 757828](https://developer.apple.com/forums/thread/757828); [forum 764814](https://developer.apple.com/forums/thread/764814).
- **Raw audio access.** `write(_:toBufferCallback:)` (macOS 10.15+) "invokes the callback with the audio buffer", so FlowShip can route Apple speech through its own audio graph [verified] — [Apple docs](https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer/write(_:tobuffercallback:)).
- **Stopping.** `stopSpeaking(at:)` stops immediately or after the current word, and "removes all unspoken utterances from the synthesizer's queue" [verified] — [Apple docs](https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer/stopspeaking(at:)).
- **FlowShip already has the plumbing.** Its native macOS work runs in a Swift sidecar (`flowship-engine`) built with `swiftc` alone and without macros. Windows has no engine; it uses cpal plus transcribe-cpp [verified] — [docs/decisions.md D11–D12](file:///Users/nealrau/Desktop/Projects/Flowship/docs/decisions.md); [docs/architecture.md](file:///Users/nealrau/Desktop/Projects/Flowship/docs/architecture.md).
- **No independent quality comparison.** None of the arena leaderboards I fetched include Apple voices; the AA board I read covers only open-weight models [verified] — [AA](https://artificialanalysis.ai/text-to-speech/leaderboard/open-weights).

### Inferences
- **Suggested tiering:**
  - Ship the Apple system voice as the instant voice on first run and as the fallback whenever the neural model is missing, failed its hash check, or is still loading.
  - Then switch to the neural default once it is downloaded.
  - List the user's installed Enhanced or Premium voices as extra choices, filtered by `quality`, rather than as the "five voices".

  Reason: zero download and zero latency, but no expressiveness control and no guarantee that a Premium voice is installed [inferred from the docs above].
- **Personal Voice as an opt-in accessibility feature** (for users who have created one): use it only after explicit authorization, and never make it a default. Reason: Apple's terms limit it to the user's own voice and noncommercial use [inferred from Apple's guide].
- **Feed Apple audio into FlowShip's own audio engine.** Using `write(_:toBufferCallback:)` keeps one playback path for both engines, which simplifies ducking, echo reference and stop handling (Q4) [inferred].
- **Windows needs its own fallback.** Apple voices don't exist there; the options would be a neural engine (Phonon/Kokoro) or Windows' own voices, which I did not research [inferred].

### Gaps
- No MOS or arena data for Apple Enhanced or Premium voices. Quality can only be compared by listening.
- I did not verify which SSML elements macOS 15/26 honors, or whether macOS 26 added new voice tiers for third-party apps.
- Whether a `swiftc`-built sidecar triggers the Personal Voice permission prompt correctly (TCC attribution for a helper process) is unknown and needs a test.
- I could not verify whether the speech-synthesis provider extension from WWDC23 10033 (custom system voices) is practical. The WWDC Notes page returned 404.

## 3. What runtime and packaging work without full Xcode and inside a Tauri v2 app, and does any option conflict with the ggml or ONNX Runtime used for speech recognition (transcribe.cpp)?

### Takeaway
The safest in-process choices use **neither ggml nor ONNX Runtime twice**:
- **Phonon's `ptts`** is a pure-Rust crate (`xn` runtime) with a C FFI, so it adds no ggml or ONNX Runtime at all.
- **sherpa-onnx's Rust crate** links a static ONNX Runtime by default and has examples for Kokoro, Kitten, Pocket TTS, Supertonic, Piper and Matcha. FlowShip has no ONNX Runtime today, so this does not clash either.

transcribe-cpp links ggml statically by default. Adding a second ggml-based TTS in the same binary risks duplicate-symbol link errors. That covers NeMo-Speech.cpp (Magpie) and llama.cpp-based NeuTTS, Orpheus and OuteTTS. The workarounds are transcribe-cpp's `shared` build or running TTS in a separate process. Everything in the shortlist builds with the Command Line Tools: ggml embeds its Metal shader source, so it never calls the offline Metal compiler.

### Cited Findings
- **FlowShip's current native stack** [verified] — [Cargo.toml](file:///Users/nealrau/Desktop/Projects/Flowship/apps/desktop/src-tauri/Cargo.toml); Cargo.lock; [decisions.md](file:///Users/nealrau/Desktop/Projects/Flowship/docs/decisions.md):
  - `transcribe-cpp = { version = "0.5", optional = true }` and Tauri 2.12.7.
  - cpal only on Windows.
  - No `ort` or sherpa crate in the manifests or lock file.
  - Decision D10 says Tauri builds with the Command Line Tools only.
- **transcribe-cpp linking.** The Rust binding (0.5.2) defaults to `metal`. "The default link is static and self-contained". The `shared` and `dynamic-backends` options switch to a shared libtranscribe, with backends optionally loaded at runtime [verified] — [transcribe-cpp Cargo.toml](https://github.com/handy-computer/transcribe.cpp/blob/main/bindings/rust/transcribe-cpp/Cargo.toml); [binding README](https://github.com/handy-computer/transcribe.cpp/tree/main/bindings/rust/transcribe-cpp).
- **ggml duplicate symbols.** One report shows linking `llama-cpp-2` and `whisper-rs` together failing with LNK2005 "already defined" errors for ggml-backend symbols, because each crate bundles its own ggml. The suggested fixes are dynamic linking or one shared ggml crate [secondary] — [Rust forum](https://users.rust-lang.org/t/bindings-linking-conflicts/116919). whisper.cpp and llama.cpp together in Xcode also hit duplicate symbols [secondary] — [whisper.cpp #1887](https://github.com/ggml-org/whisper.cpp/issues/1887).
- **Which TTS options carry ggml** [verified] — [NeMo-Speech.cpp](https://github.com/NVIDIA/NeMo-Speech.cpp); [NeuTTS](https://github.com/neuphonic/neutts); [OuteTTS](https://github.com/edwko/OuteTTS); [Orpheus](https://github.com/canopyai/Orpheus-TTS):
  - NeMo-Speech.cpp (Magpie) is "inference powered by ggml". It pulls llama.cpp in as a submodule and ships C headers and shared libraries. A source build needs CMake 3.26+, Ninja, C++17 and SentencePiece.
  - NeuTTS streams only through GGUF and llama.cpp.
  - OuteTTS uses llama.cpp backends.
  - Orpheus has a llama.cpp no-GPU path.
- **ggml Metal does not need the Metal compiler.** In ggml's CMake, `GGML_METAL_EMBED_LIBRARY` defaults to the value of `GGML_METAL`. The embed branch concatenates the `.metal` sources into an assembly file with `.incbin`; only the non-embed branch calls `xcrun` [verified] — [ggml CMakeLists](https://github.com/ggml-org/llama.cpp/blob/master/ggml/CMakeLists.txt); [ggml-metal CMakeLists](https://github.com/ggml-org/llama.cpp/blob/master/ggml/src/ggml-metal/CMakeLists.txt).
- **Phonon runtime.** "Written in Rust and needs no PyTorch". The crate is `ptts` (`cargo add ptts --features hf,hub`); the C library is `ptts-ffi` (`ptts.h`, `libptts_ffi`); the Swift package is `PhononTTS` (iOS 18+ / macOS 15+, Apple silicon); the CLI runs on Mac, Windows x64 and Linux [verified] — [xn-ptts README](https://github.com/gradium-ai/xn-ptts).
  - Crate features: `default = []` (CPU), plus optional `metal`, `accelerate`, `kai`, `cuda`, `vulkan`, `webgpu`, `hub`, `hf`, `audio` and `cli` [verified] — [ptts Cargo.toml](https://github.com/gradium-ai/xn-ptts/blob/main/ptts/Cargo.toml).
  - `tts.stream(text)?` yields bounded PCM chunks. `session_default` keeps a primed session for repeated requests in one voice [verified] — [ptts README](https://github.com/gradium-ai/xn-ptts/blob/main/ptts/README.md).
- **sherpa-onnx Rust.** "The default Rust setup uses **static** linking." The first build may download matching native libraries, and `--features shared` switches to shared libraries. Examples cover Pocket TTS (zero-shot cloning), Supertonic, ZipVoice, VITS/Piper, Matcha, Kokoro (English lexicon, English piper-phonemize, Chinese+English) and Kitten (lexicon, piper-phonemize) [verified] — [rust-api-examples](https://github.com/k2-fsa/sherpa-onnx/tree/master/rust-api-examples). The repo lists Swift and Rust among its language bindings, and its TTS demo apps ship for macOS arm64 and Windows x64 [verified] — [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx). docs.rs shows version 1.13.1 [secondary] — [docs.rs](https://docs.rs/sherpa-onnx).
- **`ort` crate.** The current API reference is 2.0.0-rc.15; it wraps ONNX Runtime and supports many execution providers [verified] — [ort](https://github.com/pykeio/ort). Kitten 2 Mini's int4 graph needs ONNX Runtime 1.20 or later [verified] — [Kitten 2 Mini](https://huggingface.co/KittenML/kitten-tts-2-mini).
- **Kokoro Core ML port.** Building its CLI "requires macOS 15+, Xcode 26+ (Swift 6.2)". The first run "includes one-time Core ML compilation". If Metal shader compilation fails it says to run `xcodebuild -downloadComponent MetalToolchain` [verified] — [kokoro-coreml](https://huggingface.co/mattmireles/kokoro-coreml).
- **FluidAudio.** A Swift SDK running Kokoro (with SSML and pronunciation control), PocketTTS (streaming) and other models on the ANE. It offers `fluidaudio-rs` for "Rust / Tauri", and its package traits require "Swift 6.2+ / Xcode 26+" [verified] — [FluidAudio](https://github.com/FluidInference/FluidAudio).
- **Gated downloads.** Pocket TTS (main repo), NeuTTS, Orpheus and CSM are gated on HF (`gated: auto`). Phonon 31M, Kokoro, Kitten, Magpie and `pocket-tts-without-voice-cloning` are not [verified] — [HF API Pocket](https://huggingface.co/api/models/kyutai/pocket-tts); [HF API no-cloning](https://huggingface.co/api/models/kyutai/pocket-tts-without-voice-cloning); [HF API Phonon](https://huggingface.co/api/models/gradium/phonon-31m-en).

### Inferences
- **Path A (recommended): `ptts` in the Rust core.**
  - Runs on the CPU path by default. Measure the `accelerate` feature on M1, and only try `metal` after confirming the `xn` Metal backend does not need the Metal toolchain at build time.
  - Links nothing that collides with transcribe-cpp's static ggml, and works on Windows unchanged.
  - Downloads the model and five voices on first use, verified by SHA-256 (FlowShip's existing model-download pattern), into the app data directory.

  Reason: Q3 findings plus FlowShip's architecture [inferred].
- **Path B (fallback engine): Kokoro or Kitten via sherpa-onnx's static Rust crate, or via `ort` directly. Choose one ONNX Runtime provider for the whole app.**
  - sherpa-onnx statically embeds its own ORT. Adding `ort` or `transcribe-rs` later could bring a second copy and the same duplicate-symbol class of problem as ggml.
  - For Kokoro, prefer the lexicon front end over piper-phonemize. piper-phonemize is built on espeak-ng (GPL-3.0), which would put GPL code into FlowShip's MIT/Apache binaries.

  Reason: sherpa's static default, espeak-ng's GPL-3.0, and FlowShip's dual MIT/Apache license files [inferred].
- **Path C (ggml TTS such as Magpie or NeuTTS-2E): avoid putting it in-process with static transcribe-cpp.** Either switch transcribe-cpp to `shared`/`dynamic-backends` so there is one shared ggml (only if the ggml versions match), or run TTS in its own sidecar process, as FlowShip already does for the Swift engine. A sidecar also isolates crashes [inferred from the duplicate-symbol reports and the transcribe-cpp options].
- **Apple path: add a `tts.speak`/`tts.stop` command to the existing `flowship-engine` sidecar's JSON-lines protocol.** AVFoundation needs only the SDK in the Command Line Tools [inferred from decision D11 and the Apple docs].
- **Core ML routes are possible but heavier.** Phonon's Swift package, FluidAudio and the Kokoro Core ML port either assume Xcode 26 / Swift 6.2 or need SwiftPM. Since FlowShip builds the helper with `swiftc`, these need a build test with the Command Line Tools before relying on them [inferred].

### Gaps
- I did not compile `ptts` with only the Command Line Tools, nor check its `metal` feature's shader handling or which crate versions it pins.
- I did not confirm which ONNX Runtime version the sherpa-onnx crate bundles, or whether static sherpa-onnx and `ort` can coexist in one binary.
- I did not verify that transcribe-cpp 0.5 and NeMo-Speech.cpp use compatible ggml versions, which a shared-ggml setup would require.
- Tauri sidecar and resource-bundling specifics for a second Rust sidecar were not researched here; FlowShip's existing engine sidecar is the precedent.

## 4. How can spoken replies feel expressive yet calm: prosody control, sentence-level streaming, interruption (Esc or when the user starts talking), and audio ducking?

### Takeaway
Get "expressive but calm" mostly from **voice selection and text shaping**, not tags:
- Choose low-arousal voices.
- Rewrite replies for speech: no markdown or code, short sentences.
- Slow the rate slightly.
- Stream sentence by sentence with a short first chunk.

For interruption, stop playback instantly on Esc or on detected user speech, flush the queue, and tell the LLM how much was actually heard. Reliable barge-in needs echo cancellation (Apple voice processing on Mac). Apple's voice-processing ducking can lower other apps' audio.

### Cited Findings
- **Prosody controls by engine** [verified]:
  - Phonon: speaking rate via `duration_delta`, plus `temperature`, `seed` and `max_tokens_per_chunk`; no emotion tags — [xn-ptts](https://github.com/gradium-ai/xn-ptts); [ptts README](https://github.com/gradium-ai/xn-ptts/blob/main/ptts/README.md).
  - Kitten 2 Mini: `speed=` — [card](https://huggingface.co/KittenML/kitten-tts-2-mini).
  - Chatterbox: `exaggeration` (default 0.5) and `cfg_weight` (0.5). "Higher exaggeration tends to speed up speech"; lowering `cfg_weight` to about 0.3 gives "slower, more deliberate pacing" — [Chatterbox](https://github.com/resemble-ai/chatterbox).
  - Supertonic 3: 10 inline tags such as `<laugh>`, `<breath>`, `<sigh>` — [Supertonic](https://github.com/supertone-inc/supertonic).
  - NeuTTS-2E: `emotion=` with 6 emotions plus neutral — [NeuTTS](https://github.com/neuphonic/neutts).
  - Zonos: emotions, rate and pitch — [Zonos](https://github.com/Zyphra/Zonos).
  - Qwen3-TTS 1.7B: natural-language instructions — [Qwen3-TTS](https://github.com/QwenLM/Qwen3-TTS).
  - Apple: `rate`/`pitchMultiplier`, or SSML prosody, but not both at once — [Apple](https://developer.apple.com/documentation/avfaudio/avspeechutterance/init(ssmlrepresentation:)-8zam9).
- **Chunking behavior** [verified]:
  - Phonon groups long text "at sentence boundaries, usually aiming for 50 text tokens per chunk", splitting sentences over 200 tokens at clause marks — [ptts README](https://github.com/gradium-ai/xn-ptts/blob/main/ptts/README.md). Because of this, "prosody does not carry across the full text" — [Phonon card](https://huggingface.co/gradium/phonon-31m-en).
  - Kokoro voices "perform best with 100-200 tokens", may be weaker on very short utterances, and "rush" beyond 400 tokens — [VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md).
  - Kitten's streamed chunks are raw, "so seams are rougher than with `generate()`" — [KittenTTS](https://github.com/KittenML/KittenTTS).
- **Why streaming matters.** In Picovoice's benchmark, only engines that both stream input and output stayed under 200 ms of response time (its own Orca). The others paid a 1.7–10 s FTTS penalty while waiting for text [verified, vendor-reported] — [Picovoice](https://picovoice.ai/blog/on-device-tts/).
- **Stop hooks** [verified]:
  - Phonon's C API: `ptts_speak` with "a callback that returns false to stop early" — [xn-ptts](https://github.com/gradium-ai/xn-ptts).
  - Apple: `stopSpeaking(at: .immediate)` cancels and clears the queue — [Apple](https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer/stopspeaking(at:)).
- **Barge-in practice** [secondary: vendor docs and search summaries]:
  - Deepgram: "stop the audio immediately, and tell your LLM what the user actually heard" — [Deepgram](https://developers.deepgram.com/docs/flux-tts/interrupt-handling).
  - NVIDIA keeps streaming ASR running during TTS playback and calls echo cancellation a prerequisite for reliable barge-in — [NVIDIA](https://perspectives.nvidia.com/nemotron-speech/task/faq/how-do-i-implement-barge-in-detection-so-a-user-can-interrupt-a-voice-agent-whil/).
  - Twilio separates true barge-in from backchannels ("uh-huh") and noise, with settings like `interruptSensitivity` and `ignoreBackchannel` — [Twilio](https://www.twilio.com/en-us/blog/insights/ai-voice-agent-interruption-handling).
- **Echo cancellation and ducking on Mac** [verified]:
  - `AVAudioIONode.setVoiceProcessingEnabled(_:)` (macOS 10.15+) — [Apple](https://developer.apple.com/documentation/avfaudio/avaudioionode/setvoiceprocessingenabled(_:)).
  - `AVAudioVoiceProcessingOtherAudioDuckingConfiguration` (macOS 14+): `enableAdvancedDucking` "ducks other audio based on the presence of voice activity", and `duckingLevel` sets how much — [Apple](https://developer.apple.com/documentation/avfaudio/avaudiovoiceprocessingotheraudioduckingconfiguration).
- **FlowShip's existing behavior.** Esc already cancels dictation with a 3 s undo, and the Swift engine owns microphone capture and interface sounds on macOS [verified] — [architecture.md](file:///Users/nealrau/Desktop/Projects/Flowship/docs/architecture.md).

### Inferences
- **Text shaping before TTS** (the text stays on screen in full):
  - Strip markdown, URLs and code blocks, and speak a short spoken version of anything code-like ("I've put the command on screen").
  - Expand numbers and abbreviations; Phonon's `lang` sets its own text normalization.
  - Avoid exclamation-heavy phrasing.

  This matters most for small models, which have limited text normalization. For example, Soprano warns that "mispronunciation of uncommon words may occur" [verified] — [Soprano](https://huggingface.co/ekwek/Soprano-1.1-80M). The general rule is [inferred].
- **Streaming design:**
  - Segment LLM tokens into sentences. Make the first chunk short (a clause of about 8–15 words) to reach first audio quickly, then use full sentences of about 50–200 tokens.
  - Synthesize at most one chunk ahead, so a stop wastes little work and memory stays low.
  - Cross-fade or trim silence at chunk joins (Kitten's warning about seams).
  - Keep each chunk's character span so the UI can highlight what is being spoken and can report "heard up to here" after an interruption.

  [inferred from the chunking findings]
- **Calm defaults:**
  - Default voice: an even, low-arousal one (e.g. Phonon Hadley or Preston).
  - Rate: about 0.9–1.0x, using Phonon `duration_delta` or Apple `rate`.
  - Phonon `temperature`: modest, for stable delivery.
  - No laughter or sigh tags by default, even on engines that support them; tags in short assistant replies risk sounding performative.
  - Let users pick "brighter" voices (e.g. Zoey, Pippa) themselves.

  [inferred]
- **Interruption:**
  - Esc stops playback within one audio buffer through the callback or `stopSpeaking(.immediate)`, cancels pending synthesis, and flushes the queue.
  - "User starts talking" needs the mic open during playback, with VAD on top of echo-cancelled input.
  - On Mac: enable voice processing on the engine's input node and play TTS through the same AVAudioEngine, so the canceller has the reference signal.
  - On Windows: no system canceller is wired in (cpal), so default to push-to-talk or headphones until an echo canceller is added.
  - After a barge-in, send the LLM only the text actually played.

  [inferred from the Apple docs and the barge-in sources]
- **Ducking:** enable advanced ducking with a moderate level while the agent speaks, and restore audio afterwards. A simpler fallback is to duck only FlowShip's own sounds [inferred from the Apple ducking docs].

### Gaps
- No primary measurements of perceived calmness for any voice. Voice selection will need a small internal listening test.
- I did not verify how Apple voice processing interacts with the Swift engine's existing capture setup, or whether macOS voice-processing ducking affects media apps as expected.
- No sourced latency numbers for cross-fading or chunk-boundary handling in `ptts`.

## 5. What voice-cloning and impersonation policies must FlowShip respect?

### Takeaway
Ship **stock voices only, with no cloning**, in v1. Never name or style a voice after a real person. Make clear that speech is AI-generated: the on-screen text already helps.

This choice satisfies every model license considered and steers clear of the strictest rules:
- Kyutai's and Supertonic's bans on impersonation without consent.
- Apple's own-voice, noncommercial Personal Voice terms.
- StyleTTS 2's disclosure duty.
- Non-commercial weights.

It also keeps FlowShip clear of the EU AI Act deep-fake disclosure duty (Art. 50(4)) and the evolving US likeness laws.

Art. 50(2) is the open legal question. It requires machine-readable marking of synthetic audio from AI providers, and its application date, per law-firm summaries, is now. Whether it covers an assistant reading its own text aloud needs legal review.

### Cited Findings
- **Model-level policies** [verified]:
  - Pocket TTS prohibits "voice impersonation or cloning without explicit and lawful consent" and presenting output "as genuine recordings of real people or events" — [Pocket TTS](https://huggingface.co/kyutai/pocket-tts).
  - Phonon asks users not to impersonate real people, deceive listeners, or clone without consent, and to disclose synthetic speech where it matters. The card says instant cloning and voice design are offered only through Gradium Studio, not the open model — [Phonon card](https://huggingface.co/gradium/phonon-31m-en). But the runtime README also documents cloning "from a 10-second recording with `clone-voice.py`" — [xn-ptts](https://github.com/gradium-ai/xn-ptts). **These two statements conflict.**
  - Supertonic's OpenRAIL-M Attachment A (g) bans uses "To impersonate or attempt to impersonate (e.g. deepfakes) others without their consent". Section 5 makes Attachment A binding use-based restrictions — [LICENSE](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE).
  - StyleTTS 2 pre-trained models: "you agree to inform the listeners that the speech samples are synthesized … unless you have the permission to use the voice you synthesize" — [StyleTTS2](https://github.com/yl4579/StyleTTS2).
  - Kyutai TTS 1.6B has no watermark, because "watermarking can easily be deactivated for open source models". Kyutai instead restricts cloning to precomputed embeddings — [Kyutai TTS](https://huggingface.co/kyutai/tts-1.6b-en_fr).
  - Chatterbox embeds a Perth watermark in "every audio file", and NeuTTS includes a Perth watermark by default — [Chatterbox](https://github.com/resemble-ai/chatterbox); [NeuTTS](https://github.com/neuphonic/neutts).
  - Magpie "removed zero-shot voice-cloning capability for security reasons" — [Magpie](https://huggingface.co/nvidia/magpie_tts_multilingual_357m).
  - Dia2 says "Do not produce audio resembling real individuals without permission" — [Dia2](https://github.com/nari-labs/dia2).
  - Spark-TTS forbids "unauthorized voice cloning, impersonation, fraud, scams, deepfakes" — [Spark-TTS](https://github.com/SparkAudio/Spark-TTS).
  - KaniTTS-2 lists "Impersonating individuals without consent" as a misuse — [KaniTTS-2](https://huggingface.co/nineninesix/kani-tts-2-en).
- **Non-commercial weights to avoid** [verified]: F5-TTS (CC-BY-NC), Llasa (CC-BY-NC-4.0), Spark-TTS and Llama-OuteTTS-1B (CC-BY-NC-SA-4.0), Phonon 40m (CC BY-NC 4.0), Breeze TTS 2, and Pocket TTS voices taken from Expresso (CC-BY-NC-4.0) — [F5](https://github.com/SWivid/F5-TTS); [Llasa](https://huggingface.co/HKUSTAudio/Llasa-1B); [Spark](https://huggingface.co/SparkAudio/Spark-TTS-0.5B); [OuteTTS 1B](https://huggingface.co/OuteAI/Llama-OuteTTS-1.0-1B); [xn-ptts](https://github.com/gradium-ai/xn-ptts); [Breeze](https://huggingface.co/BreezeBlue/Breeze-TTS-2); [tts-voices](https://huggingface.co/kyutai/tts-voices).
- **Apple Personal Voice** is limited to the user's own voice, on device, for "personal, noncommercial use", and only in apps the user allows [verified] — [Apple](https://support.apple.com/guide/mac-help/mchl4b5f02ec/mac).
- **EU AI Act Article 50** [secondary: unofficial consolidated text] — [AI Act Art. 50](https://artificialintelligenceact.eu/article/50/):
  - 50(1): providers must ensure people "are informed that they are interacting with an AI system" unless obvious.
  - 50(2): providers of systems "generating synthetic audio … shall ensure that the outputs … are marked in a machine-readable format and detectable as artificially generated". This does not apply where the system performs "an assistive function for standard editing or do[es] not substantially alter the input data … or the semantics thereof".
  - 50(4): deployers of deep fakes must disclose them.
  - The site says Article 50 applies from 2 August 2026.
- **The Digital Omnibus delay** [secondary: law-firm and search summaries] — [CMS](https://cms.law/en/gbr/publication/digital-omnibus-on-ai-adjusted-timelines-and-transitional-provisions-explained); [Ropes & Gray](https://www.ropesgray.com/en/insights/viewpoints/2026/08/102nfqm/you-talkin-to-me-operationalising-the-eu-ai-acts-transparency-obligations); [EP press release](https://www.europarl.europa.eu/news/en/press-room/20260611IPR45207/ai-act-ep-approves-simplification-measures-and-nudifier-app-ban):
  - It moves the 50(2) marking deadline to 2 December 2026, only for systems already on the market before 2 August 2026.
  - Articles 50(1), (3) and (4) are not delayed.
  - Reported as Regulation (EU) 2026/1744, published 24 July 2026.
- **US NO FAKES Act** [verified for the committee vote; secondary for the rest] — [Sen. Blackburn release](https://www.blackburn.senate.gov/2026/6/blackburn-coons-bipartisan-bill-to-protect-individuals-and-creators-from-deepfakes-passes-senate-judiciary-committee); [Manatt](https://www.manatt.com/insights/newsletters/client-alert/congress-reintroduces-the-no-fakes-act-what-s-new-in-the-2026-bill); [HK Law](https://hklaw.com/en/insights/publications/2026/06/senate-judiciary-committee-advances-legislation-to-protect-name); [tracker](https://action.freespeechcoalition.com/bill/no-fakes-act-of-2026-us-s-4591/):
  - Reintroduced in May 2026; the Senate Judiciary Committee advanced it unanimously in June 2026; a tracker shows it on the Senate calendar from 24 June 2026.
  - It would create civil liability for unauthorized digital replicas (reported $5,000 per work for individuals and $25,000 for companies), add DMCA-style counter-notices, and preempt future state laws.
  - Tennessee's ELVIS Act is described as the first state law of this kind.

### Inferences
- **v1 policy for FlowShip:**
  1. Stock voices only, each from a license that permits commercial use: Phonon 31M Apache-2.0; Kokoro Apache-2.0; Kitten 2 Mini Apache-2.0 if confirmed; Magpie under the NVIDIA Open Model License.
  2. Do not ship a cloning UI, and do not include Phonon's `audio` cloning feature or Pocket TTS's cloning repo.
  3. Give voices neutral first names, not celebrity names or "sounds like X" descriptions.
  4. Show the "AI voice" state in the UI, and keep the reply text visible.
  5. Record each voice's source and license in an in-app credits screen (CC-BY voices such as VCTK-based ones require attribution).
  6. Exclude non-commercial voices, such as Expresso-derived Pocket voices.

  [inferred from the license findings]
- **If cloning is added later,** restrict it to the user's own voice with a recorded consent step (for example, reading a randomly generated phrase), keep the cloned voice local, add a watermark (Perth-style), and do not export it. On Mac, prefer pointing users to Apple Personal Voice, which handles consent and own-voice checks at the OS level [inferred].
- **Art. 50(2) marking.** A local assistant reading its own reply aloud might fall under the "does not substantially alter the input … semantics" exemption, but that is a legal reading I cannot confirm. Ask counsel. If marking is required, the low-cost option is an inaudible watermark on saved or exported audio, since live playback isn't distributed [inferred; needs legal review].
- **Open-weight licenses pass to users.** OpenRAIL-M expects its use restrictions to be passed on to users. If FlowShip downloads OpenRAIL-M weights (Supertonic), its terms of use should repeat Attachment A [inferred from the OpenRAIL-M structure; check the full license text].

### Gaps
- I did not read the final Official Journal text of the Digital Omnibus or official guidance on whether TTS of an assistant's own replies needs Art. 50(2) marking.
- I did not read the Tennessee ELVIS Act's text or check whether it reaches tool developers. I did not check other US state laws (e.g. California digital-replica statutes) or the FTC impersonation rule's current scope.
- The Stellon Labs Community License (Kitten TTS 2 family) and the NeuTTS Open License 1.0 were not read in full. Secondary summaries only, or gated.
- I did not check the per-voice licenses of Phonon's catalogue beyond the repo-level Apache-2.0 tag. The voice card shows `apache-2.0` with no separate voice license [verified] — [phonon-voices](https://huggingface.co/gradium/phonon-voices).
