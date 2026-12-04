# Changelog

All notable changes to FlowShip are recorded here.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
FlowShip is a preview, so expect rough edges before 1.0.

## [Unreleased]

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

[Unreleased]: https://github.com/nealrau/flowship/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/nealrau/flowship/releases/tag/v0.1.0
