# Proving FlowShip on Windows (idea 9)

Nothing Windows has run yet. Windows cannot run on the build Mac and GitHub is blocked on its network, so everything below is "not verified on hardware" until you do these steps. On the Mac, the code type-checks against the real Windows target (`sh scripts/check-windows.sh`), the parity table passes with its honest "not yet" rows (`cargo test -p flowship --offline windows_parity`), and the bundle is configured (`node scripts/check-windows-bundle.mjs`).

## What is not there yet on Windows

Read these first; they are listed as "not yet" in `apps/desktop/src-tauri/tests/windows_parity.rs`.

- Flow's on-device language model (dictation polish, Flow without a cloud key). The worker is now built for Windows with llama.cpp on the processor and shipped, but FlowShip does not use it on Windows: polish stays off, and Settings and the setup say the model does not run on Windows yet. It has never been compiled: the Windows CI job is its first build, and step 4 below is its first run. This is the largest open item.
- Going back by itself when a new version does not start (the Mac does this). On Windows the installer replaces FlowShip in place; the Reload dialog says so.
- In Ghost mode a task does not open a web page or Settings on Windows: they would come to the front and take your typing, so the step stops with "In Ghost mode on Windows, Flow cannot open a page without bringing the browser forward. Switch to Watch mode for this step." This stays until the try in "Ghost mode on Windows" below shows a page can open without coming forward.
- Opening an app in Ghost mode on Windows is refused too, until the owner step "minimized open on a PC" below passes: a minimized start is only a request (an app that already runs usually brings its window forward, and Store apps ignore it), so the step stops with "In Ghost mode on Windows, Flow cannot open an app without bringing it forward. Switch to Watch mode for this step." In Watch mode the app opens as before.
- The browser tools (Chrome extension) are connected on Windows since part B, but whether Chrome comes forward when the extension has to open a new window in Ghost mode is not known yet (see "Chrome extension on Windows").
- Claude Desktop cannot be connected from FlowShip on Windows: where Claude Desktop keeps its settings on Windows is not written down in this repository, so FlowShip shows the lines to add by hand instead. Claude Code and Codex connect.
- Contact names, browser history and look: written and connected, but on Windows FlowShip asks you first through the approval queue, and the queue is not connected yet, so these stay off until it is.
- Your "no" to contacts or browser history stops rescans for the rest of that run, but not yet across restarts: the queue cannot yet say that you, and not a withdrawn request, gave the no. Until it can, FlowShip asks again once after each start.
- Ghost mode cannot type into a field named by element in a background app: naming a field makes it take the focus, which on Windows brings the app forward. Ghost mode types only into the focused classic edit field of a background app; for anything else Flow says to use Watch mode.
- The positions of the indicator and the approval queue: written and tested, waiting for the approval queue (part B2).
- The installer has never been built.

## 1. Push and let Actions build it

1. On a network that reaches GitHub, push the branch that holds this work (after the lead merges `fu/windows`).
2. Make sure Actions are on for the repository (Settings, Actions, General: allow actions). D92 says they were off.
3. Open the pull request or push to `dev` so `.github/workflows/ci.yml` runs. Its job "App builds and tests (Windows x64)" runs `cargo check`, `cargo test -p flowship` and an unsigned debug build on `windows-latest`. That is check 9.4.
   - Passing means: the app crate compiles and links on Windows and every unit test passes there, including the Windows-only ones (key state machine, paste keys, positions, sounds, voice processing, base64, what Flow knows, UI Automation mapping, the consent file) and the Flow MCP server tests over the real named pipe.
   - The language model worker is built for Windows but FlowShip does not use it there yet (see above). This job is its first build. If the build log says "flowship-llm build failed", FlowShip still works; send the log to a session. If it says libclang was not found, see the optional line in step 5.
   - If the job fails, send the log to a session.
   - The test `windows_llm_worker_starts_llama_cpp_and_answers` should pass in the same job.
4. For an installer, run the release workflow (`.github/workflows/release.yml`); its Windows job makes `FlowShip-windows-x64-setup.exe`.
5. The release workflows already list the installer's manifest entries (`windows-x86_64` and `windows-x86_64-nsis`) and check the installer and its `.sig` before a draft is finished (`scripts/verify-update-manifest.mjs --windows`). Nothing needs adding to them.
   - The Windows files are `FlowShip_<version>_x64-setup.exe` (the installer, also the update package) and `FlowShip_<version>_x64-setup.exe.sig` (its signature with the Stable key, or the Dev key for dev builds); `latest.json` lists it under `windows-x86_64-nsis` and `windows-x86_64`. The Windows build makes only the NSIS installer (`tauri.windows.conf.json`).
   - Optional, for the language model worker: give the Windows build step `LIBCLANG_PATH: C:\Program Files\LLVM\bin` if its log says libclang was not found (the runner has LLVM there).

## 2. Hands-on test on a Windows 11 PC

FlowShip needs Windows 10 or later (64-bit). On an older Windows the wake word switch stays off: Windows 7 reports the lock screen the other way round.

Install `FlowShip-windows-x64-setup.exe` (per user, no administrator prompt). Go through this list and note what fails.

First try on a real PC (part B1: do these first, they cover what the review found risky)
- [ ] Each trigger in turn (Ctrl + Win; then Right Alt, Right Ctrl and F19 set in settings.json as below), with a second key bound in Settings, Keyboard, Shortcuts (for example J): hold the trigger in Notepad, click into a Remote Desktop window (with "Apply Windows key combinations: On the remote computer"), let the trigger go there, click back into Notepad and type words with J in them. Expected: every J is typed, nothing of FlowShip starts, and the microphone stays off. Do the same letting the trigger go on a UAC prompt (open an app as administrator) and on the lock screen (Win + L while holding it).
- [ ] The wake word: turn on "Listen for the wake word without a key", then lock the PC (Win + L), let the screen turn off, and connect from another PC over Remote Desktop. In each case saying the wake word does nothing, and the microphone privacy icon in the taskbar goes off. Unlocked and at the PC again, it listens.
- [ ] Chrome: Connect Chrome and load the extension; the popup says connected. Then start the host by hand from a Command Prompt (`"%LOCALAPPDATA%\Programs\FlowShip\flowship-mcp.exe" chrome-extension://gibhhbigkpclpjpanjagojaapjdibdkm/`): FlowShip refuses it (it was not started by Chrome), and Chrome's own connection keeps working.
- [ ] The vault: save an API key, quit and start FlowShip: the key is there. Sign in to another Windows account on the same PC and copy `secrets.vault` into its `%LOCALAPPDATA%\FlowShip`: when FlowShip there needs a key, it says the saved keys could not be read, shows no key, and leaves the file as it was.
- [ ] MCP setup with npm's `claude.cmd` (`npm install -g @anthropic-ai/claude-code`) for three Windows users: one whose name has a space ("Zoe Smith"), one with an ampersand ("Tom & Jerry"), and an ordinary one. Connect Claude Code each time: it is set up (`claude mcp list` shows flow); for "Tom & Jerry" the message says the file was edited, because FlowShip does not pass that path to a batch file.

Installing
- [ ] Write down what SmartScreen and Microsoft Defender show for the unsigned installer and for the first launch. FlowShip installs a keyboard hook and sends keystrokes, which security tools watch for. Decide what to tell users (for example "More info, Run anyway", and why the app needs the keyboard), and whether to sign the installer before a public release.
- [ ] On Windows 10 without WebView2, the installer downloads it: note that this needs the network.
- [ ] Use an account whose user name has spaces and non-ASCII letters (for example "Zoë Ångström"). FlowShip's data goes to `%LOCALAPPDATA%\FlowShip`; check that speech models download there, load, and transcribe.
- [ ] Data from an earlier build in `%APPDATA%\FlowShip` moves to `%LOCALAPPDATA%\FlowShip` at the first start, with your history and settings. If you can, also try it with `%APPDATA%` redirected to another drive (folder redirection): the data is copied over, the old folder is deleted, and FlowShip never starts with empty history.
- [ ] With FlowShip quit, put an older `flowship.sqlite`, `flowship.sqlite-wal` and `settings.json` in `%APPDATA%\FlowShip` while `%LOCALAPPDATA%\FlowShip` has its own `flowship.sqlite`: after a start, the local history is intact (History lists your local entries), no `flowship.sqlite-wal` came over from the roaming folder, and the roaming database and its log are still where they were.

Setup and permissions
- [ ] The performance step ("How should I run here?") lists the chip, memory, cores, graphics, power and free space. Compare each with Task Manager (Performance tab) and Settings, System, About: the memory is what is installed (8 GB, not 7.7), the chip is the processor's name, a laptop with a graphics card says "A separate graphics card with N GB of its own", and unplugging the charger changes Power to "On battery" when you open Settings, Performance again.
- [ ] The step says that the open language model does not run on Windows yet, and no choice names Helm or Tiller (the Qwen models), counts their memory or downloads them. Choosing a preference downloads only what is missing of the speech model and the voices.
- [ ] Settings, Performance says the same, and changing the choice changes how long the voice stays ready (Best quality 5 minutes, Balanced 90 seconds, Longest battery 30 seconds) and whether screens animate.
- [ ] Onboarding shows the Windows talk key (Ctrl + Win) and the microphone step. With "Let desktop apps access your microphone" off, the step says so and its button opens Settings, Privacy and security, Microphone.
- [ ] The greeting uses your first name (from your Windows account).
- [ ] Note the size of each model download offered (speech models, voices) and how long each takes.

Dictation
- [ ] Hold Ctrl + Win, speak, release: the text appears in Notepad, Word, Chrome, Edge, VS Code, Slack (Electron) and a Windows Terminal tab.
- [ ] Releasing Ctrl + Win does not open the Start menu.
- [ ] The clipboard you had before is back about a second later.
- [ ] Ctrl + Win + Space latches hands-free; Esc cancels while recording.
- [ ] Right Alt, Right Ctrl and F19 work as the trigger. The Windows settings screen offers Ctrl + Win only, so set another one with FlowShip quit: in `%LOCALAPPDATA%\FlowShip\settings.json` set `"pushKey"` to `"right-option"` (Right Alt), `"right-command"` (Right Ctrl) or `"f19"`, then start FlowShip. Put it back to `"ctrl-win"` afterwards.
- [ ] In an app run as administrator, dictation leaves the text on the clipboard and says so.
- [ ] Unplug the headset's microphone while recording: FlowShip says the microphone was disconnected (no silent recording).
- [ ] Interface sounds play (start, stop, cancel) and follow the volume setting.
- [ ] The bubble appears above the taskbar on the monitor with the pointer, never takes the focus, and does not show in the taskbar or Alt + Tab. Try 100 % and 150 % scaling and two monitors.

Flow
- [ ] Flow speaks replies with a Hailer voice (Phonon), at the pace set in Settings, with normal pitch.
- [ ] Unplug the headphones during a spoken reply: the reply stops, and the next reply plays on the speakers.
- [ ] Restart the Windows Audio service during a spoken reply (Services, Windows Audio, Restart): the reply plays on after a short gap, or stops cleanly; it never hangs.
- [ ] Smart mode sees the page address in Chrome and Edge.
- [ ] Watch mode points Flow's cursor at the front window. Try each of these and note where the cursor lands:
  - the main monitor at 100 % scaling;
  - the main monitor at 150 % (the usual laptop default): the cursor must land on the window, not 1.5 times further out or off the screen;
  - the main monitor at 125 % and at 200 %;
  - a second monitor with a different scaling than the main one (for example the laptop at 150 % and an external screen at 100 %), placed to the right, then to the left, then above: a window on the second monitor gets Flow's cursor on that monitor, on the right control, and the yellow ring frames both monitors while Flow works. The banner and its Stop button stay on the main monitor only, and clicks on the second monitor always reach the app below.
  - unplug the second monitor between two tasks: the next task shows the cursor and ring on the main monitor only, with no empty frame left where the monitor was.
- [ ] At 150 % on the main monitor, while Flow works in Watch mode, click Stop on the banner: the run stops. Clicks elsewhere reach the app under the overlay.

Ghost mode (built-in controls; for each, note whether the app comes forward, takes the focus from the app you are typing in, or covers your work)
- [ ] Invoke: press a button in a background Settings or Calculator window.
- [ ] Select: pick a list item or a tab in a background window.
- [ ] ExpandCollapse: expand a tree item or a combo box in a background window.
- [ ] DoDefaultAction (LegacyIAccessible): press an older control that has no Invoke, for example in a classic dialog.
- [ ] `pick` on a drop-down: the opened list must not take the focus or stay open over your work.
- [ ] A menu that is not a classic menu bar (a ribbon or a context-style menu): note whether it opens on screen over your work and whether it closes again.

See and act (Flow MCP from Claude Code or Codex)
- [ ] Turn on "Let other agents use Flow". `flowship-mcp.exe` connects (the pipe is `\\.\pipe\FlowShip-flow-<your SID>-<session>`). A second Windows user on the same PC cannot connect.
- [ ] Start Claude Code or Codex "as administrator" while FlowShip runs normally: the bridge does not connect and says to start the agent the same way as FlowShip, without administrator rights.
- [ ] Remote Desktop with the same account while FlowShip also runs at the console: the bridge in the Remote Desktop session talks only to the FlowShip in that session.
- [ ] `screen` on Notepad and Settings: the outline lists buttons, the text area, and the menu bar. Settings is reported as "Settings", not ApplicationFrameHost.
- [ ] `look` on Settings or Calculator (store apps) returns that window (after the approval queue is connected).
- [ ] Notepad in Watch mode: File > New by menu, type a sentence by element, Ctrl+S as a key.
- [ ] Ghost mode must not take the focus: write in one app while Flow types into Notepad behind it. Notepad must not come to the front, and nothing may be pasted into your app. Typing into Notepad's focused text area without naming an element works in the background; typing into a field named by element id is refused with a sentence that says to use Watch mode (known limit).
- [ ] After the approval queue is connected: answer "no" to reading contacts. The hourly rescan does not ask again during that run. Turn People off and on under What Flow knows: the next scan asks again.
- [ ] A background password field must not receive keys: open a sign-in page in Edge with the cursor in the password box, put Edge in the background, and ask Flow to type or press letter keys there. Flow refuses.
- [ ] Shift+Return in a background chat app (Slack or Teams): Flow refuses the key in Ghost mode; nothing is sent.
- [ ] A password field is listed as "password field", its value is never shown, and typing into it is refused.
- [ ] Scrolling a list or a web page works without the pointer moving.
- [ ] `tabs` lists Edge or Chrome tabs; showing one in Watch mode brings that tab forward, in Ghost mode nothing comes forward.

Updates (install version N, then publish N + 1 on the channel you test)
- [ ] Settings, Updates finds N + 1 and downloads it. Reload to update shows the dialog; on Windows it says FlowShip cannot go back by itself yet (not "puts the old one back").
- [ ] Reload: FlowShip closes, a small installer window shows progress and asks nothing (no administrator prompt, no SmartScreen), and FlowShip starts again on N + 1 with your history and settings.
- [ ] Turn the network off after the download and before Reload: the update still installs (FlowShip does not need the release list again).
- [ ] With Claude Code or Codex connected to Flow (so `flowship-mcp.exe` is running), Reload: the installer does not ask to close anything, Claude Code keeps working, and after Claude Code is restarted and FlowShip starts once more, no `flowship-mcp.exe.replaced` is left in FlowShip's folder (`%LOCALAPPDATA%\Programs\FlowShip`).
- [ ] Switch Dev to Stable while running a Dev build: the newest Stable build is offered even though its number is lower, and installs the same way.
- [ ] Hold the talk key while pressing Reload: it waits for the dictation, as on the Mac.

Flow's language model worker (the proof that the "not yet" row waits for)
- [ ] Download Tiller's model file, Qwen3 1.7B (1.1 GB), into a folder, for example `C:\models`: `https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/d7f544eead698dbd1f15126ef60b45a1e1933222/Qwen3-1.7B-Q4_K_M.gguf`.
- [ ] In PowerShell, run the shipped worker with three requests:
  ```
  $w = "$env:LOCALAPPDATA\Programs\FlowShip\flowship-llm.exe"
  @('{"id":1,"method":"load","params":{"path":"C:\\models\\Qwen3-1.7B-Q4_K_M.gguf"}}',
    '{"id":2,"method":"llm.polish","params":{"text":"um so I think we should uh move the meeting to friday afternoon"}}',
    '{"id":3,"method":"shutdown"}') | & $w
  ```
- [ ] It answers `{"id":1,"result":{"loadMs":...}}`, then a cleaned sentence with `latencyMs`, then `{"id":3,"result":{}}`. Write down `loadMs`, `latencyMs`, the processor, and the memory Task Manager shows for `flowship-llm.exe` while it runs. Under about 3 seconds for that sentence on a mid-range laptop is usable for polish.
- [ ] Send the numbers to a session: turning it on for Windows is then a small change (W43), followed by this list's polish checks.

Account
- [ ] Settings, Account, Sign in with Google: the default browser opens, the page says you are signed in, and FlowShip shows your plan. Windows shows no firewall question.
- [ ] With Premium, run a Flow task without your own key; after heavy use the task says Flow is pacing itself and goes on after the wait.

Without the Visual C++ runtime (a clean Windows 11 virtual machine is best)
- [ ] Flow speaks a reply (the voice worker starts) and Claude Code connects through `flowship-mcp.exe`. Before W44 these needed `vcruntime140.dll`.

Ghost mode on Windows (ideas 5 to 7)
- [ ] A Ghost task that opens an app (for example "open Notepad") stops at that step with "In Ghost mode on Windows, Flow cannot open an app without bringing it forward. Switch to Watch mode for this step.", and nothing comes to the front. In Watch mode the app opens.
- [ ] Minimized open on a PC (the try that can lift the refusal of an app): FlowShip would open an app with `cmd /C start "" /MIN <app>`. Type in Notepad, and from a Command Prompt window run `timeout /t 3 >nul & start "" /MIN charmap`, click back into Notepad and keep typing. Do the same with `calc` (a Store app), and each of the two again while it is already open behind Notepad. Note for each of the four: does a window come to the front, does it take your typing? Send the notes to a session; only "nothing came forward" in all four lifts the refusal.
- [ ] A Ghost task that opens a web page (for example "open example.com" in Ghost mode) stops at that step with the sentence above, and nothing comes to the front. The same for "open the sound settings". In Watch mode both open.
- [ ] The try that can lift that refusal: type in Notepad, and from a second window run in PowerShell `Start-Sleep 3; Start-Process "https://example.com" -WindowStyle Minimized` and keep typing. Note for Edge and for Chrome as the default browser, each already running and each closed: does the browser come to the front, does it take your typing, does a new window appear minimized? Send the notes to a session; only "nothing came forward" in all four lifts the refusal.

MCP setup on Windows (part B: the home folder from USERPROFILE, and the claude command found with its extension; not verified on hardware)

1. Install Claude Code the way most people do (npm, so `claude.cmd` in `%APPDATA%\npm`), with no HOME variable set. In Settings, Other agents, the Claude Code row says before the click that FlowShip will run `claude mcp add`. Press Connect. Expected: no console window flashes, `claude mcp list` in a new terminal shows "flow", and `%USERPROFILE%\.claude.json` has the entry with the full path of `flowship-mcp.exe`.
2. Start Claude Code and ask it to call the tool `status`. Expected: FlowShip answers.
3. Press Disconnect. Expected: the entry is gone and nothing else in the file changed.
4. The same with Codex: Connect writes a `[mcp_servers.flow]` table to `%USERPROFILE%\.codex\config.toml`, and a new Codex session lists Flow's tools. Disconnect takes the table out again.
5. Set a user environment variable HOME to another folder (for example `C:\temp\home`), sign out and in, and press Connect: FlowShip changes nothing and says that HOME and USERPROFILE name different folders. Remove HOME again afterwards.
6. Claude Desktop: Connect says FlowShip cannot connect Claude Desktop on Windows yet and shows the lines to add by hand. Look up where Claude Desktop for Windows keeps `claude_desktop_config.json` (Claude Desktop, Settings, Developer, Edit Config opens it) and send the path to a session, so the setup can write there.
7. If your Windows user name has a character such as `&`, `(` or `%` in it, Connect still works: FlowShip does not run `claude.cmd` with that path and edits the file instead (the message says it edited the file).

Chrome extension on Windows (part B: the per-user registry key, the named pipe, the program check; not verified on hardware)
- [ ] Settings, Other agents, Connect Chrome. Expected: `%LOCALAPPDATA%\FlowShip\io.github.nealrau.flowship.json` exists and names the full path of `flowship-mcp.exe`, and in Registry Editor `HKEY_CURRENT_USER\Software\Google\Chrome\NativeMessagingHosts\io.github.nealrau.flowship` has that file's path as its default value. No administrator prompt.
- [ ] Load the extension (unpacked from `extensions/chrome`, or from the store) and open its popup: it says it is connected, and Settings says Chrome is connected. If it is refused with "only talks to its own connection program, started by Chrome", open Task Manager, Details, add the "Command line" column, and send a session which program started `flowship-mcp.exe` (FlowShip expects Chrome, or `cmd.exe` started by Chrome).
- [ ] A second Windows user on the same PC with FlowShip running cannot connect their Chrome to your FlowShip.
- [ ] Disconnect: the registry key and the file are gone, and the extension says it is waiting.
- [ ] With Chrome running behind Notepad, a Ghost task that opens a page through the extension: a background tab appears in Chrome and Chrome stays behind Notepad while you type.
- [ ] The same with no Chrome window open: note whether the new Chrome window comes to the front.
- [ ] A screen task's replies and steps never mention a Mac or Cmd; Undo uses Ctrl+Z.

Bound second keys (part B)
- [ ] Settings, Keyboard, Shortcuts: add Ctrl + Win + J for the assistant (FlowShip warns that it may be a Windows shortcut; choose Use it anyway). Hold Ctrl + Win, press J: the assistant starts, no "j" is typed into Notepad, and nothing of Windows opens. Releasing Ctrl and Win in either order before or after J types nothing either.
- [ ] Without Ctrl + Win held, J types "j" as always. Ctrl + Win + K (not added) still cancels a dictation, as before.
- [ ] Switch the keyboard layout to French (AZERTY) with Win + Space, then hold Ctrl + Win and press the key labelled A (where Q is on a US keyboard): the shortcut bound to A starts. Back on the US layout, the key labelled A again.
- [ ] With F19 or Right Alt as the trigger (if your keyboard has them), the default trigger + A starts the assistant.
- [ ] With Right Alt as the trigger, Settings, Keyboard, Shortcuts shows the line about Right Alt (AltGr) characters. On a German or Polish layout, with a key bound, Right Alt plus that key does not type its AltGr character (as the line says).

Wake word and the lock screen (part B)
- [ ] In the Agent settings, the wake word page: the "Listen for the wake word without a key" switch can be turned on (before part B it said FlowShip cannot tell when the screen is locked).
- [ ] With it on, press Win + L: the microphone light (or the privacy icon in the taskbar) goes off within a second, and saying the wake word on the lock screen does nothing. Unlock: listening resumes.
- [ ] Switch to another account (Start, your picture, Switch user): your FlowShip stops listening while the other account is in use.
- [ ] Let the screen turn off without locking (Settings, System, Power, Screen: 1 minute, and no sign-in on wake): listening stops while the screen is off and resumes when it wakes.
- [ ] Over Remote Desktop to this PC, the listener follows the Remote Desktop session's lock, not the PC's own screen.

The vault (part B)
- [ ] Save an API key in Code, then quit and start FlowShip: the key is still there, Windows asks nothing, and `%LOCALAPPDATA%\FlowShip\secrets.vault` exists. Open it in Notepad: no key or token is readable.
- [ ] Credential Manager (Control Panel, Credential Manager, Windows Credentials) shows no FlowShip entry for the key you saved.
- [ ] Copy `secrets.vault` to another Windows user's `%LOCALAPPDATA%\FlowShip` (or another PC) and start FlowShip there: it says the saved keys could not be read and changes nothing; nothing crashes.
- [ ] Sign in to an account in FlowShip (once Premium is live): the session survives a restart, with a long token too.
- [ ] With a roaming profile (a domain PC), `secrets.vault` never appears in `%APPDATA%`.

## 3. Known limits to look at first

- UI Automation coverage differs by app: Chromium and Electron build their tree when asked, but some custom-drawn apps expose little.
- Typing and keys in the background work only in classic Windows edit controls, and only into the one that already has the focus inside its app (not by element id); everything else needs Watch mode.
- Each monitor's overlay is a window of its own: check that none takes the focus or shows in Alt + Tab, at every scaling.
- Settings keeps the language model off on Windows, also when an older settings file chose one, and its download says the model does not run on Windows yet. Check that Settings shows it as off.
- Menus that are not classic Win32 menu bars open on screen when Flow uses them.
- Whether characters posted to a classic control in a Chromium-based app arrive at all.
- Speech models run on the CPU on Windows; check the time from release to text on a mid-range laptop against the Mac.
