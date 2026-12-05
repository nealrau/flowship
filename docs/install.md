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

### Setup

The first time you open FlowShip, setup has seven steps: Hello, Permissions, the fn key, This Mac, Getting to know you, Try each mode, and Ready. The This Mac step reads your Mac (chip, memory, free space, power), asks how it should run (Best quality, Balanced, or Longest battery), and downloads everything that choice needs in one pass. After that, nothing downloads by itself except FlowShip's own updates. If you change the choice later in Settings, Performance, nothing downloads until you press Download.

### Permissions

Setup asks for these in one pass, in System Settings, Privacy and Security:

- Microphone (required): so it can hear you.
- Accessibility (required): so it can type into other apps and see your trigger key.
- Screen Recording (optional): so Flow can see the window you ask about. macOS applies it only after FlowShip restarts. Setup asks now so a task never stops to ask in the middle.

Contacts and Full Disk Access are asked for only if you turn on those sources in What Flow knows. You can change any of them later in the same place.

### The Globe key

If you use the Globe (fn) key as your shortcut, set macOS to leave it alone. Open System Settings, then Keyboard, and set "Press Globe key to" to "Do Nothing". Otherwise macOS may open the emoji picker or start its own dictation at the same time.

## Windows (experimental)

Windows support is experimental. The code is written and type-checked for Windows, but no installer has been built and none of it has been tried on a real PC, so please expect problems and tell us about them. You need Windows 10 or later, 64-bit (x64).

Once a release has a Windows installer, it is a file named `FlowShip-windows-x64-setup.exe`.

1. Download `FlowShip-windows-x64-setup.exe` from the release.
2. The installer is unsigned, so Windows SmartScreen may warn you. Click "More info", then "Run anyway".
3. Follow the installer.

Not yet on Windows: Flow's on-device language model (cleanup works like Light), the approval queue, going back by itself when an update does not start, and opening apps and pages in Ghost mode.

## Channels

You can switch between Stable and Dev in Settings. See [updates.md](updates.md).
