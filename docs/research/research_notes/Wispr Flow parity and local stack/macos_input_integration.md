# macOS input integration for a system-wide dictation app (Rust / Tauri v2), as of 2026-12-02

How this was checked. API names, constants and header comments were checked against the macOS 27.2 SDK that ships with the Command Line Tools (`/Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk`) on a machine running macOS 27.2.1, build 26B7131. Those claims link to the header file with a `file://` URL, plus the Apple doc page where one exists. Open-source code was read from GitHub `main`/`master`/`dev` branches and docs.rs on 2026-12-02. Line numbers are as of that date.

Tags:
- **[verified]**: from a primary source (Apple header, doc or release note, Apple DTS forum reply, project source code, or a vendor's own docs about its own product).
- **[inferred]**: deduced, or taken from a search-result summary I did not fetch. The reason is given each time.

Network limits during research: crates.io and api.github.com were unreachable from the shell, and some docs.wisprflow.ai pages returned 404. Those gaps are called out where they matter.

---

## Q1. Which permissions does an Fn hold-to-talk plus paste-at-cursor app need, and which are optional?

### Takeaway
**Microphone and Accessibility are the minimum set.** Accessibility alone covers four things: an active (event-swallowing) CGEventTap, posting the synthetic Cmd+V, reading and writing the focused field through AX, and listening.
- **Input Monitoring is redundant once Accessibility is granted.** Apple DTS says Accessibility "should already be providing everything Input Monitoring does". Input Monitoring is only useful for a listen-only fallback mode, and that mode cannot swallow Fn or Esc.
- **Automation (Apple Events) and Screen Recording are optional.** Request them only for an AppleScript assistant or for screen-context features.
- **"Paste from Other Apps" (macOS 15.4+) is not a grant you request, but it can fire on clipboard save/restore.** It is an alert on programmatic reads of the general pasteboard, so it can affect your restore step.

### Cited Findings

**What gates an event tap**
- The CoreGraphics header gates keyboard taps on assistive access. It says taps at `kCGHIDEventTap`, `kCGSessionEventTap`, `kCGAnnotatedSessionEventTap` or on a specific process "may only receive key up and down events if access for assistive devices is enabled ... or the caller is enabled for assistive device access". If the tap is not permitted, "the appropriate bits in the mask are cleared. If that results in an empty mask, then NULL is returned." Separately, "Taps may only be placed at `kCGHIDEventTap` by a process running as the root user." — [CGEvent.h, macOS 27.2 SDK](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEvent.h); [Quartz Event Services](https://developer.apple.com/documentation/coregraphics/quartz-event-services) [verified]
- Taps "may be passive event listeners, or active filters. An active filter may pass an event through unmodified, modify an event, or discard an event." The options are `kCGEventTapOptionDefault = 0x00000000` (active) and `kCGEventTapOptionListenOnly = 0x00000001`. — [CGEvent.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEvent.h); [CGEventTypes.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEventTypes.h); [CGEventTapOptions](https://developer.apple.com/documentation/coregraphics/cgeventtapoptions) [verified]

**Preflight and request APIs (all macOS 10.15+)**
- `CGPreflightListenEventAccess()`: "Checks whether the current process already has event listening access". — [CGEvent.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEvent.h) [verified]
- `CGRequestListenEventAccess()`: "Requests event listening access if absent, potentially prompting". — same header [verified]
- `CGPreflightPostEventAccess()` and `CGRequestPostEventAccess()` are the same pair for "event synthesizing access". — same header [verified]
- IOKit has a parallel pair. `IOHIDCheckAccess(IOHIDRequestType)` and `IOHIDRequestAccess(IOHIDRequestType)` take `kIOHIDRequestTypePostEvent` or `kIOHIDRequestTypeListenEvent`, and return `kIOHIDAccessTypeGranted`, `kIOHIDAccessTypeDenied` or `kIOHIDAccessTypeUnknown` (macOS 10.15+). — [IOHIDLib.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/IOKit.framework/Headers/hidsystem/IOHIDLib.h) [verified]

**What Apple DTS says about Accessibility vs Input Monitoring**
- In May 2026, Kevin Elliott (Apple DTS) wrote that Accessibility "specifically grants both 'post' and 'listen'". He said "'Accessibility' should already be providing everything Input Monitoring does", and advised against requesting both. He also said the API that registers an app in the Input Monitoring list "is pretty obscure. The API is 'IOHIDRequestAccess()'." — [Apple Developer Forums 828052](https://developer.apple.com/forums/thread/828052) [verified]
- In the same thread, the original poster (macOS 15, signed and notarized) reported three things. `AXIsProcessTrusted()` adds the app to the Accessibility list automatically. `CGRequestListenEventAccess()` prompts once per install but does not reliably add the app to the Input Monitoring list. A `.listenOnly` session tap returned nil until Accessibility was granted. — [Forums 828052](https://developer.apple.com/forums/thread/828052) [verified as a developer report]
- DTS also flagged the entitlement `com.apple.security.device.audio-input-monitoring` as nonexistent: "an LLM hallucination that doesn't exist". — [Forums 828052](https://developer.apple.com/forums/thread/828052) [verified]
- Quinn "The Eskimo!" (DTS) in an earlier thread: "You don't need 'full' accessibility access to listen for events. There's a specific TCC service for that, namely `ListenEvent`." He added that PostEvent and ListenEvent both have CG helpers and work in sandboxed apps, and "Neither requires the full `Accessibility` privilege." Developer JWWalker replied that posting "is shown under Accessibility in System Settings". — [Forums 735204](https://developer.apple.com/forums/thread/735204) [verified]

**Accessibility trust check**
- `AXIsProcessTrustedWithOptions(CFDictionaryRef)` takes the option key `kAXTrustedCheckOptionPrompt` (macOS 10.9+). It is the replacement the header names for the deprecated `AXAPIEnabled` ("@deprecated In OS X 10.9 and later. Use AXIsProcessTrustedWithOptions instead."). Plain `AXIsProcessTrusted()` is still widely used, for example by handy-keys. — [AXUIElement.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXUIElement.h); [AXUIElement.h docs](https://developer.apple.com/documentation/applicationservices/axuielement_h) [verified]

**Microphone and Automation entitlements**
- Hardened Runtime, Audio Input entitlement (`com.apple.security.device.audio-input`): "A Boolean value that indicates whether the app may record audio using the built-in microphone and access audio input using Core Audio." — [Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime) [verified]
- Hardened Runtime, Apple Events entitlement (`com.apple.security.automation.apple-events`): "A Boolean value that indicates whether the app may prompt the user for permission to send Apple events to other apps." — [Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime) [verified]
- Microphone status APIs:
  - `+[AVCaptureDevice authorizationStatusForMediaType:]` (macOS 10.14+); if the status is NotDetermined, "you may use the +requestAccessForMediaType:completionHandler: method to request access by prompting the user." — [AVCaptureDevice.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AVFoundation.framework/Headers/AVCaptureDevice.h); [AVCaptureDevice](https://developer.apple.com/documentation/avfoundation/avcapturedevice) [verified]
  - `AVAudioApplication.recordPermission` (macOS 14.0+). — [AVAudioApplication.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AVFAudio.framework/Headers/AVAudioApplication.h); [AVAudioApplication](https://developer.apple.com/documentation/avfaudio/avaudioapplication) [verified]

**What shipping dictation apps request**
- Handy (Tauri v2, v0.10.2):
  - Info.plist has `NSMicrophoneUsageDescription`. — [Handy Info.plist](https://github.com/cjpais/Handy/blob/main/src-tauri/Info.plist) [verified]
  - Entitlements are `com.apple.security.device.microphone` and `com.apple.security.device.audio-input`. — [Handy Entitlements.plist](https://github.com/cjpais/Handy/blob/main/src-tauri/Entitlements.plist) [verified]
  - The README tells users to grant "microphone, accessibility" only. — [Handy README](https://github.com/cjpais/Handy/blob/main/README.md) [verified]
- VoiceInk (native Swift):
  - Info.plist has `NSMicrophoneUsageDescription`, `NSAppleEventsUsageDescription` ("...interact with your browser to detect the current website...") and `NSScreenCaptureUsageDescription`. — [VoiceInk Info.plist](https://github.com/Beingpax/VoiceInk/blob/main/VoiceInk/Info.plist) [verified]
  - Entitlements are `com.apple.security.app-sandbox` = false, `com.apple.security.automation.apple-events`, `com.apple.security.device.audio-input` and `com.apple.security.screen-capture`. — [VoiceInk.entitlements](https://github.com/Beingpax/VoiceInk/blob/main/VoiceInk/VoiceInk.entitlements) [verified]
- Handy's permission dependency is `tauri-plugin-macos-permissions = "2.3.0"`. — [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml) [verified]
- Handy's key crate `handy-keys` (0.3.5) checks only `AXIsProcessTrusted()`, then opens `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility`. — [handy-keys permissions.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/permissions.rs) [verified]

**System Settings pane IDs and deep links**
- On macOS 27.2.1 the System Settings extension bundle IDs are `com.apple.settings.PrivacySecurity.extension` (SecurityPrivacyExtension.appex) and `com.apple.Keyboard-Settings.extension` (KeyboardSettings.appex). Both appear in System Settings' `Sidebar124.plist`. — [local: SecurityPrivacyExtension.appex](file:///System/Library/ExtensionKit/Extensions/SecurityPrivacyExtension.appex); [local: KeyboardSettings.appex](file:///System/Library/ExtensionKit/Extensions/KeyboardSettings.appex) [verified by local inspection]
- The Privacy & Security extension on 27.2.1 contains these anchor strings: `Privacy_Accessibility`, `Privacy_ListenEvent` (Input Monitoring), `Privacy_Microphone`, `Privacy_Automation`, `Privacy_ScreenCapture`, `Privacy_SpeechRecognition`, `Privacy_Pasteboard`, `Privacy_AllFiles` and `Privacy_DevTools`. — [local: SecurityPrivacyExtension.appex](file:///System/Library/ExtensionKit/Extensions/SecurityPrivacyExtension.appex) [verified with `strings`]
- The legacy URL form `x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent` is in use on macOS 15. — [Forums 828052](https://developer.apple.com/forums/thread/828052) [verified]
- A Ventura-era list gives `x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension` as the new-style ID. — [bvanpeski/SystemPreferences](https://github.com/bvanpeski/SystemPreferences/blob/main/macos_preferencepanes-Ventura.md) [inferred: search-result summary, not fetched]

**Pasteboard privacy (macOS 15.4+)**
- `NSPasteboardAccessBehavior` has four values (`Default`, `Ask`, `AlwaysAllow`, `AlwaysDeny`), read through `-[NSPasteboard accessBehavior]` (API_AVAILABLE macOS 15.4). The header says "The default behavior for the General pasteboard is to ask upon programmatic access", and "access that is both user originated and paste related will always be allowed". — [NSPasteboard.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSPasteboard.h); [NSPasteboard.AccessBehavior](https://developer.apple.com/documentation/appkit/nspasteboard/accessbehavior-swift.enum) [verified]
- The macOS 27.2 release notes (AppKit, Deprecations) say: "The `EnablePasteboardPrivacyDeveloperPreview` user default has been removed. (186955507)" — [macOS 27.2 release notes](https://developer.apple.com/documentation/macos-release-notes/macos-27_2-release-notes) [verified]

**TCC database**
- The macOS 27 release notes (TCC, Deprecations) say: "Apps can no longer access the local TCC database directly." — [macOS 27 release notes](https://developer.apple.com/documentation/macos-release-notes/macos-27-release-notes) [verified]

### Inferences
- **Recommended permission matrix for a Fn hold-to-talk plus paste app:**

  | Permission | Required? | Why | Check / request |
  |---|---|---|---|
  | Microphone | Required | Audio capture | `AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio` / `requestAccessForMediaType:`; needs `NSMicrophoneUsageDescription` and `com.apple.security.device.audio-input` |
  | Accessibility | Required | Active tap (swallow Fn/Esc), CGEventPost Cmd+V, AX read/write | `AXIsProcessTrustedWithOptions({prompt:true})`; deep link `…?Privacy_Accessibility` |
  | Input Monitoring | Optional/redundant | Only for a listen-only fallback without Accessibility | `IOHIDCheckAccess` / `IOHIDRequestAccess(kIOHIDRequestTypeListenEvent)` or `CGPreflight/RequestListenEventAccess` |
  | Automation | Optional | AppleScript assistant (per target app) | `NSAppleEventsUsageDescription` + `com.apple.security.automation.apple-events` |
  | Screen Recording | Optional | Screen-context features only | `NSScreenCaptureUsageDescription` |
  | Paste from Other Apps | Not requested | May alert when you read the clipboard to save/restore it | `NSPasteboard.general.accessBehavior` |

  [inferred from the DTS statements, header semantics and shipping-app configurations above]
- **Onboarding flow.**
  1. On launch, call `AXIsProcessTrustedWithOptions` with prompt = false.
  2. When the user clicks "Grant", call it with prompt = true, which also adds the app to the list. Then open `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility`.
  3. Poll about once per second until it returns true, then create the tap.
  4. Do the same with the Microphone deep link (`?Privacy_Microphone`) after a denied `requestAccess`.

  [inferred: standard pattern, consistent with handy-keys and the forum threads]
- **Deep-link strategy.** Prefer the legacy `com.apple.preference.security?Privacy_*` form, which Apple's own forum posters use on macOS 15 and handy-keys uses today. Keep `com.apple.settings.PrivacySecurity.extension?Privacy_*` as an alternative. Both pane IDs and all the anchors exist on 27.2. [inferred: I did not open the URLs, to avoid side effects on the user's machine]
- **Cheap revocation check.** The TCC database is off-limits on macOS 27. The robust check is the one DTS and developers converged on: try to create the tap, and treat NULL as missing permission. [inferred from the 27 release notes and Forums 735204]

### Gaps
- I did not verify whether `CGRequestPostEventAccess()` shows a prompt distinct from Accessibility on macOS 26 or 27. The forum statements are from 2023 and 2026 and were not version-specific.
- I did not read the internals of `tauri-plugin-macos-permissions` (which API it uses for Input Monitoring), because its repository path could not be resolved.
- I did not test the deep links on macOS 14, 15 or 26. The anchors were confirmed only on 27.2.1, by inspecting strings, not by opening the URLs.

---

## Q2. What must the event tap do to capture Fn/Globe (hold vs double-tap, Esc), and to stop the Globe key opening the emoji picker or switching input source?

### Takeaway
**Use an active tap** (`kCGEventTapOptionDefault`, `kCGSessionEventTap`, `kCGHeadInsertEventTap`) on FlagsChanged, KeyDown and KeyUp. Treat a `kCGEventFlagsChanged` event with keycode 63 (`kVK_Function`) as Fn down or up, depending on whether `kCGEventFlagMaskSecondaryFn` (0x800000) is set. Return NULL to swallow Fn, and Esc while recording, when you need to. Run the tap on its own CFRunLoop thread and re-enable it on `kCGEventTapDisabledByTimeout`.

**No primary source shows that swallowing Fn reliably suppresses the system Globe action.** Shipping dictation apps instead walk users to System Settings > Keyboard > "Press 🌐 key to" > **Do Nothing**. That preference is `com.apple.HIToolbox AppleFnUsageType`, where 0 means Do Nothing. Also:
- `tauri-plugin-global-shortcut` cannot express Fn at all.
- Fn only exists on Apple keyboards.

### Cited Findings

**Constants**
- `kCGEventFlagMaskSecondaryFn = NX_SECONDARYFNMASK` and `NX_SECONDARYFNMASK = 0x00800000`. `kCGEventFlagsChanged = NX_FLAGSCHANGED`. The keycode field is `kCGKeyboardEventKeycode = 9`. `kCGEventSourceUserData = 42`. — [CGEventTypes.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEventTypes.h); [IOLLEvent.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/IOKit.framework/Headers/hidsystem/IOLLEvent.h); [CGEventFlags](https://developer.apple.com/documentation/coregraphics/cgeventflags) [verified]
- `kVK_Function = 0x3F` (63), `kVK_Escape = 0x35` (53), `kVK_ANSI_V = 0x09`, `kVK_Command = 0x37`. — [HIToolbox Events.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/Carbon.framework/Frameworks/HIToolbox.framework/Headers/Events.h) [verified]
- AppKit's equivalent bit is `NSEventModifierFlagFunction = 1 << 23` (0x800000), commented "Set if any function key is pressed". So the same bit is set for non-Globe "function keys" too. — [NSEvent.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSEvent.h); [NSEvent](https://developer.apple.com/documentation/appkit/nsevent) [verified]

**How Handy's key crate (handy-keys 0.3.5) does it**
- The tap is `CGEvent::tap_create(CGEventTapLocation::SessionEventTap, CGEventTapPlacement::HeadInsertEventTap, CGEventTapOptions::Default, …)`. The option is `Default` "to enable optional event blocking". The mask is KeyDown, KeyUp, FlagsChanged, plus mouse down and up. — [handy-keys listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs) [verified]
- On FlagsChanged, keycode `0x3F` is handled with the comment "FN key itself — tracked via flags, not keycode state". `flags_have_fn` is `flags.contains(CGEventFlags::MaskSecondaryFn)`, and `FUNCTION: u16 = 0x3F` maps to `Modifiers::FN`. — [listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs); [keycode.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/keycode.rs) [verified]
- The callback "Returns NULL to block the event, or the event pointer to pass it through". Blocking applies to mapped key down/up, modifier-only combos on modifier press, and Fn press. — [listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs) [verified]
- The dedicated dictation key is `DICTATION: u16 = 0xB0`. It "Arrives as a normal `KeyDown`/`KeyUp` pair with `MaskSecondaryFn` set in flags". — [keycode.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/keycode.rs) [verified]
- A KeyDown comment reads: "Skip keycodes we can't map (e.g. special function keys like Mission Control's 0xA0, or the Globe key's configured action)". So the Globe action surfaces in the tap as a KeyDown with an unmapped keycode, which handy-keys passes through. — [listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs) [verified]
- The tap runs on a dedicated `thread::spawn` thread parked in `CFRunLoop::run()`. "Callbacks only fire while that thread runs its run loop." — [listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs) [verified]

**Why the Tauri global-shortcut plugin cannot bind Fn**
- Handy: "HandyKeys is more permissive: allows modifier-only combos and the fn key." The tauri-plugin-global-shortcut backend stays as a fallback. If HandyKeys fails to start (for example, missing Accessibility), Handy saves `KeyboardImplementation::Tauri` and uses that. — [Handy shortcut/handy_keys.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/shortcut/handy_keys.rs); [shortcut/mod.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/shortcut/mod.rs) [verified]
- `tauri-plugin-global-shortcut` 2.4.1 depends on `global-hotkey = "0.10"`. — [plugin Cargo.toml](https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/global-shortcut/Cargo.toml) [verified]
- On macOS, global-hotkey registers through Carbon `RegisterEventHotKey`. It maps only `SHIFT`, `SUPER|META`, `ALT` and `CONTROL` modifiers, and `key_to_scancode` has no `Code::Fn` entry. Its CGEventTap (`CGEventTapOptions::Default`) is used only for media keys (`NX_KEYTYPE::Play` and similar). — [global-hotkey macOS impl](https://github.com/tauri-apps/global-hotkey/blob/dev/src/platform_impl/macos/mod.rs) [verified]

**Fn on non-Apple keyboards**
- Handy README: fn/Globe shortcuts "only work on Apple keyboards … `fn` is not part of the standard USB HID keyboard specification: Apple reports it through a vendor-specific usage that macOS honors only from Apple devices… There is no event for Handy to listen for." — [Handy README](https://github.com/cjpais/Handy/blob/main/README.md) [verified]

**The "Press 🌐 key to" preference**
- `defaults write com.apple.HIToolbox AppleFnUsageType -int N` takes four values: 0 = Do Nothing, 1 = Change input source, 2 = Show Emoji & Symbols, 3 = Start Dictation ("on a double press"). The page is tested on Sonoma and says "A restart of your Mac is required to apply these changes." — [macos-defaults: AppleFnUsageType](https://macos-defaults.netlify.app/keyboard/applefnusagetype.html) [verified, third-party reference]
- nix-darwin: "A restart is required for this setting to take effect. The default is unset ("Show Emoji & Symbols")." — [nix-darwin option](https://mynixos.com/nix-darwin/option/system.defaults.hitoolbox.AppleFnUsageType) [verified, third-party]
- The two references disagree on the default. macos-defaults labels 0 as default; nix-darwin says unset behaves as Show Emoji & Symbols. On the macOS 27.2.1 research machine, `defaults read com.apple.HIToolbox AppleFnUsageType` returned "Could not find key" (unset). So the key is written only after the user changes the popup, and apps must treat "missing" as "system default, not Do Nothing". — [macos-defaults key reference](https://macos-defaults.netlify.app/keyboard/applefnusagetype.html) [verified locally via `defaults read`; "treat missing as non-Do-Nothing" is inferred]
- Apple's macOS 26 Keyboard settings guide warns that when you choose a Dictation shortcut, "the 'Press fn key to' or 'Press Globe key to' option in Keyboard settings may change automatically" (model-dependent). For example, the Fn-twice dictation shortcut switches it to Start Dictation. — [Apple Support: Keyboard settings (macOS 26)](https://support.apple.com/guide/mac-help/mh40584/26/mac) [verified]

**How other dictation apps handle Globe**
- Wispr Flow's macOS troubleshooting says to set the Globe-key option to "Do Nothing", and says Fn on external or Microsoft keyboards is not recognized. — [Wispr Flow docs: shortcuts](https://docs.wisprflow.ai/troubleshooting/shortcuts); [Wispr Flow docs: keyboards](https://docs.wisprflow.ai/customize/keyboards) [inferred: from a search-result summary; the shortcuts page returned 404 when fetched, so not quoted]
- OpenWhispr: "On macOS the Globe key is handled by a small listener bundled with the app rather than by the normal shortcut system." — [OpenWhispr hotkeys doc](https://docs.openwhispr.com/help/dictation/hotkeys.md) [verified]

**Keycode 179 and synthetic Globe events**
- A Keyboard Maestro forum user sends the Globe action with AppleScript `tell application "System Events" to key code 179` ("I _think_ the key code is the same across localisations"). The KM developer is relayed as saying Apple's public APIs prohibit using Globe as a modifier. — [KM forum: Send Globe key action](https://forum.keyboardmaestro.com/t/send-globe-key-action/38681) [verified as a user post; the triggered action is unspecified]
- A developer reports that a synthetic `.maskSecondaryFn` does not match the hardware Fn HID usage, so simulated Fn+arrow fails (FB15532267). — [Forums 766200](https://developer.apple.com/forums/thread/766200) [inferred: search-result summary, not fetched]

### Inferences
- **Hold vs double-tap state machine.** Watch only FlagsChanged with keycode 63, and use the SecondaryFn bit on that event to decide down or up. Don't infer Fn from the SecondaryFn bit on KeyDown, because arrow and F-keys and the 0xB0 dictation key also set it.
  1. On Fn down, record t0 and start audio capture at once (pre-roll), so first words aren't lost. Show the overlay only after about 150–250 ms.
  2. If any other KeyDown arrives while Fn is held (Fn+F-key, Fn+arrow, Fn+E), abort. The user is using Fn as a modifier, so discard the pre-roll.
  3. On Fn up, a hold longer than the threshold means push-to-talk: stop and transcribe.
  4. A short press followed by a second Fn down within about 300–400 ms means double-tap: latch hands-free mode until the next Fn tap or Esc.

  [inferred: design derived from the header semantics and handy-keys' modifier-only/abort logic; the thresholds are typical UX values, not sourced]
- **Suppressing the Globe action.** The best evidence (the handy-keys comment and the KM key code 179) suggests the configured Globe action shows up in the session tap as a KeyDown/KeyUp with a special keycode, probably 179 (0xB3). An app could therefore try to swallow three things while Fn is its hotkey:
  - the keycode-63 FlagsChanged;
  - any KeyDown/KeyUp with keycode 179;
  - 0xB0, if you also bind the dictation key.

  Treat this as best-effort and test it on 14, 15, 26 and 27. The production-grade mitigation is the one Wispr Flow uses:
  1. Read `AppleFnUsageType` via `CFPreferencesCopyAppValue(CFSTR("AppleFnUsageType"), CFSTR("com.apple.HIToolbox"))`.
  2. If it is not 0, or is unset, show an onboarding card with the deep link `x-apple.systempreferences:com.apple.Keyboard-Settings.extension` and the instruction "Press 🌐 key to → Do Nothing".
  3. Re-check on every app activation, because Apple flips it automatically when the user picks a Dictation shortcut.

  [inferred: no primary source confirms the suppression; the Keyboard bundle ID was verified locally]
- **Don't write `AppleFnUsageType` yourself.** Both references say a restart is required, and writing another app's preference domain is unsupported. Guide the user instead. [inferred]
- **"Start Dictation" collides with double-tap.** With `AppleFnUsageType = 3`, Apple Dictation starts on Fn double-press, which conflicts directly with a double-tap gesture. [inferred from the macos-defaults description]
- **Esc during dictation.** Keep KeyDown and KeyUp in the same active tap. While recording, swallow keycode 53 (`kVK_Escape`) by returning NULL, so the focused app doesn't also get Esc, and cancel. Swallow the matching KeyUp too (handy-keys' `PressBlocking` keeps down and up consistent). Pass Esc through when not recording. A listen-only tap cannot do this. [inferred from the header's "active filter … discard an event" and handy-keys behavior]
- **Ignore your own synthetic events.** Tag them with `kCGEventSourceUserData` (enigo already sets `EventSourceUserData`). Otherwise your own Cmd+V or typed text is seen by your own tap and can corrupt modifier tracking (see Q7). [inferred from enigo and handy-keys `posted_by_this_process`]
- **Rust building blocks.**
  - `objc2-core-graphics` style APIs (`CGEvent::tap_create`, `CGEvent::tap_enable`), as handy-keys appears to use.
  - Or raw FFI, as in the rustdesk-org `rdev` fork, which declares `CGEventTapCreate`/`CGEventTapEnable` in `common.rs`.
  - Or depend on `handy-keys` (crates.io 0.3.5) directly.
  - Note that `rdev` listen.rs uses `ListenOnly` and grab.rs uses `Default`.

  [inferred: handy-keys' API names match objc2-core-graphics; the rdev details are verified in [rdev common.rs](https://github.com/rustdesk-org/rdev/blob/master/src/macos/common.rs), [grab.rs](https://github.com/rustdesk-org/rdev/blob/master/src/macos/grab.rs) and [listen.rs](https://github.com/rustdesk-org/rdev/blob/master/src/macos/listen.rs)]

### Gaps
- **Suppression of the emoji picker or input-source switch is unproven.** No Apple doc or reproducible test showed that returning NULL for the Fn FlagsChanged (or for a keycode-179 KeyDown) prevents either on macOS 14, 15, 26 or 27. This needs a hands-on test matrix.
- **Keycode 179 rests on one anecdotal forum post.** No Apple header defines 0xB3.
- **I did not check whether Fn FlagsChanged events still reach a tap while Secure Event Input is on.** TN2150 covers "keyboard events" generally (see Q4).
- **I found no source on whether macOS 26 or 27 changed Globe handling** (for example, new Globe shortcuts). The release notes I read had no keyboard or Globe entries.
- **The Wispr Flow guidance is not quoted verbatim**, because the fetch returned 404.

---

## Q3. What is the most reliable insertion method across apps, and what fallbacks are standard?

### Takeaway
**The de-facto standard is clipboard plus a synthetic Cmd+V, with save/restore.** Handy's default on macOS works this way, as does Maccy's paste. Get these details right:
- serialize pastes;
- use a layout-aware V keycode;
- mark the transient data with nspasteboard.org types;
- wait about 50–100 ms before sending the keystroke, and a few hundred ms before restoring.

**AX `kAXSelectedTextAttribute` writes** are a clean alternative in native Cocoa fields, but unreliable in Chromium and Electron.

**`CGEventKeyboardSetUnicodeString` typing** is the paste-blocked fallback. It is limited to 20 UTF-16 units per event, and some frameworks ignore it.

**Watch the macOS 15.4+ pasteboard privacy alert.** Reading the clipboard to restore it is a programmatic read, and Apple removed the developer-preview switch in 27.2. Enforcement status in 27.x is unclear.

### Cited Findings

**Handy's paste flow**
- The flow is: save the current clipboard text (and an image only if there is no text), write the transcript, sleep `paste_delay_ms`, send the paste combo, sleep `paste_delay_after_ms`, then restore or clear. A comment explains why pastes are serialized: "overlapping ones would restore each other's transcript". — [Handy clipboard.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs) [verified]
- `default_paste_delay_ms() = 60`. On Linux `paste_delay_after_ms` defaults to 500, because "apps fetch the pasted text from Handy only when they handle the key, so restoring the old clipboard too soon pastes the old content (#502)". — [Handy settings.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/settings.rs) [verified]
- The `PasteMethod` variants are `CtrlV` (the macOS and Windows default; Meta+V on macOS), `Direct`, `CtrlShiftV`, `ShiftInsert` and `ExternalScript`. `ClipboardHandling` is `DontModify` or `CopyToClipboard`. — [Handy settings.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/settings.rs) [verified]
- Handy picks the V keycode by layout. It "Resolves the physical key that macOS interprets as `v` while Command is held… non-Latin layouts commonly map Cmd shortcuts to their ANSI equivalents, while standard Dvorak does not". It uses `TISCopyCurrentKeyboardLayoutInputSource` and `UCKeyTranslate`, falls back to `ANSI_V_KEYCODE = 9`, and notes "TIS APIs must run on the main thread". — [Handy input.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/input.rs) [verified]
- Handy's clipboard.rs contains no nspasteboard.org markers: a grep for `Transient|Concealed|nspasteboard` found nothing. Its transcripts therefore look like normal copies to clipboard managers. — [Handy clipboard.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs) [verified by grep]

**Maccy's paste and ignore rules**
- Maccy creates `CGEventSource(stateID: .combinedSessionState)` and calls `setLocalEventsFilterDuringSuppressionState([.permitLocalMouseEvents, .permitSystemDefinedEvents], state: .eventSuppressionStateSuppressionInterval)` ("Disable local keyboard events while pasting"). It then posts V down and up with the Command flag to `.cgSessionEventTap`. It special-cases layouts like "Dvorak - QWERTY ⌘" ([issue #482](https://github.com/p0deje/Maccy/issues/482)). — [Maccy Clipboard.swift](https://github.com/p0deje/Maccy/blob/master/Maccy/Clipboard.swift) [verified]
- Maccy ignores pasteboard changes that carry `.autoGenerated`, `.concealed` or `.transient`, and uses `NSWorkspace.shared.frontmostApplication` as the source app. — [Maccy Clipboard.swift](https://github.com/p0deje/Maccy/blob/master/Maccy/Clipboard.swift) [verified]

**nspasteboard.org markers**
- `org.nspasteboard.TransientType`: "The pasteboard will either be restored to previous content, or the current content will be replaced within seconds." — [nspasteboard.org](http://nspasteboard.org/) [verified]
- `org.nspasteboard.ConcealedType`: confidential content. — [nspasteboard.org](http://nspasteboard.org/) [verified]
- `org.nspasteboard.AutoGeneratedType`: content placed without a user Copy action, usually paired with Transient. — [nspasteboard.org](http://nspasteboard.org/) [verified]
- `org.nspasteboard.source`: the source app's bundle ID as UTF-8. — [nspasteboard.org](http://nspasteboard.org/) [verified]
- Clipboard managers should not record Transient items. The site also lists legacy markers such as `de.petermaurer.TransientPasteboardType` and `com.agilebits.onepassword`. — [nspasteboard.org](http://nspasteboard.org/) [verified]
- On macOS 26.0 beta, a developer found that declaring `org.nspasteboard.ConcealedType` and `TransientType` kept an item out of Spotlight's new Clipboard History. Removing them made it appear. No Apple engineer answered. — [Forums 794798](https://developer.apple.com/forums/thread/794798) [verified as a developer report]

**Pasteboard privacy behavior**
- Apple (via Jeff Nadeau, quoted by Michael Tsai) said the alert appears when an app "programmatically reads the general pasteboard" and the access "wasn't a result of someone's input on a UI element that the system considers paste-related". The new `detect…` methods on `NSPasteboard` and `NSPasteboardItem` let apps "examine the kinds of data on the pasteboard without actually reading them". In the same post, Felix Schwarz found the feature absent in macOS 26 unless enabled manually. — [mjtsai.com: Pasteboard Privacy Preview in macOS 15.4](https://mjtsai.com/blog/2025/05/12/pasteboard-privacy-preview-in-macos-15-4) [verified: secondary quoting of Apple plus developer reports]
- The detect methods exist in the 27.2 SDK: `detectPatternsForPatterns:`, `detectValuesForPatterns:` and `detectMetadataForTypes:`. — [NSPasteboard.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSPasteboard.h) [verified]
- macOS 27.2 removed the `EnablePasteboardPrivacyDeveloperPreview` default, and the `Privacy_Pasteboard` anchor exists in 27.2.1's Settings. — [macOS 27.2 release notes](https://developer.apple.com/documentation/macos-release-notes/macos-27_2-release-notes); [local: SecurityPrivacyExtension.appex](file:///System/Library/ExtensionKit/Extensions/SecurityPrivacyExtension.appex) [verified]

**Typing with CGEventKeyboardSetUnicodeString**
- The header says frameworks may ignore it: "application frameworks may ignore the Unicode string in a keyboard event and do their own translation based on the virtual keycode and perceived event state." — [CGEvent.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEvent.h) [verified]
- enigo (0.6.x, used by Handy) works around two limits: "The CGEventKeyboardSetUnicodeString function … truncates strings down to 20 characters", so it uses `chunks(text, 20)`; and `set_string` "silently fails if the chunk starts with a newline character", so it special-cases chunks that start with `\t`, `\r` or `\n`. enigo stamps posted events with `CGEventField::EventSourceUserData`, and uses `CGEventSourceStateID::Private` or `CombinedSessionState`. — [enigo macos_impl.rs](https://github.com/enigo-rs/enigo/blob/main/src/macos/macos_impl.rs) [verified]

**AX insertion and why it breaks in web content**
- `kAXSelectedTextAttribute` is `"AXSelectedText"`. Setting it replaces the selection, or inserts at the caret when the selection is empty. `AXUIElementIsAttributeSettable` exists to probe writability. — [AXAttributeConstants.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXAttributeConstants.h); [AXUIElement.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXUIElement.h) [verified constants; the insert-at-caret semantics are inferred from common AX usage]
- Electron apps expose their accessibility tree only when assistive tech is detected. Third-party tools can force it by setting `AXManualAccessibility` on the app element. — [Electron accessibility docs](https://www.electronjs.org/docs/latest/tutorial/accessibility) [verified]
- Chromium-based apps key off `AXEnhancedUserInterface`. — [Forums 659755](https://developer.apple.com/forums/thread/659755) [inferred: search-result summary, not fetched]
- WebKit has reported bugs where contenteditable nodes return wrong `AXSelectedText*` values. — [WebKit bug 20997](https://bugs.webkit.org/show_bug.cgi?id=20997) [inferred: search-result summary, not fetched]
- A developer got `kAXErrorCannotComplete` reading Chrome even with Accessibility granted. — [Forums 740000](https://developer.apple.com/forums/thread/740000) [inferred: search-result summary, not fetched]

### Inferences
- **Recommended insertion pipeline (most to least reliable):**
  1. Check the focused element through AX (see Q4). Abort if its subrole is `AXSecureTextField` or `IsSecureEventInputEnabled()` is true.
  2. **Paste path, the default.**
     - Snapshot the general pasteboard (see the privacy caveat below).
     - Write the transcript as `public.utf8-plain-text` plus empty-data markers `org.nspasteboard.TransientType`, `org.nspasteboard.AutoGeneratedType` and `org.nspasteboard.source` = your bundle ID.
     - Wait about 50–80 ms. Post Cmd+V from a `kCGEventSourceStateCombinedSessionState` source with the local-events suppression filter, explicit `kCGEventFlagMaskCommand` flags only (so a still-held Fn or Option doesn't leak in), a layout-resolved V keycode, and a `kCGEventSourceUserData` tag.
     - Wait about 200–500 ms, then restore only if `changeCount` still equals the value you wrote. Otherwise the user or the target app has changed the clipboard, so don't clobber it.
  3. **AX path**, an opt-in or per-app allowlist for native AppKit apps: set `kAXSelectedTextAttribute`, then verify by re-reading `kAXValueAttribute` or the selected range. If nothing changed, fall back to paste.
  4. **Typing path**, used for apps that block paste or when the user disables clipboard use: enigo `text()`, or your own 20-unit chunks, with handling for newline-led chunks.

  [inferred: synthesized from Handy, Maccy, enigo and the header semantics]
- **Which methods break where:**
  - Paste breaks when the target fetches clipboard data lazily and you restore too early. Handy documents this on Linux, and Electron or remote-desktop apps likely behave similarly.
  - Paste breaks on non-QWERTY layouts with naive keycode 9.
  - Clipboard managers record un-marked transcripts.
  - AX writes are largely ineffective in Chromium/Electron web content (no tree, or contenteditable quirks).
  - Unicode typing is ignored by apps that translate keycodes themselves (per the header), and is slow and prone to interleaving with the user's own keystrokes on long text.

  [inferred: specific apps such as JetBrains, Office and terminals are not confirmed by primary sources, see Gaps]
- **Pasteboard privacy risk to save/restore.** If enforced, the dictation app's own read of the general pasteboard to snapshot it is a programmatic read and could raise "Paste from Other Apps" alerts. The target app's read caused by your synthetic Cmd+V is probably treated as "user originated and paste related", but that is not confirmed for synthetic events. Mitigations:
  - offer "don't restore clipboard" (Handy's `ClipboardHandling` already allows this);
  - check `NSPasteboard.general.accessBehavior` and skip the snapshot when it is `AlwaysDeny`;
  - prefer the AX path in native apps.

  [inferred]
- **Restore the full clipboard, not just text.** Restoring only plain text, as Handy does (text, or an image only if there is no text), silently drops rich text, files and multi-item clipboards. Snapshot all `NSPasteboardItem` types and data instead. This conflicts with privacy minimization, so it is a design decision. [inferred from Handy's comment and the NSPasteboard model]

### Gaps
- **App-specific behavior is unverified.** I found no primary sources for JetBrains/Java (AX exposure, paste timing), Microsoft Office, Terminal or iTerm2, or specific Electron apps (Slack, VS Code, Notion) for each method. This needs a test matrix.
- **I could not confirm which NSPasteboard calls trigger the 15.4+ alert** (`types`, `changeCount`, `stringForType:`), or whether the alert is enforced by default on macOS 27.0–27.2.
- **Default `paste_delay_after_ms` on macOS in Handy is unknown.** Only the Linux value (500 ms) was read; a migration check suggests the old default was 60 ms everywhere.
- **I did not check whether `arboard` (used by Handy) can write custom marker types.** Verify in the arboard docs, or write the pasteboard with `objc2-app-kit` directly.

---

## Q4. How do you read focused-field context via AX, detect "no editable field", and handle secure input and password fields?

### Takeaway
Get `kAXFocusedUIElementAttribute` from `AXUIElementCreateSystemWide()`, then read role, subrole, value, selected range and windowed text (`kAXStringForRangeParameterizedAttribute`) with a short messaging timeout, off the main thread.

**Never read or type into anything with subrole `AXSecureTextField`.** Also back off whenever `IsSecureEventInputEnabled()` is true: it reports secure input by any process, and while it is on, event taps don't get keyboard events.

Chromium/Electron need `AXEnhancedUserInterface` / `AXManualAccessibility` set before they expose usable text, with side effects. Get the frontmost app from `NSWorkspace.frontmostApplication`.

### Cited Findings

**AX attributes and roles**
- All of these constants exist in the 27.2 SDK:
  - Attributes: `kAXFocusedUIElementAttribute` ("AXFocusedUIElement"), `kAXFocusedApplicationAttribute`, `kAXValueAttribute`, `kAXSelectedTextAttribute`, `kAXSelectedTextRangeAttribute`, `kAXNumberOfCharactersAttribute`, `kAXInsertionPointLineNumberAttribute`.
  - Parameterized attributes: `kAXStringForRangeParameterizedAttribute` ("AXStringForRange") and `kAXBoundsForRangeParameterizedAttribute`.
  - Roles: `kAXTextFieldRole`, `kAXComboBoxRole`.
  - Subroles: `kAXSecureTextFieldSubrole` ("AXSecureTextField"), `kAXSearchFieldSubrole`.
  - Web: `kAXEditableAncestorAttribute` (AXWebConstants.h).

  — [AXAttributeConstants.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXAttributeConstants.h); [AXRoleConstants.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXRoleConstants.h); [AXWebConstants.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXWebConstants.h) [verified]

**Messaging timeout and errors**
- `AXUIElementSetMessagingTimeout`: "Pass the system-wide accessibility object … if you want to set the timeout globally for this process. Setting the timeout on another accessibility object sets it only for that object". Setting 0 on the system-wide object "resets the global timeout to its default value". — [AXUIElement.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXUIElement.h) [verified]
- `kAXErrorCannotComplete` is described as "messaging has failed in some way or the application has not yet responded". The header suggests retrying or raising the timeout. — same header [verified]
- Error values: `kAXErrorCannotComplete = -25204`, `kAXErrorAttributeUnsupported = -25205`, `kAXErrorNotImplemented = -25208`, `kAXErrorAPIDisabled = -25211`, `kAXErrorNoValue = -25212`. — [AXError.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Headers/AXError.h) [verified]

**Secure Event Input**
- `IsSecureEventInputEnabled()` "returns whether secure event input is enabled by any process, not just the current process". `EnableSecureEventInput` is reference-counted. — [CarbonEventsCore.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/Carbon.framework/Frameworks/HIToolbox.framework/Headers/CarbonEventsCore.h) [verified]
- TN2150 says Apple's fix was "to stop passing keyboard events to any intercept process whenever any process has enabled secure event input, whether that process is in the foreground or background". "Installing a CoreGraphics event tap" is listed as an intercept technique, and apps should "never enable secure event input for general text input". — [TN2150: Using Secure Event Input Fairly](https://developer.apple.com/library/archive/technotes/tn2150/_index.html) [verified]

**Chromium, Electron and side effects**
- Electron docs: assistive tech can set `AXManualAccessibility` on the app's AX element to turn on Electron's accessibility. `app.setAccessibilitySupportEnabled` is the in-app equivalent, and system assistive utilities override it. — [Electron accessibility](https://www.electronjs.org/docs/latest/tutorial/accessibility) [verified]
- Setting `AXEnhancedUserInterface` reportedly breaks window managers such as Magnet. Many non-AppKit apps wait for it before building their accessibility. — [accessibility-dev list, Sep 2020](https://lists.apple.com/archives/accessibility-dev/2020/Sep/msg00007.html); [Hammerspoon #3224](https://github.com/Hammerspoon/hammerspoon/issues/3224) [inferred: search-result summary, not fetched]

**Frontmost app**
- `NSWorkspace.frontmostApplication` (macOS 10.7+) and `NSWorkspaceDidActivateApplicationNotification`. — [NSWorkspace.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSWorkspace.h); [NSWorkspace](https://developer.apple.com/documentation/appkit/nsworkspace) [verified]

### Inferences
- **Context read** (worker thread, timeout about 0.2–0.5 s per call):
  1. `sys = AXUIElementCreateSystemWide()`, then `AXUIElementSetMessagingTimeout(sys, 0.3)`.
  2. Get `focused = sys[AXFocusedUIElement]`.
  3. If `focused` is NULL, or `kAXErrorCannotComplete`/`NoValue`, there is no known editable field.
  4. Read `role`/`subrole`. If subrole is `AXSecureTextField`, stop: no context read, no insertion.
  5. Read `AXSelectedTextRange` (an AXValue `CFRange`). For large documents, pull a window, such as the 1,000 characters before the caret, with `AXStringForRange` instead of reading the whole `AXValue`.
  6. Read `AXSelectedText` for the "rewrite selection" commands.
  7. Optionally use `AXBoundsForRange` on the caret range to place the overlay near the cursor.

  [inferred]
- **"Is there an editable field?" heuristic:** role ∈ {AXTextField, AXTextArea, AXComboBox}, or subrole is AXSearchField, or `AXUIElementIsAttributeSettable(kAXValueAttribute)` is true, or `AXEditableAncestor` is present for web content. If unknown (for example, Electron without the tree), don't block the paste; just paste. If AX positively reports a non-editable element, fall back to copying to the clipboard plus a "copied, press ⌘V" notice. [inferred]
- **Chromium and Electron.** Set `AXManualAccessibility = true` (Electron) and/or `AXEnhancedUserInterface = true` (Chrome) on the app element. Do it once per app session, only when context is needed, because of the window-manager side effects. [inferred]
- **Secure input.** Check `IsSecureEventInputEnabled()` when Fn goes down. If true, show "Secure input is active (password field or Terminal Secure Keyboard Entry)". While it is on, your tap may not see Esc or other keys (TN2150), so don't rely on keyboard-driven cancel during that window. [inferred]
- **Threading.** Do AX calls on a dedicated worker thread, not the tap thread (tap callbacks must return fast; see Q7) and not the Tauri main thread. [inferred]

### Gaps
- **The default AX messaging timeout value** is not stated in the header.
- **Java (JetBrains) and Microsoft Office AX behavior for `AXSelectedText` and `AXStringForRange`** were not checked against primary sources.
- **Whether FlagsChanged (Fn) events reach taps under Secure Event Input** is unknown; TN2150 says only "keyboard events".

---

## Q5. How do you show a floating overlay that never steals focus (including over full-screen apps) from Tauri v2, and run as a menu-bar accessory app?

### Takeaway
**Make the overlay a real `NSPanel`** with `NSWindowStyleMaskNonactivatingPanel`, `canBecomeKeyWindow = NO` and `floatingPanel = YES`.
- **Level:** Status or higher.
- **collectionBehavior:** `canJoinAllSpaces | fullScreenAuxiliary`, plus `ignoresCycle`/`stationary` as desired. On macOS 13+, consider `canJoinAllApplications`, which Apple documents for "floating windows and system overlays".
- **Showing:** use `orderFrontRegardless`, never `makeKeyAndOrderFront`.
- **Click-through:** `setIgnoresMouseEvents` / Tauri `set_ignore_cursor_events(true)`.

In Tauri v2 the proven path is `tauri-nspanel`, as Handy does. The README now advertises crates.io `"2.1"`; Handy pins git branch `v2.1`. Add `WebviewWindowBuilder.focusable(false).focused(false)`, and run the app with `ActivationPolicy::Accessory` plus a `TrayIconBuilder` tray.

### Cited Findings

**AppKit primitives**
- `NSWindowStyleMaskNonactivatingPanel = 1 << 7`: "Specifies that a panel that does not activate the owning application. Only applicable for NSPanel (or a subclass thereof)." NSPanel has `floatingPanel`, `becomesKeyOnlyIfNeeded` and `worksWhenModal`. — [NSWindow.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSWindow.h); [NSPanel.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSPanel.h); [NSPanel](https://developer.apple.com/documentation/appkit/nspanel) [verified]
- `canBecomeKeyWindow` and `canBecomeMainWindow` are readonly, so you override them in a subclass. `orderFrontRegardless`, `ignoresMouseEvents` and `hidesOnDeactivate` are on NSWindow. — [NSWindow.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSWindow.h); [NSWindow](https://developer.apple.com/documentation/appkit/nswindow) [verified]
- Collection behavior bits and rules:
  - Bits: `CanJoinAllSpaces = 1<<0`, `MoveToActiveSpace = 1<<1`, `Managed = 1<<2`, `Transient = 1<<3`, `Stationary = 1<<4`, `ParticipatesInCycle = 1<<5`, `IgnoresCycle = 1<<6`, `FullScreenPrimary = 1<<7`, `FullScreenAuxiliary = 1<<8`, `FullScreenNone = 1<<9`, and on macOS 13+ `Primary = 1<<16`, `Auxiliary = 1<<17`, `CanJoinAllApplications = 1<<18`.
  - Rules: specify at most one of Managed, Transient or Stationary. `IgnoresCycle` is the "Default behavior if `windowLevel != NSNormalWindowLevel`". `FullScreenAuxiliary`: "Windows with this collection behavior can be shown with the fullscreen window."
  - `CanJoinAllApplications`: "Marks a window as able to join all applications, allowing it to join other apps' sets and full screen spaces when eligible. This collection behavior should commonly be used for floating windows and system overlays." Use at most one of Primary, Auxiliary or CanJoinAllApplications.

  — [NSWindow.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSWindow.h) [verified]
- Levels available: `NSFloatingWindowLevel`, `NSMainMenuWindowLevel`, `NSStatusWindowLevel`, `NSPopUpMenuWindowLevel` and `NSScreenSaverWindowLevel`. — [NSWindow.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSWindow.h) [verified]

**Handy's overlay**
- Handy declares `tauri_panel! { panel!(RecordingOverlayPanel { config: { can_become_key_window: false, is_floating_panel: true } }) }`. It then builds with `PanelBuilder::<_, RecordingOverlayPanel>::new(app, "recording_overlay")`, chaining:
  - `.level(PanelLevel::Status)`, `.has_shadow(false)`, `.transparent(true)`, `.no_activate(true)`;
  - `.style_mask(StyleMask::empty().borderless().nonactivating_panel())`;
  - `.with_window(|w| w.decorations(false).transparent(true).focusable(false))`;
  - `.collection_behavior(CollectionBehavior::new().can_join_all_spaces().full_screen_auxiliary())`;
  - and finally `panel.hide()` until needed.

  Comment: "PanelBuilder creates a Tauri window then converts it to NSPanel. The window remains registered, so get_webview_window() still works." — [Handy overlay.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/overlay.rs) [verified]
- Handy's non-panel path uses `WebviewWindowBuilder` with `.accept_first_mouse(true)`, `.always_on_top(true)`, `.skip_taskbar(true)`, `.transparent(true)`, `.focusable(false)` and `.focused(false)`. Its z-order helper `force_overlay_topmost` is `#[cfg(target_os = "windows")]` and uses Win32 ("more reliable than Tauri's set_always_on_top which can be overridden"). On macOS the NSPanel level does that job. Mic levels reach the overlay through `app_handle.emit_to("recording_overlay", "mic-level", levels)`. — [Handy overlay.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/overlay.rs) [verified]
- Handy's dependencies are `tauri-nspanel = { git = "https://github.com/ahkohd/tauri-nspanel", branch = "v2.1" }`, `objc2 = "0.6"`, `objc2-foundation = "0.3"`, `objc2-app-kit = "0.3"` and `tauri = "2.11.5"`. tauri.conf has `"macOSPrivateApi": true` and `"minimumSystemVersion": "10.15"`. — [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml); [tauri.conf.json](https://github.com/cjpais/Handy/blob/main/src-tauri/tauri.conf.json) [verified]

**tauri-nspanel status**
- README install: `tauri-nspanel = "2.1"`, or the git `branch = "v2.1"`, which "follows the latest commit on the branch rather than a published crates.io release". Features: "Create panels with PanelBuilder API or convert existing windows", mouse tracking, "Explicit main-thread handling for AppKit panel operations". The showcase includes Handy, Vibe, Openless and screenpipe. — [tauri-nspanel README (v2.1)](https://github.com/ahkohd/tauri-nspanel/blob/v2.1/README.md) [verified]
- Its Cargo.toml has `version = "2.1.1"`, `publish = ["crates-io"]`, `tauri = { version = "2.8.5", features = ["macos-private-api"] }`, `objc2 = "0.6.1"` and `objc2-app-kit = "0.3.1"`. — [tauri-nspanel Cargo.toml (v2.1)](https://github.com/ahkohd/tauri-nspanel/blob/v2.1/Cargo.toml) [verified]

**Tauri APIs (dev branch, version 2.13.0)**
- `WebviewWindowBuilder::focusable` ("Whether the window will be focusable or not."), `focused` ("Whether the window will be initially focused or not."), `visible_on_all_workspaces`, `always_on_top`, `accept_first_mouse`, `transparent` and `content_protected`. — [webview_window.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/src/webview/webview_window.rs) [verified]
- `WebviewWindow::set_ignore_cursor_events(bool)`, `set_focusable(bool)`, `ns_window() -> crate::Result<*mut std::ffi::c_void>`, `ns_view()` and `run_on_main_thread`. `set_focusable` caveat: "macOS: If the window is already focused, it is not possible to unfocus it after calling `set_focusable(false)`". — [webview_window.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/src/webview/webview_window.rs) [verified]
- Tauri config: `macOSPrivateApi` "Enables the transparent background API and sets the `fullScreenEnabled` preference to `true`. No-op in Tauri 2.12.1+ because the APIs are always enabled now." — [tauri-utils config.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-utils/src/config.rs) [verified]

**Accessory policy and tray**
- `AppHandle::set_activation_policy(ActivationPolicy::Accessory)` is shown in the docs inside `.setup`. `set_dock_visibility(false)` exists too, both macOS-only. — [tauri app.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/src/app.rs) [verified]
- `NSApplicationActivationPolicyAccessory` exists. — [NSRunningApplication.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/AppKit.framework/Headers/NSRunningApplication.h) [verified]
- The tray is behind the `tray-icon` cargo feature (`tray-icon = "0.27"`). `TrayIconBuilder` has `icon_as_template`, `show_menu_on_left_click`, `on_menu_event` and `on_tray_icon_event`. — [tauri Cargo.toml](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/Cargo.toml); [tray/mod.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/src/tray/mod.rs) [verified]
- VoiceInk ships `LSUIElement = false`, so it keeps its Dock icon. — [VoiceInk Info.plist](https://github.com/Beingpax/VoiceInk/blob/main/VoiceInk/Info.plist) [verified]

### Inferences
- **Recipe A (recommended): tauri-nspanel.**
  1. Add the dependency. Use `tauri-nspanel = "2.1"`, or pin the git branch as Handy does if you need unreleased fixes. Call `.plugin(tauri_nspanel::init())`.
  2. Declare the panel class with `can_become_key_window: false` and `is_floating_panel: true`.
  3. Build with: `PanelLevel::Status`; `StyleMask::empty().borderless().nonactivating_panel()`; `CollectionBehavior::new().can_join_all_spaces().full_screen_auxiliary()` (optionally `.stationary().ignores_cycle()`, if the builder exposes them); `.no_activate(true)`; `.with_window(|w| w.focusable(false).transparent(true).decorations(false))`.
  4. Create it hidden at startup.
  5. Show and hide on Fn events from the main thread (`app.run_on_main_thread`), using the panel's own show (order-front without key). Don't use `set_focus`.
  6. Call `set_ignore_cursor_events(true)` while it is purely a status HUD. Flip it to false only while it shows clickable controls.

  [inferred from Handy plus the AppKit header semantics]
- **Recipe B (DIY with objc2).** `let ns: *mut AnyObject = window.ns_window()? as _;`, then on the main thread, through `objc2-app-kit` `NSWindow`, call `setLevel(NSStatusWindowLevel)`, `setCollectionBehavior(CanJoinAllSpaces | FullScreenAuxiliary | Stationary | IgnoresCycle)`, `setIgnoresMouseEvents(true)`, `setHidesOnDeactivate(false)` and `orderFrontRegardless()`.
  - Limitation: a Tauri window is an NSWindow, not an NSPanel, and the non-activating style mask only works on NSPanel (per the header). A click on it would activate your app unless `ignoresMouseEvents` is on.
  - Converting the class at runtime (`object_setClass`) is what tauri-nspanel encapsulates. Don't hand-roll it.

  [inferred]
- **Over full-screen apps.** Combine `FullScreenAuxiliary` with `CanJoinAllSpaces`, or on macOS 13+ consider `CanJoinAllApplications` (Apple documents it for "floating windows and system overlays"), with Accessory activation policy. Verify on macOS 26 and 27 in a full-screen Space, Stage Manager, and with multiple displays. [inferred: Handy's flags are verified; full-screen behavior on 26/27 is not tested here]
- **No Dock icon.** Set `LSUIElement = true` in the bundled Info.plist (Tauri merges a project Info.plist), so there is no Dock flash at launch. Or call `set_activation_policy(Accessory)` in `setup`. When opening a Settings window from the tray, temporarily switch to `Regular` (or call `set_dock_visibility(true)`) so it can take focus, then switch back on close. [inferred]
- **Tray.** Enable the `tauri = { features = ["tray-icon"] }` feature and use `TrayIconBuilder::new().icon(template_png).icon_as_template(true).menu(&menu).show_menu_on_left_click(true)`. Template icons adapt to light and dark menu bars. [inferred from the verified API names]

### Gaps
- **The latest tauri-nspanel version on crates.io is not directly confirmed**, because the crates.io API was unreachable. The README and Cargo.toml (`publish = ["crates-io"]`, 2.1.1) imply 2.1.x is published.
- **I did not determine which Tauri 2.x release first added `WebviewWindowBuilder::focusable`.** It exists in 2.11.5 (Handy uses it) and on dev 2.13.0.
- **I did not test full-screen-Space behavior on macOS 26 or 27** for Status-level panels with and without `CanJoinAllApplications`.

---

## Q6. How should audio capture be implemented from Rust (cpal) on macOS?

### Takeaway
Open the default input device at its native config (typically 44.1 or 48 kHz f32; 24 kHz for AirPods in hands-free mode), downmix to mono, and resample to 16 kHz with `rubato` (as Handy does). Compute RMS or peak per buffer for the overlay meter.

Recent cpal (0.18.x, 2026) reports `StreamInvalidated` on any sample-rate change on macOS, and `DeviceChanged` only for default-output changes. So handle default-input changes yourself and rebuild the stream.

AirPods and other Bluetooth mics add wake-up latency, which drops first words, and switch the headset to a low-quality hands-free profile.

### Cited Findings

**cpal releases and CoreAudio behavior**
- cpal master's `Cargo.toml` is `version = "0.19.0"`, with an `[Unreleased]` changelog section. Dated releases: 0.18.2 (2026-08-16), 0.18.1 (2026-06-07), 0.18.0 (2026-06-06), 0.17.3 (2026-02-18; 0.17.2 yanked), 0.17.0 (2025-12-20). — [cpal CHANGELOG](https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md) [verified]
- In the 0.18.0 section:
  - "CoreAudio: Stream error callback now receives `ErrorKind::StreamInvalidated` on any sample rate change on macOS".
  - "receives `ErrorKind::DeviceChanged` when the system default output device changes".
  - "Fix default output streams silently stopping when the system default device is unplugged; they now reroute or report `ErrorKind::DeviceNotAvailable`".
  - "Timestamps now include device latency and safety offset".

  — [cpal CHANGELOG](https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md) [verified]
- 0.17.0 changes: "Default audio device detection to be lazy when building a stream"; "Configure device buffer to ensure predictable callback buffer sizes"; fixed "Unnecessary microphone permission requests when using output devices only". — [cpal CHANGELOG](https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md) [verified]
- In cpal's CoreAudio `device.rs`, only `AudioUnitMode::DefaultOutput` streams get a `DefaultOutputMonitor` ("Refresh the buffer depth whenever the default device reroutes automatically"). Other streams get a `DisconnectManager` ("An explicit device never reroutes"). — [cpal device.rs](https://github.com/RustAudio/cpal/blob/master/src/host/coreaudio/macos/device.rs) [verified]

**Handy and macOS fixes**
- Handy uses `handy-recorder = "0.1.1"` and `rubato = "5"` for capture and resampling, and streams `mic-level` arrays to the overlay webview. — [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml); [overlay.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/overlay.rs) [verified]
- macOS 27 release notes (AVFAudio, Resolved): "Fixed: AudioDSP might crash when audio device properties change. (163978549)" — [macOS 27 release notes](https://developer.apple.com/documentation/macos-release-notes/macos-27-release-notes) [verified]

**AirPods and Bluetooth mics**
- AirPods appear as their own input device and support only 24 kHz input. Apps that open at 44.1 or 48 kHz fail, and Godot fixed this by resampling input in real time. — [ChucK users list (Apr 2023)](https://lists.cs.princeton.edu/pipermail/chuck-users/2023-April/009051.html); [Godot #64583](https://github.com/godotengine/godot/issues/64583) [inferred: search-result summary, not fetched]
- Wispr Flow attributes "missing first words" mainly to wireless mics taking time to wake, and recommends built-in or wired mics. Its AirPods page warns AirPods can be slow to start and less accurate. — [Wispr Flow: Missing first words](https://docs.wisprflow.ai/articles/3566082841); [Wispr Flow: AirPods issues](https://docs.wisprflow.ai/articles/8533503284-knwon-audio-playback-airpod-issues-ios-macos) [inferred: search-result summary, not fetched]
- Activating the AirPods mic moves output from stereo (A2DP) to the hands-free profile, degrading playback. — [Apple Community 251965051](https://discussions.apple.com/thread/251965051) [inferred: user reports via search summary]

### Inferences
- **Pipeline.**
  - `host.default_input_device()` → `default_input_config()`. Don't request 16 kHz from the device; most Mac devices won't offer it.
  - Build an f32 stream with a callback that only copies into a lock-free ring buffer (rtrb or ringbuf) and updates an atomic peak/RMS. No allocation, locks or IPC in the callback.
  - On a worker thread: downmix to mono, then resample to 16 kHz with rubato. `SincFixedIn` or `FftFixedIn` both work; use FFT for throughput and sinc for quality. Feed the ASR in 16 kHz f32.
  - Emit meter values at about 20–30 Hz to the overlay with `emit_to`.

  [inferred]
- **Device changes.**
  - Treat `StreamInvalidated`, `DeviceNotAvailable` and `DeviceChanged` from the error callback as "rebuild the stream".
  - Separately, register a CoreAudio property listener for `kAudioHardwarePropertyDefaultInputDevice` (via `objc2-core-audio` or `coreaudio-sys`). The changelog only promises default-*output* change detection, and explicit-device streams "never reroute". On change, rebuild between utterances, or mid-utterance with a short gap.

  [inferred]
- **Latency and first words.** Start capture on Fn-down (before the hold threshold) and keep a 300–500 ms pre-roll ring. Optionally keep the input stream warm while the app is armed. That costs battery and shows the orange mic indicator constantly, so offer it as a setting. For Bluetooth inputs, detect the transport (cpal 0.19 unreleased: `DeviceDescription::interface_type()` now reports transport on CoreAudio) and warn about AirPods hands-free mode and latency. [inferred]

### Gaps
- **I have no measured AirPods mic switch latency** (seconds to first valid samples) from a primary source; reports are anecdotal.
- **I did not verify whether cpal 0.19 adds default-input-device change notifications.** The changelog wording covers output only.
- **The typical default input sample rate for built-in Mac mics** (44.1 vs 48 kHz) was not verified on 26 or 27.

---

## Q7. What are the known gotchas?

### Takeaway
The biggest traps:
- an event tap silently disabled by timeout (must be re-enabled from the callback);
- Accessibility revoked under a live active tap (can wedge system input until reboot);
- TCC grants lost on every rebuild for ad-hoc-signed builds;
- clipboard managers, including macOS 26+ Spotlight history, capturing un-marked transient transcripts;
- the 15.4+ pasteboard-read alert;
- layout-dependent Cmd+V;
- Secure Event Input blinding the tap;
- your own synthetic events feeding back into your tap.

### Cited Findings

**Tap disabled by timeout or user input**
- Out-of-band types `kCGEventTapDisabledByTimeout = 0xFFFFFFFE` and `kCGEventTapDisabledByUserInput = 0xFFFFFFFF` "are delivered to the event tap callback to notify it of unusual conditions that disable the event tap". — [CGEventTypes.h](file:///Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk/System/Library/Frameworks/CoreGraphics.framework/Headers/CGEventTypes.h) [verified]
- handy-keys re-enables with `CGEvent::tap_enable(tap, true)` inside the callback on those events. It clears per-press blocking decisions and reconciles modifiers ("Reconcile modifiers: we may have missed events while disabled") against `CGEventSource::flags_state(CombinedSessionState)`. A doc comment notes drift from "tap disabled by timeout, system interruptions like Mission Control or screen lock". Its earlier polling watchdog was removed in favor of event-driven recovery. — [handy-keys listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs) [verified]
- The rustdesk-org `rdev` fork only logs, and does not re-enable: "macOS event tap disabled by timeout; capture through this tap has stopped and pending key-up events may be lost". — [rdev common.rs](https://github.com/rustdesk-org/rdev/blob/master/src/macos/common.rs) [verified]

**Accessibility revoked under a live tap**
- With an active (`Default`) tap, removing the app from the Accessibility list left left and right clicks blocked until restart. `AXIsProcessTrusted()` kept returning `true` after removal. The `com.apple.accessibility.api` distributed notification fires on toggle-off but not on removal, and `CGPreflightPostEventAccess` doesn't update while running.
- The accepted workaround polls by creating a throwaway `kCGEventTapOptionDefault` tap and treating NULL as revoked. Quinn (DTS): "the best option there is to accept the quit and relaunch".

  — [Forums 735204](https://developer.apple.com/forums/thread/735204) [verified]

**Clipboard managers**
- Maccy honors the Transient, Concealed and AutoGenerated markers; Handy doesn't set them; the macOS 26.0 beta Spotlight Clipboard History appeared to honor Concealed plus Transient. — [Maccy Clipboard.swift](https://github.com/p0deje/Maccy/blob/master/Maccy/Clipboard.swift); [Handy clipboard.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs); [Forums 794798](https://developer.apple.com/forums/thread/794798) [verified]

**Developer and app-maker reports on pasteboard privacy**
- Clipboard-manager authors warned that once access is denied, "those apps are basically rendered useless". Apple's alert initially had no "always allow" option. — [mjtsai.com pasteboard privacy](https://mjtsai.com/blog/2025/05/12/pasteboard-privacy-preview-in-macos-15-4) [verified: developer reports]

**Main-thread and serialization requirements**
- Layout APIs: "TIS APIs must run on the main thread". Pastes must be serialized ("overlapping ones would restore each other's transcript"). — [Handy input.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/input.rs); [Handy clipboard.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs) [verified]

**Self-generated events**
- handy-keys: "Our own posted events (e.g. enigo typing with flags forced to zero) don't reflect what the user is holding; storing them would invert the FlagsChanged toggle below." It detects them with `posted_by_this_process`. — [handy-keys listener.rs](https://docs.rs/crate/handy-keys/latest/source/src/platform/macos/listener.rs) [verified]

**Secure Event Input**
- Secure Event Input stops keyboard events going to CG event taps while any process has it enabled. — [TN2150](https://developer.apple.com/library/archive/technotes/tn2150/_index.html) [verified]

**Input Monitoring registration**
- Use `IOHIDRequestAccess`. `CGRequestListenEventAccess` may not list the app. — [Forums 828052](https://developer.apple.com/forums/thread/828052) [verified]

**TCC and signing**
- macOS 27 blocks direct TCC database access. — [macOS 27 release notes](https://developer.apple.com/documentation/macos-release-notes/macos-27-release-notes) [verified]
- `tccutil reset <Service> <bundle-id>` resets one app's grant. — [Apple: Resetting access to protected resources in macOS](https://developer.apple.com/documentation/xcode/resetting-access-to-protected-resources-in-macos) [inferred: search-result summary, not fetched]

**Tauri and tauri-nspanel**
- Tauri `set_focusable(false)` cannot unfocus an already-focused window on macOS. — [webview_window.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri/src/webview/webview_window.rs) [verified]
- tauri-nspanel requires Tauri's `macos-private-api` feature. `macOSPrivateApi` itself is a no-op since Tauri 2.12.1 (always on). — [tauri-nspanel Cargo.toml](https://github.com/ahkohd/tauri-nspanel/blob/v2.1/Cargo.toml); [tauri-utils config.rs](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-utils/src/config.rs) [verified]

**Globe setting drift**
- Choosing a Dictation shortcut can silently change "Press 🌐 key to" (Q2). — [Apple Support mh40584](https://support.apple.com/guide/mac-help/mh40584/26/mac) [verified]

**Build environment**
- The Command Line Tools on the research machine include `MacOSX27.2.sdk`, `MacOSX27.sdk`, `MacOSX26.5.sdk` and `MacOSX26.sdk`. All header facts above can be re-checked locally without full Xcode. — [local SDK dir](file:///Library/Developer/CommandLineTools/SDKs/) [verified locally]

### Inferences
- **Tap hygiene.**
  - Keep the callback O(1): no AX calls, no locks held across IPC, no logging I/O. Hand events to a channel.
  - Re-enable on both disabled-event types and reconcile modifiers.
  - Also run a slow watchdog (about 5 s) that checks `CGEventTapIsEnabled` and re-creates the tap if needed. This belt-and-braces approach is not required by handy-keys.

  [inferred]
- **Revocation safety.**
  - Poll permission (try-create a throwaway tap) every few seconds while your active tap is live.
  - On NULL, immediately `CGEventTapEnable(tap, false)`, invalidate the mach port, and drop to a degraded mode.
  - Never keep an active tap alive after revocation.

  [inferred from Forums 735204]
- **Dev builds lose TCC grants on every rebuild if ad-hoc signed.** TCC identifies apps by code signature, and an ad-hoc signature changes every build. With only Command Line Tools, `codesign` is still available, so sign `tauri dev`/`tauri build` outputs with a stable Apple Development or Developer ID identity (set `APPLE_SIGNING_IDENTITY` / `bundle.macOS.signingIdentity`). Use `tccutil reset Accessibility <bundle-id>` when grants get stuck. [inferred: TCC behavior widely reported, not fetched from a primary source this session]
- **Clipboard hygiene.**
  - Always add the `TransientType` and `AutoGeneratedType` markers, plus `org.nspasteboard.source`.
  - Restore only if `changeCount` is unchanged since your write.
  - Never restore over a newer user copy.
  - Offer a "keep transcript on clipboard" option, since some users want it (Handy `CopyToClipboard`).

  [inferred]
- **Modifier leakage.** If Fn (or Option) is still physically down when you post Cmd+V, implicit flags from a combined-state source can turn it into Fn+Cmd+V or Opt+Cmd+V. Always set explicit flags on synthetic events, and/or wait for the Fn-up FlagsChanged before pasting. [inferred]

### Gaps
- **The exact timeout threshold that triggers `kCGEventTapDisabledByTimeout`** is not documented in the header or the sources I reviewed.
- **No primary-source measurements of paste timing** for apps that read the pasteboard lazily on macOS (Electron, Java), and so no evidence-based `paste_delay_after_ms` for macOS.
- **macOS 27.0–27.2 enforcement of pasteboard-read alerts is unconfirmed.** The developer default was removed in 27.2; whether that means "on by default" or "dropped" is not stated in the release notes I read.
