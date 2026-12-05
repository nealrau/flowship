# FlowShip plan (Stage 2)

## Architecture

```
                 +------------------------------------------------------------+
                 |                     FlowShip.app                           |
                 |                                                            |
 React UI  <---->|  Rust core (Tauri v2)                                      |
 (webviews:      |   hotkey tap (CGEventTap) -> dictation state machine        |
  main window,   |   text pipeline: natural edits, dictionary, snippets, style |
  bubble panel,  |   context reader (AX) and inserter (pasteboard, AX)         |
  onboarding)    |   storage (SQLite), settings, Keychain, model downloads     |
                 |   Agent executor (tools, approvals, action log, undo)       |
                 |   Code loop (Anthropic + OpenAI-compatible, permissions)    |
                 |        ^  JSON lines over stdio                             |
                 |        v                                                    |
                 |  flowship-engine (Swift, built with swiftc from CLT)        |
                 |   AVAudioEngine capture + levels, start/stop sounds         |
                 |   Apple SpeechAnalyzer, optional Sounder (Parakeet)         |
                 |   Apple Foundation Models: polish, voice edits, Agent plans |
                 +------------------------------------------------------------+
 Network: model downloads, update checks, Code mode, opt-in remote Agent model. Nothing else.
```

Repository layout:

```
apps/desktop       React UI (src), Rust core (src-tauri), Swift engine (engine)
apps/site          Marketing site (Vite + React, static)
packages/ui        Tokens, pixel icons, restyled 21st.dev components
packages/font      Inkstep Display and Inkstep Mono: glyph source and build
packages/art       Pixel scenes: palette, raster engine, React component
crates/flowship-core  Pure Rust: text pipeline, providers, key detection (no macOS deps, fast tests)
docs               research, design, decisions, disk log, this plan
```

## Milestones and exit criteria

| # | Milestone | Done when |
|---|---|---|
| M0 | Foundations | Workspace, tokens, font, icons, scenes; `pnpm dev` serves the UI (1420) and site (4321); `/gallery` shows every component in every state. |
| M1 | Scribe engine | `flowship-core` pipeline passes unit tests for fillers, backtrack, lists, spoken commands, dictionary, snippets, styles, names from context. `flowship-engine` transcribes `say` fixtures offline. Benchmark of Apple speech vs Sounder (Parakeet) written to `docs/benchmarks.md`, loser deleted. |
| M2 | Scribe in the app | Tauri app builds (debug), runs as a menu bar accessory, shows the bubble panel without taking focus, hotkey state machine unit-tested, insertion and context code compiled and exercised where the build machine allows; a hand-test checklist covers what needs a human and a microphone. |
| M3 | Onboarding | First launch flow: introduction, permissions with live status, Globe key setting, model choice with size and progress, Fn practice, one real task per mode. |
| M4 | Agent (experimental) | Plan, approve, execute, log, undo for the documented tools; the ad blocker acceptance test passes in the mock and its native tools are implemented. |
| M5 | Code (experimental) | Key paste, provider detection, Keychain storage, tool loop with permission prompts and diffs inside a chosen folder; Scribe shapes spoken input into goal, context, constraints, done-when. |
| M6 | Site | Hero, three modes, local processing, minimum specs, open source, download; five or more original pixel scenes; reduced motion respected. |
| M7 | Release engineering | CI (lint, typecheck, unit tests, contrast check, Rust tests), tag-triggered DMG + SHA-256 + draft release, conditional notarization, updater keys as secrets, professional repo files, GitHub repository set up. |
| M8 | Verify and hand off | One local release build verified and cleaned, disk measured, servers running, final report with what was and was not tested. |

## Test strategy

- Unit: Rust pipeline and providers (`cargo test -p flowship-core`), TypeScript logic (`vitest`), font, icon, and scene tests (`node --test`), palette contrast (`scripts/contrast.mjs`).
- Integration: Swift engine self-test on short audio fixtures generated with macOS `say` (seconds long, checked in as 16 kHz WAV).
- End-to-end smoke: one local run of the engine on a fixture with the smallest model that passes, plus the app launch check.
- CI never downloads a model.

## Risks

| Risk | Mitigation |
|---|---|
| Fn swallowing may not stop the Globe action on every macOS version | Onboarding sets "Press Globe key to: Do Nothing" and offers Right Option as the fallback key. |
| TCC grants reset on rebuild | Self-signed dev identity in a dedicated keychain; release notes warn preview users. |
| Clipboard restore race | Restore only after a read delay and only if the change count is still ours. |
| Small on-device model quality | Deterministic pipeline first; polish and Agent clearly labeled; plans always shown before acting. |
| Disk budget | Shared Cargo target, reduced debug info, no bundled models, `pnpm clean:all`. |
| No github.com from the shell | Create the repo through the API; push via an allowed path or report the boundary. |
