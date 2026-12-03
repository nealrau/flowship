<p align="center"><img src="docs/images/logo-badge-lg-light@2x.png" alt="FlowShip" width="288"></p>

# FlowShip

Talk, it types. FlowShip is a free, local, open-source dictation app for the Mac: hold fn, say what you want to write, let go, and your words appear wherever the cursor is, cleaned up. It is an open-source alternative to Wispr Flow that runs on your Mac with networking off. Its assistant is called Flow.

> **Preview.** FlowShip is not notarized by Apple yet, so macOS asks you to confirm the first time you open it. [docs/install.md](docs/install.md) shows two ways through. Apple Silicon and macOS 26 or later.

## What it does

**Scribe** (dictation, the heart of FlowShip)
- Hold fn to talk, double-tap fn or press fn and Space for hands-free, Esc to cancel, with a speech bubble at the bottom of the screen and sounds of its own.
- Types into any text field. With no field, it puts the text on the clipboard and tells you. It never types into password fields.
- Natural edits ("at three, actually four" becomes "at four"), spoken formatting, filler removal.
- Smart mode: spells names the way they appear on screen (Ashlee, not Ashley), adapts the style to the app, and switches to Prompt Mode in AI chat apps.
- Learns words from your corrections, snippets, per-app styles, voice edits on selected text, quiet speech, many languages, and a searchable history kept on your Mac.
- A dictation streak: an animated pixel flame in the sidebar counts the days in a row you dictated, with tokens dictated and money saved against a $12-a-month dictation subscription.
- Setup is a conversation: Flow asks six quick questions (your name, the people and words you use, where you dictate, how you sign off, how you talk) and sets itself up from your answers, by voice or typing.

**Agent** (Flow does things on your Mac)
- Ask by voice or text. Flow shows the plan first, then runs it.
- Two ways to run: Watch (apps come forward, Flow's pixel cursor shows each step, a yellow ring marks the screen) and Ninja (in the background, your mouse and keyboard stay yours). Esc stops either one.
- Four permission modes: Manual asks before every step, Auto pauses anything risky, Rogue never pauses, Custom follows your rules. In every mode Flow never types passwords or asks for administrator rights.
- Flow speaks its replies with five local voices (Hadley, Preston, Hugh, Bryony, Zoey) or the Mac's own voice, and always shows them on screen. You can turn the voice off.
- An action log with undo for file steps.

**Code** (a coding terminal with your own key)
- Paste any API key: Anthropic first, then OpenAI-compatible providers. Keys live in the macOS Keychain only.
- File and command tools in a folder you choose, with diffs and a prompt before anything changes. Scribe turns what you say into a goal, context, constraints, and done-when.

**Flow for other agents (Flow MCP)**
- Claude Code, Codex, VS Code, Grok Build, Claude Desktop, or any MCP client can use Flow for native computer use: it reads the accessibility tree and presses, types, and picks menu items by element instead of guessing pixels.
- Off until you turn it on. Each app needs your OK, payments and installs always wait for you, password fields are never read or typed, and Esc stops it. See [docs/mcp.md](docs/mcp.md).

## Local first

Speech is recognized on your Mac by an open model: Parakeet TDT 0.6B v2 for English, v3 for 25 European languages, and Whisper large-v3-turbo for the rest, picked from your system languages and downloaded during setup. Apple's speech engine is only a choice you can make in Settings. Cleanup, planning, and voices run on your Mac. Models are never bundled: they download on demand to `~/Library/Application Support/FlowShip/models`, with their size shown first. FlowShip has no accounts, analytics, or telemetry. The network is used only for model downloads, update checks, Code mode with your own key, and the optional remote model for Agent: off by default and labeled as leaving your device, it plans Agent requests with your Code key's provider (Anthropic first) and sends only the request, Flow's tool list, and the app and browser names it plans with, never screen or file contents; planning on your Mac stays the fallback. Details: [docs/privacy.md](docs/privacy.md).

## Status, honestly

Built and tested on the build Mac (Apple M6, macOS 27.2):
- Unit and integration tests: core 76, app 216, Flow MCP bridge 41, voice worker 5, pixel art 86, UI icons 23, plus typechecks for every package and a site build.
- The app launched earlier in the build with the speech engine ready and its windows created.
- Speech models benchmarked on recorded fixtures ([docs/benchmarks.md](docs/benchmarks.md)): Parakeet v2 is the English default, with key release to text in 54 to 61 ms for a 2-second utterance (audio files fed to the engine, not a live microphone).
- Flow's Phonon voices spoke through the real audio path (checked by events, timing, and speech recognition, not by ear); about 75 to 105 ms from a reply to sound.
- Esc was captured from the front app while an Agent run was active, using synthetic key events.

Not yet verified:
- A full session of the finished app with every feature together, and permissions surviving rebuilds (see [docs/hand-test.md](docs/hand-test.md)).
- Real MCP clients (Claude Code, Codex) driving the app end to end.
- Any GitHub Actions run, the updater, and releases: the build machine's network blocked GitHub, so the repository was never pushed from it.
- Windows: it compiles in CI only and has not run on Windows hardware, so it is labeled experimental.
- Timings on an 8 GB M1, and a listening test of the five voices.

## Build from source

You need macOS 26 or later on Apple Silicon, the Xcode Command Line Tools (not full Xcode), Rust (pinned in `rust-toolchain.toml`), Node 22.12 or later, and pnpm 10.

```sh
pnpm install
```

```sh
pnpm dev
```

`pnpm dev` serves everything on one local server with a mocked native bridge, so the whole interface runs in a browser: the site at http://localhost:1420/, the app at http://localhost:1420/app, plus `/onboarding`, `/gallery`, `/bubble`, and `/overlay`.

```sh
pnpm dev:app
```

`pnpm dev:app` runs the real app. Run `scripts/dev-cert.sh` once first so local builds share a signing identity and keep their permissions.

Other commands: `pnpm build:app` (release build), `pnpm test`, `pnpm typecheck`, `pnpm check` (contrast, banned styles, brand, plugin files), `pnpm disk` (disk use against the 12 GB budget), `pnpm clean` and `pnpm clean:all`.

## Repository

| Path | What it is |
|---|---|
| `apps/desktop` | The Tauri app: React UI, Rust backend, and the Swift helper for speech, audio, and the Mac voice |
| `apps/site` | The marketing site |
| `crates/flowship-core` | Pure Rust core: text pipeline, Smart mode, dictation state machine, permissions, risk rules |
| `crates/flowship-mcp` | The Flow MCP bridge (`flowship-mcp`) |
| `crates/flowship-voice` | The voice worker that runs Phonon and exits when idle |
| `packages/ui` | Pixel components, icons, and sounds |
| `packages/art` | Pixel scenes, parallax layers, and the logo |
| `packages/font` | Inkstep, the pixel typeface (Display and Mono) |
| `plugins/flowship` | The plugin for Claude Code and Agent Plugins clients |
| `docs` | Decisions, architecture, research, design, and guides |

## Releases and updates

`master` is the stable channel and `dev` the unstable one. Merging into `master` publishes a release, and installed apps show an "Update FlowShip" button; Settings switches channels. See [docs/updates.md](docs/updates.md). To list the plugin and the MCP server, follow [docs/submit-plugin.md](docs/submit-plugin.md).

## Documentation

- [docs/decisions.md](docs/decisions.md): every design decision and why
- [docs/architecture.md](docs/architecture.md), [docs/platform.md](docs/platform.md), [docs/engine-protocol.md](docs/engine-protocol.md), [docs/mcp-protocol.md](docs/mcp-protocol.md)
- Research: [Wispr Flow parity and local stack](docs/research/reports/Wispr%20Flow%20parity%20and%20local%20stack.md), [Clicky inspired local voice agent](docs/research/reports/Clicky%20inspired%20local%20voice%20agent.md)
- Design: [docs/design](docs/design) (color, type, icons, art, sound, motion, components)

## License

Code: MIT OR Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). The Inkstep fonts: SIL Open Font License 1.1. Model weights keep their own licenses, shown before download.
