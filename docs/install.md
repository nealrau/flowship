# Installing FlowShip

FlowShip is a preview. Download the latest build from the [Releases page](https://github.com/nealrau/flowship/releases/latest).

## macOS (Apple Silicon)

Download `FlowShip-mac-arm64.dmg`, open it, and drag FlowShip to Applications.

### Opening a preview build

Preview builds are not notarized by Apple yet, so macOS will stop you the first time. You have two ways through.

**Option 1: Open Anyway**

1. Try to open FlowShip. macOS shows a warning and does not open it.
2. Open System Settings, then Privacy and Security.
3. Scroll down to the message about FlowShip and click Open Anyway. This button appears for about an hour after you try to open the app.
4. Confirm, and FlowShip opens. You only need to do this once.

**Option 2: Verify, then clear quarantine**

1. Download `SHA256SUMS.txt` from the same release.
2. Check the file you downloaded matches: `shasum -a 256 FlowShip-mac-arm64.dmg` and compare with the line in `SHA256SUMS.txt`.
3. If they match, run:

```sh
xattr -dr com.apple.quarantine /Applications/FlowShip.app
```

Updates after this one install from inside the app.

### Permissions

FlowShip asks for these in System Settings, Privacy and Security:

- Microphone (required): so it can hear you.
- Accessibility (required): so it can type into other apps.
- Input Monitoring (optional): only for shortcuts that need it.

You can change any of them later in the same place.

### The Globe key

If you use the Globe (fn) key as your shortcut, set macOS to leave it alone. Open System Settings, then Keyboard, and set "Press Globe key to" to "Do Nothing". Otherwise macOS may open the emoji picker or start its own dictation at the same time.

## Windows (experimental)

Windows support is experimental. It is built in CI and has not been tested on real hardware, so please expect problems and tell us about them.

1. Download `FlowShip-windows-x64-setup.exe` from the release.
2. The installer is unsigned, so Windows SmartScreen may warn you. Click "More info", then "Run anyway".
3. Follow the installer.

## Channels

You can switch between Stable and Dev in Settings. See [updates.md](updates.md).
