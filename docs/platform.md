# Platform layer

Everything that differs between macOS and Windows lives in `apps/desktop/src-tauri/src/platform/`. The contract is `platform/mod.rs`; `macos.rs` (with `macos/*.rs`) and `windows.rs` (with `windows/*.rs`) implement it. The rest of the app only calls the functions in `mod.rs`.

Status:

- **macOS**: compiles in the real crate (`cargo check -p flowship --offline`), 42 unit tests pass, and the read-only paths were run on macOS 27.2.1 (see "Verification"). Hold-to-talk, paste and the bubble still need a hands-on test with a signed build that has Accessibility.
- **Windows**: experimental. Type-checked against `windows` 0.61 and its 23 unit tests pass, but it has never run on Windows. CI on `windows-latest` is the first real compile.

Every function can be called from any thread and never panics. Failures come back as `PlatformError` or as empty fields.

## What the app must set up

- **macOS bubble**: register `tauri_nspanel::init()`, then create the bubble window hidden: `decorations(false)`, `transparent(true)`, `focusable(false)`, `focused(false)`, `accept_first_mouse(true)` for clickable controls, and `visible(false)`. Call `make_overlay` once. It also works without the plugin, but the plugin makes the panel reachable through `get_webview_panel`.
- **Windows bubble**: call `make_overlay` while the bubble is hidden. tao rewrites the window's extended style from its own flags; after a raw show, tao thinks the window is hidden, and any later tao flag change on that window hides it again.
- **Windows crate features**: `windows` needs `Win32_System_LibraryLoader` (`GetModuleHandleW`) and `Win32_UI_HiDpi` (`GetDpiForMonitor`). Both are now in `Cargo.toml`.

## Functions

| Function | macOS | Windows |
|---|---|---|
| `start_key_listener` | Active `CGEventTap` (session level, head insert) on the "flowship-key-tap" thread with its own CFRunLoop. Returns `MissingPermission("Accessibility")` without Accessibility. | `WH_KEYBOARD_LL` hook on the "flowship-key-hook" thread with a message loop. |
| `set_trigger`, `set_capture_escape` | Atomics read by the tap callback; take effect on the next key event. Changing the trigger mid-press reports `TriggerUp`. | Same. |
| `capture_context` | App from `NSWorkspace.frontmostApplication`. Focused element via Accessibility. Text around the caret via `AXSelectedTextRange` plus `AXStringForRange` (UTF-16 aware, trimmed to `max_chars` characters). Browser URL, nearby text. Budget 300 ms; each AX call is capped at 0.25 s. | App and title from the foreground window. Exe path via `QueryFullProcessImageNameW`. Focused element via UI Automation on a COM worker thread, 100 ms budget. Falls back to `GetGUIThreadInfo` (editable when a caret exists). |
| `read_focused_text` | `AXValue` of the focused element (up to 1,000,000 UTF-16 units). `None` when secure. | TextPattern document text, else the ValuePattern value. `None` for password fields. |
| `frontmost_app` | Bundle id and localized name. | Exe path and file stem. |
| `default_browser` | `NSWorkspace URLForApplicationToOpenURL:` for https: bundle id and app name. | `UserChoice\ProgId` for https, mapped to a friendly name. `id` is the exe from `HKCR\<ProgId>\shell\open\command`. |
| `insert_text` | Paste path (below). If the paste cannot be done, AX write; if that also fails, the text goes on the clipboard and `Clipboard` is returned. | Paste path (below); on failure, plain clipboard copy and `Clipboard`. |
| `replace_selection` | AX write of `AXSelectedText` first (verified), then the paste path. | The paste path (Ctrl+V replaces the selection). |
| `copy_to_clipboard` | Plain `public.utf8-plain-text`. Cancels any pending restore. | Plain `CF_UNICODETEXT`. Cancels any pending restore. |
| `permission_state` | Accessibility: `AXIsProcessTrustedWithOptions`, untrusted reports `NotDetermined` (macOS cannot tell denied from never asked). Input Monitoring: `CGPreflightListenEventAccess`, plus `IOHIDCheckAccess` for denied vs not asked. Microphone: `AVCaptureDevice authorizationStatusForMediaType:` (AVFoundation loaded lazily). Automation: `NotDetermined`. | All `Granted` except Microphone, which reads the privacy switches (machine, user, desktop apps). |
| `request_permission` | Accessibility shows the system dialog. Input Monitoring calls `CGRequestListenEventAccess` and `IOHIDRequestAccess`. Microphone and Automation only report state (the Swift engine owns the microphone prompt). | Same as `permission_state`. |
| `globe_key_action` | `AppleFnUsageType` in `com.apple.HIToolbox`: 0 Do Nothing, 1 Input Source, 2 Emoji, 3 Dictation; other values `Unknown`; missing means `Emoji`. Agrees with HIToolbox's own `TISGetFnUsageType` (tested). | `NotApplicable`. |
| `fix_globe_key` | Sets "Press Globe key to" to Do Nothing for this user (`system_fix_globe_key`, only when the person presses the button): calls HIToolbox's private `TISUpdateFnUsageType(0)`, the setter System Settings' Keyboard pane imports, which writes the preference and broadcasts the change so it applies without a logout; without that symbol, writes the preference. Then reads it back and fails unless it reads Do Nothing. Tested against a scratch preferences domain; the live change is the ignored test `live_fix_globe_key` (restores the old value unless `FLOWSHIP_TEST_KEEP_GLOBE=1`). | `NotApplicable`. |
| `open_settings_pane` | `NSWorkspace openURL:` with the deep links below, falling back to `/usr/bin/open`. | `ShellExecuteW` with `ms-settings:` URIs. |
| `make_overlay` | Converts the window into an `NSPanel` subclass with tauri-nspanel 2.1: cannot become key or main, floating, does not hide on deactivate, works when modal. Gives it the overlay layer, the same for every surface (`overlay_layer`): the non-activating style mask; collection behavior canJoinAllSpaces, fullScreenAuxiliary, stationary, ignoresCycle; level `OVERLAY_LEVEL`, kCGOverlayWindowLevel (102), above full-screen apps, the Dock, the menu bar and other apps' pop-up panels (101), below tooltips, the screen saver and the lock screen. Reads the layer back and fails if any part did not take. After a Space change, a display change or a wake, every overlay is read back and given the layer again if anything moved it. Ignores mouse events unless `interactive`. Runs on the main thread and waits up to 2 s. | Sets tao's own flags (not focusable, always on top, skip taskbar, ignore cursor events unless `interactive`), then `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW` and `WS_EX_TOPMOST`, plus `WS_EX_TRANSPARENT` and `WS_EX_LAYERED` when not interactive. |
| `show_overlay`, `hide_overlay` | `orderFrontRegardless` (never `makeKeyAndOrderFront`) and `orderOut:`, on the main thread. | `ShowWindow(SW_SHOWNOACTIVATE)` plus the top of the topmost band (styles re-applied first), and `ShowWindow(SW_HIDE)`. |
| `bubble_position` | Picks the screen under `NSEvent.mouseLocation` and takes the bottom centre of its `visibleFrame`, 8 pt above the Dock. Returns logical points with the origin at the top-left of the primary screen: `y = primary_height - cocoa_top_edge`, the same flip tao uses. If the main thread does not answer within 300 ms, it falls back to CoreGraphics display bounds minus a 72 pt Dock allowance. | Takes the bottom centre of the work area of the monitor under the cursor, 8 px above the taskbar. Physical pixels are divided by that monitor's scale (`GetDpiForMonitor` / 96). |
| `notch_screen` | The main display (`NSScreen.screens[0]`) in top-left points, its notch from `safeAreaInsets.top` and the gap between `auxiliaryTopLeftArea` and `auxiliaryTopRightArea`, and its menu bar height (frame top minus visible frame top; the notch height, or 24, when the menu bar hides itself). | None: the notch surface is macOS only until Step 10. |
| `watch_pointer_moves` | A global and a local `NSEvent` monitor for mouse moved and dragged, installed while the pointer companion shows and removed after; the position comes from `NSEvent.mouseLocation`, flipped to top-left points. Mouse moves need no permission. | Not yet (Step 10). |
| `watch_notch_pointer` | The same pair of monitors under its own name, for the notch surface, installed when its window is made: every move reaches the notch whichever app is in front and whether or not its window takes mouse events. Nothing runs while the pointer is still. | Not yet (Step 10). |
| `set_notch_interactive` | `setIgnoresMouseEvents:` on the notch panel: it takes clicks only while the pointer is on its visible shape. | `set_overlay_interactive`. |
| `watch_notch_clicks` | A global and a local `NSEvent` monitor for left, right and other mouse-down, installed only while the notch's panel is open or its field has the keyboard and removed after; the place is the event's own `CGEventGetLocation`, in top-left points. Both only listen (the local one returns each event unchanged), so every click reaches what is under it. Installed and removed on a later turn of the main queue. Mouse-downs need no permission. | Not yet (Step 10). |
| `watch_person_keys` | A global and a local `NSEvent` key-down monitor, installed only while Flow's drawings are on screen and removed after: any key the person presses (Esc included; not a repeat, and never a key FlowShip posts, which carries its event tag) clears them. Both only listen (the local one returns each event unchanged), so every key still reaches the app in front; nothing is captured, unlike the Esc that stops a run. | Not yet (Step 10). |
| `watch_person_clicks` | The `watch_notch_clicks` monitors under their own name, installed only while Flow's drawings are on screen: a mouse-down the person makes (never one FlowShip posts) away from a drawing's close button or Clear all clears them. Both only listen. | Not yet (Step 10). |
| `watch_drawings_pointer` | The `watch_pointer_moves` monitors under their own name, installed only while Flow's drawings are on screen: the pointer near a drawing shows its close button, and over a button the overlay takes the click (`set_overlay_interactive`). | Not yet (Step 10). |
| `on_notch_resign_key` | `NSWindowDidResignKeyNotification` for the notch's panel only, through a block observer: the field's typing ends when another window takes the keyboard. | Not yet (Step 10). |
| `on_person_away` | `NSWorkspace` notifications (another app activated, active Space changed, screens slept, session resigned) and the distributed `com.apple.screenIsLocked`, each through a block observer. | Not yet (Step 10). |
| `on_screens_changed` | `NSApplicationDidChangeScreenParametersNotification` through `NSNotificationCenter`, with a block. | Not yet (Step 10). |
| `place_overlay` | One `setFrame:display:` on the main thread, flipped from top-left points, so the page never sees the new size at the old place. The notch calls it only when its window is made and when the displays change. | `set_position` then `set_size`. |
| `pointer_location` | `CGEventGetLocation`: points from the main display's top-left. | `GetCursorPos` (physical pixels), minus the main monitor's origin and divided by its scale: the logical space Flow's cursor overlay draws in and reports its click areas in (`to_overlay_space`). The see-and-act layer's frames and the front window frame go through the same conversion before they reach the overlay. |
| `web_pointer` (uia) | Safari only: AppleScript `do JavaScript` in the front window's current tab, through `/usr/bin/osascript` with a 6 s limit. The script (`pointer::page_script`) dispatches pointer and mouse events at page coordinates mapped from the web area's frame, keeps pointer capture for the page while it runs, and answers whether the page's canvases, text or title changed. Safari's "Allow JavaScript from Apple Events" off answers `ScriptsOff`; Flow says once how to turn it on and never changes it. | Not yet: the trait's default says Flow cannot. Chrome pages go through the FlowShip extension's `browser_*` tools on both systems. |
| `real_pointer` (uia) | Watch mode only, after `pointer_still` reports 400 ms: saves the pointer, `CGWarpMouseCursorPosition` plus `CGAssociateMouseAndMouseCursorPosition` to the spot, mouse events tagged with FlowShip's tag posted at `kCGHIDEventTap` (a drag at 120 steps a second), then warps back; about 40 ms for a click. A pointer that is not where Flow left it ends the action at once: the button goes up and the pointer stays with the person. | Not yet: the trait's default says Flow cannot. |
| `pointer_still` (uia) | `CGEventSourceSecondsSinceLastEventType` (HID system state) for mouse moved and the three dragged types: the smallest. A warp makes no event. | Not yet: `None` (the real pointer is never used). |

### Paste path

- **macOS**:
  1. Snapshot every pasteboard item (all types, up to 64 MB). If FlowShip's previous transcript is still on the pasteboard, the older snapshot is kept instead.
  2. Write the text plus `org.nspasteboard.TransientType`, `ConcealedType`, `AutoGeneratedType` and `org.nspasteboard.source`, then record `changeCount`.
  3. Wait 50 ms, then post Cmd+V:
     - the V keycode comes from the current layout (`UCKeyTranslate` over keycodes 0..127 with Command held, on the main thread; default 9);
     - the source is `kCGEventSourceStateCombinedSessionState`, with the local-events suppression filter;
     - the Command flag is set explicitly on both key down and key up;
     - the events are tagged with `kCGEventSourceUserData` = `0x464C53484950` so FlowShip's own tap ignores them.
  4. After 1 s, restore the snapshot, but only if `changeCount` is unchanged and no newer paste took over.

  Pastes are serialized with a mutex. When pasteboard privacy (macOS 15.4+) is set to `AlwaysDeny`, nothing is snapshotted and the transcript stays on the clipboard.
- **Windows**:
  1. Save every clipboard format backed by global memory. GDI handle formats and private formats are skipped.
  2. Write `CF_UNICODETEXT` plus `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` = 0 and `CanUploadToCloudClipboard` = 0.
  3. Wait 30 ms, then `SendInput` Ctrl+V.
  4. After 1 s, restore the saved formats if `GetClipboardSequenceNumber` is unchanged.

### Trigger keys

| Trigger | macOS | Windows |
|---|---|---|
| `Fn` | fn/Globe, keycode 63: FlagsChanged with the SecondaryFn flag 0x800000. The bare fn flags change is swallowed, and so is keycode 179 (a reported Globe action code). | Same as `CtrlWin`. |
| `RightOption` | Keycode 61, using the device flag `NX_DEVICERALTKEYMASK`. | Right Alt (`VK_RMENU`). |
| `RightCommand` | Keycode 54, using the device flag `NX_DEVICERCMDKEYMASK`. | Right Ctrl (`VK_RCONTROL`). |
| `F19` | Keycode 80, KeyDown and KeyUp, swallowed. | `VK_F19`, swallowed. |
| `CtrlWin` | Treated as `Fn`. | Ctrl and Win held together; up when either is released. |

While the trigger is held:

- Space reports `SpaceWithTrigger`; it is swallowed together with its key-up.
- The primary modifier reports `CommandWithTrigger` and passes through. It is Control on macOS (also when Control was already held at trigger-down) and Alt on Windows. The app starts Agent mode with it, or a voice edit when voice edits are set to it (`flowship_core::bindings::modifier_function`, platform-neutral, so another system maps its own keys to the same two modes).
- The secondary modifier reports `OptionWithTrigger` and passes through: Option on macOS, left or right (also when already held at trigger-down), not watched while Right Option is the trigger. Voice edits by default. Windows reports none yet.
- Any other non-modifier key down reports `OtherWithTrigger` once and passes through. Auto-repeat never reports.

Esc is swallowed and reported only while capture is on; its key-up is swallowed too. On Windows, when a trigger involving Win or Alt goes down, an unassigned key (0xE8) is injected so that releasing it opens neither Start nor the menu bar.

Note: Space is always swallowed while the trigger is held, as the contract says, even if the app then treats it as a cancel.

### Emergency stop keys

A few clean taps of one key stop everything Flow does (`flowship_core::emergency`, `src/emergency.rs`). Right Command three times by default; right Option, right Control, right Shift or Esc, and 2 to 4 taps (Esc at least 3), in Settings, Flow, Emergency stop.

- **macOS**: counted in the key listener's own event tap, before anything else looks at the key. Nothing is swallowed. The callback reads the setting from an atomic, takes no lock, and sends on a channel to the `flowship-emergency` thread, which does the stopping without the async runtime, the main thread or a window. The tap also receives mouse-button-down events, only so a click starts the count over; they pass through untouched. Events with FlowShip's tag never count. While Secure Event Input is on, macOS may keep key-down events from the tap: modifier keys change flags instead, so the default key is the better choice than Esc.
- Each part is stopped on a thread of its own with a limit, so one that hangs costs the others nothing. If Flow is not idle after 1 s, the speech helper is ended with SIGKILL (it holds the microphone and the speaker; its supervisor starts it again). If that does not help within 2 s more, the notch offers the Kill Switch. FlowShip never quits by itself here.
- **Windows**: not yet (see Parity below). Stop everything in the tray menu works.

### What the app in front allows (macOS)

`platform/macos/session.rs` watches, and never polls: `-[NSApplication currentSystemPresentationOptions]` by key-value observing, NSWorkspace's notifications (another app, another Space, the session switched away and back, the screens, waking), and the screen lock's distributed notifications. `src/restricted.rs` acts on it on a thread of its own:

- Full screen alone changes nothing.
- An app that turned off app switching or Force Quit (`NSApplicationPresentationDisableProcessSwitching`, `...DisableForceQuit`) holds the Mac in a controlled session: an exam, a kiosk. Flow stops its work, starts none, reads no screen and no text around the cursor, acts in no app, also for other agents through Flow MCP, closes the wake word listener, and orders the notch and its other overlays out. The menu bar menu says why. Dictation the person starts with their own key goes on, with its popup; names from the screen, requests without a wake word and cloud shaping are off. After 1.5 s without the limit, everything comes back and a task that was cut off is offered, never restarted.
- FlowShip does not try to get around any of this: no hiding, no window raised, no other input path. An app that limits the Mac in another way, without these options, is not recognized as a controlled session.
- How the app is signed (Apple, App Store, notarized, Developer ID) comes from `SecStaticCodeCheckValidity` with Apple's requirement language, off the main thread. The page states only that.
- Device management is read with `profiles status -type enrollment`, only when the Mac access page opens. Which app has Secure Event Input on is named when the session dictionary (`CGSessionCopyCurrentDictionary`) has `kCGSSessionSecureInputPID`, a key Apple does not document; without it the page says only "On".
- A permission lost during a task stops the task cleanly. FlowShip then looks again every 2 s for a minute, every 30 s for ten minutes, and after that only when System Settings comes forward or leaves. The key listener waits the same way.

### Network

`src/net.rs` starts every HTTP client FlowShip builds. The system's proxy settings decide per address: HTTP, HTTPS, SOCKS, the bypass list and PAC files on macOS (`platform/macos/proxy.rs`, CFNetwork); HTTP and HTTPS on Windows (the HTTP client reads them; no PAC). A proxy that needs a name and password is reported, not signed in to. Certificates are checked by the system (`rustls-platform-verifier`), so a root an organization installed is trusted here as it is in Safari; no check is ever turned off. The updater plugin's own client, used only for an install that needs an administrator, reads the HTTP and HTTPS proxy but no PAC file.

### Parity still open on Windows

- The emergency stop's keys: the low-level hook would count them in `windows/keys.rs`; the recognizer is platform-neutral. Settings says the shortcut is not on this system yet.
- Controlled sessions (Assigned Access, a lockdown browser) are not recognized, and the Mac access page has no Windows counterpart.

### Listener health

- **macOS**:
  - When macOS disables the tap (`kCGEventTapDisabledByTimeout`, `...ByUserInput`), the callback re-enables it and checks the hardware modifier state. If the trigger was released while the tap was off, it reports `TriggerUp`.
  - Every 5 s, a watchdog on the tap thread re-enables the tap if needed. It also confirms Accessibility by creating and discarding a probe tap: `AXIsProcessTrusted` can stay true after the app is removed from the list.
  - On failure it reports `ListenerLost` once and tears the tap down, so a revoked active tap can never wedge the keyboard.
- **Windows**:
  - If the message loop ends unexpectedly, the listener reports `ListenerLost`.
  - Windows silently removes a low-level hook whose procedure is too slow. This hook does no I/O.
  - Key states are re-read with `GetAsyncKeyState`, so a Win key-up lost to the lock screen (Win+L) cannot leave the chord stuck.

### Settings links

| Pane | macOS (verified on 27.2 unless noted) | Windows |
|---|---|---|
| Microphone | `x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Microphone` | `ms-settings:privacy-microphone` |
| Accessibility | `...PrivacySecurity.extension?Privacy_Accessibility` | `ms-settings:privacy` |
| InputMonitoring | `...PrivacySecurity.extension?Privacy_ListenEvent` | `ms-settings:privacy` |
| Automation | `...PrivacySecurity.extension?Privacy_Automation` | `ms-settings:privacy` |
| Keyboard | `x-apple.systempreferences:com.apple.Keyboard-Settings.extension` | `ms-settings:keyboard` |
| SpeechAndDictation | `x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Dictation` (anchor unverified; an unknown anchor still opens Keyboard settings) | `ms-settings:speech` |

## Context details (macOS)

- **Secure**: the subrole (or role) is `AXSecureTextField`, or `IsSecureEventInputEnabled()` is true. Then no value, selection, URL or nearby text is read.
- **Editable**:
  - Yes for `AXTextField`, `AXTextArea`, `AXComboBox` and `AXSearchField`, for a settable string `AXValue`, for `AXEditable`, and for an `AXEditableAncestor`.
  - No for clearly non-text controls (buttons, lists, menus, images, links and similar), and for a browser's own `AXWebArea`.
  - Anything else counts as editable: when FlowShip cannot tell, it pastes instead of blocking.
- **Electron and Chromium**: when no useful element is focused, FlowShip sets `AXManualAccessibility = true` on that app once per process id. It never sets `AXEnhancedUserInterface`, which disturbs window managers. The tree may only appear on the next dictation.
- **URL**: read for known browsers only (by bundle id prefix): the `AXURL` of the outermost `AXWebArea` above the focus, else the window's `AXDocument`. Only http and https.
- **Nearby text**: the window title plus up to 40 sibling `AXStaticText` values, one or two levels up. Capped at 2,000 characters and 50 ms.

## Context details (Windows)

- **Editable**:
  - Yes for Edit, Document and ComboBox, unless read-only.
  - No for clearly non-text controls.
  - Yes otherwise.
  - Without UI Automation, editable only when the foreground thread has a caret. Many modern apps draw their own caret, so they count as not editable in that fallback.
- **Before and after**: TextPattern selection range expanded by `max_chars` characters each way. With only a ValuePattern, the caret is assumed to be at the end.
- **No URL** on Windows; nearby text is the window title.

## Not tested yet

macOS, needs a signed build with Accessibility and a person at the keyboard:

- fn and Control held on a real keyboard, in both orders and with Control added during a hold, starting Agent mode; fn and Option starting a voice edit. The key machine and the routing are unit tested; the hardware events are not.

- Swallowing the fn flags change (and keycode 179) to stop the Globe action. This is unproven on every macOS version, which is why onboarding also asks for "Do Nothing".
- Paste timing in Electron, JetBrains, Office, terminals and remote desktop apps. Remote desktop clients may need a real Command key down/up; FlowShip sends flags only.
- AX writes in native and web fields.
- The `AXManualAccessibility` effect.
- Restoring rich, file or image clipboards.
- Behavior with the 15.4+ pasteboard privacy alert enabled.
- The bubble and the approval queue over full-screen apps (the notch and the agent overlay are checked with `flowship --layers`, see docs/ghost-mode.md), in Stage Manager, and on several displays.
- The revocation watchdog.
- The emergency stop's taps on a real keyboard, the time it takes in the running app, and the practice area with the system-wide keys.
- A controlled session held by a real exam or kiosk app, and Automatic Assessment Configuration sessions.
- A real proxy that wants a sign-in, a captive portal, and an organization's root certificate.
- What the Input Monitoring request shows on macOS 26 and 27.

Windows, all of it. In particular:

- the low-level hook, including the AltGr fake Ctrl, the Start and menu-bar mask key, and hook removal on timeout;
- UI Automation in Chrome, Edge, Electron, Office and UWP;
- `SendInput` into elevated windows, which is blocked silently by UIPI;
- clipboard owners with delayed rendering, which can stall a snapshot;
- the interplay with tao's style rewriting;
- `bubble_position` with mixed DPI monitors. Tauri converts a `LogicalPosition` with the scale of the monitor the window is currently on.
- Flow's cursor and the banner's click area at 125 %, 150 % and 200 % scaling. The overlay covers the main monitor only, so a target on another monitor shows no cursor (not yet).

## Verification done

- `cargo check -p flowship --offline` (aarch64-apple-darwin): passes. The only warnings are dead-code warnings for `frontmost_app` and `default_browser`, which the app does not call yet.
- macOS unit tests (key state machine, keycodes, layout V lookup, UTF-16 slicing, editability, browser ids, AX write verification, Globe mapping, settings links, permission mappings, bubble coordinates): 42 pass. They ran in a scratch harness that mounts `platform/` unchanged, because the app's own test build needs the full toolchain.
- Read-only run on macOS 27.2.1:
  - `frontmost_app` returned Safari, and so did `default_browser`.
  - `globe_key_action` returned `Emoji` (the key is unset).
  - Input Monitoring and Microphone reported `NotDetermined` with no prompt.
  - The layout V keycode was 9.
  - `bubble_position` returned (656, 837) through AppKit in 4 ms, and (656, 854) through the CoreGraphics fallback when the main thread was blocked.
  - The key tap, AX reads, paste and the overlay were not run, to avoid permission prompts and changes to the clipboard.
- Windows: type-checked and clippy-clean on macOS against the real `windows` 0.61.3 bindings. This used a scratch harness: the crate-level `cfg(windows)` gates were removed, `std` was turned off, and a stub supplied the six `tauri::WebviewWindow` methods with Tauri 2.12's exact signatures. The 23 Windows unit tests pass there. It is not the real Windows target, so CI may still find target-specific issues.

## See-and-act layer (`src/uia`)

Flow's native see-and-act layer (D72) lives beside the platform layer, in `src/uia/`, and serves Flow MCP (`src/mcp/`) and Agent pointing. It has its own small Accessibility wrapper so the two can change separately; it calls into this layer only for typing into the front app (`capture_context` and `insert_text`).

| Part | macOS behavior |
|---|---|
| Apps | The front app from the system-wide `AXFocusedApplication` (falling back to `NSWorkspace`); a named app by name or bundle id from `NSWorkspace.runningApplications`, then by asking `NSRunningApplication` about every process id (`proc_listallpids`), because the workspace list only updates while a main run loop runs. |
| Outline | The app's `AXFocusedWindow`, else `AXMainWindow`, else its first window, walked depth first: role, subrole, title, description, value, placeholder, identifier, help, enabled, focused, position, and size in one `AXUIElementCopyMultipleAttributeValues` round trip per element, action names where the role can act, and `AXValue` settability for value-taking roles. Every element gets a 0.5 s messaging timeout, a walk stops after 2.5 s or 4,000 elements, and `kAXErrorCannotComplete` ends it. Unlabeled layout groups and zero-size elements are left out. |
| Ids | `e<generation>-<n>`, registered per outline. Reading the same window again keeps them; another window, another app in front (for a front-app outline), or a vanished element makes them stale (`stale_element`). |
| Secrets | `AXSecureTextField` (role or subrole) and text entries labeled like a password, passcode, PIN, one-time or verification code, CVV, card number, recovery or API key, token, secret, or seed phrase: their values are never read out or matched, and press, value, focus, and typing are refused in every mode. Typing and keys are refused while Secure Event Input is on, except Tab, Escape, and the arrows. |
| Press | `AXPress`, or `AXPick` or `AXConfirm` where that is the element's action; `show_menu`, `increment`, `decrement`, `confirm`, `cancel`, `pick`, and `raise` when the element lists them. Disabled elements are not pressed. |
| Values and focus | `AXValue` as the type it already has (number, boolean, or text); a pop-up button picks its item by title through its menu. Focus sets `AXFocused` (windows get `AXMain` and `AXRaise`). |
| Menus | The app's `AXMenuBar`, matched title by title (case ignored, three dots match the ellipsis), then `AXPress` on the item without opening the menus. A miss lists what is there. |
| Typing | Into the front app through dictation's insertion (paste with clipboard restore, or AX); into a background app with `AXSelectedText`, then keystrokes carrying the text posted to the process. |
| Keys and scrolling | `CGEventPostToPid` to the target process only, tagged with FlowShip's synthetic-event value so its own key tap ignores them. Scroll wheel events carry the target's location; the pointer never moves. Letter shortcuts use ANSI key positions. |
| Web content | Chrome-family browsers get `AXEnhancedUserInterface` for ten seconds at a time (it upsets window managers if left on; it is left alone when VoiceOver set it); Electron apps (an `Electron Framework.framework` in the bundle) get `AXManualAccessibility` once. |
| Watch and Ghost | Watch brings the target app forward (`AXFrontmost`, then `NSRunningApplication.activate`). Ghost acts in the background and shows Flow's cursor only where a hit test at the target finds the target app. |
| Look | The Swift helper captures one window with ScreenCaptureKit (`desktopIndependentWindow`, so the overlay is never in it), runs Vision text recognition at the fast level, and returns a JPEG at most 1,568 pixels on the long side (docs/engine-protocol.md). It needs Screen Recording, which is asked for once, the first time `look` is used. |

Verified live on the development Mac (macOS 27.2.1, Accessibility granted to the session; `src/uia/tests.rs`):

- Finder's outline: its desktop (scroll area, group, and icons), six elements in 70 to 130 ms.
- System Settings, opened in the background: 84 elements, the sidebar buttons labeled.
- TextEdit, five full runs: File > New by menu, a sentence typed into the text area by element (through paste when TextEdit was in front, through `AXSelectedText` when it was not; both read back from the document), Format > Font > Show Fonts, Cmd+W posted to the process, the unsaved-document sheet's Delete pressed, and TextEdit > Quit TextEdit.
- The same through the real `flowship-mcp` binary over stdio (`src/mcp/tests.rs`), including a press on the format bar's bold checkbox and Delete waiting for an approval.
- Not verified: `look` beyond its permission check (Screen Recording is not granted to this session, and it was not requested), Chrome and Electron web content, scrolling, pop-up picking, and anything in a password field (by design, nothing was tried).
