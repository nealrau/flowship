# Small local LLMs and runtimes for dictation cleanup (Role A) and tool-calling agents (Role B) on Apple Silicon, as of 2026-12-02

Tag legend: **[verified]** = read directly from a primary source (official docs, model card, official leaderboard data, crate source), or the primary record of a community benchmark (marked "community"). **[verified-local]** = observed on this project's build machine on 2026-12-02 (macOS 27.2.1, Xcode Command Line Tools only, no Xcode; chip reports "Apple M6", 16 GB). It is not an M1/M2, so local latency numbers are an upper bound for older Macs. **[secondary]** = third-party or aggregator page, or a search-result excerpt I could not open; use with caution. **[inferred]** = my deduction, with the reason given.

## Q1. What is the smallest model that does reliable transcript cleanup, and the smallest that does reliable tool calling? (candidate comparison and per-role recommendation)

### Takeaway
No independent benchmark measures "dictation cleanup" directly. The evidence points to the 1.2B–2B instruction-tuned, non-thinking class as the smallest prompt-only floor for cleanup: Qwen3-1.7B, LFM2.5-1.2B, Granite-4.0-H-1B, LFM3-1.7B and Qwen3.5-2B. Sub-1B models score about 52–55 on IFEval and are unlikely to handle self-corrections reliably without fine-tuning.

For tool calling, the only independent leaderboard (BFCL V4, updated 2026-04-12) puts Qwen3-4B-Instruct-2507 at the top of the Apache-licensed models of 4B or less. Qwen3-1.7B is the smallest with strong single-call accuracy (83% non-live AST, 75% live). Every Apache-licensed small model is weak at multi-turn (22% or less); only the non-commercial xLAM-2 1B/3B models do better (36% and 58%).

Recommendation:
- **Role A:** Apple Foundation Models where available. Otherwise use Qwen3-1.7B (non-thinking, Apache-2.0, 1.1 GB), with LFM2.5-1.2B or Granite-4.0-H-1B as lighter alternatives.
- **Role B:** Qwen3-4B-Instruct-2507 on 16 GB Macs and Qwen3-1.7B on 8 GB Macs, both with grammar- or JSON-schema-constrained decoding and a small tool set. Apple Foundation Models' Tool protocol works for simple single-tool commands.

### Cited Findings

#### Candidate snapshot (release, size, context, license, languages)
All GGUF sizes are Q4_K_M files read from the Hugging Face API on 2026-12-02 (decimal GB) [verified]. Parameter counts are Hugging Face safetensors totals [verified].

| Model | Released (HF repo created) | Params | Q4_K_M GGUF | Context | License | Languages |
|---|---|---|---|---|---|---|
| Qwen3-0.6B / 1.7B / 4B | 2025-04-27 | 0.75B / 2.03B / 4.02B | 0.397 / 1.107 / 2.497 GB ([unsloth/Qwen3-1.7B-GGUF](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF)) | 32K for 0.6B/1.7B and 128K for 4B in Table 1 of the [Qwen3 tech report](https://arxiv.org/html/2505.09388v1); config.json max_position_embeddings is 40,960 for all three | Apache-2.0 ([HF](https://huggingface.co/Qwen/Qwen3-1.7B)) | 119 languages and dialects ([report](https://arxiv.org/html/2505.09388v1)) |
| Qwen3-4B-Instruct-2507 | 2025-08-05 | 4.0B | 2.497 GB ([unsloth](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF)) | 262,144 native ([card](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507)) | Apache-2.0 | (Qwen3 family) |
| Qwen3.5-0.8B / 2B / 4B | 2026-02-27/28 (public release 2026-03-02 per [Artificial Analysis](https://artificialanalysis.ai/articles/qwen3-5-small-models) [secondary]) | 0.87B / 2.27B / 4.66B (include vision encoder) | 0.533 / 1.281 / 2.741 GB ([unsloth/Qwen3.5-2B-GGUF](https://huggingface.co/unsloth/Qwen3.5-2B-GGUF)) | 262,144 native ([card](https://huggingface.co/Qwen/Qwen3.5-2B)) | Apache-2.0 | 201 languages and dialects ([card](https://huggingface.co/Qwen/Qwen3.5-2B)) |
| Qwen2.5-0.5B / 1.5B / 3B (older, Sept 2024) | 2024-09-16/17 | 0.49B / 1.54B / 3.09B | 0.491 / 1.117 / 2.105 GB ([Qwen GGUF](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF)) | not checked | 0.5B/1.5B Apache-2.0; **3B "qwen-research" (non-commercial)** ([LICENSE](https://huggingface.co/Qwen/Qwen2.5-3B-Instruct/blob/main/LICENSE)) | not checked |
| Gemma 3 270M / 1B / 4B | 2025-07-30 / 2025-03-10 / 2025-02-20 | 0.27B / 1.0B / 4.3B | 0.253 / 0.806 / 2.490 GB ([unsloth](https://huggingface.co/unsloth/gemma-3-1b-it-GGUF)) | 32K (270M, 1B), 128K (4B) ([gemma.ai](https://gemma.ai/models/gemma-3/)) | Gemma Terms of Use. Google's HF repos are gated with manual approval; the unsloth mirrors are not gated | 140+ ([gemma.ai](https://gemma.ai/models/gemma-3/)) |
| Gemma 3n E2B / E4B | 2025-06 | 5.44B / 7.85B raw (E2B "effective memory load" 1.91B) | 3.027 / 4.539 GB ([unsloth](https://huggingface.co/unsloth/gemma-3n-E2B-it-GGUF)) | 32K ([gemma.ai](https://gemma.ai/models/gemma-3n/)) | Gemma Terms | 140+ |
| Gemma 4 E2B / E4B | blog dated 2026-04-02 ([Google OSS blog](https://opensource.googleblog.com/2026/03/gemma-4-expanding-the-gemmaverse-with-apache-20.html)); HF repo created 2026-03-02 | 2.3B effective (5.1B with embeddings) / 4.5B effective (8B) | 3.107 / 4.977 GB ([unsloth](https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF)) | 128K ([card](https://huggingface.co/google/gemma-4-E2B-it)) | **Apache-2.0**, the first Gemma under it ([blog](https://opensource.googleblog.com/2026/03/gemma-4-expanding-the-gemmaverse-with-apache-20.html)) | "over 140 languages", "35+ out-of-the-box" ([card](https://huggingface.co/google/gemma-4-E2B-it)) |
| FunctionGemma 270M | 2025-10-08 (repo) | 0.27B | 0.253 GB ([unsloth](https://huggingface.co/unsloth/functiongemma-270m-it-GGUF)) | 32K ([card](https://huggingface.co/google/functiongemma-270m-it)) | Gemma Terms (gated) | evaluated in English only |
| Llama 3.2 1B / 3B (older, 2024-09-25) | 2024-09-18 | 1.24B / 3.21B | 0.808 / 2.019 GB ([unsloth](https://huggingface.co/unsloth/Llama-3.2-1B-Instruct-GGUF)) | 128K ([card](https://huggingface.co/meta-llama/Llama-3.2-1B-Instruct)) | Llama 3.2 Community License (Meta repos gated; unsloth mirror not gated) | 8 official |
| Phi-4-mini-instruct | Feb 2025 | 3.84B | 2.492 GB ([unsloth](https://huggingface.co/unsloth/Phi-4-mini-instruct-GGUF)) | 128K ([card](https://huggingface.co/microsoft/Phi-4-mini-instruct)) | MIT | 23 listed (header says 24) |
| SmolLM3-3B | 2025-07-08 | 3.08B | 1.915 GB ([unsloth](https://huggingface.co/unsloth/SmolLM3-3B-GGUF)) | 64K trained, 128K with YaRN ([blog](https://huggingface.co/blog/smollm3)) | Apache-2.0 ([card](https://huggingface.co/HuggingFaceTB/SmolLM3-3B)) | 6 main (en, fr, es, de, it, pt) |
| Granite 4.0 Nano: H-1B / 1B / H-350M | 2025-10-28 | 1.46B / 1.63B / ~0.35B | 0.901 / 1.024 / 0.223 GB ([ibm-granite GGUF](https://huggingface.co/ibm-granite/granite-4.0-h-1b-GGUF)) | 128K ([card](https://huggingface.co/ibm-granite/granite-4.0-h-1b)) | Apache-2.0 | 12 |
| Granite 4.0 Micro / H-Micro (3B) | 2025-09-16 | 3.40B / 3.19B | 2.100 / 1.943 GB ([ibm-granite](https://huggingface.co/ibm-granite/granite-4.0-h-micro-GGUF)) | 128K (config) | Apache-2.0 | (Granite family) |
| LFM2.5-1.2B-Instruct (Liquid) | 2026-01-06 | 1.17B | 0.731 GB ([LiquidAI GGUF](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Instruct-GGUF)) | 32,768 per the card ([card](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Instruct)); config says 128000 | LFM Open License v1.0 (revenue threshold, see Q5) | 8 |
| LFM2.5-2.6B | 2026-07-28 (blog 2026-08-04) | 2.70B | 1.674 GB ([LiquidAI](https://huggingface.co/LiquidAI/LFM2.5-2.6B-GGUF)) | 128K ([blog](https://huggingface.co/blog/LiquidAI/lfm2-5-2-6b)) | LFM Open License v1.0 | not checked |
| LFM3-1.7B | 2026-10-23 (blog 2026-10-27) | 1.73B | 1.100 GB ([LiquidAI](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF)) | 256K ([card](https://huggingface.co/LiquidAI/LFM3-1.7B)) | LFM Open License v1.0 | 16 (en, ar, zh, fr, de, it, ja, ko, pt, es, vi, th, id, hi, ru, pl) |
| Apple on-device Foundation Model | ships with OS; 3 model versions so far (26.0–26.3, 26.4, 27.0) ([docs](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)) | ~3B, 2-bit QAT ([Apple ML](https://machinelearning.apple.com/research/apple-foundation-models-2025-updates)) | no download (OS-managed) | 4096 tokens per session on 26.x ([TN3193](https://developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window)); 8192 on the 27.0 model (see Q4) | Apple acceptable-use requirements | 15 at 2025 launch; Apple Intelligence now lists 16 |

- Qwen3.5 small models are hybrids: 18 Gated DeltaNet ("linear_attention") layers plus 6 full-attention layers for 0.8B/2B, and 24 + 8 for 4B. They are natively multimodal ([config.json](https://huggingface.co/Qwen/Qwen3.5-2B/blob/main/config.json); [card](https://huggingface.co/Qwen/Qwen3.5-2B)) [verified].
  - 0.8B and 2B default to non-thinking. 4B defaults to thinking.
  - The `/think` and `/nothink` soft switches are not supported.
  - The 2B "is more prone to entering thinking loops" ([2B card](https://huggingface.co/Qwen/Qwen3.5-2B); [4B card](https://huggingface.co/Qwen/Qwen3.5-4B); [0.8B README](https://huggingface.co/Qwen/Qwen3.5-0.8B)) [verified].
- No Qwen3.6, 3.7 or 3.8 model of 4B or less was found. The Qwen3.6 open releases are 27B and 35B-A3B, and Qwen3.8 is 27B and above ([NYU Shanghai RITS](https://rits.shanghai.nyu.edu/ai/qwen3-6-35b-a3b-alibaba-open-sources-a-frontier-class-agentic-coder/); [The New Stack](https://thenewstack.io/qwen38-flash-previews-qwen4/)) [secondary].
- Gemma 4 E2B/E4B accept text, image and audio input and have "native function-calling support". Thinking is toggled with `<|think|>` in the system prompt ([card](https://huggingface.co/google/gemma-4-E2B-it)) [verified].
- LFM3-1.7B is "designed for local agents, tool calling, structured outputs". It emits XML `<tool_call>` blocks and supports deferred tool loading. The card says it is "not recommended for agentic coding or complex multi-step reasoning" ([card](https://huggingface.co/LiquidAI/LFM3-1.7B)) [verified].
- LFM2.5-1.2B writes Pythonic tool calls by default and can be told to emit JSON. It is "not recommended for knowledge-intensive tasks and programming" ([card](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Instruct)) [verified].
- Granite 4.0 Nano emits `<tool_call>{"name":…, "arguments":…}</tool_call>` from OpenAI-style function schemas ([card](https://huggingface.co/ibm-granite/granite-4.0-h-1b)) [verified].
- Phi-4-mini expects tools inside `<|tool|>…<|/tool|>` in the system prompt ([card](https://huggingface.co/microsoft/Phi-4-mini-instruct)) [verified].
- SmolLM3 takes `xml_tools` or `python_tools`. Extended thinking is on by default and toggled with `/think` or `/no_think` ([blog](https://huggingface.co/blog/smollm3)) [verified].

#### Tool calling: independent evidence (BFCL V4 leaderboard)
Source: [BFCL leaderboard](https://gorilla.cs.berkeley.edu/leaderboard.html), page "Last Updated: 2026-04-12", 109 models; data from [data_overall.csv](https://gorilla.cs.berkeley.edu/data_overall.csv) (file last-modified 2026-10-17) [verified]. "Overall" includes agentic web-search and memory tasks. Non-live and live AST measure single-turn call correctness.

| Model (mode) | Rank / 109 | Overall | Non-live AST | Live | Multi-turn | Irrelevance detection | License |
|---|---|---|---|---|---|---|---|
| xLAM-2-3b-fc-r (FC) | 42 | 41.22% | 82.96% | 62.92% | 58.38% | 63.45% | **cc-by-nc-4.0** |
| Qwen3-4B-Instruct-2507 (FC) | 54 | 35.68% | 87.88% | 76.39% | 22.12% | 84.93% | apache-2.0 |
| xLAM-2-1b-fc-r (FC) | 65 | 30.44% | 69.04% | 55.14% | 36.00% | 64.47% | **cc-by-nc-4.0** |
| Qwen3-1.7B (FC) | 71 | 28.41% | 82.92% | 74.61% | 11.00% | 76.54% | apache-2.0 |
| Hammer2.1-1.5b (FC) | 75 | 27.88% | 82.98% | 69.50% | 15.62% | 79.40% | **cc-by-nc-4.0** |
| Qwen3-0.6B (FC) | 92 | 23.93% | 71.79% | 56.62% | 3.62% | 80.84% | apache-2.0 |
| Llama-3.2-3B-Instruct (FC) | 98 | 21.95% | 82.67% | 58.33% | 4.00% | 52.06% | Llama |
| Gemma-3-4b-it (Prompt) | 101 | 19.62% | 61.12% | 60.84% | 0.38% | 53.94% | Gemma terms |
| Granite-4.0-350m (FC) | 103 | 18.98% | 67.92% | 46.11% | 2.50% | 60.84% | Apache-2.0 |
| Llama-3.2-1B-Instruct (FC) | 107 | 10.82% | 38.38% | 11.77% | 0.00% | 51.57% | Llama |
| Gemma-3-1b-it (Prompt) | 109 (last) | 7.17% | 20.21% | 11.84% | 0.00% | 33.18% | Gemma terms |

- The leaderboard does not list Qwen3.5, Gemma 4, LFM2/2.5/3, SmolLM3, Phi-4-mini, Granite 4.0 1B/H-1B or Apple's model. For those, only vendor-reported numbers exist ([CSV](https://gorilla.cs.berkeley.edu/data_overall.csv)) [verified].

#### Tool calling and instruction following: vendor-reported numbers (not comparable across tables)
- Qwen3 tech report ([arXiv HTML](https://arxiv.org/html/2505.09388v1)) [verified]:

  | Model | Mode | BFCL v3 | IFEval (strict prompt) | Multi-IF |
  |---|---|---|---|---|
  | Qwen3-4B | non-thinking | 57.6 | 81.2 | 61.3 |
  | Qwen3-1.7B | non-thinking | 52.2 | 68.2 | 44.7 |
  | Qwen3-0.6B | non-thinking | 44.1 | 54.5 | 33.3 |
  | Qwen3-4B | thinking | 65.9 | 81.9 | 66.3 |
  | Qwen3-1.7B | thinking | 56.6 | 72.5 | 51.2 |
  | Qwen3-0.6B | thinking | 46.4 | 59.2 | 36.1 |
  | Gemma-3-1B-IT | (baseline) | 16.3 | 54.5 | 32.8 |
  | Phi-4-mini | (baseline) | 31.3 | 68.6 | 40.5 |
  | Qwen2.5-1.5B-Instruct | (baseline) | 47.8 | 42.5 | 20.2 |
  | Qwen2.5-3B-Instruct | (baseline) | 50.4 | 58.2 | 32.3 |

- Qwen3-4B-Instruct-2507: IFEval 83.4, BFCL-v3 61.9, TAU1-Retail 48.7, TAU2-Retail 40.4, MMLU-ProX 61.6. Non-thinking only ([card README](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507)) [verified]. Qwen3-4B-Thinking-2507: IFEval 87.4, BFCL-v3 71.2 ([card](https://huggingface.co/Qwen/Qwen3-4B-Thinking-2507)) [secondary: quoted by a search result, not re-checked].
- Qwen3.5 ([2B card](https://huggingface.co/Qwen/Qwen3.5-2B); [4B card](https://huggingface.co/Qwen/Qwen3.5-4B)) [verified]:
  - 0.8B: IFEval 52.1 (non-thinking) / 44.0 (thinking); BFCL-V4 25.3 (thinking); TAU2 11.6.
  - 2B: IFEval 61.2 / 78.6; BFCL-V4 43.6 (thinking); TAU2 48.8.
  - 4B (mode not labeled; defaults to thinking): IFEval 89.8, IFBench 59.2, BFCL-V4 50.3, TAU2 79.9.
- LFM2.5-1.2B-Instruct card ([card](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Instruct)) [verified]:

  | Model | IFEval | IFBench | Multi-IF | BFCLv3 |
  |---|---|---|---|---|
  | LFM2.5-1.2B-Instruct | 86.23 | 47.33 | 60.98 | 49.12 |
  | Qwen3-1.7B | 73.68 | 21.33 | 56.48 | 46.30 |
  | Granite 4.0-1B | 79.61 | 21.00 | 43.65 | 52.43 |
  | Llama 3.2 1B | 52.37 | 15.93 | 30.16 | 21.44 |
  | Gemma 3 1B | 63.25 | 20.47 | 44.31 | 16.64 |

- Liquid's LFM3 blog ([blog](https://www.liquid.ai/blog/lfm3)) [verified as vendor claims]:

  | Model | BFCL V4 | IFEval | IFBench | τ³-bench |
  |---|---|---|---|---|
  | LFM3-1.7B | 71.39 | 96.66 | 73.03 | 68.01 |
  | LFM2.5-2.6B | 55.89 | 95.39 | 60.48 | 56.77 |
  | Gemma 4 E4B | 48.25 | 90.02 | 44.56 | 33.53 |
  | Qwen3.5 4B | 55.12 | 92.52 | 38.16 | 65.98 |

  The earlier LFM2.5-2.6B blog gives that model BFCLv4 56.88, versus Gemma 4 E2B 36.98, E4B 46.39, Qwen3.5-4B 50.56 and Qwen3.5-9B 60.13 ([HF blog](https://huggingface.co/blog/LiquidAI/lfm2-5-2-6b)) [verified as vendor claims].
- Granite 4.0 Nano card ([card](https://huggingface.co/ibm-granite/granite-4.0-h-1b)) [verified]:

  | Model | IFEval average | BFCL v3 |
  |---|---|---|
  | 350M | 55.4 | 39.32 |
  | H-350M | 61.63 | 43.32 |
  | 1B | 77.38 | 54.82 |
  | H-1B | 78.53 | 50.21 |

- Llama 3.2 instruct (older, 2024). 1B: IFEval 59.5, BFCL V2 25.7, Nexus 13.5. 3B: IFEval 77.4, BFCL V2 67.0, Nexus 34.3 ([card](https://huggingface.co/meta-llama/Llama-3.2-1B-Instruct)) [verified].
- SmolLM3 card, no-think mode: IFEval 76.7 and "BFCL" 92.3, versus Qwen3-1.7B 74.0 / 89.5 and Qwen3-4B 68.9 / 95.0 ([README](https://huggingface.co/HuggingFaceTB/SmolLM3-3B)) [verified]. These "BFCL" values are far above Qwen's own BFCL v3 scores for the same Qwen models (52.2 and 57.6), so they must come from a different subset or harness [inferred].
- Gemma 3 instruct IFEval as reported by Google: 270M 51.2, 1B 80.2, 4B 90.2 ([gemma.ai](https://gemma.ai/models/gemma-3/)) [verified]. This conflicts with third-party harnesses: 54.5 in the Qwen3 report and 63.25 on the LFM2.5 card for Gemma 3 1B (sources above).
- FunctionGemma 270M is "intended to be fine-tuned for your specific function-calling task" and is "not intended for use as a direct dialogue model" ([card](https://huggingface.co/google/functiongemma-270m-it)) [verified].
  - BFCL Simple 61.6, Multiple 63.5, Parallel 39, Live Simple 36.2, Live Multiple 25.7, Irrelevance 73.7.
  - Mobile Actions accuracy rose from 58% (base) to 85% (fine-tuned).
- Apple's on-device model "performs favorably against the slightly larger Qwen-2.5-3B across all languages" and is "competitive against the larger Qwen-3-4B and Gemma-3-4B in English" in human evaluations. No numeric BFCL score is published ([Apple ML Research](https://machinelearning.apple.com/research/apple-foundation-models-2025-updates)) [verified].

#### Transcript cleanup (disfluency and self-correction) evidence
- DRES ([arXiv 2509.20321](https://arxiv.org/html/2509.20321v2)) [verified] benchmarks LLM disfluency removal on gold Switchboard transcripts.
  - Models: Qwen3 0.6B/1.7B/4B/8B, Llama-3.2 1B/3B, Phi-4-mini, MobileLLM 125M–1B, GPT-4o/4o-mini and o4-mini.
  - Segmenting input into about 4-sentence chunks "consistently" helps.
  - Reasoning models "systematically shift toward aggressive over-deletion".
  - Fine-tuning lifts Llama-3B's word-level F1 "from the high–60s to above 90".
  - Recommendation R1: a small, under-deleting model "such as Qwen3-1.7B" for edge, real-time use.
  - Per-model scores appear only in figures.
- A summary of DRES says "Qwen3-1.7B underperforms both smaller and larger variants", so scaling is non-monotonic ([aitopics summary](https://aitopics.org/doc/arxivorg:98B47D97)) [secondary].
- Local Apple Foundation Models test, run on 2026-12-02 on the macOS 27.2.1 machine (model API: [SystemLanguageModel](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)) [verified-local]:
  - Input: a 47-word raw utterance with "um/uh/like", a doubled "the the", and "at three, actually four".
  - With a one-line zero-shot instruction, the model removed fillers and repeats but kept "at three, actually four" (self-correction **not** applied).
  - With an explicit rule ("when the speaker corrects themselves… keep only the correction") plus one example, the output was "…the meeting is at four on Thursday…", which is correct.

### Inferences
- **Smallest reliable cleanup model.** About 1.2–2B, non-thinking, with an explicit rule list and 1–3 examples. Candidates: Qwen3-1.7B, LFM2.5-1.2B, Granite-4.0-H-1B, Qwen3.5-2B and LFM3-1.7B. [inferred]
  - Sub-1B models (Qwen3-0.6B, Qwen3.5-0.8B, Gemma-3-270M, Granite-350M) score about 51–61 on IFEval in these tables, so formatting and self-correction rules will be followed inconsistently.
  - DRES names Qwen3-1.7B for edge use.
  - Even the roughly 3B Apple model needed an explicit self-correction rule.
  - A fine-tuned sub-1B model could close the gap. DRES's fine-tuning gains and FunctionGemma's 58%→85% jump suggest this, but no cleanup-specific fine-tune was found.
- **Use non-thinking modes for cleanup.** DRES found reasoning models over-delete, and thinking tokens add latency. [inferred]
- **Smallest reliable tool caller.** Qwen3-1.7B (Apache-2.0) for single-step commands: about 83% non-live and 75% live AST on BFCL V4. Qwen3-4B-Instruct-2507 is the most reliable Apache model of 4B or less on the same independent leaderboard (88% / 76%, 85% irrelevance detection). [inferred]
  - Multi-turn accuracy is 22% or less for every Apache small model. Role B should therefore plan in app code or one model step at a time, with a small, fixed tool set.
  - Use constrained decoding (llama-server JSON schema or grammar, see Q3) so malformed JSON cannot occur.
- Higher-scoring small tool callers have non-commercial licenses (xLAM-2 1B/3B and Hammer2.1 are CC-BY-NC-4.0 in the BFCL data), so they don't suit an MIT/Apache app that may be used commercially. [inferred from license column]
- **Newest candidates to evaluate.** LFM3-1.7B (Oct 2026, 1.1 GB, vendor BFCL V4 71.39) and Qwen3.5-2B/4B. [inferred]
  - Their scores are vendor-reported, and their "BFCL V4" numbers are not the leaderboard's "Overall": Qwen3.5-4B appears as 50.3, 50.56 and 55.12 in three vendor tables.
  - LFM3 also carries the LFM license revenue threshold.
- **Older or weak models to deprioritize.** Gemma-3-1B and Llama-3.2-1B rank last on BFCL V4. Qwen2.5-3B is non-commercial. Llama 3.2 and Qwen2.5 date from 2024. [inferred]
- **Role A recommendation.** [inferred from all of the above]
  1. Apple Foundation Models via a Swift helper when `availability == .available`. No download, about 0.55 s measured locally (Q2), constrained decoding.
  2. Otherwise Qwen3-1.7B Q4_K_M (1.1 GB, Apache-2.0, 119 languages) via llama-server.
  3. A "fast/8 GB" option: LFM2.5-1.2B (0.73 GB; LFM license) or Granite-4.0-H-1B (0.90 GB; Apache-2.0, tiny KV cache).
  4. Validate all of these on an in-house dictation test set.
- **Role B recommendation.** [inferred]
  1. Qwen3-4B-Instruct-2507 Q4_K_M (2.5 GB, Apache-2.0) on 16 GB Macs; Qwen3-1.7B on 8 GB Macs.
  2. Apple Foundation Models tools for simple single-tool intents. The macro-free tool call succeeded locally in 646 ms (Q4).
  3. Keep 3–5 tools per request, as Apple advises for its model ([TN3193](https://developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window)).
  4. Require user confirmation for shell and file operations.

### Gaps
- No public benchmark scores "dictation cleanup" (fillers, self-corrections, list formatting, style, name spelling from context) across these models. DRES covers only disfluency removal, and its per-model numbers are in figures only. An in-house eval set is required.
- Name spelling from provided context and list formatting were not tested on any model.
- BFCL V4 has no independent scores for Qwen3.5, Gemma 4, LFM2.5/LFM3, SmolLM3, Phi-4-mini, Granite 4.0 1B or Apple's model. Vendor tables use different harnesses.
- No model card was checked for Qwen2.5 context lengths or LFM2.5-2.6B's languages.
- The llama.cpp function-calling docs show a `granite-4.1-3b` GGUF example, so Granite 4.1 apparently exists. It was not researched ([docs](https://github.com/ggml-org/llama.cpp/blob/master/docs/function-calling.md)).

## Q2. What are the realistic latencies and memory on an 8 GB / 16 GB M1/M2 Mac?

### Takeaway
Decode is memory-bandwidth-bound, and cleanup output is about as long as its input (about 70–95 tokens for 50 words). On a base M1 a 1B 4-bit model decodes at about 68 tok/s (measured), so a full 50-word rewrite takes about 1.1 s of decode alone. On an M2 it is about 0.9 s. A 4B model on a base M1 decodes at only about 22 tok/s with about 140 tok/s prefill (community MLX figures), roughly 4–6 s per utterance.

"Well under 1 s" on base M1/M2 therefore needs a ≤1B-class model and/or n-gram speculative decoding plus prompt caching, Apple Foundation Models, or streaming insertion. Pro/Max chips are 2–3× faster.

Memory is not the binding constraint for 1–2B models: about 1.3–1.7 GB resident at 1–4K context. A 4B model needs about 3–3.5 GB and is comfortable on 16 GB but tight on 8 GB next to Whisper.

### Cited Findings
- Apple: "M2 delivers 100GB/s of unified memory bandwidth — 50 percent more than M1" ([Apple Newsroom, June 2022](https://www.apple.com/newsroom/2022/06/apple-unveils-m2-with-breakthrough-performance-and-capabilities/)) [verified]. That puts the M1 at about 67 GB/s [inferred: 100/1.5].
- Measured on a base M1 (8-core GPU, 16 GB, macOS 26.4) with oMLX v0.2.11, Llama-3.2-1B-Instruct 4-bit, 2026-03-14 ([oMLX entry](https://omlx.ai/benchmarks/wmr9xlia)) [verified, community]:
  - 1k context: prefill 800.4 tok/s, decode 67.8 tok/s, TTFT 1281 ms (for a 1,024-token prompt), peak memory 1.3 GB.
  - 4k context: prefill 796.7 tok/s, decode 50.7 tok/s, peak 1.4 GB.
- Other oMLX community results, from search-result summaries of [omlx.ai/benchmarks](https://omlx.ai/benchmarks) [secondary]:
  - Base M1 (8-core GPU, 16 GB), Qwen3.5-4B 4-bit: prefill 142.1 tok/s, decode 22.2 tok/s at 1k; 20.7 tok/s decode at 4k (2026-03-09).
  - M2 (10-core GPU, 24 GB), Llama-3.2-1B-Instruct: decode 87.2 tok/s at 1k.
  - M4 (10-core GPU), Qwen3-0.6B: decode 167.6 tok/s.
  - M4 Pro, Qwen3-1.7B: decode 170.8 tok/s, prefill 1,455 tok/s, peak 1.7 GB at 1k.
- LocalScore (Mozilla, llamafile/llama.cpp-based), M1 Pro (16-core GPU), Llama 3.2 1B Q4_K_M: generation about 180 tok/s, prompt about 1,204 tok/s, TTFT about 1,002 (presumably ms) ([benchmarklist mirror](https://benchmarklist.com/benchmarks/localscore/); [LocalScore](https://huggingface.co/Mozilla/LocalScore)) [secondary; table garbled in extraction].
- Mac Studio M3 Ultra with MLX 4-bit: Qwen3 1.7B about 276 tok/s; Qwen3 4B about 169 tok/s ([MacRumors forum](https://forums.macrumors.com/threads/mac-studio-m3-ultra-96gb-28-60-llm-performance.2456559)) [secondary].
- Estimate sites conflict with measurements. willitrunai claims about 14 tok/s and a 13.8 s TTFT for Llama 3.2 1B Q4_K_M on an M1 16 GB ([willitrunai](https://willitrunai.com/de/can-run/llama-3.2-1b-on-m1-16gb)) [secondary, estimate], against 67.8 tok/s measured above. Ignore estimate sites.
- On phone CPU, llama.cpp Q4_0 with 1K prefill and 100 decode tokens on a Galaxy S25 Ultra ([LFM2.5 card](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Instruct)) [verified, vendor]:
  - LFM2.5-1.2B: prefill 335, decode 70 tok/s, 719 MB.
  - Qwen3-1.7B: prefill 181, decode 40 tok/s, 1,306 MB.
- LFM2.5-2.6B: "220 tok/s on an Apple M5 Max… in under 2.5 GB of memory" ([HF blog](https://huggingface.co/blog/LiquidAI/lfm2-5-2-6b)) [verified, vendor claim].
- Tokens per word: Apple says a token is "roughly three to four characters in Latin alphabet languages like English" ([TN3193](https://developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window)) [verified]. A 50-word utterance (about 285 characters) is therefore about 70–95 tokens [inferred].
- KV cache per token at f16, computed from each model's Hugging Face config.json (layers × KV heads × head_dim × 2 × 2 bytes; configs [verified], arithmetic [inferred]):

  | Model | KV per token | KV at 4K context | Notes |
  |---|---|---|---|
  | Qwen3-0.6B / 1.7B | 112 KiB | 448 MiB | 28 layers × 8 KV heads × 128 |
  | Qwen3-4B | 144 KiB | 576 MiB | |
  | Llama-3.2-1B | 32 KiB | 128 MiB | |
  | Llama-3.2-3B | 112 KiB | 448 MiB | |
  | Phi-4-mini | 128 KiB | 512 MiB | |
  | SmolLM3-3B | 72 KiB | 288 MiB | |
  | Granite-4.0-1B (dense) | 80 KiB | 320 MiB | |
  | Qwen3.5-0.8B / 2B | 12 KiB | 48 MiB | hybrid: only 6 full-attention layers |
  | Qwen3.5-4B | 32 KiB | 128 MiB | hybrid |
  | LFM2.5-1.2B | 12 KiB | 48 MiB | hybrid: 6 attention layers |
  | Granite-4.0-H-1B | 8 KiB | 32 MiB | 4 attention layers |

  Hybrid models also keep a small fixed recurrent or convolution state [inferred].
  - LFM3-1.7B: KV cache at full 128K context is 1.6 GB, versus 4.3 GB for Qwen3.5-4B ([Liquid](https://www.liquid.ai/blog/lfm3)) [verified, vendor].
- Metal's GPU working-set limit (`recommendedMaxWorkingSetSize`) is about 75% of RAM. A 16 GB Mac mini printed 12,124 MiB, and `sysctl iogpu.wired_limit_mb` can raise it ([levelup article](https://levelup.gitconnected.com/a-16gb-mac-mini-gives-local-ai-11-8gb-not-16-googles-12b-model-still-fit-with-4-6gb-left-43965e5f1a73); [Apple forum](https://developer.apple.com/forums/thread/732035)) [secondary].
- Apple Foundation Models latency, local run on 2026-12-02 (macOS 27.2.1, "Apple M6", 16 GB; streaming API per [docs](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)) [verified-local]:
  - Cleanup of the 47-word utterance after `prewarm()`, three runs: TTFT 421–484 ms, total 520–579 ms, 194-character output.
  - With the longer rule-plus-example instruction: total 551–586 ms.
  - Not representative of M1/M2.
- Apple's DTS engineer (July 2025): "if it is consistently much worse than 20~30/s, I'd suggest that you file a feedback report" ([Apple forums](https://developer.apple.com/forums/thread/791993)) [verified]. Apple's 2025 architecture shares KV caches between blocks, cutting KV memory by 37.5% and "significantly improving the time-to-first-token" ([Apple ML](https://machinelearning.apple.com/research/apple-foundation-models-2025-updates)) [verified].
- Apple Intelligence storage on Mac: "up to 14 GB" for M3 or later with at least 12 GB of unified memory, and "up to 8 GB" for other Macs ([Apple Support](https://support.apple.com/en-us/121115)) [verified]. This space is OS-managed, outside the app's model downloads.

### Inferences
- Estimated cleanup latency for a 50-word utterance (about 75 output tokens; about 300–400 prompt tokens, of which the fixed system/style prefix can be cached by llama-server, see Q3) [inferred from the measured tok/s above; decode time ≈ tokens ÷ decode speed]:

  | Chip | Model | Decode | Prefill (cached / uncached) | Total |
  |---|---|---|---|---|
  | Base M1 | 1B 4-bit | ~1.1 s | ~0.13 s / ~0.45 s | ~1.3–1.6 s |
  | Base M1 | Qwen3-0.6B (~half the bytes) | ~0.7 s | — | ~0.8–1.0 s |
  | Base M1 | Qwen3-1.7B / LFM3-1.7B (~1.1 GB) | ~1.7 s | — | ~1.9–2.5 s |
  | Base M1 | 4B (Qwen3.5-4B community figures) | ~3.4 s | ~0.7 s / ~2.5 s | ~4–6 s |
  | Base M2 | 1B (87 tok/s) | ~0.9 s | — | ~1.0–1.2 s |
  | Base M2 | 1.7B | — | — | ~1.5–1.9 s |
  | M1/M2 Pro (≈200 GB/s) | 1B (~180 tok/s) | — | — | ~0.5–0.7 s |
  | M1/M2 Pro (≈200 GB/s) | 1.7B | — | — | ~0.8–1.1 s |

- Ways to get under 1 s on base chips [inferred]:
  - **N-gram speculative decoding:** cleanup output mostly copies the input, so prompt-lookup or n-gram drafting should accept many tokens per step. llama-server exposes `--spec-type ngram-simple|ngram-mod` (Q3); the gain is unmeasured.
  - **Streaming insertion:** perceived latency drops to TTFT.
  - **Skip the LLM** for short or already-clean utterances.
  - **Apple Foundation Models**, measured at about 0.55 s total on a recent chip; unknown on M1/M2.
- 8 GB Macs: with the GPU cap around 5.3–6 GB (75% rule) and Whisper, macOS and the foreground app resident, keep the LLM at about 2 GB or less resident. That means a 0.6–2B Q4 model at 2–4K context (about 0.5–1.7 GB). A 4B model (about 3–3.5 GB resident) risks memory pressure on 8 GB but is fine on 16 GB. [inferred]
- Gemma 4 E2B/E4B and Gemma 3n GGUFs are 3.0–5.0 GB because per-layer embeddings are included. Despite the "effective 2B/4B" naming they are a poor fit for 8 GB Macs and for the 12 GB disk budget [inferred from verified file sizes].
- Disk budget example: Qwen3-1.7B (1.11 GB) plus Qwen3-4B-Instruct-2507 (2.50 GB) is 3.6 GB, leaving room for Whisper models inside 12 GB [inferred from verified sizes].

### Gaps
- No measured llama.cpp (Metal, Q4_K_M) numbers were found for Qwen3, LFM or Granite on base M1/M2.
  - The canonical llama.cpp Apple Silicon thread ([discussion #4167](https://github.com/ggml-org/llama.cpp/discussions/4167)) could not be fetched; GitHub was unreachable from this environment.
  - The M1/M2 figures above are MLX community runs or estimates.
  - Recommended: run `llama-bench -m <gguf> -p 512 -n 128` on an 8 GB M1 Air and an M2.
- Apple Foundation Models latency on M1/M2 was not measured (only the local newer chip). Tokens/s is not exposed by the API.
- The speedup from n-gram speculative decoding on cleanup prompts is unmeasured.
- Peak RSS of llama-server with Metal buffers for each model was not measured.

## Q3. Which runtime fits a Rust/Tauri app (llama-cpp-2, mistral.rs, candle, MLX, or a user's Ollama/LM Studio), and is a llama.cpp server sidecar a better isolation boundary?

### Takeaway
A `llama-server` sidecar (one bundled binary, spawned through Tauri's sidecar API, talking OpenAI-compatible HTTP on 127.0.0.1) is the best fit:
- It sidesteps the ggml duplicate-symbol problem with whisper-rs entirely.
- It isolates crashes and memory, so the process can be killed to free RAM.
- It already provides tool calling, JSON-schema/grammar-constrained output, prompt caching and n-gram speculative decoding.

In-process llama-cpp-2 works but needs cmake, which Command Line Tools lack. Combined statically with whisper-rs it vendors a second ggml (link clash risk); its `dynamic-link` feature is a possible but untested escape. MLX needs the Metal compiler, which Command Line Tools lack. candle's README has no Metal backend and misses most target models. mistral.rs is Rust-native with Metal and tool calling, but small-model coverage and Metal performance are unverified. Ollama and LM Studio make good optional "bring your own server" backends, not defaults.

### Cited Findings
- **llama-cpp-2 0.1.161** ([Cargo.toml](https://docs.rs/crate/llama-cpp-2/latest/source/Cargo.toml.orig)) [verified]:
  - Features include `metal`, `dynamic-link`, `system-ggml`, `system-ggml-static`, `llguidance`, `mtmd`, `sampler`.
  - On macOS aarch64, `llama-cpp-sys-2` is pulled in with `features = ["metal"]` automatically.
- **llama-cpp-sys-2 build script** ([build.rs](https://docs.rs/crate/llama-cpp-sys-2/latest/source/build.rs)) [verified]:
  - Builds llama.cpp with the `cmake` crate (`Config::new(&llama_src)`) and generates bindings with `bindgen` (needs libclang).
  - `dynamic-link` sets `BUILD_SHARED_LIBS=ON` and links `.dylib`s.
  - `system-ggml` sets `LLAMA_USE_SYSTEM_GGML=ON` and links an external `ggml`, `ggml-base` and `ggml-cpu`.
  - Links the Foundation, Metal, MetalKit and Accelerate frameworks plus `c++`.
  - Never sets `GGML_METAL_EMBED_LIBRARY`.
- Local build environment check [verified-local]:
  - `xcode-select -p` = `/Library/Developer/CommandLineTools`.
  - **`cmake` is not installed.**
  - `xcrun --find metal` fails: "unable to find utility "metal"".
  - `/Library/Developer/CommandLineTools/usr/lib/libclang.dylib` is present, so bindgen can work.
  - swiftc is Apple Swift 6.4.2.
- **whisper-rs 0.16.0** features: `metal`, `coreml`, `cuda`, `vulkan`, `openblas`, and others. There is **no** system-ggml or dynamic-link option ([Cargo.toml](https://docs.rs/crate/whisper-rs/latest/source/Cargo.toml.orig)) [verified].
- Rust forum, Sept 2024: combining `llama-cpp-2` and `whisper-rs` failed at link time on Windows/MSVC with "ggml_backend_buft_name already defined" (LNK2005) because both bundle ggml ([users.rust-lang.org](https://users.rust-lang.org/t/bindings-linking-conflicts/116919)) [verified]. Suggested fixes, with no maintainer response:
  - a shared `ggml-backend-sys` crate;
  - dynamic linking;
  - `/FORCE:MULTIPLE` (untested);
  - splitting the work across two binaries.
- The same class of problem occurs in C++: an Xcode build that included both whisper.cpp and llama.cpp hit duplicate ggml symbols, and the separate-framework workaround caused header mismatches ([whisper.cpp issue #1887](https://github.com/ggml-org/whisper.cpp/issues/1887)) [secondary]. Debian chose to build one shared ggml for both ([debian-ai list](https://lists.debian.org/debian-ai/2025/02/msg00245.html)) [secondary].
- **llama-server** (current README, [tools/server/README.md](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)) [verified]:
  - Endpoints: OpenAI-compatible `/v1/chat/completions`.
  - Tool calling: with `--jinja`, now listed as "default: enabled".
  - Structured output: `response_format` with `json_schema`, plus `--grammar` / `--json-schema`.
  - Prompt caching: `--cache-prompt` is "default: enabled"; per-request `cache_prompt` defaults to true; `--cache-reuse N`.
  - Network: `--host` defaults to 127.0.0.1; `--port` defaults to **9931** in the current README, while its Docker examples use 8080.
  - `--api-key` is available.
  - `GET /health` returns 503 while loading and 200 `{"status":"ok"}` when ready.
  - Speculative decoding: `--spec-type` with `draft-simple`, `ngram-simple`, `ngram-mod`; `--spec-draft-model`.
- llama.cpp function calling ([docs](https://github.com/ggml-org/llama.cpp/blob/master/docs/function-calling.md)) [verified]:
  - Native handlers for Llama 3.x, Functionary, Hermes 2/3, Qwen 2.5, Mistral Nemo, Firefunction, Command R7B, DeepSeek R1 and GPT-OSS.
  - A "Generic" fallback for other templates, which "may consume more tokens and be less efficient".
  - Parallel tool calls are off by default.
  - Warning: extreme KV quantization (e.g., `-ctk q4_0`) "can substantially degrade the model's tool calling performance".
- llama.cpp build docs: "On MacOS, Metal is enabled by default" ([build.md](https://github.com/ggml-org/llama.cpp/blob/master/docs/build.md)) [verified].
- **Tauri v2 sidecars** ([Tauri docs](https://v2.tauri.app/develop/sidecar/)) [verified]:
  - Configure `bundle.externalBin`; the binary must exist with a `-$TARGET_TRIPLE` suffix (e.g., `-aarch64-apple-darwin`).
  - Spawn from Rust with `tauri_plugin_shell::ShellExt` → `app.shell().sidecar(name).spawn()`.
  - Capabilities `shell:allow-spawn` / `shell:allow-execute`; arguments can be restricted with validators.
- **mistral.rs** ([README](https://github.com/EricLBuehler/mistral.rs)) [verified]:
  - Supports "Metal" and "GGUF (2-8 bit)", with "Integrated tool calling with grammar enforcement and strict schema mode".
  - Embeds via the `mistralrs` crate; offers an OpenAI-compatible `mistralrs serve` and MCP.
  - Credits Candle.
  - Its benchmarks cover CUDA only.
  - The README mentions Gemma 4 and the LFM3 family but does not list Qwen3, Qwen3.5, Llama 3.2, Phi-4, SmolLM3, Granite 4 or LFM2.
- **candle** ([README](https://github.com/huggingface/candle)) [verified]: CPU (MKL/Accelerate) and CUDA backends are listed, with no Metal mention. Quantization uses llama.cpp types. The model list includes Qwen3 MoE but not Gemma 3, Phi-4, SmolLM3, Granite or LFM2. Dual MIT/Apache.
- **MLX** from source requires "Xcode >= 15.0 and macOS SDK >= 14.0", cmake ≥ 3.25 and the `metal` utility ([MLX install docs](https://ml-explore.github.io/mlx/build/html/install.html)) [verified].
  - The documented fix for "unable to find utility "metal"" is installing Xcode.
  - `MLX_METAL_JIT` reduces prebuilt kernels by compiling at first use.
  - A user with only Command Line Tools hit the error until full Xcode was installed ([mlx issue #103](https://github.com/ml-explore/mlx/issues/103)) [secondary].
  - In Xcode 26+, the Metal toolchain can be a separate download via `xcodebuild -downloadComponent MetalToolchain` ([Apple forum](https://developer.apple.com/forums/thread/787221)) [secondary].
- **Ollama** tool calling: `/api/chat` with a `tools` array, streamed `tool_calls`, parallel tool calls; examples at `localhost:11434` ([Ollama docs](https://docs.ollama.com/capabilities/tool-calling)) [verified].
- **LM Studio**: tools via `/v1/chat/completions` and `/v1/responses` at `localhost:1234` ([LM Studio docs](https://lmstudio.ai/docs/developer/openai-compat/tools)) [verified].
  - "Native" tool support for Qwen, Llama-3.1/3.2 and Mistral; a generic "default" format for others ("Results will vary by model").
  - Smaller models "may produce malformed calls".
  - Ships GGUF and MLX builds.
- No Ollama, LM Studio, llama.cpp or Homebrew installation exists on the local machine [verified-local], so a user-server backend cannot be assumed present.

### Inferences
- **Why the sidecar is the better isolation boundary.** [inferred]
  1. whisper-rs statically links its own ggml and has no option to share one. An in-process llama.cpp is a second ggml copy (likely a different version) in the same binary. With static archives that risks duplicate-symbol link errors (seen on Windows) or ODR mismatches if both link.
  2. A crash in Metal or model code cannot take down the dictation UI.
  3. Unloading means killing a process, which matters on 8 GB Macs.
  4. Upgrading llama.cpp means swapping a binary, not bumping crate versions in lockstep with whisper-rs.
  5. The same HTTP client code can target llama-server, Ollama, LM Studio or apfel (Q4), because all are OpenAI-compatible.
  - Costs: HTTP/JSON overhead of a few ms, process management and port selection, plus signing and notarizing an extra Mach-O.
  - Bind to 127.0.0.1 and pass `--api-key` so other local processes cannot drive it.
- **llama-cpp-2 `dynamic-link` as the in-process alternative.** It puts llama.cpp's ggml in `.dylib`s. On macOS, two-level namespaces should keep the dylib's ggml references bound to its own copy, avoiding link-time clashes with whisper-rs's static ggml. You must bundle and sign the dylibs and set rpaths, and two ggml/Metal backends would coexist in one process. Untested. [inferred]
- **Build constraint.** Building llama.cpp (crate or llama-server) needs cmake, which Command Line Tools lack. It could be installed via Homebrew, pip or a pinned binary, or prebuilt llama-server binaries could be fetched in CI. MLX additionally needs the Metal compiler, which violates the CLT-only constraint unless the Metal toolchain is added. [inferred from the verified-local checks and docs]
- **Ollama/LM Studio** are fine as an opt-in "use my existing server" setting with a model picker. They should not be the default: you cannot control model, quantization, context or keep-alive, and apfel also defaults to port 11434 (Q4), which collides with Ollama. [inferred]

### Gaps
- Whether llama.cpp's Metal backend embeds its shader source by default (`GGML_METAL_EMBED_LIBRARY`), so that a CLT-only plus cmake build needs no `metal` compiler, was not confirmed from source in this session. llama-cpp-sys-2 does not set it. Do a test build.
- No GitHub issue was found from either crate's maintainers on whisper-rs + llama-cpp-2 coexistence on macOS. GitHub was unreachable from this environment, so the issue trackers were not searched directly.
- llama.cpp prebuilt macOS arm64 release binaries were not verified from this environment.
- mistral.rs Metal throughput and support for the target small models (Qwen3, LFM, Granite) were not verified. Neither were mlx-rs (Rust MLX bindings) build requirements.
- Prompt and KV-prefix caching behavior for hybrid/recurrent models (Qwen3.5, LFM, Granite-H) in llama-server was not verified. It affects the cached-prefix latency math in Q2.

## Q4. Can Apple's Foundation Models be called from a non-Swift app (e.g., via a small Swift helper process), and what are its limits and availability checks?

### Takeaway
Yes. A Swift helper compiled with Command Line Tools only (no Xcode) can call the on-device model and do tool calling. This was verified locally on 2026-12-02: availability check, streaming cleanup at about 0.55 s, and a correct `open_url` tool call in 646 ms.

The catch: the `@Generable`/`@Guide` macros fail under Command Line Tools ("plugin for module 'FoundationModelsMacros' not found"). Use `DynamicGenerationSchema` + `GeneratedContent` instead.

Limits:
- 4096-token context per session on 26.x. The 27.0 model reports 8192, but a third-party tool says M1/M2 stay at 4096.
- Apple Intelligence must be on: M1 or later, matching device and Siri language, not in mainland China.
- Guardrails apply; use `.permissiveContentTransformations` for rewriting.
- Tools are fixed per session, with 3–5 recommended.
- Behavior changes with each OS model version.

Third-party routes exist: the `foundation-models` Rust crate, the apfel OpenAI-compatible server, Apple's Python SDK, and the `fm` CLI on macOS 27.

### Cited Findings
- **Platforms and model versions.** `SystemLanguageModel` is available on macOS 26.0+ and iOS/iPadOS/visionOS 26.0+. Apple "periodically updates" the model; current versions align with 26.0–26.3, 26.4 and 27.0 ([SystemLanguageModel docs](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)) [verified].
- **Availability check.** `model.availability` returns `.available` or `.unavailable(reason)` ([docs](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel)) [verified]:
  - `.deviceNotEligible`
  - `.modelNotReady`, meaning "downloading or because of other system reasons"
  - other cases, which should be handled generically
  - `.appleIntelligenceNotEnabled` is described in Apple's sample code as "Apple Intelligence isn't enabled" ([Apple docs page](https://developer.apple.com/documentation/foundationmodels/detecting-available-apple-foundation-models); [forum](https://developer.apple.com/forums/thread/788983)) [secondary: via search excerpt].
- A beta-era report says availability on iOS 27 beta 1 also required Siri to be enabled ([Apple forum](https://developer.apple.com/forums/thread/835211)) [secondary].
- **Apple Intelligence on Mac** ([Apple Support](https://support.apple.com/en-us/121115)) [verified]:
  - Requires "Mac with M1 or later".
  - The page now refers to "macOS 27 Golden Gate".
  - Device language and Siri language must be the same supported language.
  - Features "will not currently work" for devices bought in mainland China or used there with a China Apple Account.
  - Supported languages: English, Danish, Dutch, French, German, Italian, Norwegian, Portuguese, Spanish, Swedish, Turkish, Vietnamese, Chinese (simplified and traditional), Japanese, Korean.
- The model "can only run on Apple Intelligence-enabled devices in supported regions". It is "built into the operating system, so it won't increase your app size". It is "not designed for world knowledge or advanced reasoning" ([WWDC25 session 286](https://developer.apple.com/videos/play/wwdc2025/286/)) [verified].
- **Context window.** "Apple's on-device foundation model has a context window of 4096 tokens per language model session". Instructions, prompts, tool schemas, tool I/O, Generable schemas and responses all count. Exceeding it throws `.exceededContextWindowSize`. `tokenCount(for:)` and `contextSize` arrived in 26.4 (technote updated 2026-03-31). Apple advises "a maximum of 3–5 tools" ([TN3193](https://developer.apple.com/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window)) [verified].
- **WWDC26 updates** ([session 241](https://developer.apple.com/videos/play/wwdc2026/241/)) [verified]:
  - A "new on-device model, rebuilt from the ground up… better at logic and tool calling", with sample code showing `print(model.contextSize) // 8192`.
  - A Private Cloud Compute model with a "32,000 token context window" and reasoning levels. It needs an entitlement and has no cloud API cost for developers with fewer than 2 million first-time downloads.
  - A `LanguageModel` protocol with open-source `MLXLanguageModel`/`CoreAILanguageModel` conformers.
  - The framework "is going open source".
- **Local check of context size** [verified-local]: on macOS 27.2.1 (newer chip, 16 GB), `contextSize` printed **8192** and `supportedLanguages.count` printed 24 (locale variants).
- The apfel README says 4096 tokens "on macOS 26 and on M1/M2 Macs", and 8192 only "on macOS 27 with an M3 or newer chip and 12 GB+" ([apfel README](https://cdn.jsdelivr.net/gh/arthur-ficial/apfel@main/README.md)) [secondary/third-party]. This is consistent with Apple's larger storage footprint for M3+/12 GB Macs ([Apple Support](https://support.apple.com/en-us/121115)) [inferred link].
- **Guided generation and tools** ([WWDC25 session 286](https://developer.apple.com/videos/play/wwdc2025/286/)) [verified]:
  - Guided generation "fundamentally guarantees structural correctness using a technique called constrained decoding".
  - Tool calling "is built on guided generation to ensure that the model will never produce invalid tool names or arguments".
  - "Tools must be attached at session initialization".
- **Guardrails**: `.default` and `.permissiveContentTransformations` ("allow for permissively transforming text input, including potentially unsafe content, to text responses"), plus a `guardrailViolation` error ([Guardrails docs](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel/guardrails)) [verified]. iOS 26.4 adjusted guardrails "to reduce the number of false positives" ([WWDC26 241](https://developer.apple.com/videos/play/wwdc2026/241/)) [verified].
- **Command Line Tools build test** (local, 2026-12-02) [verified-local]:
  - `FoundationModels.framework` is present in the CLT's MacOSX27.2 SDK.
  - A Swift file using `SystemLanguageModel`, `LanguageModelSession`, `streamResponse` and `respond` compiled with `swiftc -parse-as-library` and ran.
  - `@Generable struct …` failed: "external macro implementation type 'FoundationModelsMacros.GenerableMacro' could not be found… plugin for module 'FoundationModelsMacros' not found". The CLT plugins directory holds only Observation and Swift macro plugins.
  - A macro-free tool compiled and ran; the model called `open_url(url: https://developer.apple.com)` and replied, in 646 ms total. The tool definition:
  ```swift
  struct OpenURLTool: Tool {
    let name = "open_url"; let description = "Open a web URL in the default browser"
    typealias Arguments = GeneratedContent
    var parameters: GenerationSchema {
      let root = DynamicGenerationSchema(name: "OpenURLArgs", properties: [
        .init(name: "url", description: "Full https URL to open", schema: DynamicGenerationSchema(type: String.self))])
      return try! GenerationSchema(root: root, dependencies: []) }
    func call(arguments: GeneratedContent) async throws -> String {
      let url = try arguments.value(String.self, forProperty: "url"); return "Opened \(url)" }
  }
  ```
- **Handy** (an open-source Tauri dictation app) has PR #391 adding an Apple Intelligence post-processing provider over a Swift FFI bridge. Its thread reportedly shows a "macro plugin could not be found" build failure ([PR #391](https://github.com/cjpais/Handy/pull/391)) [secondary: search excerpt; page not fetched].
- **`foundation-models` Rust crate** 0.12.3 (2026-11-21) offers Rust bindings with streaming, tool calling via Rust callbacks, and "JSON-schema validation, dynamic schemas". It requires a macOS 26.0+ build host with the Xcode 26 SDK, plus "Apple Intelligence enabled in System Settings". Apache-2.0 or MIT ([docs.rs](https://docs.rs/crate/foundation-models/latest)) [verified].
- **apfel** (MIT) is a CLI plus "local OpenAI-compatible server" at `http://localhost:11434/v1`, built with "Command Line Tools with the macOS 27 SDK / Swift 6.3, no Xcode". It runs on macOS 26/27 and supports tool calling ([README](https://cdn.jsdelivr.net/gh/arthur-ficial/apfel@main/README.md)) [secondary/third-party].
- **Apple's Python SDK** `apple-fm-sdk` (beta) requires macOS 26.0+, Xcode 26.0+ and Python 3.10+, with Apple Intelligence enabled ([docs](https://apple.github.io/python-apple-fm-sdk); [PyPI](https://pypi.org/project/apple-fm-sdk/)) [verified via search excerpt].
- **`fm` CLI**: "In macOS 27, the models are coming to the command line" ([WWDC26 241](https://developer.apple.com/videos/play/wwdc2026/241/); [WWDC26 334](https://developer.apple.com/videos/play/wwdc2026/334/)) [verified].
- **Acceptable use**: developers may not use the framework in ways that, among other things, "Circumvents any safety policies, guardrails, or restrictions", or provide high-risk decisions without human supervision ([Apple](https://developer.apple.com/apple-intelligence/acceptable-use-requirements-for-the-foundation-models-framework/)) [verified].

### Inferences
- Recommended pattern: a tiny Swift CLI helper (built with `swiftc` from Command Line Tools, signed with the app) that speaks JSON lines over stdin/stdout, spawned as a Tauri sidecar. [inferred]
  - Commands: `availability`, `cleanup {text, style, glossary}`, `agent {utterance, tools}`.
  - Keep one prewarmed session per request type. Use a fresh session per cleanup to stay inside 4096 tokens.
  - Use `.permissiveContentTransformations` for cleanup so dictated profanity or sensitive topics aren't blocked.
  - Define tools with `DynamicGenerationSchema` to avoid the macro dependency.
  - Map `deviceNotEligible`, `appleIntelligenceNotEnabled` and `modelNotReady` to UI states, falling back to llama-server.
- Shelling out to Apple's `fm` CLI or relying on apfel avoids writing Swift, but couples the app to tools that are macOS 27-only or third-party. A self-built helper is more controllable. [inferred]
- Budget the prompt to fit 4096 tokens on M1/M2: style instructions, glossary of names, 1–3 examples, transcript and output. Use `tokenCount(for:)` on 26.4+ to trim the glossary. [inferred]
- Re-validate cleanup prompts on every OS model update; Apple ships new model versions in point releases. [inferred from the version list]
- The PCC model (32K context, reasoning) needs an entitlement and is not on-device. It likely isn't usable from an ad-hoc-signed open-source helper, and it breaks the local-only premise. [inferred]

### Gaps
- Whether M1/M2 Macs on macOS 27 get the 8192-token model is unresolved: WWDC sample code and the local newer-chip run say 8192; the third-party apfel README says 4096 on M1/M2.
- Foundation Models latency on M1/M2 is unmeasured.
- Whether a CLT-built, ad-hoc or Developer-ID-signed helper outside the App Store needs any entitlement for the on-device model: none was needed locally for an unsigned binary run from a terminal. Behavior when spawned from a sandboxed or hardened-runtime Tauri app is untested.
- The exact build requirements of the `foundation-models` crate under CLT only (it states "Xcode 26 SDK") were not tested.

## Q5. Which licenses allow redistribution of download links in an MIT/Apache open-source app?

### Takeaway
Download links (models fetched on first run from Hugging Face) are clean for Apache-2.0 models (Qwen3, Qwen3-2507, Qwen3.5, Qwen2.5 0.5B/1.5B, Gemma 4, SmolLM3, Granite 4.0) and MIT models (Phi-4-mini). They are workable with notice obligations for the Gemma Terms (Gemma 3, 3n, FunctionGemma) and the Llama 3.2 Community License; official repos are gated, so link to ungated mirrors and show the terms.

Avoid, or warn users about:
- Qwen2.5-3B, under a non-commercial research license;
- xLAM-2 and Hammer2.1, CC-BY-NC-4.0;
- the LFM Open License v1.0 (LFM2/2.5/3), which does not license commercial use by entities with $10M or more annual revenue. That restriction flows to downstream users of an MIT app.

Apple's model needs no download and is governed by Apple's acceptable-use requirements.

### Cited Findings
- **Hugging Face license metadata** (2026-12-02 API) [verified]:
  - apache-2.0: Qwen3-0.6B/1.7B/4B, Qwen3-4B-Instruct-2507, Qwen3.5-0.8B/2B/4B, Qwen2.5-0.5B/1.5B-Instruct, SmolLM3-3B, Granite 4.0 (h-1b, 1b, h-micro, micro), Gemma 4 E2B/E4B (license link: [Gemma 4 license](https://ai.google.dev/gemma/docs/gemma_4_license)).
  - mit: Phi-4-mini-instruct.
  - "other/qwen-research": Qwen2.5-3B-Instruct.
  - "gemma", gated "manual": gemma-3-270m/1b/4b-it, gemma-3n-E2B/E4B-it, functiongemma-270m-it.
  - "llama3.2", gated "manual": Llama-3.2-1B/3B-Instruct.
  - "other/lfm1.0": LFM2-1.2B, LFM2-2.6B, LFM2-1.2B-Tool, LFM2.5-1.2B, LFM2.5-2.6B, LFM2.5-350M, LFM3-1.7B.
  - Model pages: [Qwen3-1.7B](https://huggingface.co/Qwen/Qwen3-1.7B), [Qwen2.5-3B LICENSE](https://huggingface.co/Qwen/Qwen2.5-3B-Instruct/blob/main/LICENSE), [gemma-4-E2B-it](https://huggingface.co/google/gemma-4-E2B-it), [Phi-4-mini](https://huggingface.co/microsoft/Phi-4-mini-instruct), [LFM3-1.7B](https://huggingface.co/LiquidAI/LFM3-1.7B).
- The unsloth GGUF mirrors of Gemma 3, Gemma 3n and Llama 3.2 are **not gated** and keep the same license tags ([unsloth/gemma-3-1b-it-GGUF](https://huggingface.co/unsloth/gemma-3-1b-it-GGUF); [unsloth/Llama-3.2-1B-Instruct-GGUF](https://huggingface.co/unsloth/Llama-3.2-1B-Instruct-GGUF)) [verified via HF API].
- **Gemma 4** "models are the first in the Gemmaverse to be released under the OSI-approved Apache 2.0 license" ([Google Open Source Blog](https://opensource.googleblog.com/2026/03/gemma-4-expanding-the-gemmaverse-with-apache-20.html)) [verified]. The Gemma Terms of Use do not apply to Gemma 4: "For Gemma 4 terms, see the Gemma 4 license" ([Gemma Terms](https://gemma.ai/resources/terms/)) [verified].
- **Gemma Terms of Use** (last modified 2026-04-01; covers Gemma 1 through Gemma 3n and variants). Redistributors must ([gemma.ai/resources/terms](https://gemma.ai/resources/terms/)) [verified]:
  - include the Section 3.2 use restrictions "as an enforceable provision" and notify users;
  - give recipients a copy of the terms;
  - mark modified files;
  - ship a NOTICE file ("Gemma is provided under and subject to the Gemma Terms of Use…").
  - Google "reserves the right to restrict (remotely or otherwise) usage".
- **Llama 3.2 Community License** ([card](https://huggingface.co/meta-llama/Llama-3.2-1B-Instruct)) [verified]:
  - Distributors must "prominently display" "Built with Llama", provide a copy of the agreement, and include a Notice.
  - Models trained on outputs must be named starting with "Llama".
  - The 700M monthly-active-users clause applies.
  - The AUP's EU restriction targets multimodal models, not the 1B/3B text models.
- **LFM Open License v1.0** ([LICENSE](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Instruct/blob/main/LICENSE)) [verified]:
  - Apache-style grants and redistribution conditions: give recipients a copy, mark modified files, keep notices.
  - "Threshold" means "annual revenue of 10 million United States dollars ($10,000,000) or more".
  - "Any Commercial Use of the Work or a Derivative Work by a Legal Entity that exceeds the Threshold is not licensed under this Agreement."
- The BFCL data lists xLAM-2-1b/3b-fc-r and Hammer2.1 models as **cc-by-nc-4.0** ([BFCL CSV](https://gorilla.cs.berkeley.edu/data_overall.csv)) [verified].
- **Apple Foundation Models**: no weights are distributed. The model is "built into the operating system" ([WWDC25 286](https://developer.apple.com/videos/play/wwdc2025/286/)) [verified]. Use is subject to the acceptable-use requirements ([Apple](https://developer.apple.com/apple-intelligence/acceptable-use-requirements-for-the-foundation-models-framework/)) [verified].

### Inferences
- Linking to a model file is generally not "distribution" of the weights by the app author. The app's own MIT/Apache license is unaffected by model licenses as long as weights are not bundled. This is not legal advice. [inferred]
  - Good practice: show each model's license and link at download time.
  - Store the license and NOTICE text next to the downloaded file.
  - For Gemma 3/3n and Llama 3.2, show the use restrictions or AUP and the "Built with Llama" attribution in the UI or docs.
- Prefer Apache/MIT defaults (Qwen3/Qwen3.5, Granite 4.0, Gemma 4, SmolLM3, Phi-4-mini). Offer LFM models only as opt-in with a clear revenue-threshold notice. [inferred]
- Gated Google and Meta repos would require each user to have a Hugging Face account and accept terms. Pointing at ungated mirrors (unsloth, bartowski, ggml-org) avoids that friction, but it trusts a third party's conversion. Pin file hashes; the HF API returns LFS SHA-256 values for each GGUF. [inferred]

### Gaps
- The Gemma 4 license page was not fetched to check for any Gemma-specific additions to Apache-2.0. The blog says plain Apache 2.0.
- Apple's Developer Program License Agreement terms for the Foundation Models framework were not reviewed; the acceptable-use page does not mention them.
- No legal review of whether auto-downloading Gemma/Llama weights without a click-through is permissible.
