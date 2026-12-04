# Changelog

All notable changes to FlowShip are recorded here.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
FlowShip is a preview, so expect rough edges before 1.0.

## [Unreleased]

## [0.1.2] - 2026-12-03

### Fixed

- The fn key and the other trigger keys work right after you turn on Accessibility during setup on a Mac that never had FlowShip, such as a MacBook Neo, without reopening FlowShip. If FlowShip loses the keyboard, it listens again by itself once Accessibility is back.

## [0.1.1] - 2026-12-03

### Added

- Any AI provider's API key works for Flow and Code: Google Gemini (including Google's new `AQ.` keys), Groq, OpenRouter, Cloudflare Workers AI, NVIDIA, Cerebras, Hugging Face, Together AI, and any OpenAI-compatible service, including Ollama or LM Studio on your Mac.
- Show models picks the model from the provider's own list, and picks one that can see the screen when the provider has one. Change model switches a saved key's model.
- Use this key chooses which saved key Flow and Code use.
- [Free keys](docs/free-keys.md): where to get a free key, the limits, and what each provider does with what you send.

### Changed

- Flow sees the screen with any model that takes pictures, not only Claude. A model that reads text only gets the screen as text.
- Flow and Code use the newest key you saved or picked, instead of always Anthropic first.

### Removed

- GitHub tokens are turned away with the reason: GitHub Models closed on July 30, 2026.

## [0.1.0] - 2026-12-03

The first preview, for Apple silicon Macs on macOS 26 or later.

### Added

- Scribe: hold fn, talk, and FlowShip types what you said into the app you are using. Speech recognition runs on your Mac.
- Smart mode: names and spellings from context (Ashlee, not Ashley), a style for each app, and Prompt Mode in AI chat apps.
- What Flow knows: with your permission, Flow learns the people, apps, places, and sites on your Mac and spells them right.
- Natural edits: corrections ("at three, actually four", "never mind"), spoken lists with a colon and one entry per line, and spoken punctuation.
- Agent (experimental): ask Flow to do things on your Mac, in Watch or Ninja mode. Say "Hey Flow" while dictating to hand off a task, or press Tell Flow to add a note while it works. It never types passwords.
- Code (experimental): a coding terminal with your own API key.
- Updates: FlowShip checks for updates in the background and shows an "Update FlowShip" button. Settings has a Stable and a Dev channel.
- Open source under MIT OR Apache-2.0. Inkstep fonts under OFL-1.1.

### Known issues

- Not notarized by Apple yet, so the first launch needs Open Anyway in System Settings, Privacy & Security.
- No Windows build yet.

[Unreleased]: https://github.com/nealrau/flowship/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/nealrau/flowship/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/nealrau/flowship/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/nealrau/flowship/releases/tag/v0.1.0
