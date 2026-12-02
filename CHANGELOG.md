# Changelog

All notable changes to FlowShip are recorded here.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
FlowShip is a preview, so expect rough edges before 1.0.

## [Unreleased]

### Added

The initial preview, 0.1.0.

- Scribe: hold a key, talk, and FlowShip types what you said into the app you are using. Speech recognition runs locally on your machine.
- Smart mode: names and spellings come from context (Ashlee, not Ashley), style adapts to the app you are in, and Prompt Mode shapes speech into a clear prompt when you are in an AI chat app.
- Agent (experimental): ask Flow to do things on your computer. It asks before installing, deleting, sending, spending, or changing settings, and it never types passwords.
- Code (experimental): voice for writing and editing code.
- Windows (experimental): a Windows build made in CI. It has not been tested on real hardware and is unsigned.
- Update channels: Stable (from `master`) and Dev (from `dev`). FlowShip checks for updates quietly in the background and shows an "Update FlowShip" button. Settings has a channel switch.
- Open source under MIT OR Apache-2.0. Inkstep fonts under OFL-1.1.

[Unreleased]: https://github.com/nealrau/flowship/commits/dev
