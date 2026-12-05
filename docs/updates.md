# Updates and release channels

FlowShip has two update channels, Stable and Dev. This page explains how they work for users and for maintainers.

## For users

### Stable

Stable is the default. It is built from the `master` branch. Every merge into `master` prepares a new release, and the owner publishes it when it is ready, so Stable updates are tested, versioned, and listed in [CHANGELOG.md](../CHANGELOG.md).

### Dev

Dev is built from the `dev` branch. Every push to `dev` builds a version like `0.2.0-dev.57`. It becomes a download only when the owner has turned on Dev publishing (the repository variable `DEV_CHANNEL_PUBLISH`); until then the builds wait as drafts and nobody can install them. It gets new things first and may have rough edges. Choose it if you want to help test. Dev always takes the newest of the Dev and Stable builds, so it is never behind Stable.

### Reload to update

FlowShip checks for updates quietly: when it starts, every few hours, when you ask, and when the network comes back after a failed check. It downloads the update in the background. When one is ready, a "Reload to update" button appears in the window and in the menu bar menu. One click relaunches FlowShip into the new version. You never have to visit the website or drag anything into Applications.

What makes this safe:

- Before anything is downloaded, the update list is checked: the version, the build for your computer, an address that uses https, and a signature made by the update key that is built into FlowShip.
- The download continues where it stopped if the connection drops, and retries with growing pauses. A half-finished download is never mistaken for an update.
- The file is checked against its signature again right before it is installed.
- On a Mac, the new version replaces the old one in a single step or not at all. The old version is kept next to it until the new one has started.
- On a Mac, after the relaunch the new version reports that it started. If it does not (it never starts, crashes, or hangs), the previous version is put back, FlowShip tells you, and it does not offer that version again.
- Not yet tried on a Windows PC. On Windows, FlowShip starts the checked installer for your account only: it shows its progress, asks nothing, replaces FlowShip in place, and starts it again. It keeps no copy of the version you had, so if the new version does not start, FlowShip cannot go back by itself yet: install the version you had again from the Releases page. The Reload dialog says this before you reload.
- With no network, or when GitHub cannot be reached, background checks say nothing. If you check by hand you get one plain sentence about what happened.
- FlowShip waits while you are dictating before it reloads.

Going back on a failed start works on macOS only. On Windows it is not there yet (see above).

### The install window

The first time, FlowShip comes as a disk image. Opening it shows a small window: the FlowShip badge at the top, one line that says "DRAG FLOWSHIP TO APPLICATIONS", FlowShip on the left, the Applications folder on the right, and a chunky arrow between them. Drag one onto the other and you are done. The picture behind the icons is drawn by code in `packages/art` (see [design/install-window.md](design/install-window.md)), not painted by hand, so it can be made again and tested. Updates do not show this window: they replace FlowShip from inside the app.

### Switching channels

Open Settings, then Updates, and use the channel switch to choose Stable or Dev.

Switching from Dev back to Stable installs the newest stable build, even if its version number is lower than the dev build you are on. For example, going from `0.2.0-dev.57` back to Stable can install `0.1.4`. This is intended, and your settings and history are kept.

## For maintainers

### How releases are made

- Stable: `.github/workflows/release.yml` runs on every push to `master`, in the `release` Environment (the owner approves the run). Step by step:
  1. It builds macOS (Apple Silicon), and Windows once `apps/desktop/src-tauri/tauri.windows.conf.json` exists, with `tauri-action`, as a **draft** release (the build step is the only thing that creates it). That puts the build's own files into the draft: the disk image, the update archive, the Windows installer and their `.sig` files, and `latest.json`.
  2. The finishing job first confirms the release is still a draft, then downloads those files and **checks them before it adds anything**: `scripts/verify-update-manifest.mjs` requires the manifest to carry exactly the four entries the app reads (`darwin-aarch64-app` and `darwin-aarch64` for the Mac archive, `windows-x86_64-nsis` and `windows-x86_64` for the Windows installer; an unknown or stale entry is an error, because a published release cannot be changed) at their exact addresses (`https://github.com/<owner>/<repo>/releases/download/v<version>/<file>`), the installer to be called exactly `FlowShip_<version>_x64-setup.exe`, every signature to hold over the bytes of its file (the same steps the app takes, with strict base64: a stray character or a space inside a signature fails), and each to name its exact version.
  3. Only then it adds the MCP bundle, `FlowShip-mac-arm64.dmg`, the Windows installer under its stable name and `SHA256SUMS.txt` to the draft, and attests every file.
  4. If anything fails, a last job **deletes the failed draft** (a draft has no tag, and no tag is touched), after confirming it is still a draft, and says in its summary what was deleted and why; the log of the failed job keeps the evidence. A retitled draft would still have a working Publish button and would still hold `latest.json` and its signatures, so nothing failed is kept. A published release is never touched. After the fix, run the workflow again.
  A stable workflow never publishes: the owner publishes the draft on the Releases page. The updater reads `latest.json` from `releases/latest`, which skips drafts, so publishing is the approval and no installed app sees the update before it.
- Dev: `.github/workflows/dev-release.yml` runs on every push to `dev`. It stamps the version as `X.Y.Z-dev.N` (the next patch if `X.Y.Z` is already released, so a dev build is never older than the newest stable build), builds a **draft** with the same files, checks and attests them, and then:
  - **Dev builds are published by themselves only after you set the repository variable `DEV_CHANNEL_PUBLISH` to `true`. Until then they are drafts.** With the variable set, the build is made public as a prerelease (after the `dev-channel` release was confirmed to be a prerelease) and the rolling release tagged `dev-channel`, which holds the `latest.json` the Dev channel reads, is moved to it. With the variable unset, the job says in its summary that the build stays a draft, and nothing is published.
  - A build that fails any check is deleted (its draft and tag), so it is never downloadable.
  - While `DEV_CHANNEL_PUBLISH` is unset, each successful Dev build stays a draft, and only the newest one is kept: the job deletes older Dev drafts (drafts only, whose names are Dev versions like `v0.2.0-dev.7`; never a published release, never a stable draft, each looked at again just before it is deleted). A Dev-named draft you make by hand is deleted by this tidy step too. If the tidy step fails, the build that passed is kept.
- The repository variables: `DEV_CHANNEL_PUBLISH` (Dev builds publish themselves) and `MCP_REGISTRY_PUBLISH` (the MCP Registry listing after the owner publishes a release). Both are off unless set to `true`.
- **The disk image's Finder styling on a hosted runner.** Tauri's disk image tool skips all of the window styling (background, size, icon places) when `CI=true`, which GitHub always sets, unless `TAURI_BUNDLER_DMG_IGNORE_CI` is `true`; both workflows set it on the build step. The styling is done by running a Finder script on the runner, which can time out there. So the first try is on the Dev channel, and the owner opens that disk image on a Mac (light and dark appearance, Retina) before the first stable release.

The channel manifests are listed in `brand.json`. `scripts/check-release-workflows.mjs` parses both workflow files and proves these promises (stable releases are never published by a workflow; Dev prereleases only with `DEV_CHANNEL_PUBLISH`), comments do not count as checks, and it then checks that it would notice each of them being broken.

Download verification for anyone: `gh attestation verify <file> --repo nealrau/flowship`.

### The disk image and the Windows installer

- The Mac disk image uses the art's window: `apps/desktop/src-tauri/tauri.macos.conf.json` sets the window to 660 by 400 points, FlowShip at (180, 220), the Applications folder at (480, 220), and the background `dmg/background.tiff`, the two resolution image made from `background.png` and `background@2x.png` by `node packages/art/scripts/install-window.mjs` (on a Mac, with `tiffutil`). `scripts/check-install-window.mjs`, part of `pnpm check`, fails if any of that stops matching the art's constants.
- The Windows build makes the NSIS installer (`FlowShip_<version>_x64-setup.exe`) and its `.sig`. The update manifest must carry the entries the app reads for the Windows installer, `windows-x86_64-nsis` and `windows-x86_64`, next to the two Mac ones. Both release workflows check, before anything can be published, that the Windows job produced the installer and its `.sig` and that the manifest's `windows-x86_64-nsis` entry names that installer and carries that signature (`scripts/verify-update-manifest.mjs --windows`). A release stays a draft either way.

### Where the rules live

- `crates/flowship-core/src/update.rs`: which version replaces which on each channel, the manifest rules (version, platform, signature key, https address), and the Dev to Stable rule.
- `crates/flowship-core/src/updates.rs`: schedule, retry and resume rules, what to say when something fails, when installing is safe, the record of an install and what a freshly started version does with it.
- `apps/desktop/src-tauri/src/updater/`: the engine (manifest, download with resume, signature check), the macOS install (`bundle.rs`: unpack next to the app, check, swap in one step), the rollback watchdog (`rollback.rs`), and the Windows install (`installer.rs`, `windows.rs`: the checked installer held unchanged and started per user in passive mode; no rollback).
- The tests run against a local update server written with the standard library (`updater/test_server.rs`). No test reaches the real network.

### Version bumps

Every pull request into `master` must bump `version` in `apps/desktop/package.json`, and add a `CHANGELOG.md` entry. CI checks the bump with `scripts/check-version-bump.mjs`. If a version already has a release (draft or published), the stable workflow does nothing.

### Update keys and secrets

There are two update keys, so a build from the `dev` branch can never pass as a release:

- The **Stable key** signs releases. FlowShip trusts it for stable versions. Its public half is `plugins.updater.pubkey` in `tauri.conf.json`. Its private half is a secret of the protected GitHub Environment `release`, which only `master` can use and which waits for the owner's approval.
- The **Dev key** signs dev builds. FlowShip trusts it only for prerelease versions (`0.2.0-dev.7`), and only on the Dev channel. Its public half is `channels.dev.pubkey` in `brand.json`. Its private half is a secret of the Environment `dev-release`, which only `dev` can use.

A signature must also name the exact version it was made for, and the app checks that version again against the new app's own `Info.plist` before it replaces the old one.

Secrets (see [flow-upgrade/owner-steps-updates.md](flow-upgrade/owner-steps-updates.md) for where each goes):

- `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in `release`; `TAURI_DEV_SIGNING_PRIVATE_KEY`, `TAURI_DEV_SIGNING_PRIVATE_KEY_PASSWORD` in `dev-release`. A build stops at once without its key.
- A Mac signing identity: in `release`, the Developer ID set (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, and for notarization `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_P8`) or the self-signed set (`SELFSIGNED_CERTIFICATE`, `SELFSIGNED_CERTIFICATE_PASSWORD`, `SELFSIGNED_IDENTITY`); in `dev-release`, a separate dev certificate (`DEVCHANNEL_CERTIFICATE`, `DEVCHANNEL_CERTIFICATE_PASSWORD`, `DEVCHANNEL_IDENTITY`). A set is used whole, and with none complete the build stops: nothing ships ad hoc signed.

### Signing and notarization

Every Mac build is signed with a stable identity, never ad hoc: macOS then keeps the permissions a person granted, and the Keychain does not ask for its password again after each update. With a Developer ID the Keychain's "Always Allow" survives updates too, and notarization switches on with the Apple secrets. With the self-signed certificate (D51) macOS keeps the permissions and the Keychain asks once per new build. Dev builds have their own certificate, so to macOS a dev build is a different app from a release: switching channel asks the permission questions and one Keychain prompt once. Users of a build that is not notarized follow the steps in [install.md](install.md) to open it.
