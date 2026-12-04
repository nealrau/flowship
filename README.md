<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-badge-lg-dark@2x.png">
    <img src="docs/images/logo-badge-lg-light@2x.png" alt="FlowShip" width="288">
  </picture>
</p>

<h1 align="center">Talk, it types.</h1>

<p align="center">
  Free dictation for your Mac, running on your Mac.<br>
  Hold fn, say it, let go. Your words appear wherever you type.
</p>

<p align="center">
  <a href="https://github.com/nealrau/flowship/releases/latest/download/FlowShip-mac-arm64.dmg"><b>Download for Mac</b></a>
  &nbsp;&middot;&nbsp;
  <a href="https://flowship-one.vercel.app">Website</a>
  <br>
  <sub>Apple silicon. macOS 26 or later.</sub>
</p>

## Speak in any app.

Mail, Slack, Notes, a browser. FlowShip types clean text where your cursor is, with punctuation, lists, and your corrections already done. Say "at three, actually four," and it writes four.

## It knows your words.

Names come out right. FlowShip spells them the way they look on your screen and, if you allow it, learns the people, apps, and places on your Mac.

## Meet Flow.

Ask Flow to do things on your Mac, by voice or text. Watch it work, or let it work in the background while you keep going. Say "Hey Flow" in the middle of dictating to hand off a task.

Other agents, like Claude Code and Codex, can use Flow too, once you allow them. [Here's how](docs/mcp.md).

## Code out loud.

A coding terminal that turns what you say into clear tasks. Bring a key from any AI provider, even [a free one](docs/free-keys.md). It stays in your Keychain.

## Private by design.

Dictation runs entirely on your Mac. No account, no analytics, no tracking. Flow and Code use your own API key only for tasks that need a bigger model. [How your data is handled](docs/privacy.md).

## Free and open source.

An open alternative to Wispr Flow, free to use, read, and change.

## Get started

1. Download FlowShip and drag it to Applications.
2. Open it. This preview is not notarized yet, so macOS asks first: open System Settings, then Privacy & Security, and click Open Anyway.
3. Setup downloads the speech model and asks for Microphone and Accessibility. Then hold fn and talk.

Updates arrive inside the app. FlowShip is a preview, and Flow and Code are experimental. More help is in [docs/install.md](docs/install.md).

## Build it yourself

You need macOS 26 on Apple silicon, the Xcode Command Line Tools, Rust, Node 22.12 or later, and pnpm 10.

```sh
pnpm install
```

```sh
pnpm dev:app
```

Run `scripts/dev-cert.sh` once first, so your builds keep their permissions. `pnpm dev` shows the whole interface in a browser at http://localhost:1420. Every design decision, and why, is in [docs/decisions.md](docs/decisions.md). To contribute, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Code: MIT or Apache 2.0, at your option ([MIT](LICENSE-MIT), [Apache](LICENSE-APACHE)). The Inkstep typeface: SIL Open Font License 1.1. Speech and language models keep their own licenses, shown before download.
