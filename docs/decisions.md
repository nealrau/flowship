# Decision log

One line of reasoning per decision. Newest decisions are appended at the bottom of each section. Research backing: `docs/research/reports/Wispr Flow parity and local stack.md`.

## Process

- **D1. The pasted brief ended mid-sentence in Stage 1, item 5.** Stage 2 (Plan) and Stage 3 (Build) were inferred from the rest of the brief: milestones, exit criteria, and the final report follow its principles and requirements.
- **D2. Design screenshots were not attached to the session.** cofounder.co, vega.io, and claude.com were viewed live instead; principles are in `docs/design/references.md`.
- **D3. Design assets (font, icons, scenes) started during research**, because they depend on the design direction, not on research findings. Saves wall-clock time.
- **D4. User direction mid-build:** no emojis anywhere, no icon libraries, custom pixel icons only; keep a live dev server open while building UI.
- **D5. github.com is unreachable from the build shell** (DNS returns a private address, TLS fails) while api.github.com works. Repository creation uses the GitHub API; pushing may need a network path outside the sandbox. Recorded in the final report either way.

## Stack

- **D10. Tauri v2 + Rust + React 19 + Vite + Tailwind v4.** The brief asks for pnpm and a Cargo workspace and bans Electron; Tauri builds with the Command Line Tools only (verified in research).
- **D11. Native work is split between a Rust core and a small Swift helper, `flowship-engine`.** Apple's Speech and Foundation Models frameworks are Swift-only; a stdio JSON-lines sidecar keeps that boundary testable, crash-isolated, and buildable with `swiftc` alone.
- **D12. Swift helper uses no macros.** `@Generable` needs Xcode's macro plugin (verified on this Mac by research), so schemas use `DynamicGenerationSchema` and `GeneratedContent`.
- **D13. Minimum system: Apple Silicon, macOS 26 or later.** Apple's on-device speech and language frameworks start at macOS 26; supporting older systems would double the test surface for v0.1.
- **D14. License: code is `MIT OR Apache-2.0`, the font is OFL-1.1.** Matches Rust ecosystem convention, offers Apache's patent grant, and keeps GPL/AGPL projects (VoiceInk, FluidVoice, Whispering) as read-only inspiration.
- **D15. Storage: SQLite for history, dictionary, snippets, and the Agent action log; JSON for settings; all under `~/Library/Application Support/FlowShip`.** Local, inspectable, and one folder to delete.

## Scribe

- **D20. Default speech engine: Apple on-device speech (SpeechAnalyzer).** It is already installed on this Mac (en-US present, 45 locales supported), costs zero download, and runs outside the app's memory. "Reuse compatible models already on this machine."
- **D21. Open alternative: Parakeet TDT 0.6B v3 (CC-BY-4.0, about 480 MB).** Best open accuracy and speed on the current Open ASR Leaderboard (7.04 average vs Whisper large-v3-turbo 8.75) and the de facto model in Mac dictation apps. Downloaded only if chosen.
- **D22. Local benchmark: Apple speech vs Parakeet v3, at most these two.** Result (docs/benchmarks.md): Apple with contextual strings 8.9 to 9.7% WER vs Parakeet 11.3%, similar latency; Apple stays default, the Parakeet download was deleted after the run, its code path stays for Windows and open-weights users.
- **D23. Cleanup is a deterministic Rust engine by default, with an optional on-device LLM polish.** Instant, testable, offline; matches Wispr's "Light" level. Polish uses Apple Foundation Models with explicit rules and an example (research showed a one-line prompt fails "at three, actually four").
- **D24. Insertion: clipboard plus synthetic Cmd+V, marked transient for clipboard managers, restored only after the target app has had time to read it and only if the clipboard is still ours.** The clipboard restore race is the most-reported bug in prior art (Handy #502).
- **D25. Fallbacks: Accessibility write of the selected text, then clipboard plus notice when no editable field is focused.** Never read from or type into secure fields (AXSecureTextField, Secure Event Input).
- **D26. Hotkeys come from a CGEventTap in Rust.** `tauri-plugin-global-shortcut` cannot bind Fn alone. Timings follow Wispr's documented 0.5 s rules (tap vs hold, double-tap window).
- **D27. Permissions: Microphone and Accessibility are required; Input Monitoring is shown as optional.** Apple DTS: Accessibility covers both listening and posting events.
- **D28. The speech bubble is an NSPanel (tauri-nspanel 2.1): non-activating, status level, all Spaces, full-screen auxiliary.** Never steals focus, shows over full-screen apps.
- **D29. Sounds are original, synthesized in-repo** (`scripts/make-sounds.mjs`), played by the Swift helper for low latency.

## Agent and Code

- **D30. Agent model: Apple Foundation Models on-device, plan-then-execute.** Already on this Mac (no download), tool calling measured at about 0.65 s. The model proposes a structured plan; Rust executes steps only after the user approves risky ones.
- **D31. No bundled Agent model download in v0.1.** Fallbacks are a user's own local OpenAI-compatible server (Ollama, LM Studio) or a remote key, off by default and labeled as leaving the device. Qwen3-4B-Instruct-2507 via a llama-server sidecar is documented as the next step.
- **D32. Code mode is FlowShip's own provider-neutral tool loop in Rust, not the Claude Agent SDK.** The SDK ships a 150+ MB proprietary binary, needs Node, speaks only to Claude, and makes non-inference network calls.
- **D33. API keys live only in the macOS Keychain and never reach the webview.** The UI only ever sees a masked hint.

## Design

- **D40. 21st.dev components are retrieved through the 21st.dev MCP server.** The shadcn CLI registry install requires `API_KEY_21ST`, which is not set here (verified: "Authentication required").
- **D41. Bloop Orb is re-rendered as a pixel canvas.** Its WebGPU shader files are not served without the API key, and a watercolor shader contradicts the pixel system; the state model and audio smoothing are kept.
- **D42. Body paragraphs use the system font stack;** the Inkstep pixel faces are for display, labels, buttons, and the terminal, where they read well at integer sizes.

## Build and release

- **D50. Local debug builds only, release builds in CI**, one local release build at the end to verify packaging.
- **D51. Dev builds are signed with a self-signed identity in a dedicated keychain** so TCC grants survive rebuilds (designated requirement uses the certificate hash, not the cdhash).
- **D52. CI builds are ad-hoc signed; Developer ID signing and notarization activate only when those secrets exist.**

## Additions from the user during the build

- **D60. Smart mode** is the name for context awareness: names from context (Ashlee, not Ashley), per-app style, and app modes. Prompt Mode turns on when Flow sees an AI chat app (ChatGPT, Claude, Gemini, Perplexity, Copilot and similar, as apps or in the browser) and shapes speech into a clear prompt. One switch, one place in settings, one label in the bubble when a mode kicks in.
- **D61. The assistant is called Flow,** stored next to the app name in `brand.json` so renaming stays one commit. Noted risk: Wispr uses "Flow" as its product name; the name was the user's explicit choice.
- **D62. Windows support is added through a platform layer.** The Rust core gets `platform::{macos, windows}` implementations of hotkeys, insertion, context, overlay, and permissions. The open-model speech path (transcribe-cpp, Parakeet and Whisper) is shared by both systems; Apple's engines stay a macOS accelerator. Windows cannot be run or tested on this Mac, so it is built in CI and labeled experimental until someone tests it on hardware.
- **D63. Two branches: `master` is production, `dev` is unstable.** Merging a PR into master publishes a stable release (the PR must bump the version; CI enforces it). Every push to dev publishes a prerelease and refreshes a rolling `dev-channel` manifest.
- **D64. In-app updates work like Claude Desktop:** FlowShip checks quietly in the background, downloads the update, and shows an "Update FlowShip" button in the window and the menu bar menu; one click relaunches into the new version. Settings has a channel switch (Stable or Dev). Switching from Dev back to Stable installs the newest stable build even if its version number is lower.
- **D65. Network boundary (diagnosed 11:20 local).** The Mac's DNS resolver (10.175.1.71) sinkholes a growing list of domains to its own address: github.com, crates.io (index and static), registry.npmjs.org, docs.rs. Hugging Face, PyPI, and api.github.com still resolve. This is a network filter outside the build sandbox, not something to work around. Consequences: the Tauri app crate cannot download its dependencies or compile here; npm packages already installed keep working; GitHub pushes need github.com. The native Rust app is therefore written to compile in CI or once the network allows, and the final report lists exactly what was not compiled locally.
- **D66. Agent has two execution modes (user request).** Watch: Flow brings apps forward, its pixel cursor shows each step, a yellow ring marks the screen edge while Flow is in control, and Esc stops the run. Ninja: steps run in the background (apps and pages open without taking focus where the system allows), Flow's cursor moves on its own, and the user's mouse and keyboard stay theirs. Flow acts through the system (open, scripts, Shortcuts, files), never by moving the user's real cursor, and the UI says so. Default: Watch, so a first run is visible; the choice is remembered.
- **D67. The yellow ring uses the `mark` token.** Yellow already means "attention" in FlowShip; vermilion stays reserved for the live microphone.
- **D68. Agent speaks (user request).** Agent replies are spoken aloud by default with local, lightweight, expressive voice models (five voices to choose from) and are always shown on screen as text at the same time; spoken replies can be turned off. Everything stays on device. Clicky (heyclicky) is the named inspiration for Agent mode; a second research pass (docs/research/research_notes/Clicky inspired local voice agent/) decides the voice model, local screen grounding for Flow's cursor, and the conversation loop.
- **D69. Agent permission modes (user request).** Four modes decide when Flow pauses for your OK, each with its own pixel icon: **Manual** (a raised palm) asks before every step; **Auto** (default) runs a local, rule-based classifier that lets look-ups, opening pages, and small undoable file moves run and pauses anything that installs, deletes, sends, spends, changes settings, or that it cannot judge (unknown scripts and Shortcuts pause; when unsure, it pauses); **Rogue** never pauses, like bypassing permissions, and needs a one-time confirmation when turned on; **Custom** uses the user's own ask-or-allow rule per kind of step plus trusted folders, trusted sites, and tools that always ask. Hard limits hold in every mode, Rogue included: Flow never types, reads, or changes passwords, never asks for administrator rights, and shell commands stay on the read-only allowlist; installs remain a hand-off where the user clicks Install. Each step carries a one-sentence reason that the plan and the approval card show. The logic lives in `crates/flowship-core/src/permissions.rs` (tested) and is mirrored for the browser preview in `apps/desktop/src/lib/permissions.ts`. The classifier is rules, not a model, so its verdicts are predictable and testable; a model can propose steps but cannot talk its way past a pause.
- **D70. Flow's voice (follows D68).** Spoken Agent replies run on Phonon 31M English (gradium/phonon-31m-en, Apache-2.0 weights and voices, MIT OR Apache-2.0 runtime): a 64.5 MB Q8 model plus about 0.25 MB per voice, one shared download of about 66 MB, streamed and stoppable mid-word. It ranked above Kokoro-82M on the independent Artificial Analysis open-weights arena (Elo 1108 vs 1060) at under half the size. Five stock catalogue voices, picked to run from calm to playful: Hadley (default; settled and kind), Preston (steady), Hugh (soft, lively pitch), Bryony (warm and brisk), Zoey (playful). They are provisional until someone listens to them on an M1. The Mac's own spoken content voice (AVSpeechSynthesizer in the Swift helper) speaks instantly on first run, while the voice model downloads, and whenever Phonon is not available. Kokoro-82M is the documented fallback engine if Phonon disappoints. Replies are rewritten for listening (no markdown, code, or URLs), kept to about one breath, always shown on screen with the spoken word highlighted, and stop instantly on Esc, Stop, or when you start talking. Stock voices only: no cloning, no voices named after real people. Source: docs/research/reports/Clicky inspired local voice agent.md and its notes.
- **D71. Agent's approved folders are a setting** (`agentFolders`, default Desktop, Documents, Downloads), shown in Settings next to the permission modes. File tools refuse anything outside them in every mode, Rogue included.
