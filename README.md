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

Mail, Slack, Notes, a browser. FlowShip types clean text where your cursor is, with punctuation, lists, and your corrections already done. Say "at three, actually four," and it writes four. This is Scribe.

While you talk, a small box shows your words as they are heard. Words FlowShip removes are struck through and fade out, and what is left is what gets typed. You can turn the box off in Settings, Speech. [More](docs/live-transcript.md).

Speech recognition is Sounder (Parakeet TDT 0.6B v2) for English, Sounder Europe for European languages, and Sounder World for about 100 languages. They run on your Mac.

## It knows your words.

Names come out right. FlowShip spells them the way they look on your screen and, if you allow it, learns the people, apps, and places on your Mac.

## Meet Flow.

Ask Flow to do things on your Mac, by voice or text. This is Agent. Hold fn and Control to ask by voice. Or say "Hey Flow" in the middle of dictating to switch to Agent mode and hand off a task. You can also turn on the wake word without a key. It is off until you do. [How it works](docs/wake-word.md).

A plain request, like "play some Christmas music" or "open Safari", runs at once from a fixed recipe on your Mac, with no model planning it. In a longer request the plain part runs first and the rest goes to Flow. [Obvious mode](docs/obvious-mode.md).

Flow works in one of two ways. In Watch mode you see each step. In Ghost mode Flow works in the background while you keep typing, and a small indicator below the notch shows that it is busy and in which app. In Ghost mode Flow types only into a field it focused itself or typed into by name, and it asks first before it changes a field that holds your text. [Ghost mode and the approval queue](docs/ghost-mode.md).

Flow asks for your OK in a small queue at the right edge of the screen. The queue never takes your typing focus. Each card offers Allow and Deny, and Allow All where that is safe.

For a big task Flow can call Buddies, helpers that work on parts of it at the same time. It asks first, and tells you that they use your usage faster.

Other agents, like Claude Code and Codex, can use Flow too, once you allow them. In Settings, Other agents, one click sets each one up. [Here's how](docs/mcp.md).

## Flow in Chrome.

The FlowShip extension lets Flow work in your Chrome tabs, in a background tab in Ghost mode. It talks to FlowShip only on your Mac. It is not in the Chrome Web Store yet, so for now only people who build it from this repository can load it. [Details](docs/chrome-extension.md).

## Any provider. Flow picks the model.

Bring a key from any AI provider, even [a free one](docs/free-keys.md). It stays in your Keychain. Paste the key and Flow chooses the model from the provider's own list. You can change it. Flow follows the same rules whichever provider you use, and it says plainly if a model declines a task.

For each step of a task Flow uses a fast model, and it asks a stronger one for the plan or when the fast one is stuck.

## Code out loud.

A coding terminal that turns what you say into clear tasks, with your own key.

## Premium.

Free is not limited by FlowShip: everything is in it, with your own key. Premium is $12 a month, with a Google account, and adds the models, so you need no key for Agent and Flow. Heavy use is paced, never cut off. Code stays on your own key. [Prices and how pacing works](docs/pricing.md).

Premium's models are Flagship and Clipper. Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from OpenAI. What a task sends goes through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI. Premium is not on sale yet. Until its service is switched on, the app says Premium opens soon.

## Set up for your Mac.

Setup has seven steps. It reads your Mac (chip, memory, free space, power), asks how it should run (Best quality, Balanced, or Longest battery), and downloads what that needs in one pass. Every choice keeps every function. After that, nothing downloads by itself except FlowShip's own updates. Changing the choice later downloads nothing until you say so.

## Private by design.

Dictation runs entirely on your Mac. No analytics, no tracking, and no account unless you buy Premium. Flow and Code send a task to your provider only for work that needs a bigger model, and Flow asks before it sends personal items such as contact names. [How your data is handled](docs/privacy.md).

## Free and open source.

An open alternative to Wispr Flow, free to use, read, and change.

## Get started

1. Download FlowShip and drag it to Applications.
2. Open it. This preview is not notarized yet, so macOS asks first: open System Settings, then Privacy & Security, and click Open Anyway.
3. Setup asks for Microphone and Accessibility (and Screen Recording, which is optional), and downloads the speech model. Then hold fn and talk.

FlowShip is a preview, and Flow and Code are experimental. More help is in [docs/install.md](docs/install.md).

## Updates

Updates arrive inside the app. When one is ready, a Reload to update button appears. One click relaunches FlowShip into the new version, and if that version does not start, the Mac version puts the previous one back. In Settings, Updates you can switch between Stable and Dev. Stable gets releases that the owner has published. Dev gets new builds first and may have rough edges. [Updates and channels](docs/updates.md).

## Windows

A Windows version is written. It has not been built into an installer or tried on a PC yet. Not yet on Windows: Flow's on-device language model (cleanup works like Light), the approval queue, going back by itself when an update does not start, and opening apps and pages in Ghost mode. The list is in [docs/platform.md](docs/platform.md) and [docs/install.md](docs/install.md).

## Build it yourself

You need macOS 26 on Apple silicon, the Xcode Command Line Tools, Rust, Node 22.12 or later, and pnpm 10.

```sh
pnpm install
```

```sh
pnpm dev:app
```

Run `scripts/dev-cert.sh` once first, so your builds keep their permissions. `pnpm dev` shows the whole interface in a browser at http://localhost:1420. `pnpm check` runs the repository's rules, and `pnpm test` runs the tests. To contribute, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Code: MIT or Apache 2.0, at your option ([MIT](LICENSE-MIT), [Apache](LICENSE-APACHE)). The Inkstep typeface: SIL Open Font License 1.1. Speech and language models keep their own licenses, shown before download.
