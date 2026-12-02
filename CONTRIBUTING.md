# Contributing to FlowShip

Thanks for wanting to help. FlowShip is a free, local, open source voice-to-text app, and it is a preview, so there is plenty to improve. This guide covers how to get set up, how we work, and the rules that keep the project consistent.

## Prerequisites

- macOS on Apple Silicon. This is the primary development platform.
- Xcode Command Line Tools only (`xcode-select --install`). You do not need the full Xcode app.
- Node, at the version in `.node-version`.
- pnpm, at the version pinned in the `packageManager` field of `package.json` (Corepack picks it up automatically).
- Rust, at the version in `rust-toolchain.toml`. `rustup` installs it on first use.

Windows support is experimental and is built in CI. It cannot be tested on the maintainer's Mac, so Windows testing on real hardware is very welcome.

## Getting started

```sh
pnpm install
pnpm dev
```

`pnpm dev` starts two things with a mocked native bridge, so no permissions or microphone are needed:

- One preview at http://localhost:1420: the website at /, the app at /app, the component gallery at /gallery. A small "preview" menu at the bottom left switches between them.
- `pnpm dev:site` serves the website alone at http://localhost:4321 when you need it.

## Commands

| Command | What it does |
| --- | --- |
| `pnpm install` | Install dependencies. |
| `pnpm dev` | Desktop UI and site in the browser, mocked native bridge. |
| `pnpm dev:app` | The real app window (Tauri), with the real native layer. |
| `pnpm test` | JavaScript and TypeScript tests, plus `cargo test` for the Rust core. |
| `pnpm check` | Design rule checks: contrast, banned characters, brand. Run it before you push. |
| `pnpm disk` | Report how much disk space the project uses. |
| `pnpm clean` | Remove regenerable build output. |
| `pnpm clean:all` | Remove build output and installed dependencies too. |

## Branches and pull requests

- `master` is production. Every merge into `master` ships a stable update to everyone on the Stable channel.
- `dev` is unstable. Every push to `dev` ships a prerelease to people on the Dev channel.
- Work on a feature branch, and open your pull request into `dev`.
- When `dev` is ready, it is merged into `master` with a pull request.
- Every pull request into `master` must bump the `version` in `apps/desktop/package.json` and add a `CHANGELOG.md` entry. CI fails the PR if the version has not moved. See [docs/updates.md](docs/updates.md) for how releases work.

## Commit style

We use [Conventional Commits](https://www.conventionalcommits.org): `type(scope): summary`. Common types are `feat`, `fix`, `docs`, `refactor`, `test`, `chore`, and `ci`. Keep the summary short and in the imperative, for example `fix(scribe): keep punctuation after a pause`.

## Design rules

FlowShip has a strong, simple look, and contributions need to follow it:

- No em dashes. Use periods, commas, and colons.
- No emojis, in code, copy, or docs.
- No icon libraries. Icons are custom pixel icons only.
- No gradients.
- No pills or badges above headings.
- No small eyebrow text above headings.
- Pixel fonts are used at integer sizes only, so the pixels stay crisp.
- Text and interface colors meet WCAG AA contrast.
- Respect reduced motion. Animations must calm down or stop when the system asks for it.
- Write plain, warm, direct English.

CI enforces some of these. `scripts/check-banned.mjs` fails on em dashes and emojis, and `scripts/contrast.mjs` checks color contrast. `scripts/check-brand.mjs` keeps names consistent with `brand.json`. Run `pnpm check` to run all three locally. The rest is checked by review, so please look at your own changes with these rules in mind.

## Storage philosophy

FlowShip should be light to work on.

- Locally, build debug builds. They are quicker to build and take less disk space.
- Release builds happen in CI. At most, do one local release build to verify packaging.
- Speech models are never committed to the repository. They are downloaded at runtime.
- Use `pnpm disk` to see where space goes, and `pnpm clean` when `target` and friends get large.

## Security and secrets

Never commit API keys, tokens, signing keys, or certificates. To report a vulnerability, follow [SECURITY.md](SECURITY.md) rather than opening a public issue.

## Licensing of contributions

FlowShip is dual licensed under MIT OR Apache-2.0. Unless you say otherwise, any contribution you submit is licensed under the same terms, with no additional conditions.

## Code of conduct

Everyone taking part is expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md).
