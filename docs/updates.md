# Updates and release channels

FlowShip has two update channels, Stable and Dev. This page explains how they work for users and for maintainers.

## For users

### Stable

Stable is the default. It is built from the `master` branch. Every merge into `master` publishes a new release, so Stable updates are tested, versioned, and listed in [CHANGELOG.md](../CHANGELOG.md).

### Dev

Dev is built from the `dev` branch. Every push to `dev` publishes a prerelease with a version like `0.2.0-dev.57`. It gets new things first and may have rough edges. Choose it if you want to help test.

### The Update FlowShip button

FlowShip checks for updates quietly in the background and downloads them when it finds one. When an update is ready, an "Update FlowShip" button appears in the window and in the menu bar menu. One click relaunches FlowShip into the new version. You never have to visit the website or drag anything into Applications.

Updates are verified with a signature before they are installed.

### Switching channels

Open Settings and use the channel switch to choose Stable or Dev.

Switching from Dev back to Stable installs the newest stable build, even if its version number is lower than the dev build you are on. For example, going from `0.2.0-dev.57` back to Stable can install `0.1.4`. This is intended, and your settings are kept.

## For maintainers

### How releases are made

- Stable: `.github/workflows/release.yml` runs on every push to `master`. It builds macOS (Apple Silicon) and Windows (experimental), creates a draft release, adds `FlowShip-mac-arm64.dmg`, a Windows installer, and `SHA256SUMS.txt`, then publishes it as the latest release. The updater reads `latest.json` from the latest release.
- Dev: `.github/workflows/dev-release.yml` runs on every push to `dev`. It stamps the version as `X.Y.Z-dev.N`, publishes a prerelease, and refreshes a rolling release tagged `dev-channel` that holds the newest `latest.json`.

The channel manifests are listed in `brand.json`.

### Version bumps

Every pull request into `master` must bump `version` in `apps/desktop/package.json`, and add a `CHANGELOG.md` entry. CI checks the bump with `scripts/check-version-bump.mjs`. If a version has already been released, the stable workflow does nothing.

### Required repository secrets

Updater signatures are always required. These are the minisign key for Tauri's updater, and they are separate from Apple signing:

- `TAURI_SIGNING_PRIVATE_KEY`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`

Optional Apple secrets, for Developer ID signing and notarization:

- `APPLE_CERTIFICATE`
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY`
- `APPLE_API_ISSUER`
- `APPLE_API_KEY`
- `APPLE_API_KEY_P8`

### Signing and notarization

Without the Apple secrets, builds are ad-hoc signed and not notarized. Users follow the steps in [install.md](install.md) to open them.

Developer ID signing and notarization switch on automatically once the Apple secrets exist. No workflow changes are needed. Add the secrets, merge a version bump into `master`, and the next stable release is signed and notarized.
