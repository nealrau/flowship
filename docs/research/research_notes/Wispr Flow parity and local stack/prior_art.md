# Prior art: open-source voice dictation apps for macOS (Wispr Flow alternatives), as of 2026-12-02

Tag legend: **[verified]** = read directly from a primary source (repo file, README, project docs, GitHub/ecosyste.ms metadata, Hugging Face model card API). **[inferred]** = deduced; the reason is given. Star counts, licenses, and release dates come from the GitHub REST API, queried 2026-12-02, unless noted otherwise. Issue titles and comment counts come from the issues.ecosyste.ms mirror of GitHub (synced mid/late Nov 2026). GitHub blocked direct access partway through the session, so I could not read issue bodies or maintainer comments (see Gaps).

## Which projects are most similar to FlowShip's goals, and what did they get right and wrong?

### Takeaway
The closest prior art to a local-first, MIT/Apache Wispr Flow alternative is **Handy** (Tauri/Rust, MIT, 41k stars, by far the most popular). Next come **Hex** (anomalyco/hex, Rust, MIT, rewritten cross-platform in 2026), **FluidVoice** (Swift, GPL-3.0, the most complete local cleanup stack), and **VoiceInk** (Swift, GPL-3.0, the strongest context-aware "Modes"). Smaller MIT/Apache Swift apps (FreeFlow, Pindrop, Ghost Pepper, BetterWispr) each solved one piece well.

What these projects got right:
- hold-or-toggle hotkeys
- a VAD gate
- Parakeet as the fast default model
- an always-available clipboard fallback
- per-app output rules
- shared Hugging Face model caches

What they got wrong, and keep fixing:
- the clipboard-restore race during paste
- Accessibility (TCC) grants that go stale after updates
- overlays that steal focus
- Fn/Globe limitations
- idle RAM and CPU use (resident models, warm microphones)
- cleanup LLMs that "answer" the dictation instead of cleaning it

### Cited Findings

#### At-a-glance snapshot (2026-12-02)
| Project | Repo | License | Stack | Stars | Latest release | Status | Source |
|---|---|---|---|---|---|---|---|
| Handy | cjpais/Handy | MIT (brand assets excluded) | Tauri + Rust | 41,166 | v0.10.2, 2026-11-24 | Active | [repo](https://github.com/cjpais/Handy) [verified] |
| Buzz | chidiwilliams/buzz | MIT | Python | 23,251 | v1.4.5, 2026-08-23 | Active (file transcription, not dictation) | [repo](https://github.com/chidiwilliams/buzz) [verified] |
| FluidVoice | altic-dev/FluidVoice | GPL-3.0 | Swift | 13,415 | v1.6.13, 2026-11-13 | Active | [repo](https://github.com/altic-dev/FluidVoice) [verified] |
| OpenWhispr | OpenWhispr/openwhispr | MIT | Electron 41 + React 19 | 12,546 | v1.12.2, 2026-11-25 | Active; 512 open issues+PRs | [repo](https://github.com/OpenWhispr/openwhispr) [verified] |
| Hex (new) | anomalyco/hex | MIT | Rust (cross-platform) | 9,426 | v3.5.2, 2026-11-27 | Active; created 2026-07-17 | [repo](https://github.com/anomalyco/hex) [verified] |
| Vibe | thewh1teagle/vibe | MIT | Tauri + Rust | 8,307 | v3.4.0, 2026-12-01 | Active (file transcription) | [repo](https://github.com/thewh1teagle/vibe) [verified] |
| VoiceInk | Beingpax/VoiceInk | GPL-3.0 (abridged LICENSE file, so GitHub reports NOASSERTION) | Swift | 7,262 | v2.27, 2026-11-11 | Active; no PRs accepted | [repo](https://github.com/Beingpax/VoiceInk), [LICENSE](https://github.com/Beingpax/VoiceInk/blob/HEAD/LICENSE) [verified] |
| Whispering (Epicenter) | EpicenterHQ/epicenter | AGPL-3.0-or-later | Tauri + Svelte + Rust | 4,853 (monorepo) | v7.11.0, 2025-12-27 | Active repo (pushed 2026-12-02), but no new stable GitHub release in ~11 months | [repo](https://github.com/EpicenterHQ/epicenter) [verified] |
| Ghost Pepper | matthartman/ghost-pepper | MIT (README; no LICENSE file found at root) | Swift | 3,243 | n/a | Last push 2026-07-27 | [repo](https://github.com/matthartman/ghost-pepper) [verified] |
| OpenSuperWhisper | Starmel/OpenSuperWhisper | MIT | Swift | 3,190 | 0.1.0, 2026-03-03 | Active commits, rare releases | [repo](https://github.com/Starmel/OpenSuperWhisper) [verified] |
| FreeFlow | zachlatta/freeflow | MIT | Swift | 3,172 | v1.3.1, 2026-10-09 | Active (community maintainer) | [repo](https://github.com/zachlatta/freeflow) [verified] |
| Hex (legacy) | kitlangton/Hex | MIT | Swift | 2,890 | v0.8.5, 2026-08-27 | **Archived**; moved to anomalyco/hex | [repo](https://github.com/kitlangton/Hex) [verified] |
| transcribe.cpp (runtime) | handy-computer/transcribe.cpp | MIT | C++/ggml | 2,209 | n/a | Active; created 2026-04-07 | [repo](https://github.com/handy-computer/transcribe.cpp) [verified] |
| TypeWhisper | TypeWhisper/typewhisper-mac | GPL-3.0 | Swift | 1,948 | n/a | Active | [ecosyste.ms](https://repos.ecosyste.ms/api/v1/hosts/GitHub/repositories/typewhisper%2Ftypewhisper-mac) [verified] |
| Amical | amicalhq/amical | MIT | TypeScript | 1,665 | n/a | Active | [repo](https://github.com/amicalhq/amical) [verified] |
| whisper-writer | savbell/whisper-writer | GPL-3.0 | Python | 1,106 | v1.0.1, 2024-01-29 | Dormant (last push 2024-08) | [repo](https://github.com/savbell/whisper-writer) [verified] |
| Voquill | voquill/voquill | AGPLv3 + proprietary "enterprise" directory | TypeScript (Tauri) | 1,037 | desktop-v0.0.661, 2026-11-22 | Active, open-core | [LICENCE](https://github.com/voquill/voquill/blob/HEAD/LICENCE) [verified] |
| Voicetypr | ideaplexa/voicetypr | AGPL-3.0 | Tauri v2 + Rust + React | 749 | v2.0.13, 2026-11-30 | Active; paid lifetime license | [repo](https://github.com/ideaplexa/voicetypr) [verified] |
| Pindrop | watzon/pindrop | MIT | Swift | 621 | v1.23.0, 2026-10-04 | **Archived/discontinued**; replaced by Sayso (GPL-3.0, Rust) | [repo](https://github.com/watzon/pindrop), [Sayso](https://github.com/watzon/sayso) [verified] |
| BetterWispr | opennookorg/betterwispr | Apache-2.0 | Swift | 547 | v0.1.6, 2026-11-13 | New (created 2026-10-07) | [repo](https://github.com/opennookorg/betterwispr) [verified] |
| SpeakoFlow | AbhishekBarali/SpeakoFlow | MIT | Tauri 2 + Rust + React | 413 | v2.2.0, 2026-10-21 | Active; unsigned on macOS | [repo](https://github.com/AbhishekBarali/SpeakoFlow) [verified] |
| Tambourine | kstonekuan/tambourine-voice | AGPL-3.0 | Tauri + Python (Pipecat) | 396 | none | Active; cloud-provider oriented | [repo](https://github.com/kstonekuan/tambourine-voice) [verified] |
| AudioWhisper | mazdak/AudioWhisper | MIT | Swift | 262 | v2.1.0, 2026-02-06 | Quiet since 2026-02 | [repo](https://github.com/mazdak/AudioWhisper) [verified] |
| Whispree | Arsture/whispree | MIT | Swift | 134 | v0.1.23, 2026-11-09 | Not notarized | [repo](https://github.com/Arsture/whispree) [verified] |

- A GitHub search for "wispr flow alternative" turns up a long tail of small 2026 clones, nearly all MIT, for example SpeakoFlow (413★), whishpy (98★), oliv (93★), Yap (80★), golos (74★), voz (69★), velora (22★), and a Handy fork, "openflow" (15★, "Fork of Handy (MIT)") — [GitHub search](https://github.com/search?q=wispr+flow+alternative&type=repositories) [verified]
- Ghost Pepper's Show HN thread had commenters joking it was "a support group for people who built the same app". The other independent apps named there were FluidVoice, Wordbird, Foxsay, D-scribe, KeyVox, hyprwhspr and pepper-x — [HN 47666024](https://news.ycombinator.com/item?id=47666024) [verified]

#### Handy (cjpais/Handy) — closest analogue
- **Stack and status:** Cross-platform (macOS/Windows/Linux) Tauri app with a Rust backend. MIT-licensed, but "the Handy name, logo, icon, and brand assets are not open-source". Installs via a community Homebrew cask and winget — [README](https://github.com/cjpais/Handy#readme) [verified]
- **Models and runtime:**
  - Silero VAD filters silence. Whisper Small/Medium/Turbo/Large use GPU acceleration. "Parakeet V3" is described as "CPU-optimized … automatic language detection". The recommended download is "Parakeet Unified EN 0.6B" GGUF Q8_0 (731 MB) — [README](https://github.com/cjpais/Handy#readme) [verified]
  - Handy's Whisper files: Small 487 MB, Medium q4_1 492 MB, Turbo 1,600 MB, Large q5_0 1,100 MB, hosted on blob.handy.computer plus Hugging Face. Handy also picks up models already in `~/.cache/huggingface/hub` and auto-discovers custom GGML `.bin` files — [README](https://github.com/cjpais/Handy#readme) [verified]
  - The issue tracker also mentions Canary 1B v2, Fun-ASR-Nano and Nemotron 3.5 streaming — [#2405](https://github.com/cjpais/Handy/issues/2405), [#2015](https://github.com/cjpais/Handy/issues/2015), [#2137](https://github.com/cjpais/Handy/issues/2137) [verified]
  - The same GitHub org publishes **transcribe.cpp** ("ggml speech-to-text inference for 16+ model families", MIT) — [repo](https://github.com/handy-computer/transcribe.cpp) [verified]. That Handy itself runs on it is [inferred: same org, and Handy ships GGUF Parakeet].
- **Hotkeys:**
  - Shortcut modes are `Toggle`, `PushToTalk` and `HoldOrToggle` (hold to record, or tap to toggle). Keyboard backends are `Tauri`, `HandyKeys` and `None` — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs) [verified]
  - Fn/Globe shortcuts "only work on Apple keyboards… a hardware limitation". Apple reports Fn through a vendor-specific HID usage, and third-party keyboards handle Fn in firmware — [README](https://github.com/cjpais/Handy#readme) [verified]
  - Handy detects macOS Secure Input, shows a warning banner and switches affected shortcuts to a fallback. Modifier-only `fn` shortcuts keep working under Secure Input, so the docs recommend them for push-to-talk — [docs](https://handy.computer/docs/troubleshooting) [verified]
  - There are also CLI and Unix-signal triggers (`--toggle-transcription`, `SIGUSR2`) and a Raycast extension — [README](https://github.com/cjpais/Handy#readme) [verified]
- **Overlay:**
  - Position is `Top`/`Bottom` (or None). Style is `None`/`Minimal`/`Live`; Live shows streaming text — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs) [verified]
  - On Linux the overlay is off by default because "when the overlay is visible it can steal focus, which prevents Handy from pasting back" — [README](https://github.com/cjpais/Handy#readme) [verified]
- **Text insertion:**
  - Methods are `CtrlV` (the default on macOS and Windows), `Direct` (types characters; garbles non-QWERTY layouts), `ShiftInsert`, `CtrlShiftV`, `None` (clipboard only) and `ExternalScript`. Clipboard handling is either "Don't Modify" (restore) or "Copy to Clipboard". The default paste delay is 60 ms (raise to 100–200 ms if the wrong text is pasted). There is no automatic fallback between methods — [paste-methods docs](https://handy.computer/docs/paste-methods), [troubleshooting](https://handy.computer/docs/troubleshooting) [verified]
  - "Reliable Paste (Beta)" (macOS/Windows) "uses clipboard read notifications to delay restoration instead of relying on the standard fixed delay" — [README](https://github.com/cjpais/Handy#readme) [verified]
  - Auto-submit keys are Enter, Ctrl+Enter and Cmd+Enter. A user "transcription hook" script (stdin to stdout) runs after LLM post-processing — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs), [README](https://github.com/cjpais/Handy#readme) [verified]
- **LLM cleanup:** Built-in provider presets are OpenAI, Z.AI, OpenRouter, Anthropic, Groq, Cerebras, Apple Intelligence (on-device), AWS Bedrock (Mantle), and "Custom" (default base URL `http://localhost:11434/v1`, the Ollama port). A separate `--toggle-post-process` trigger exists — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs), [README](https://github.com/cjpais/Handy#readme) [verified]
- **Context awareness and dictionary:** There is no built-in screen or app context. The README's hook example checks the frontmost app via `osascript` — [README](https://github.com/cjpais/Handy#readme) [verified]. Custom words use a fuzzy `word_correction_threshold` — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs) [verified]
- **Memory controls:** A model unload timeout can be set to Never, Immediately, 2, 5, 10 or 15 min, or 1 h. `always_on_microphone` defaults to false — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs) [verified]
- **Distribution:** The `build.yml` workflow references `APPLE_ID`, `APPLE_SIGNING_IDENTITY` and "Developer ID Application" — [build.yml](https://github.com/cjpais/Handy/blob/HEAD/.github/workflows/build.yml) [verified]. That macOS builds are Developer-ID signed and notarized is [inferred: those are the Tauri notarization env vars]. Updater artifacts are minisign-signed — [README](https://github.com/cjpais/Handy#readme) [verified]
- **Right:** Simplicity ("one tool, one job"), a permissive license, cross-platform reach, and transparent known-issues docs. HN commenters recommend it; one (cootsnuck) said it ended their search for Wispr Flow alternatives (paraphrase) — [HN 47666024](https://news.ycombinator.com/item?id=47666024) [verified]
- **Wrong / recurring:**
  - The top issue is [#502](https://github.com/cjpais/Handy/issues/502), "Pastes clipboard instead of spoken text" (92 comments, open)
  - [#1579](https://github.com/cjpais/Handy/issues/1579): Hugging Face model download failures (47 comments)
  - Linux and Wayland input problems: [#102](https://github.com/cjpais/Handy/issues/102) (45 comments), [#429](https://github.com/cjpais/Handy/issues/429) (42 comments)
  - [#1281](https://github.com/cjpais/Handy/issues/1281): "System-wide freeze when Accessibility permissions are revoked while app is running"
  - [#646](https://github.com/cjpais/Handy/issues/646): "Audio session activation triggers Handoff, stealing AirPods"
  - [#5](https://github.com/cjpais/Handy/issues/5): "Microphone Always Active Prevents Sleep"
  - [#1891](https://github.com/cjpais/Handy/issues/1891): Windows Defender flagged the 0.9.5 installer as a Trojan
  - Sources: titles and counts via the [ecosyste.ms mirror](https://issues.ecosyste.ms/api/v1/hosts/GitHub/repositories/cjpais%2Fhandy) [verified]

#### Hex (kitlangton/Hex → anomalyco/hex)
- **Status:** The original Swift Hex is archived, and its README says "Hex has moved" to anomalyco/hex — [legacy repo](https://github.com/kitlangton/Hex) [verified]. The new Hex is MIT and covers Mac, Windows and Linux; its README links to opencode.ai and offers an "OpenCode rewrite" step — [README](https://github.com/anomalyco/hex#readme) [verified]
- **Contributions:** "We don't take pull requests… our agents usually turn it around fast" — [README](https://github.com/anomalyco/hex#readme) [verified]
- **Models:** The first run downloads one model chosen for the system language. On English systems that is Parakeet Unified English, which "writes while you talk". Others on offer: Parakeet v3, Cohere Transcribe, Whisper large-v3-turbo, Qwen3-ASR 0.6B, SenseVoice Small, Nemotron 3.5, Granite Speech 5.0, single-language models, and user-added GGUF files — [README](https://github.com/anomalyco/hex#readme) [verified]
- **Hotkeys and output:**
  - Hold to dictate, or Tap mode. Option-Shift-V re-pastes the last dictation. History is kept for 7 days by default — [README](https://github.com/anomalyco/hex#readme) [verified]
  - An "Output" pipeline runs per app or website: word replacements, built-in cleanups, user scripts, and an optional OpenCode rewrite — [README](https://github.com/anomalyco/hex#readme) [verified]
  - A Vocabulary list is fed to Whisper and Qwen3-ASR, and to Parakeet when a Labs flag is on — [README](https://github.com/anomalyco/hex#readme) [verified]
- **Extras:** An authenticated local API, a TypeScript SDK, a CLI (`hex transcribe`) and a read-only MCP server over meeting transcripts — [README](https://github.com/anomalyco/hex#readme) [verified]
- **Recurring issues:**
  - [#127](https://github.com/anomalyco/hex/issues/127): "Input Monitoring and Accessibility permissions fail due to mismatched bundle identifier"
  - [#168](https://github.com/anomalyco/hex/issues/168): "Dictation leaves the transcript on the clipboard for 500 ms"
  - [#136](https://github.com/anomalyco/hex/issues/136): "Pastes into Chrome 155 web pages insert nothing (Chrome bug; short delay before ⌘V may avoid it)"
  - [#24](https://github.com/anomalyco/hex/issues/24): "handle clipboard consumers stalled beyond the settling window"
  - [#78](https://github.com/anomalyco/hex/issues/78): high idle CPU in coreaudiod/kernel_task
  - legacy Hex [#209](https://github.com/kitlangton/Hex/issues/209): "Severe coreaudiod CPU spin (~65%) and leaked PreventUserIdleSystemSleep assertions while Hex is idle"
  - [#37](https://github.com/anomalyco/hex/issues/37): remapped Caps Lock also fires a Right Control shortcut
  - [#100](https://github.com/anomalyco/hex/issues/100): support managed preferences to disable self-updates
  - legacy Hex [#69](https://github.com/kitlangton/Hex/issues/69): doesn't paste into panel apps like Alfred and Raycast
  - All [verified, titles via mirror]

#### FluidVoice (altic-dev/FluidVoice)
- **Platforms:** The macOS app is GPLv3 and needs macOS 15 or later. Windows and Linux betas and an iPhone TestFlight exist. The README warns that the domain fluidvoice.org impersonates the project — [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
- **Speech models (Mac):**
  - In-house "Fluid Speech" Pro (622 MiB, 0.63B parameters, claimed #1 open model under 1B on the Open ASR Leaderboard at its Nov 2026 launch), Mini (650 MB) and Pico (154 MiB)
  - Nemotron 3.5 (531–668 MiB); Parakeet TDT v3 (461 MiB) and v2 (443 MiB); Parakeet Flash (428 MiB)
  - Qwen3 ASR 1.7B (2.03 GiB); Cohere Transcribe (1.54 GiB); Apple Speech; Whisper Tiny to Large (44 MiB–1.55 GiB)
  - Source: [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
- **Local cleanup ("Fluid Intelligence"):** Fluid 1.1 Ripple (~600 MB) and Splash (~750 MB) remove fillers and false starts, format lists, and apply per-app writing styles. The README suggests about 1.25 GB for Mini plus Ripple. OpenAI, Groq or custom providers are optional, with keys in the Keychain — [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
- **UX features:**
  - Command Mode (control the Mac by voice) and Edit Mode (rewrite text in place)
  - A live-preview overlay that is notch-aware, sized from a pill up to large
  - "Hold Space to Mute" mid-dictation
  - "Smart Typing — direct insertion into any app via accessibility APIs"
  - Per-app prompt sets; a custom dictionary with experimental pronunciation training
  - Shortcuts that distinguish left and right modifiers (v1.6.13); mouse buttons and F13–F19 are documented
  - Source: [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
- **Right:** "Everything is optional" defaults and on-Mac model recommendations from the Dashboard — [README](https://github.com/altic-dev/FluidVoice#readme) [verified]. **Wrong:** The issue tracker could not be analyzed because the mirror held only 3 records (see Gaps).

#### VoiceInk (Beingpax/VoiceInk)
- **Model and license:** Native Swift, GPL-3.0. The source is open, but the official binary is paid (free trial); purchasing gives "automatic updates, priority support". The project is "not accepting pull requests". It needs macOS 15+ — [README](https://github.com/Beingpax/VoiceInk#readme) [verified]
- **Engines:** whisper.cpp; FluidAudio (Parakeet); TranscribeCpp for Swift (a SwiftPM wrapper of transcribe.cpp) for GGUF models; and SenseVoice Small under the FunASR model license. Dependencies include Sparkle, KeyboardShortcuts, LaunchAtLogin and MediaRemoteAdapter — [README](https://github.com/Beingpax/VoiceInk#readme) [verified]
- **Features:**
  - "Modes" that apply per app or URL; "Context Aware… understands your screen content"
  - Personal Dictionary with smart replacements
  - Keyboard or mouse shortcuts with push-to-talk; an AI Assistant mode
  - Source: [README](https://github.com/Beingpax/VoiceInk#readme) [verified]
  - Clipboard and screen-capture context are toggleable per mode — [#56](https://github.com/Beingpax/VoiceInk/issues/56), [#100](https://github.com/Beingpax/VoiceInk/issues/100) [verified, titles]
- **Insertion:** Text goes on the clipboard, then Cmd+V. "Keep Clipboard Content" restores the old clipboard after a Restore Delay (default 2 s, range 250 ms–5 s). An alternative "AppleScript" paste method is recommended for custom keyboard layouts — [docs](https://tryvoiceink.com/docs/clipboard-issues) [verified]
- **Right:** UX polish is praised over Whispering ("far superior… in terms of UX, and clarity of settings", per d4rkp4ttern) — [HN 44942731](https://news.ycombinator.com/item?id=44942731) [verified]
- **Wrong / recurring:**
  - [#735](https://github.com/Beingpax/VoiceInk/issues/735): "Global Shortcut Key not working on macOS 26" (21 comments; the most-commented)
  - [#1000](https://github.com/Beingpax/VoiceInk/issues/1000): "Paste into web page fields (Chromium browsers) fails intermittently; Edit > Paste via Accessibility fixes it"
  - [#996](https://github.com/Beingpax/VoiceInk/issues/996): "Push-to-talk audio capture starts late (~0.5 s, longer after idle), first words dropped"
  - [#760](https://github.com/Beingpax/VoiceInk/issues/760): "Stuck Sparkle updater causes macOS launchservicesd to leak GBs of memory"
  - [#941](https://github.com/Beingpax/VoiceInk/issues/941): "Main window pins a full CPU core with a SwiftUI re-layout loop during model download"
  - [#595](https://github.com/Beingpax/VoiceInk/issues/595): "Local model transcription slow after idle — keep model memory paged in"
  - [#785](https://github.com/Beingpax/VoiceInk/issues/785): "Mode is locked at record-start — re-resolve the target app at delivery/paste time"
  - [#827](https://github.com/Beingpax/VoiceInk/issues/827): "Lost custom modes on upgrade to 2.0"
  - [#829](https://github.com/Beingpax/VoiceInk/issues/829): "Local builds silently auto-update to the release build, then ask for a license"
  - [#88](https://github.com/Beingpax/VoiceInk/issues/88): empty recordings become "Thank you"
  - [#59](https://github.com/Beingpax/VoiceInk/issues/59): volume jumps to full during dictation
  - All [verified, titles via mirror]

#### OpenSuperWhisper (Starmel/OpenSuperWhisper)
- **Features:** MIT, Swift, Apple Silicon only. Engines are whisper.cpp and Parakeet via FluidAudio. Global shortcuts include a combination or a single modifier key ("Left ⌘, Right ⌥, Fn"), a mouse-button trigger and hold-to-record. It also offers drag-and-drop file queues, microphone selection including iPhone Continuity, Asian-language autocorrect, and Homebrew install — [README](https://github.com/Starmel/OpenSuperWhisper/blob/HEAD/Readme.md) [verified]
- **Roadmap gaps:** Streaming and a custom dictionary ([#19](https://github.com/Starmel/OpenSuperWhisper/issues/19)) are still open TODOs — [README](https://github.com/Starmel/OpenSuperWhisper/blob/HEAD/Readme.md) [verified]
- **Issues:**
  - [#171](https://github.com/Starmel/OpenSuperWhisper/issues/171): "Whisper model stays loaded in RAM (~1GB) at all times even when idle"
  - [#181](https://github.com/Starmel/OpenSuperWhisper/issues/181): mini recorder z-index wrong over many apps
  - [#153](https://github.com/Starmel/OpenSuperWhisper/issues/153): copied text pasted instead of the transcription
  - [#141](https://github.com/Starmel/OpenSuperWhisper/issues/141): pasting into VMs types "V"
  - [#30](https://github.com/Starmel/OpenSuperWhisper/issues/30): cannot insert into a web page
  - [#176](https://github.com/Starmel/OpenSuperWhisper/issues/176): Bluetooth mic missing after reconnect, app "silently records from wrong (dead)" device
  - [#213](https://github.com/Starmel/OpenSuperWhisper/issues/213): Parakeet "No speech detected" with multi-channel interfaces
  - All [verified, titles via mirror]
- **Signing:** `build.yml` contains no signing or notarization steps — [build.yml](https://github.com/Starmel/OpenSuperWhisper/blob/HEAD/.github/workflows/build.yml) [verified]. Whether releases are signed elsewhere is unknown [inferred].

#### Whispering (EpicenterHQ/epicenter, apps/whispering)
- **License and stack:** The desktop app is Tauri and the same page also runs in a browser tab. The whole Epicenter monorepo is **AGPL-3.0-or-later** — [Epicenter README](https://github.com/EpicenterHQ/epicenter#readme), [LICENSE](https://github.com/EpicenterHQ/epicenter/blob/HEAD/LICENSE) [verified]
- **License history:** At its Show HN (591 points, 2025-08-18) the author said "Everything's MIT licensed" — [HN 44942731](https://news.ycombinator.com/item?id=44942731) [verified]. The project was therefore relicensed from MIT to AGPL after Aug 2025 [inferred: the two statements conflict and the current LICENSE is AGPL]. The old repo braden-w/whispering is archived — [repo](https://github.com/braden-w/whispering) [verified]
- **Design notes from the README:**
  - Local models run on transcribe.cpp; any OpenAI-compatible transcription server also works
  - Keys are kept in the macOS Keychain
  - The floating pill is "a panel over every app that never takes focus"
  - Models live in the shared Hugging Face cache "which other apps on the computer share"
  - `dictionary.txt` holds "words to spell as written, and `heard -> written` fixes"; `cleanup.md` holds the user's own cleanup prompt
  - Each recording is a Markdown note plus its audio file
  - Hands-free mode and pausing media during takes
  - Source: [Whispering README](https://github.com/EpicenterHQ/epicenter/tree/HEAD/apps/whispering) [verified]
- **HN feedback (Aug 2025):**
  - Windows Defender and AV vendors flagged the 7.3.0 EXE; the author suspected the `enigo` crate
  - Cleanup models "sometimes respond to dictated text instead of transforming it"
  - Docs were unclear on running fully offline
  - Users asked for Parakeet and found auto-paste "frustrating"
  - Source: [HN 44942731](https://news.ycombinator.com/item?id=44942731) [verified]
- **Issues:**
  - [#1263](https://github.com/EpicenterHQ/epicenter/issues/1263): default shortcuts conflict with browsers and dev tools
  - [#1671](https://github.com/EpicenterHQ/epicenter/issues/1671): "Push-to-talk drops quick release and leaves recording active on macOS (v7.11.0)"
  - [#1418](https://github.com/EpicenterHQ/epicenter/issues/1418): interrupted Parakeet download leaves invalid model files and a generic ORT error
  - [#781](https://github.com/EpicenterHQ/epicenter/issues/781): memory leaks
  - All [verified, titles via mirror]

#### OpenWhispr (OpenWhispr/openwhispr, formerly HeroTools/open-whispr)
- **Stack:** MIT; Electron 41, React 19, better-sqlite3, whisper.cpp, sherpa-onnx (Parakeet), llama.cpp — [README](https://github.com/OpenWhispr/openwhispr#readme) [verified]
- **Business model:** Open-core. Local features are free with no account; the cloud has a free tier of 2,000 words/week and paid plans. The product has grown far beyond dictation: meetings with diarization, notes, an agent, team spaces, a public API and MCP, and enterprise SSO/SCIM — [README](https://github.com/OpenWhispr/openwhispr#readme) [verified]
- **Intel Macs:** Some features are missing because ONNX Runtime stopped shipping macOS x86_64 binaries in 1.24 — [README](https://github.com/OpenWhispr/openwhispr#readme) [verified]
- **Insertion:** Copy to the clipboard, simulate paste into the focused window, then restore the old clipboard, leaving it alone if the user changed it meanwhile. The paste shortcut switches when a terminal is recognized. Text goes to whatever has focus when dictation ends — [docs](https://docs.openwhispr.com/platform/dictating-into-other-apps) [verified]
- **Permissions after updates:** "macOS may treat it as a 'new application'". The app shows a notice when it detects this and offers a "Reset accessibility permissions" troubleshooting action — [docs](https://docs.openwhispr.com/help/fix/updates-and-reinstalling) [verified]
- **Scale:** 512 open issues and PRs, the most of any project surveyed — [repo API](https://github.com/OpenWhispr/openwhispr) [verified]. Scope creep may be outpacing maintenance [inferred from the issue count and feature breadth].

#### FreeFlow (zachlatta/freeflow)
- **Approach:** MIT, Swift, works on Intel and Apple Silicon. It is cloud-first: the default is a free Groq API key, with any OpenAI-compatible provider (including Ollama or LM Studio) configurable — [README](https://github.com/zachlatta/freeflow#readme) [verified]
- **Hotkeys:** Hold Fn to talk; tap Command-Fn to toggle. A hold can be "latched" into tap mode by adding modifiers, and double-tap is optional — [README](https://github.com/zachlatta/freeflow#readme) [verified]
- **Other features:**
  - Context-aware cleanup that "can read nearby app context"
  - Opt-in "Insert into the original field" that keeps dictation tied to the field it started in
  - Edit Mode on selected text
  - A published "simple post-processing prompt" with rules: return only cleaned text, output `EMPTY` for empty input, and "Never insert names or terms from context that the speaker did not say"
  - Source: [README](https://github.com/zachlatta/freeflow#readme) [verified]
- **Issues:** [#7](https://github.com/zachlatta/freeflow/issues/7) "Application crashes when action button (Fn, Option) is pressed"; [#56](https://github.com/zachlatta/freeflow/issues/56) "Make screenshot optional" [verified, titles]. The second suggests the context feature uses screenshots [inferred from the title].

#### Pindrop (watzon/pindrop) → Sayso
- **Status:** Discontinued with v1.23.0 and archived. Replaced by Sayso (GPL-3.0, Rust, cross-platform), which imports Pindrop dictations, dictionary and presets — [README](https://github.com/watzon/pindrop#readme), [Sayso repo](https://github.com/watzon/sayso) [verified]
- **Features:**
  - Engines: WhisperKit, Parakeet, SenseVoice, Apple on-device speech, and Nemotron streaming
  - Four indicator styles: Orb, Pill, Notch and Bubble
  - Pauses music and mutes system audio while recording
  - "Text lands in your clipboard every time, and directly at your cursor if you grant Accessibility"; Accessibility is optional
  - A dictionary that "learns from your corrections"
  - Optional AI enhancement (Apple Intelligence, Anthropic, OpenRouter, Ollama, OpenAI-compatible), off by default
  - Opt-in TelemetryDeck diagnostics; releases are Developer-ID signed and notarized
  - Source: [README](https://github.com/watzon/pindrop#readme) [verified]
- **Issues:**
  - [#6](https://github.com/watzon/pindrop/issues/6): "Loops into asking audio permissions again and again" (18 comments)
  - [#14](https://github.com/watzon/pindrop/issues/14): "Microphone permission is spammed 10x when trying to use push-to-talk"
  - [#25](https://github.com/watzon/pindrop/issues/25): "Repeated macOS Accessibility permission prompts due to incomplete code signing"
  - [#33](https://github.com/watzon/pindrop/issues/33): "v1.11.0 still complain of unsigned app"
  - All [verified, titles via mirror]

#### Ghost Pepper (matthartman/ghost-pepper)
- **Stack:** MIT per the README; Swift; macOS 14+ on Apple Silicon. Speech runs on WhisperKit, FluidAudio or MLX Audio — [README](https://github.com/matthartman/ghost-pepper#readme) [verified]
- **Models and footprint:**
  - Speech: Whisper small.en ~466 MB (default), tiny.en ~75 MB, Parakeet v3 ~1.4 GB, Qwen3-ASR 0.6B int8 ~900 MB, Nemotron streaming ~633–721 MB
  - Local cleanup: Qwen 3.5 0.8B ~535 MB (the default, ~1–2 s), 2B ~1.3 GB, 4B ~2.8 GB
  - Source: [README](https://github.com/matthartman/ghost-pepper#readme) [verified]
- **Context:** OCR of the screen via Apple Vision — [README](https://github.com/matthartman/ghost-pepper#readme) [verified]
- **HN (467 points):**
  - The cleanup LLM sometimes behaves like an assistant; one user got a refusal instead of the transcribed text "Create tests"
  - Whisper hallucination and Parakeet word repetition
  - Requests for streaming text and voice formatting commands
  - Source: [HN 47666024](https://news.ycombinator.com/item?id=47666024) [verified]

#### Other notable projects (brief)
- **BetterWispr**
  - Apache-2.0, Swift. Default ⌥Space, hold-to-talk or toggle. Engines: Parakeet, Whisper, Cohere Transcribe, Apple speech
  - "Dictate and format" (fn ⌃) through Claude Code, Codex, an API or Ollama; voice commands "comma", "new line", "scratch that"
  - "If paste can't safely reach the app, the text is copied to your clipboard instead"; it "never falls back to a cloud provider on its own"
  - Failed dictations are kept 7 days for retry. Its troubleshooting says: "Paste stopped working after an update: remove and re-add BetterWispr in … Accessibility"
  - Source: [README](https://github.com/opennookorg/betterwispr#readme) [verified]
- **SpeakoFlow**
  - MIT, Tauri 2 with a Rust backend and a React/TS frontend. Speech runs on transcribe.cpp plus sherpa-onnx, with 69 models in its catalog. Cleanup runs on a built-in llama.cpp engine, Ollama, LM Studio or Apple Intelligence
  - Unsigned on macOS: users get the "is damaged and can't be opened" message and must run `xattr -dr com.apple.quarantine`. It notes "macOS 15 and later removed the old right-click → Open bypass"
  - It advises setting "Press 🌐 key to → Do Nothing", otherwise the Globe key also opens the emoji picker
  - "After an update, macOS sometimes keeps showing SpeakoFlow as allowed … while no longer honouring it", handled with a "Reset permission" button
  - Source: [README](https://github.com/AbhishekBarali/SpeakoFlow#readme) [verified]
- **Voicetypr**
  - AGPL-3.0, Tauri v2, Rust, React. Local Whisper, plus a Parakeet sidecar on Apple Silicon. Optional cloud STT (Soniox, OpenAI, Groq, Deepgram, Cohere) and AI formatting
  - A CLI for agents and LAN "Network Sharing". Signed and notarized. A lifetime license is required after the trial
  - On Windows, the Vulkan GPU path is isolated in a sidecar with CPU fallback
  - Source: [README](https://github.com/ideaplexa/voicetypr#readme) [verified]
- **Voquill:** AGPLv3 for most code, but "code residing within the enterprise directory" is under a proprietary enterprise license. Features: overlay, hotkeys, local Whisper or cloud, AI cleanup, glossary and replacement rules — [LICENCE](https://github.com/voquill/voquill/blob/HEAD/LICENCE), [README](https://github.com/voquill/voquill#readme) [verified]
- **Amical:** MIT. Snippets ("say a short trigger to insert longer text"). Recommends "Parakeet v3 for European languages, or Whisper Large v3 Turbo for all other languages". Sizes: Parakeet v3 ~640 MB, Whisper Large v3 Turbo ~1.5 GB, Large v3 ~3.1 GB, Small ~488 MB, Base ~148 MB, Tiny ~78 MB — [README](https://github.com/amicalhq/amical#readme) [verified]
- **Tambourine:** AGPL-3.0. A Tauri app plus a Python Pipecat server, with pluggable cloud STT and LLM providers and a recording overlay — [README](https://github.com/kstonekuan/tambourine-voice#readme) [verified]
- **Whispree:** MIT, Swift. Groq STT plus OpenAI via Codex CLI auth tokens, screenshot context, and local WhisperKit/MLX. "The app is not notarized" — [README](https://github.com/Arsture/whispree#readme) [verified]
- **Vibe and Buzz:** Both are file and batch transcription apps, not system-wide dictation.
  - Vibe: Whisper, Nemotron 3.5, Parakeet TDT v3; an HTTP API; a `vibe://download/?url=` custom-model deep link — [Vibe README](https://github.com/thewh1teagle/vibe#readme) [verified]
  - Recurring Windows Defender false positives: Vibe [#71](https://github.com/thewh1teagle/vibe/issues/71) and [#377](https://github.com/thewh1teagle/vibe/issues/377); Buzz [#1028](https://github.com/chidiwilliams/buzz/issues/1028) and [#1664](https://github.com/chidiwilliams/buzz/issues/1664) (VirusTotal 5/70) [verified, titles]
  - SIGILL crashes on CPUs without AVX2: Vibe [#981](https://github.com/thewh1teagle/vibe/issues/981) and [#1499](https://github.com/thewh1teagle/vibe/issues/1499) [verified, titles]

#### Closed-source competitors (feature and price expectations only)
- **Wispr Flow:** Cloud-based. Pro is $15/mo or $144/yr, with a free tier of 2,000 words/week — [dupple](https://dupple.com/learn/best-ai-dictation-software), [Voibe pricing](https://www.getvoibe.com/resources/dictation-app-pricing/) [inferred: search-engine summaries of secondary pages, not fetched]
  - Its own docs tell Mac users to re-verify Microphone and Accessibility after updates. They note that on macOS 27 the Accessibility permission is named "Device Control and Data Access", and that Flow must be in an Applications folder — [Wispr Flow docs](https://docs.wisprflow.ai/articles/5510622673-re-verify-wispr-flow-permissions-after-updating) [verified]
  - Its shortcut docs say Flow "might not recognize the Fn key on your external keyboard" — [Wispr Flow docs](https://docs.wisprflow.ai/troubleshooting/shortcuts) [inferred: seen only as a search snippet]
- **Superwhisper:** $8.49/mo, $84.99/yr or $249.99 lifetime. Local on Mac plus cloud; macOS, Windows and iOS — [Voibe pricing](https://www.getvoibe.com/resources/dictation-app-pricing/), [Superwhisper vs Wispr](https://superwhisper.com/vs/wispr-flow/pricing) [inferred: search summaries]
- **MacWhisper:** One-time purchase, focused on file transcription. "No system-wide dictation in the Mac App Store version" because of Apple restrictions — [dupple](https://dupple.com/learn/best-ai-dictation-software) [inferred: search summary]. HN users praise its Parakeet speed — [HN 44942731](https://news.ycombinator.com/item?id=44942731) [verified]
- **Aqua Voice:** Cloud-only, Pro $8/mo. Sources disagree on platform coverage — [Voibe](https://www.getvoibe.com/resources/aqua-voice-vs-superwhisper/) [inferred: search summary]
- **Willow Voice:** Little reliable detail found (see Gaps).

### Inferences
- **Most similar to FlowShip:**
  - Handy: same stack family if FlowShip uses Tauri, permissive, local-first, cross-platform
  - anomalyco/hex: MIT Rust rewrite with per-app output pipelines, a vocabulary feature and a streaming default model
  - FreeFlow: closest to Wispr Flow's hotkey feel (hold Fn, latch to hands-free), but cloud-first
  - FluidVoice and VoiceInk: the feature bar for "Flow parity" (local cleanup LLM, per-app modes, screen context, Command and Edit modes). Both are GPL, so ideas only.
  - [inferred: compares the documented features above with a "local-first Wispr Flow alternative" goal]
- **Market direction:** Feature parity converged in 2026. Nearly every serious project now offers Parakeet, a cleanup LLM (often local Qwen or Apple Intelligence), a dictionary, per-app behavior, and an agent/MCP/CLI surface. Differentiation will come from reliability in insertion, permissions and latency, not feature count [inferred: the feature lists above overlap heavily, and the issue trackers are dominated by reliability bugs].
- **Governance is a gap:** Several leaders reject outside PRs (VoiceInk, anomalyco/hex; Vibe limits PRs to collaborators). A contributor-friendly permissive project is a positioning opportunity [inferred from the READMEs].
- **Business models seen:** a paid binary of GPL source (VoiceInk), a paid lifetime license with AGPL source (Voicetypr), open-core cloud (OpenWhispr, Voquill), free plus sponsors (Handy) and free (FluidVoice, FreeFlow, Hex) [inferred: a summary of the cited READMEs].

### Gaps
- FluidVoice, OpenWhispr and Voicetypr issue trackers could not be analyzed: the ecosyste.ms mirror held only 3, 3 and 0 records respectively, and GitHub was blocking direct access during this session.
- No Reddit r/macapps or r/LocalLLaMA thread could be retrieved; search surfaced only aggregator and affiliate pages.
- Willow Voice pricing and features were not found in any reliable source.
- Handy's frontend framework and its internal use of transcribe.cpp were not confirmed from the source.

## Which licenses are compatible with an MIT or Apache-2.0 project (i.e. what may we read for ideas vs never copy, e.g. GPL-3.0 code)?

### Takeaway
Code from MIT and Apache-2.0 projects (Handy, Hex, OpenWhispr, OpenSuperWhisper, FreeFlow, Pindrop, Ghost Pepper, Amical, SpeakoFlow, BetterWispr, Vibe, Buzz, plus the runtimes whisper.cpp, transcribe.cpp, WhisperKit, FluidAudio and sherpa-onnx) may be reused with attribution. GPL-3.0 projects (VoiceInk, FluidVoice, TypeWhisper, Sayso, whisper-writer) and AGPL-3.0 projects (Whispering/Epicenter, Voicetypr, Voquill, Tambourine) are "read for ideas only, never copy". Model weights carry separate licenses: CC-BY-4.0, the NVIDIA Open Model License, Apache-2.0, MIT, and the FunASR license. Brand assets (Handy, Tauri's logo) are excluded even where the code is permissive.

### Cited Findings
- **Permissive code (copy allowed, keep the notices):**
  - Handy: MIT, but "the Handy name, logo, icon, and brand assets are not open-source. Unofficial forks… must use their own branding" — [README](https://github.com/cjpais/Handy#readme) [verified]
  - anomalyco/hex and kitlangton/Hex: MIT — [README](https://github.com/anomalyco/hex#readme), [repo](https://github.com/kitlangton/Hex) [verified]
  - OpenWhispr: MIT ("free for personal and commercial use") — [README](https://github.com/OpenWhispr/openwhispr#readme) [verified]
  - OpenSuperWhisper: MIT — [README](https://github.com/Starmel/OpenSuperWhisper/blob/HEAD/Readme.md) [verified]
  - FreeFlow: MIT — [README](https://github.com/zachlatta/freeflow#readme) [verified]
  - Pindrop: MIT. Its successor Sayso is **GPL-3.0**, so only Pindrop ≤ v1.23.0 code is permissive — [Pindrop repo](https://github.com/watzon/pindrop), [Sayso LICENSE](https://github.com/watzon/sayso/blob/HEAD/LICENSE) [verified]
  - Ghost Pepper: the README declares MIT, but no LICENSE file was found at the repo root — [README](https://github.com/matthartman/ghost-pepper#readme) [verified]. Confirm before copying [inferred: a missing license file makes the grant ambiguous].
  - Amical, SpeakoFlow, Vibe, Buzz, AudioWhisper, Whispree: MIT — [Amical](https://github.com/amicalhq/amical), [SpeakoFlow](https://github.com/AbhishekBarali/SpeakoFlow), [Vibe](https://github.com/thewh1teagle/vibe), [Buzz](https://github.com/chidiwilliams/buzz), [AudioWhisper](https://github.com/mazdak/AudioWhisper), [Whispree](https://github.com/Arsture/whispree) [verified]
  - BetterWispr: Apache-2.0 ("Third-party code and model weights keep their own terms") — [README](https://github.com/opennookorg/betterwispr#readme) [verified]
- **Permissive runtimes and libraries:**
  - whisper.cpp: MIT ("Copyright (c) 2023-2026 The ggml authors") — [LICENSE](https://github.com/ggml-org/whisper.cpp/blob/HEAD/LICENSE) [verified]
  - transcribe.cpp: MIT — [LICENSE](https://github.com/handy-computer/transcribe.cpp/blob/HEAD/LICENSE) [verified]
  - WhisperKit: MIT — [LICENSE](https://github.com/argmaxinc/WhisperKit/blob/HEAD/LICENSE) [verified]
  - FluidAudio: Apache-2.0 — [LICENSE](https://github.com/FluidInference/FluidAudio/blob/HEAD/LICENSE) [verified]
  - sherpa-onnx: Apache-2.0 — [LICENSE](https://github.com/k2-fsa/sherpa-onnx/blob/HEAD/LICENSE) [verified]
  - KeyboardShortcuts: MIT — [license](https://github.com/sindresorhus/KeyboardShortcuts/blob/HEAD/license) [verified]
  - Sparkle: MIT-style — [LICENSE](https://github.com/sparkle-project/Sparkle/blob/HEAD/LICENSE) [verified]
  - Tauri: "MIT or MIT/Apache 2.0 where applicable"; the Tauri **logo is CC-BY-NC-ND** — [Tauri README](https://github.com/tauri-apps/tauri#licenses) [verified]
- **Copyleft (read for ideas only):**
  - VoiceInk: GPL-3.0 — [README](https://github.com/Beingpax/VoiceInk#readme) [verified]
  - FluidVoice: GPLv3 — [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
  - TypeWhisper: GPL-3.0 — [ecosyste.ms](https://repos.ecosyste.ms/api/v1/hosts/GitHub/repositories/typewhisper%2Ftypewhisper-mac) [verified]
  - whisper-writer: GPL-3.0 — [repo](https://github.com/savbell/whisper-writer) [verified]
  - Epicenter/Whispering: AGPL-3.0-or-later — [LICENSE](https://github.com/EpicenterHQ/epicenter/blob/HEAD/LICENSE) [verified]
  - Voicetypr: AGPL-3.0 — [repo](https://github.com/ideaplexa/voicetypr) [verified]
  - Tambourine: AGPL-3.0 — [repo](https://github.com/kstonekuan/tambourine-voice) [verified]
  - Voquill: AGPLv3 plus a proprietary enterprise directory — [LICENCE](https://github.com/voquill/voquill/blob/HEAD/LICENCE) [verified]
- **Model weights:**
  - NVIDIA Parakeet TDT 0.6B v3 and v2: CC-BY-4.0 — [v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [v2 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2) [verified via HF API]
  - FluidInference CoreML conversion of v3: CC-BY-4.0 — [card](https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml) [verified]
  - **Parakeet Unified EN 0.6B (Handy's recommended GGUF): NVIDIA Open Model License**, not CC-BY — [card](https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf), [license](https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/) [verified]
  - Whisper large-v3-turbo: MIT — [card](https://huggingface.co/openai/whisper-large-v3-turbo) [verified]
  - Cohere Transcribe (03-2026): Apache-2.0 — [card](https://huggingface.co/CohereLabs/cohere-transcribe-03-2026) [verified]
  - Qwen3-ASR-0.6B: Apache-2.0 — [card](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) [verified]
  - FluidVoice "Fluid Speech Pro": CC-BY-4.0, base models parakeet-tdt-0.6b-v3 and moondream/parakeet-ultra — [card](https://huggingface.co/FluidVoice-Labs/fluid-speech-pro) [verified]
  - SenseVoice Small: "FunASR Model Open Source License Agreement" — [VoiceInk README](https://github.com/Beingpax/VoiceInk#readme) [verified]

### Inferences
- **The Whispering trap:** Snapshots published while it was MIT (≤ mid-2025 per the HN statement) remain MIT-licensed. Current code is AGPL. Treat the whole Epicenter tree as "do not copy" unless a specific commit's license is verified [inferred: relicensing does not retroactively revoke grants on earlier releases, but provenance is hard to prove].
- **The Pindrop/Sayso trap:** Pindrop code is MIT, but anything copied from Sayso would be GPL-3.0 [inferred from the two licenses].
- **Reading GPL code for ideas:** Studying the architecture of a GPL or AGPL app is normally fine, because copyright covers expression, not ideas. Mechanical translation or close paraphrase of GPL code (for example, porting VoiceInk's Swift paste logic line by line) risks creating a derivative work. Keep a "clean-room" habit of writing specs from behavior and docs, not from source listings, and consult counsel for anything borderline [inferred: standard OSS compliance practice, not legal advice].
- **Apache-2.0 into MIT:** Apache-2.0 code (BetterWispr, FluidAudio, sherpa-onnx) can be included in an MIT project if its license text and NOTICE are preserved and modifications are marked. It fits most naturally in an Apache-2.0 project [inferred: Apache-2.0 §4 obligations].

### Gaps
- The full NVIDIA Open Model License terms (redistribution, attribution, field-of-use limits) were not read in this session.
- The FunASR model license was not read.
- The exact commit or date of Whispering's MIT-to-AGPL relicense could not be verified, because GitHub history was inaccessible.

## What are the most common user complaints across these projects, and what technical root causes do maintainers identify?

### Takeaway
Six complaint clusters recur across nearly every project:
1. **Paste/insertion failures**, especially the clipboard-restore race, Chromium web fields, terminals, VMs, panel apps and non-QWERTY layouts
2. **macOS permissions** that go stale or re-prompt after updates, caused by TCC identity (code signature, bundle ID, path) and incomplete or ad-hoc signing
3. **Hotkey and Fn problems**: Fn/Globe works only on Apple keyboards, the Globe key opens the emoji picker, Secure Input blocks keys, and macOS 26 regressions
4. **Resource use**: resident models of about 1 GB, warm microphones driving coreaudiod CPU and blocking sleep, and updater or UI loops
5. **Audio side effects**: Bluetooth HFP quality drops, AirPods Handoff, stale devices
6. **Gatekeeper and AV friction** for unsigned or un-notarized builds

Two more recur: "Thank you" hallucinations on silence, and cleanup LLMs that answer instead of clean.

### Cited Findings

#### 1. Paste / text-insertion failures (most-discussed)
- **Clipboard-restore race:**
  - Handy [#502](https://github.com/cjpais/Handy/issues/502), "Pastes clipboard instead of spoken text", is the most-commented issue surveyed (92 comments, still open) [verified, title via mirror]
  - Root cause per maintainers: "Handy restores your previous clipboard after a fixed delay. Under load, the receiving application may read the clipboard only after that restoration." Mitigations: "Reliable Paste (Beta)", which "uses clipboard read notifications", and tunable Paste Delay Before/After — [README](https://github.com/cjpais/Handy#readme) [verified]
  - Default paste delay is 60 ms; the docs suggest 100–200 ms — [docs](https://handy.computer/docs/troubleshooting) [verified]
  - The same race elsewhere: VoiceInk's cause is "clipboard restored before the target app finished pasting", with a default Restore Delay of 2 s — [docs](https://tryvoiceink.com/docs/clipboard-issues) [verified]. Also OpenSuperWhisper [#153](https://github.com/Starmel/OpenSuperWhisper/issues/153), Hex [#24](https://github.com/anomalyco/hex/issues/24) ("clipboard consumers stalled beyond the settling window"), and the opposite failure, Hex [#168](https://github.com/anomalyco/hex/issues/168) (transcript left on the clipboard for 500 ms, so the user's own ⌘V pastes the transcript) [verified, titles]
- **Chromium/Chrome web fields:**
  - VoiceInk [#1000](https://github.com/Beingpax/VoiceInk/issues/1000): "fails intermittently; Edit > Paste via Accessibility fixes it"
  - Hex [#136](https://github.com/anomalyco/hex/issues/136): "Chrome 155… insert nothing (Chrome bug; short delay before ⌘V may avoid it)"
  - OpenSuperWhisper [#30](https://github.com/Starmel/OpenSuperWhisper/issues/30): cannot insert into a web page
  - [verified, titles]
- **Special targets:**
  - Virtual machines type "V" instead of pasting — [OSW #141](https://github.com/Starmel/OpenSuperWhisper/issues/141) [verified, title]
  - Panel apps like Alfred and Raycast — [Hex #69](https://github.com/kitlangton/Hex/issues/69) [verified, title]
  - Terminals need Shift+Insert or Ctrl+Shift+V — [Handy docs](https://handy.computer/docs/paste-methods) [verified]; OpenWhispr switches the shortcut "when it recognizes the terminal" — [docs](https://docs.openwhispr.com/platform/dictating-into-other-apps) [verified]
  - Windows admin (elevated) windows reject paste — [Handy README](https://github.com/cjpais/Handy#readme) [verified]
  - Secure fields reject pasted text — [OpenWhispr docs](https://docs.openwhispr.com/platform/dictating-into-other-apps) [verified]
- **Direct typing:** It garbles AZERTY/QWERTZ layouts — [Handy docs](https://handy.computer/docs/troubleshooting) [verified]. Handy [#439](https://github.com/cjpais/Handy/issues/439) ("does not use the correct keyboard layout") and [#429](https://github.com/cjpais/Handy/issues/429) ("First character missing… Wayland", 42 comments) [verified, titles]. VoiceInk recommends its AppleScript method for custom layouts — [docs](https://tryvoiceink.com/docs/clipboard-issues) [verified]
- **Wrong target app:**
  - OpenWhispr: text goes to whatever has focus when dictation ends, and "a notification or another app that takes focus mid-dictation can send the text to the wrong window" — [docs](https://docs.openwhispr.com/platform/dictating-into-other-apps) [verified]
  - Opposite design choices: VoiceInk [#785](https://github.com/Beingpax/VoiceInk/issues/785) asks to "re-resolve the target app at delivery/paste time" [verified, title], while FreeFlow offers opt-in "Insert into the original field" — [README](https://github.com/zachlatta/freeflow#readme) [verified]

#### 2. Permissions: stale or re-prompting after updates, onboarding loops
- **Project docs describe stale grants after updates:**
  - OpenWhispr: after an update "macOS may treat it as a 'new application' and stop honoring permissions"; dictation or paste "may stop… without an explicit error" — [docs](https://docs.openwhispr.com/help/fix/updates-and-reinstalling) [verified]
  - SpeakoFlow: "macOS sometimes keeps showing SpeakoFlow as allowed… while no longer honouring it" — [README](https://github.com/AbhishekBarali/SpeakoFlow#readme) [verified]
  - BetterWispr: "Paste stopped working after an update: remove and re-add" — [README](https://github.com/opennookorg/betterwispr#readme) [verified]
  - Wispr Flow tells users to re-verify permissions after updates — [docs](https://docs.wisprflow.ai/articles/5510622673-re-verify-wispr-flow-permissions-after-updating) [verified]
  - Handy's doc fix is "Remove and re-add Handy… Accessibility" — [docs](https://handy.computer/docs/troubleshooting) [verified]
- **Root causes named in titles:**
  - "incomplete code signing" — [Pindrop #25](https://github.com/watzon/pindrop/issues/25) [verified, title]
  - "mismatched bundle identifier" — [Hex #127](https://github.com/anomalyco/hex/issues/127) [verified, title]
- **TCC identity mechanics (third-party docs):** TCC "ties a grant to the app's code signature, bundle identifier, and on-disk path". "Ad-hoc builds get a new identity on every build, so macOS forgets earlier grants". An Accessibility row "can stay enabled while its code requirement points to an older build". Recovery is `tccutil reset Accessibility <bundle-id>`, then re-grant — [OpenClaw macOS permissions docs](https://docs.openclaw.ai/platforms/mac/permissions) [verified]
- **Onboarding and permission-loop bugs:**
  - Pindrop: [#6](https://github.com/watzon/pindrop/issues/6) "Loops into asking audio permissions again and again" (18 comments); [#14](https://github.com/watzon/pindrop/issues/14) "Microphone permission is spammed 10x"
  - Handy: [#1618](https://github.com/cjpais/Handy/issues/1618) "permission onboarding can get stuck after microphone prompt and stale Accessibility entries"; [#1234](https://github.com/cjpais/Handy/issues/1234) "Accessibility Access not detected on first run"; [#2314](https://github.com/cjpais/Handy/issues/2314) "shortcut silently doesn't work without Accessibility"; [#1281](https://github.com/cjpais/Handy/issues/1281) "System-wide freeze when Accessibility permissions are revoked while app is running"
  - OpenSuperWhisper [#3](https://github.com/Starmel/OpenSuperWhisper/issues/3): "Unable to Grant Microphone Access on macOS Sequoia 15.3"
  - All [verified, titles]
- **macOS 27 changes:** The Accessibility permission is renamed "Device Control and Data Access" — [Wispr Flow docs](https://docs.wisprflow.ai/articles/5510622673-re-verify-wispr-flow-permissions-after-updating) [verified]. An OpenWhispr changelog entry mentions "macOS 27.3: auto-paste setup works with the new app control permission picker" — [changelog](https://openwhispr.com/changelog) [inferred: seen only as a search snippet]

#### 3. Hotkeys, Fn/Globe, Secure Input
- **Fn on third-party keyboards:** Fn is hardware-limited to Apple keyboards ("There is no event for Handy to listen for") — [Handy README](https://github.com/cjpais/Handy#readme) [verified]. Wispr Flow documents the same limit for external keyboards — [docs](https://docs.wisprflow.ai/troubleshooting/shortcuts) [inferred: search snippet]
- **Globe key conflict:** Set "Press 🌐 key to → Do Nothing", or the Globe key also opens the emoji picker — [SpeakoFlow README](https://github.com/AbhishekBarali/SpeakoFlow#readme) [verified]
- **Secure Input:** Active in Terminal's Secure Keyboard Entry and in password managers, it blocks regular-key and fn+key shortcuts while modifier-only shortcuts keep working. Handy detects it and falls back — [Handy docs](https://handy.computer/docs/troubleshooting) [verified]
- **Regressions and edge cases:**
  - VoiceInk [#735](https://github.com/Beingpax/VoiceInk/issues/735): "Global Shortcut Key not working on macOS 26" (21 comments)
  - FreeFlow [#7](https://github.com/zachlatta/freeflow/issues/7): crash on Fn/Option
  - Whispering [#1671](https://github.com/EpicenterHQ/epicenter/issues/1671): push-to-talk "drops quick release and leaves recording active"
  - Hex [#37](https://github.com/anomalyco/hex/issues/37): remapped Caps Lock triggers Right Control; [#48](https://github.com/anomalyco/hex/issues/48): double-tap lock starts repeated captures; [#181](https://github.com/anomalyco/hex/issues/181): allow the F5 dictation key
  - Whispering [#1263](https://github.com/EpicenterHQ/epicenter/issues/1263): default shortcuts conflict with browsers and dev tools
  - All [verified, titles]
- **Latency at hotkey press:**
  - VoiceInk [#996](https://github.com/Beingpax/VoiceInk/issues/996): capture "starts late (~0.5 s, longer after idle), first words dropped"; [#277](https://github.com/Beingpax/VoiceInk/issues/277): "Too much delay from pressing the shortcut to starting the recording"
  - [verified, titles]

#### 4. Memory / CPU / energy
- **Resident models:** OpenSuperWhisper [#171](https://github.com/Starmel/OpenSuperWhisper/issues/171), "Whisper model stays loaded in RAM (~1GB) at all times" [verified, title]. Handy exposes a configurable model unload timeout — [settings.rs](https://github.com/cjpais/Handy/blob/HEAD/src-tauri/src/settings.rs) [verified]. Unloading has the opposite cost: VoiceInk [#595](https://github.com/Beingpax/VoiceInk/issues/595), "slow after idle — keep model memory paged in" [verified, title]
- **Warm microphone and audio engine:**
  - Hex [#78](https://github.com/anomalyco/hex/issues/78): "High idle CPU usage in coreaudiod and kernel_task"
  - Legacy Hex [#137](https://github.com/kitlangton/Hex/issues/137): coreaudiod at 10% CPU; [#209](https://github.com/kitlangton/Hex/issues/209): ~65% CPU and "leaked PreventUserIdleSystemSleep assertions"
  - Handy [#5](https://github.com/cjpais/Handy/issues/5): "Microphone Always Active Prevents Sleep"
  - Hex [#80](https://github.com/anomalyco/hex/issues/80): "Add settings flag for caffeinate usage"
  - All [verified, titles]
- **UI and updater loops:** VoiceInk [#941](https://github.com/Beingpax/VoiceInk/issues/941), a SwiftUI re-layout loop pinning a core during model download; [#760](https://github.com/Beingpax/VoiceInk/issues/760), a stuck Sparkle updater leaking GBs in launchservicesd [verified, titles]
- **Other memory reports:** Hex [#92](https://github.com/anomalyco/hex/issues/92), "macOS: high memory usage"; Whispering [#781](https://github.com/EpicenterHQ/epicenter/issues/781), "Memory leaks" [verified, titles]

#### 5. Audio side effects
- **Bluetooth headsets:** A Bluetooth headset mic "may temporarily reduce playback quality or volume… because Bluetooth switches to bidirectional audio". The advice is to select the built-in mic instead — [Handy README](https://github.com/cjpais/Handy#readme) [verified]. Hex [#106](https://github.com/anomalyco/hex/issues/106): "Worse Music quality when Hex is active" [verified, title]
- **Device and media handling:**
  - Handy [#646](https://github.com/cjpais/Handy/issues/646): AirPods Handoff stolen by audio session activation
  - VoiceInk [#59](https://github.com/Beingpax/VoiceInk/issues/59): volume jumps to full
  - Stale or dead device after reconnect: OSW [#176](https://github.com/Starmel/OpenSuperWhisper/issues/176), Hex [#169](https://github.com/anomalyco/hex/issues/169)
  - Hex [#99](https://github.com/anomalyco/hex/issues/99): the media-pause feature launches VLC
  - All [verified, titles]

#### 6. Gatekeeper, notarization, antivirus
- **Unsigned macOS builds:** Users see "is damaged and can't be opened"; "macOS 15 and later removed the old right-click → Open bypass"; signing costs $99/yr — [SpeakoFlow README](https://github.com/AbhishekBarali/SpeakoFlow#readme) [verified]. Whispree: "The app is not notarized" — [README](https://github.com/Arsture/whispree#readme) [verified]. Pindrop [#33](https://github.com/watzon/pindrop/issues/33): "v1.11.0 still complain of unsigned app" [verified, title]
- **Signed and notarized releases:** Pindrop and Voicetypr state this in their READMEs — [Pindrop](https://github.com/watzon/pindrop#readme), [Voicetypr](https://github.com/ideaplexa/voicetypr#readme) [verified]. Handy's CI uses Developer ID signing variables — [build.yml](https://github.com/cjpais/Handy/blob/HEAD/.github/workflows/build.yml) [verified]; that it notarizes is [inferred: Tauri's notarization env vars]. FluidVoice's notarization status was not checked.
- **Homebrew policy:** Homebrew 5.0.0 deprecated casks that fail Gatekeeper checks, with disabling planned for Sept 2026; Homebrew 6.0.0 said they "remain on track to be disabled" — [Homebrew 5.0.0](https://brew.sh/2025/11/12/homebrew-5.0.0), [Homebrew 6.0.0](https://brew.sh/2026/06/11/homebrew-6.0.0/) [inferred: search-engine summaries of these posts, not fetched; whether disabling happened on schedule is unconfirmed]
- **Windows AV false positives** (likely relevant if FlowShip ships on Windows):
  - Handy [#1891](https://github.com/cjpais/Handy/issues/1891) and [#13](https://github.com/cjpais/Handy/issues/13) (SmartScreen) [verified, titles]
  - Vibe [#71](https://github.com/thewh1teagle/vibe/issues/71) and [#377](https://github.com/thewh1teagle/vibe/issues/377); Buzz [#1028](https://github.com/chidiwilliams/buzz/issues/1028) and [#1664](https://github.com/chidiwilliams/buzz/issues/1664) [verified, titles]
  - Whispering's 7.3.0 EXE, with the `enigo` keystroke crate suspected — [HN 44942731](https://news.ycombinator.com/item?id=44942731) [verified]

#### 7. Model downloads
- **Download failures:**
  - Handy [#1579](https://github.com/cjpais/Handy/issues/1579): "Hugging Face download for the new models fails" (47 comments)
  - Handy [#858](https://github.com/cjpais/Handy/issues/858): "Partial downloads prevent the model from ever being downloaded again"
  - Handy [#2100](https://github.com/cjpais/Handy/issues/2100): "Infinite download while downloading first model"
  - Whispering [#1418](https://github.com/EpicenterHQ/epicenter/issues/1418): interrupted download leads to "invalid model files and generic ORT error"
  - VoiceInk [#942](https://github.com/Beingpax/VoiceInk/issues/942): downloads can't be cancelled
  - Legacy Hex [#198](https://github.com/kitlangton/Hex/issues/198): "Download models from mirrors"
  - All [verified, titles]
- **Handy's documented fix:** Delete partial files in `models/`, then restart. It also offers manual installation for proxy or firewall users — [docs](https://handy.computer/docs/troubleshooting), [README](https://github.com/cjpais/Handy#readme) [verified]

#### 8. Output quality: hallucinations and cleanup-LLM misbehavior
- **"Thank you" on silence:**
  - Handy [#11](https://github.com/cjpais/Handy/issues/11)
  - VoiceInk [#88](https://github.com/Beingpax/VoiceInk/issues/88) and [#70](https://github.com/Beingpax/VoiceInk/issues/70)
  - Hex [#108](https://github.com/anomalyco/hex/issues/108), and legacy [#206](https://github.com/kitlangton/Hex/issues/206) ("always only writes 'Thank You.'" during a WhatsApp call)
  - All [verified, titles]
- **Parakeet repetition:** VoiceInk [#256](https://github.com/Beingpax/VoiceInk/issues/256) [verified, title]. HN users also report it — [HN 47666024](https://news.ycombinator.com/item?id=47666024) [verified]
- **Cleanup LLM answers instead of cleaning:** Reported in Whispering's thread ([HN 44942731](https://news.ycombinator.com/item?id=44942731)) and Ghost Pepper's ([HN 47666024](https://news.ycombinator.com/item?id=47666024)) [verified]. FreeFlow's mitigation is a strict prompt with an `EMPTY` sentinel and a "no new names from context" rule — [README](https://github.com/zachlatta/freeflow#readme) [verified]
- **Upgrade regressions:**
  - VoiceInk [#827](https://github.com/Beingpax/VoiceInk/issues/827): lost modes on upgrade to 2.0; [#989](https://github.com/Beingpax/VoiceInk/issues/989): "2.21 broke auto send"
  - Handy [#1833](https://github.com/cjpais/Handy/issues/1833): "Custom word recognition degraded… after v0.9 upgrade"
  - All [verified, titles]

#### Scale
- Handy's mirror shows 293 issues: 173 labeled `bug`, 23 Linux, 14 macOS, 10 Windows. Linux and Wayland problems dominate Handy's tracker — [ecosyste.ms](https://issues.ecosyste.ms/api/v1/hosts/GitHub/repositories/cjpais%2Fhandy) [verified]

### Inferences
- **The paste race is architectural.** Any design that writes the clipboard, sends ⌘V, then restores after a fixed timer will fail under load or in slow-reading targets (Chromium, VMs, Electron). Fixed delays trade one failure for another (Hex #168 versus Handy #502). For FlowShip:
  - use pasteboard `changeCount` and read-detection where possible, as Handy's Reliable Paste does
  - add an AX-based insertion path (set `kAXSelectedText`, or press the target app's Edit ▸ Paste menu item via AX, as the VoiceInk #1000 workaround implies)
  - add a short pre-paste settle delay for Chrome
  - always keep history plus a "paste last" hotkey as a fallback (Hex's Option-Shift-V)
  - [inferred: synthesizes the cited bugs and workarounds]
- **The permission fix is mostly release engineering.** Sign every build, including dev builds, with a stable Developer ID; keep one bundle ID; install to /Applications; notarize; never ship ad-hoc updates. At runtime:
  - detect "listed but not trusted" (`AXIsProcessTrusted()` false after an update)
  - offer a one-click `tccutil reset` and re-grant flow, like OpenWhispr's and SpeakoFlow's reset buttons
  - stop event taps cleanly if trust is revoked mid-session; Handy #1281 suggests a stalled event tap can freeze input system-wide
  - [inferred: OpenClaw TCC docs plus the Pindrop #25 and Hex #127 titles; the Handy #1281 cause is a hypothesis]
- **The warm-mic trade-off needs an explicit policy.** Starting capture lazily drops first words (VoiceInk #996). Keeping the audio engine running costs coreaudiod CPU, sleep assertions, Bluetooth HFP degradation and the orange mic indicator (Hex #78/#209, Handy #5/#646). A middle path: open the input only on hotkey-down, keep a short ring buffer while the hotkey is held, pre-warm the model on hotkey-down, and unload the model after N idle minutes [inferred].
- **Fn needs fallbacks.** FlowShip should support Fn hold (Apple keyboards) but default-detect third-party keyboards and suggest Right ⌥ or Right ⌘, F5, or mouse buttons. It should check the Globe-key system setting and warn about Secure Input as Handy does [inferred].
- **Hallucination guards are table stakes.** Gate on VAD (Silero) before decoding, drop known silence artifacts ("Thank you", "Subtitles by…"), and constrain cleanup prompts so they cannot answer the content [inferred from the cited issues].

### Gaps
- Maintainer root-cause comments inside issue threads (for example Handy #502, Pindrop #25, Hex #127, VoiceInk #735) could not be read. GitHub blocked API, HTML and proxy access mid-session, and ecosyste.ms provides titles only. Root causes above come from READMEs and docs, or are [inferred] from titles.
- No quantitative RAM or CPU measurements across apps were found.
- Whether Homebrew actually disabled non-notarized casks in Sept 2026 is unconfirmed.

## What onboarding and model-download patterns work best?

### Takeaway
The patterns with the fewest complaints:
- a short linear onboarding: Microphone, then Accessibility (optional if clipboard-only works), then hotkey test
- **one auto-selected default model** chosen by system language and hardware, downloaded on first run (Hex, FluidVoice), with a small "first pick" fallback
- downloads that resume or clean up partial files, can be cancelled, and reuse the shared Hugging Face cache
- a visible permission-health panel with reset buttons, plus an "after update" detector

Anti-patterns: onboarding that can deadlock on stale TCC rows, partial downloads that block retries, and requiring a cloud key to start.

### Cited Findings
- **Pindrop's onboarding** covers microphone permission, "downloading a model (Tiny is about 75 MB and a good first pick)", and setting the hotkey (Option+Space by default). Accessibility is optional: "clipboard output works without it" — [README](https://github.com/watzon/pindrop#readme) [verified]
- **Hex** auto-downloads one model on first run, matched to the system language ("On an English system that's Parakeet Unified English"). After that, "nothing leaves your machine" — [README](https://github.com/anomalyco/hex#readme) [verified]
- **FluidVoice:** "Go through onboarding — choose your voice model based on your language and latency needs". "Dashboard also recommends models for your Mac". It states disk budgets (about 1.25 GB for Mini plus Ripple), and core dictation works "with zero configuration beyond permissions and a hotkey" — [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
- **BetterWispr:** A welcome guide, then pick a model in Models, then grant Microphone and Accessibility, then hold ⌥Space. "Built-in models use the network only when you download one" — [README](https://github.com/opennookorg/betterwispr#readme) [verified]
- **Amical** gives a one-line default rule: "Start with Parakeet v3 for European languages, or Whisper Large v3 Turbo for all other languages" — [README](https://github.com/amicalhq/amical#readme) [verified]
- **Handy:**
  - Onboarding grants microphone and accessibility. Its docs cover a "Stuck on the setup screen" escape hatch (set `onboarding_completed: true`) — [docs](https://handy.computer/docs/troubleshooting) [verified]
  - Its shared-HF-cache reuse ("a copy downloaded by another tool works without being moved") and manual-install path are documented — [README](https://github.com/cjpais/Handy#readme) [verified]
  - Onboarding bugs: [#1618](https://github.com/cjpais/Handy/issues/1618), [#1284](https://github.com/cjpais/Handy/issues/1284) ("Mic permission page loading forever") [verified, titles]
- **Whispering** stores models in the shared Hugging Face cache. After HN feedback that offline setup was confusing, the author said local would become the default — [README](https://github.com/EpicenterHQ/epicenter/tree/HEAD/apps/whispering), [HN 44942731](https://news.ycombinator.com/item?id=44942731) [verified]
- **Permission-health UX:**
  - OpenWhispr shows a notice when it detects post-update permission loss, has Permission cards with "Grant Access" buttons, and a "Reset accessibility permissions" action — [docs](https://docs.openwhispr.com/help/fix/updates-and-reinstalling) [verified]
  - SpeakoFlow has a "Reset permission" button — [README](https://github.com/AbhishekBarali/SpeakoFlow#readme) [verified]
  - Handy shows a Secure Input warning banner — [docs](https://handy.computer/docs/troubleshooting) [verified]
- **Storage footprints** (download sizes):

  | Model | Size by app |
  |---|---|
  | Parakeet TDT v3 | 461 MiB (FluidVoice), ~640 MB (Amical), ~1.4 GB (Ghost Pepper via FluidAudio) |
  | Parakeet Unified EN Q8_0 | 731 MB (Handy) |
  | Whisper Large v3 Turbo | 1,600 MB (Handy), ~1.5 GB (Amical) |
  | Whisper Small | 466–488 MB |
  | Whisper Tiny | ~75–78 MB |
  | Qwen3-ASR | 0.6B int8 ~900 MB; 1.7B 2.03 GiB |
  | Cohere Transcribe | 1.54 GiB |
  | Local cleanup LLMs | ~535 MB (Qwen 3.5 0.8B) to ~2.8 GB (4B); FluidVoice Ripple ~600 MB, Splash ~750 MB |

  Sources: [FluidVoice](https://github.com/altic-dev/FluidVoice#readme), [Amical](https://github.com/amicalhq/amical#readme), [Ghost Pepper](https://github.com/matthartman/ghost-pepper#readme), [Handy](https://github.com/cjpais/Handy#readme) [verified]
- **Download robustness bugs** to design against: partial downloads blocking retries (Handy [#858](https://github.com/cjpais/Handy/issues/858)), infinite first download (Handy [#2100](https://github.com/cjpais/Handy/issues/2100)), invalid files after interruption (Whispering [#1418](https://github.com/EpicenterHQ/epicenter/issues/1418)), no cancel (VoiceInk [#942](https://github.com/Beingpax/VoiceInk/issues/942)), and a CPU-pinning UI during download (VoiceInk [#941](https://github.com/Beingpax/VoiceInk/issues/941)) [verified, titles]
- **Deep links:** Vibe supports custom-model install links (`vibe://download/?url=`) — [README](https://github.com/thewh1teagle/vibe#readme) [verified]

### Inferences
- **Recommended FlowShip first run:**
  1. Microphone prompt, with a live level meter to prove the right device
  2. Accessibility, explained as optional: without it, clipboard plus a notification still work
  3. A hotkey test ("hold Fn and say 'testing'"), with detection of a non-Apple keyboard and the Globe-key setting
  4. Background download of one auto-chosen model: Parakeet (TDT v3, or Unified EN if its license is acceptable) on Apple Silicon for supported languages, else Whisper Turbo or Small, showing size and free disk
  5. A first dictation into a built-in practice field, so paste problems surface immediately
  - [inferred: combines Pindrop, Hex, FluidVoice and BetterWispr patterns with the failure modes above]
- **Downloads should be:**
  - resumable (HTTP Range), written to `*.partial`, then checksum-verified (SHA-256 from a signed manifest) and atomically renamed
  - cancellable, with cleanup
  - mirror-capable, with proxy support and manual-install docs
  - able to reuse `~/.cache/huggingface/hub` when present
  - [inferred: directly addresses Handy #858/#2100/#1579, Whispering #1418 and VoiceInk #942]
- Keep the cleanup LLM **off by default**, or ship a small local default (≤ ~600 MB). Show its disk and latency cost next to its value, because Pindrop and FluidVoice make enhancement optional and Ghost Pepper documents latency per model size [inferred].

### Gaps
- No usability studies or completion-rate data for any project's onboarding were found. "Works best" is inferred from complaint volume and design convergence, not measured outcomes.

## What license should FlowShip choose, considering dependencies (whisper.cpp MIT, Parakeet CC-BY-4.0, Tauri MIT/Apache) and fonts (OFL)?

### Takeaway
All likely dependencies are permissive, so FlowShip can choose either MIT or Apache-2.0:
- whisper.cpp, transcribe.cpp, WhisperKit, Tauri (MIT or MIT/Apache), FluidAudio and sherpa-onnx (Apache-2.0)
- model weights downloaded at runtime under their own terms, not relicensed by the app
- OFL fonts, which can be bundled with software under any license

**Apache-2.0 is the slightly better fit:**
- an explicit patent grant
- a NOTICE mechanism suited to the many attribution obligations (CC-BY-4.0 Parakeet credits, Apache deps)
- no trademark grant, which reinforces a Handy-style brand policy

Either way, FlowShip must never incorporate GPL or AGPL code from VoiceInk, FluidVoice, Whispering, Voicetypr, Voquill, TypeWhisper or Sayso.

### Cited Findings
- **Library licenses:**
  - whisper.cpp: MIT — [LICENSE](https://github.com/ggml-org/whisper.cpp/blob/HEAD/LICENSE) [verified]
  - transcribe.cpp: MIT — [LICENSE](https://github.com/handy-computer/transcribe.cpp/blob/HEAD/LICENSE) [verified]
  - WhisperKit: MIT — [LICENSE](https://github.com/argmaxinc/WhisperKit/blob/HEAD/LICENSE) [verified]
  - FluidAudio: Apache-2.0 — [LICENSE](https://github.com/FluidInference/FluidAudio/blob/HEAD/LICENSE) [verified]
  - sherpa-onnx: Apache-2.0 — [LICENSE](https://github.com/k2-fsa/sherpa-onnx/blob/HEAD/LICENSE) [verified]
- **Tauri:** "MIT or MIT/Apache 2.0 where applicable", with the logo under CC-BY-NC-ND. Don't use the Tauri logo in FlowShip branding — [Tauri README](https://github.com/tauri-apps/tauri#licenses) [verified]
- **Model weights:**
  - Parakeet TDT v2/v3 and their CoreML conversions: CC-BY-4.0, which requires attribution — [v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [CoreML v3](https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml) [verified]
  - Parakeet Unified EN 0.6B (GGUF): NVIDIA Open Model License — [card](https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf) [verified]
  - Whisper: MIT — [card](https://huggingface.co/openai/whisper-large-v3-turbo) [verified]
  - Cohere Transcribe and Qwen3-ASR: Apache-2.0 — [Cohere](https://huggingface.co/CohereLabs/cohere-transcribe-03-2026), [Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) [verified]
- **OFL 1.1:**
  - Fonts "may be bundled, redistributed and/or sold with any software" if the copyright notice and license accompany them
  - "Neither the Font Software nor any of its individual components… may be sold by itself"
  - The Font Software "must be distributed entirely under this license"
  - "Reserved Font Name" restrictions apply to modified versions
  - Source: [OFL official text](https://openfontlicense.org/open-font-license-official-text/) [verified]
- **What peers chose:**
  - MIT: Handy, OpenWhispr, Hex, FreeFlow, OpenSuperWhisper, Pindrop, Amical, SpeakoFlow
  - Apache-2.0: BetterWispr
  - GPL-3.0: VoiceInk, FluidVoice
  - AGPL-3.0: Epicenter, Voicetypr, Voquill
  - Sources: the repos above [verified]
- **Brand policy precedent:** Handy keeps its brand assets out of the MIT grant — [README](https://github.com/cjpais/Handy#readme) [verified]. FluidVoice had to warn users about an impersonating domain (fluidvoice.org) — [README](https://github.com/altic-dev/FluidVoice#readme) [verified]
- **Licensing as business strategy:** Copyleft is being used to protect paid binaries (VoiceInk GPL plus paid builds; Voicetypr AGPL plus a lifetime license) and open-core (Voquill's proprietary enterprise directory) — [VoiceInk](https://github.com/Beingpax/VoiceInk#readme), [Voicetypr](https://github.com/ideaplexa/voicetypr#readme), [Voquill LICENCE](https://github.com/voquill/voquill/blob/HEAD/LICENCE) [verified]

### Inferences
- **Recommendation: Apache-2.0** for FlowShip's code [inferred]:
  - Section 3 patent grant and termination protect contributors and users in a crowded, VC-adjacent space
  - Section 4(d) NOTICE gives one canonical place to carry third-party attributions: Apache NOTICEs (FluidAudio, sherpa-onnx), MIT notices (whisper.cpp, transcribe.cpp), and CC-BY-4.0 credits for Parakeet weights the app downloads
  - Section 6 grants no trademark rights, which pairs with a TRADEMARKS.md like Handy's brand carve-out
  - It is one-way compatible with GPL-3.0, so GPL projects may absorb FlowShip code, but not the reverse
  - MIT is an acceptable, simpler alternative and the most common choice among peers. Its only real drawback is the lack of an explicit patent grant.
- **Weights are not "dependencies" of the code license.** Don't vendor model weights in the repository. Download them at runtime from their canonical hosts, and show each model's license and attribution in the model picker and an About/Acknowledgements screen. This satisfies CC-BY-4.0 attribution and keeps FlowShip's code license clean [inferred: Hex, Handy and FluidVoice all download weights at runtime].
- **The NVIDIA Open Model License must be reviewed** before shipping Parakeet Unified or Nemotron as a default. It is a custom license, not OSI or CC, and its terms were not verified here [inferred].
- **Fonts:** Bundling OFL fonts inside an Apache-2.0 or MIT app is permitted. Ship `OFL.txt` alongside the fonts, don't sell the fonts separately, and don't reuse Reserved Font Names in modified fonts [inferred from the OFL text].
- **Copyleft hygiene:** Add a CONTRIBUTING rule that contributors must not paste code from GPL or AGPL dictation apps (VoiceInk, FluidVoice, Whispering, Voicetypr, Voquill, TypeWhisper, Sayso). Optionally require a DCO sign-off [inferred].

### Gaps
- No legal review was performed. The NVIDIA Open Model License and FunASR model license terms were not read.
- Whether FlowShip will bundle any model in the app bundle (which would put CC-BY or NVIDIA terms on the distribution itself) is a product decision not covered by this research.
