# FlowShip architecture (app core)

This describes the Rust app core in `apps/desktop/src-tauri`: the threads and tasks it runs, the path from a key press to inserted text, and what it stores on disk. The text pipeline lives in `crates/flowship-core`, the platform layer (keys, field context, insertion, overlay, permissions) in `src/platform/` (see `docs/platform.md`), and the Swift engine protocol in `docs/engine-protocol.md`.

## Processes

| Process | What it does |
|---|---|
| `FlowShip` (Rust, Tauri v2) | Menu bar app. Owns the dictation state machine, the text pipeline, storage, settings, model downloads, updates, and every command the UI calls. Hosts three webviews: `main`, `bubble`, `onboarding`. |
| `flowship-engine` (Swift, macOS only) | Sidecar started by the app with no arguments. Microphone capture (recording for the open speech model), Apple on-device speech (only when chosen in Settings, D74), interface sounds, Apple Foundation Models, Flow's spoken replies (the Mac voice, and playback of Phonon audio). JSON lines over stdin and stdout. |
| `flowship-mcp` (Rust, macOS only for now) | Started by an MCP client (Claude Code, Codex, Claude Desktop), not by the app. Speaks MCP on stdio and relays each tool call to the app's Unix socket (`flow.sock` in the data folder, mode 0600), where `mcp/` answers it (D72; docs/mcp-protocol.md). Shipped next to the app as an `externalBin` sidecar so setup commands can name it (`mcp_server_path`). |
| `flowship-voice` (Rust, macOS only for now) | Sidecar from `crates/flowship-voice` (D73). Started on the first reply in a Hailer voice, makes each reply's audio with the Phonon 31M model (Hailer) and streams it back as JSON lines, and is closed 90 s after the last reply so the model's memory goes back to the system. |

On Windows there is no engine: audio is captured with cpal and transcribed with transcribe-cpp, and there are no interface sounds yet.

## Modules

| Module | Role |
|---|---|
| `lib.rs` | Plugins, setup, the bubble window, the tray, the command list, run events. |
| `paths.rs` | Data and cache folders (named from `brand.json`), the 14-day audio sweep. |
| `settings.rs` | `Settings` mirroring `bridge/types.ts`, defaults from the browser mock, JSON patches, atomic save. Picks the default speech model from the system's preferred languages (D74). |
| `db.rs` | SQLite: history, dictionary (with learned-word tombstones), snippets, provider key hints, key-value flags. |
| `engine.rs` | The engine client: supervisor with restart and backoff, `request()` with timeouts, an event broadcast. |
| `speech.rs` | `Backend::Open(model)` (transcribe-cpp with Metal: the default, D74) or `Backend::Apple` (the engine, only when chosen). Loads the chosen open model at start and on key-down if needed, warms it up once, keeps one session open, gates each recording with Silero VAD (skip silence, trim both ends), and passes recognizer hints as vocabulary. Never falls back to another engine: a missing or broken model is an error with a fix. Live events go to a `SpeechSink`. |
| `audio.rs` | WAV read and write, the level meter, a resampler (open-model and Windows paths). |
| `context.rs` | Names from nearby text and the window title; recognizer hints. |
| `scribe.rs` | Builds `flowship_core::Options` from settings and context; optional on-device polish with fallback. |
| `dictation.rs` | The dictation thread, the worker, insertion, history, correction learning, paste and copy last. |
| `bubble.rs` | The `BubbleSnapshot` the bubble renders (with a Download or Retry button on speech model errors), the "bubble" event, showing and hiding the overlay. |
| `ui.rs`, `tray.rs` | Windows created on demand; the menu bar icon and menu. |
| `models.rs` | Model list; pinned downloads (URL with revision, size, SHA-256) of Parakeet v2 and v3 (Sounder, Sounder Europe), Whisper large-v3-turbo (Sounder World), the shared Silero VAD gate, and the Phonon voices (Hailer); the names come from the `models` block of `brand.json`; resume, cancel, delete (the gate stays while another speech model uses it). |
| `keys.rs` | Code mode keys in the system keychain (service "FlowShip Code"); masked hints in SQLite. |
| `updater.rs` | Background checks every 6 hours, download, "Update FlowShip", install and relaunch. |
| `commands.rs` | The commands in `bridge/tauri.ts` (plus `dictation_undo`, `dictation_copy_last`, and `dictation_action` for the bubble's Download or Retry). |
| `agent.rs`, `code/` | The Agent runtime (plans, permission modes, Watch and Ghost, the action log) and the Code runtime (provider-neutral tool loop). `agent/obvious.rs` and `agent/music.rs` are [Obvious mode](obvious-mode.md): a plain request ("play some Christmas music") becomes a plan from a fixed recipe with no model, and a longer request runs its plain parts first and hands the rest to the agent, in the order said. The words are read in `flowship_core::obvious`. |
| `uia/` | Flow's see-and-act layer (D72): outlines of the front window as accessibility elements with expiring ids, find, press, values, focus, typing, keys and scrolling posted to one process, menu commands, `look` (window capture and OCR in the Swift helper), and `point` with Flow's cursor. A `Platform` trait with the macOS implementation (`uia/macos.rs`); other systems say it is not available yet. Never moves the pointer; refuses password-like fields in every mode. |
| `mcp/` | FlowShip's end of Flow MCP: the socket server (only while `mcpEnabled` is on), the client list and its approvals, each tool on `uia/` under `ui_risk::decide_ui`, waiting events while the user decides, Esc and `mcp_stop`, and action-log entries with the client's name. |
| `fade_test.rs` | `flowship --fade-test`: hands the Agent-mode fade test to the running app, which enters and leaves Agent mode once (one pass whatever number is given, each hand-over once, each page ending its part by itself) on the real overlay and notch (no task, no microphone), collects each page's frame timing (`fade_test_report`), and writes the table to the log and a file the command prints. |
| `companion.rs` | Flow's pointer companion: its mark beside the pointer on the agent overlay, shown exactly when the notch shows something (`companion_state` from the notch page), following native pointer moves only while shown, with `point`, `say` and `hide` for later steps and `--companion` for screenshots. |
| `escape.rs` | One Esc for dictation, Agent runs, actions through Flow MCP, and speech. |
| `notch.rs` | The notch surface (macOS): one non-activating panel at the top centre of the main display (route #/notch). Makes and shows its window once at a fixed frame that holds every shape (`surface_frame`; it moves only when the displays change, never on a state change), decides from the pointer's real position whether it is on the visible shape (`notch-hover`, `hover_step`) and lets every click through except on that shape (`clicks_step`, ignoresMouseEvents), from native mouse-moved monitors plus a 50 ms watcher while the pointer is inside the window, writes one log line per finished movement of the shape (`notch_motion`), closes the panel when another app, Space, sleep or lock takes the person away (`notch-dismiss`), gives the keyboard to its chat field only on a click (`notch_typing`), sends a typed request down the Agent mode path (`notch_ask` to `wake::hand_request`), and takes `--notch <state>` for screenshots. Tell Flow uses this window where it exists. The page's parts are in `src/components/notch/` (geometry from the screen, the state machine, the feed of app events, the shape's one spring in `motion.ts`, the view). |
| `voice.rs`, `voice/` | Spoken replies: the Mac voice and the Phonon voices (through the `flowship-voice` worker). |

## Threads and tasks

| Where | Runs | Talks to |
|---|---|---|
| Main thread | Tauri event loop, windows, tray menu, all AppKit work (the platform layer hops here as needed) | everything, through events |
| `flowship-keys` thread | Starts the platform key listener (retrying every 2 s until Accessibility is granted), then stamps each `KeyEvent` with the time it arrived and forwards it | dictation thread |
| Platform listener thread | CGEventTap (macOS) or a keyboard hook (Windows); owned by `src/platform/` | `flowship-keys` |
| `flowship-dictation` thread | Owns `flowship_core::dictation::Dictation`. Feeds it keys, bubble clicks, "mic is live", and a 100 ms tick. Performs quick actions itself: bubble state, sounds, Esc capture, tray icon. | worker (operations), bubble, engine (sounds) |
| Dictation worker (async task) | Takes `Start`, `Stop`, `Cancel`, `Undo`, `Retry` in order: reads the field, records, recognizes, runs the pipeline, inserts, saves history. Ordering means a cancel never overtakes its start. `Retry` loads a speech model that failed and finishes the recording that waited for it. | speech, engine, platform, db, dictation thread |
| Engine supervisor (async) | Spawns `flowship-engine`, reads stdout (responses to pending requests, events to a broadcast), restarts with backoff (0.5 s doubling to 30 s), fails pending requests on exit | engine process |
| Engine writer and stderr tasks (async) | Write request lines; log engine stderr at debug level | engine process |
| Flow MCP socket (async) | Accepts bridge connections while "Let other agents use Flow" is on; one reader and one writer task per connection, one task per call (actions run one at a time; `uia` work goes to the blocking pool) | bridges, `uia`, Agent screen (approvals), action log |
| Speech pump (async) | Routes engine events for the active recording (`recording`, `level`, `partial`, `sessionError`) to the sink; remembers a `recording` that arrives before `audio.start` returns | dictation thread, bubble, webviews |
| Blocking pool | Field context reads, insertion, keychain calls, transcribe-cpp loads and runs (one model in memory, one run at a time), file hashing | platform, keyring, transcribe-cpp |
| Background tasks (async) | Update checks (20 s after launch, then every 6 hours), daily retention and audio cleanup, model downloads, permission watching after a Settings link, correction checks | network, db |
| `flowship-capture` thread (Windows) | cpal input stream, downmix, resample to 16 kHz, level meter | speech sink |

Commands are async, so none of them blocks the main thread.

## From key press to inserted text (macOS, the open model)

1. Fn goes down. The listener swallows it and reports `TriggerDown`; the forwarder stamps the time.
2. The dictation thread feeds the state machine, which returns `StartRecording` and `CaptureEscape(true)`. The thread switches the tray icon, shows the bubble in the listening state (positioned bottom centre on the screen with the pointer, shown without taking focus), turns on Esc capture, and queues `Start`.
3. The worker reads the focused field (`capture_context(800)`: app, window title, URL, before and after the caret, selection, nearby text, secure flag). Smart mode extracts names from the nearby text and window title. Recognizer hints are the dictionary terms, then those names. The bubble gets the target app and the Smart mode label ("prompt", "code"). The worker checks the chosen speech model: not downloaded, or failed to load, ends here with an error bubble that offers Download or Retry (never another engine). If the model is not loaded yet (just downloaded or just chosen), it starts loading now, while the person speaks. The worker sends `audio.start` with `engine: "record-only"` (sounds off) and, when sounds are on, a sounds-only `prewarm` so the output device is awake.
4. When real samples flow, the engine sends `recording`. The dictation thread feeds `MicLive` and plays `start`. `level` events go to the webviews (about 30 per second).
5. Fn comes up after at least 0.5 s: the machine returns `StopAndProcess(Hold)`. The thread plays `stop` (only if `start` played), shows processing, and queues `Stop`. A shorter press waits 0.5 s for a second press (hands-free) and otherwise cancels silently.
6. The worker sends `audio.stop` and gets the WAV path and duration. FlowShip reads the WAV; the Silero voice-activity gate finds the speech (no speech: no text, "FlowShip did not hear any words") and trims the silence at both ends with a quarter second of margin; the open model's kept session turns the rest into text, with the recognizer hints as vocabulary. With Parakeet v2 this took 46 to 61 ms after a 2 s utterance and 113 to 164 ms after a 10.8 s one, from the stop to the text (docs/benchmarks.md). The worker reads the field again (the text goes where the caret is now). A password field ends here: nothing is typed and the audio is deleted.
7. `scribe::plan` builds the options: cleanup level, backtrack, spoken formatting, dictionary and snippets from SQLite, Smart mode, the app kind from `classify(bundle id, window title, URL)`, and the tone for that app's style category. `flowship_core::process` produces the deterministic text. In an AI chat app, Prompt Mode also picks the kind of request and the agent it is for, which choose the layout and the model's shaping guide ([Prompt Mode](prompt-mode.md)). With Medium cleanup, or Prompt Mode in an AI chat app, and Apple Intelligence available, the worker asks `llm.polish` (2.5 s budget) and re-applies dictionary spellings, snippets, and the caret fit to its answer; any failure keeps the deterministic text.
8. The platform layer inserts (paste with clipboard restore, Accessibility, or typing). With no editable field the text goes to the clipboard and the bubble shows "copied". The bubble shows "inserted", the engine plays `done`, the entry is saved to history (and sent as a "history" event), and the text becomes the "last transcript" for the tray menu.
9. About 10 s later, if learning is on, FlowShip reads the field once more, finds the text it inserted between the old before and after text, and runs `flowship_core::learn::detect_correction`. A single corrected spelling becomes a learned dictionary word ("learned-word" event) unless the user deleted that word before.

Variations: double tap or Fn+Space latch hands-free (tap Fn or the bubble's stop to finish); Fn+Control is Agent mode (the transcript is a request for Flow; `flowship_core::bindings::modifier_function`), also when Control is pressed during a hold, and "Hey Flow" in the live words switches a dictation to Agent mode (`flowship_core::wake::heard_live`, `after_switch`); Fn+Option is command mode (the transcript is an instruction for `llm.edit` on the selection, then `replace_selection`; without a selection the result is inserted), on Control instead when the user sets voice edits there; Esc cancels with a 3 s undo that re-transcribes the kept audio with `transcribe.file`; a recording warns one minute before the 20 minute limit and then stops on its own.

With Apple speech (chosen in Settings), step 3 sends `audio.start` with the hybrid transcriber and partials on, step 4 shows `partial` words in the bubble, and step 6 gets the text from `audio.stop`. On Windows, cpal records instead of the engine.

The open model is loaded and warmed up (a 1 s and an 8 s clip of quiet noise, so the Metal kernels are built before the first dictation) when FlowShip starts, when a download of the chosen model finishes, and when the choice changes; the model it replaces is unloaded first. It stays loaded: dropping it gives back only 30 to 50 MB. At quit it is freed before the process exits.

## Events to the webviews

| Event | Payload | From |
|---|---|---|
| `bubble` | `BubbleSnapshot` (an error may carry `action`: Download or Retry) | dictation thread, worker, speech sink |
| `level` | number 0..1 | speech sink (about 30 per second), 0 when a recording ends |
| `history` | `HistoryEntry` | worker after saving |
| `learned-word` | `DictionaryEntry` | correction check |
| `model-progress` | `{ id, progress, status }` | model downloads |
| `permissions` | `PermissionStatus` | permission requests and the one-minute watcher |
| `update` | `UpdateStatus` | updater |

## Data on disk

| Path (macOS; Windows in brackets) | Contents | Kept |
|---|---|---|
| `~/Library/Application Support/FlowShip/settings.json` [`%LOCALAPPDATA%\FlowShip`] | Settings (camelCase JSON), written atomically. An unreadable file is moved to `settings.json.bad`. | Until changed |
| `.../FlowShip/flowship.sqlite` (WAL) | `history` (raw and final text, app name and id, mode, duration, words, locale, insertion method, edits as JSON, app kind, audio path), `dictionary` (term, heard as, manual or learned), `learned_tombstones`, `snippets`, `provider_keys` (provider, masked hint, base URL, model), `kv` (onboarding flag, the one-time move to the open speech model) | History follows `historyRetentionDays` (0 keeps it); the rest until deleted |
| `.../FlowShip/models/` | Downloaded models, for example `parakeet-tdt-0.6b-v2-Q4_K_M.gguf` (475,491,840 bytes) with the shared `silero-vad-v6.2-F32.gguf` (1,241,056 bytes), each SHA-256 checked; `*.part` while downloading; `.verified.json`, the signed record of verified files (see Model files below); `.asked.json`, the downloads started from the model list; `*.changed`, a file that failed its check, moved aside | Until removed in Settings; a `.part` nobody needs or asked for goes when a choice is saved or a download pass ends |
| `.../FlowShip/logs/flowship.log` | States, codes, and errors. Rotated to `flowship.log.1` past 2 MB. | One rotation |
| `~/Library/Caches/FlowShip/audio/` [`%LOCALAPPDATA%\FlowShip\Cache\audio`] | 16 kHz mono WAV per recording, written by the engine (or by FlowShip on Windows) | 14 days; deleted with its history entry; taps, cancelled recordings past their undo window, empty recordings, and password-field recordings are deleted right away |
| Keychain, service "FlowShip Code" [Credential Manager] | Code mode API keys, one per provider | Until removed |

Never stored: field context (text around the caret, nearby text, window titles) is held in memory for one dictation. Never logged: transcripts, field contents, clipboard text, keys.

### Model files

FlowShip reads its models inside the app, which holds the microphone and Accessibility permissions, and any program you run can write to the models folder. So a model file is used only while it is the file whose SHA-256 matched the pinned value. When it matches (as it downloads, or when it is checked), FlowShip notes the file's size, its modification time, and on a Mac its change time and inode (which a program cannot set back), and keeps that note in `.verified.json`, signed with a key kept in FlowShip's keychain item. While a file still matches its note, it is used without being hashed again. When it does not, or the note's signature does not verify, the file is hashed again in the background, one file at a time, the speech model in use first, and counts as missing until that passes (dictation says it is being checked). A file that fails is moved aside and offered for download again.

FlowShip never opens the keychain just to check that note, and never waits for it: no keychain read is added to a launch, so a person with no saved API keys never sees a keychain prompt because of it, and while a keychain prompt shows (for saved keys), a dictation does not wait behind it; the model is checked by hashing instead. On such a Mac the models in use are hashed once at each launch, in the background (with the hashing FlowShip uses, a fifth to a third of a second for the speech model and one to two seconds for the larger language model on an M6 under load, docs/benchmarks.md), and stay trusted in memory for the rest of that launch. When the keychain item is opened later in the same launch for its own reasons (a saved key is used), the note is verified then, nothing more is hashed, and the next note written is signed with what the launch verified. On Windows the note is not signed yet: FlowShip's Windows vault is not wired to it yet.

## Network

Model downloads (Hugging Face, pinned revision), update checks and downloads (GitHub release manifests from `brand.json`), Code mode and Agent tasks on a saved key, and, for Obvious mode's music recipe, Apple's public search at itunes.apple.com, which gets the search words and the Mac's region only. Nothing else. The `offline` flag in `system_info` reflects the last download or update attempt; FlowShip does not probe the network.

## Failure handling

- Engine missing or a build placeholder: requests fail at once with a plain message; dictation shows it in the bubble.
- Engine exits: pending requests fail, the bubble says so, the supervisor restarts it with backoff.
- Start fails (no permission, locale not installed, no microphone): the bubble shows why, the error sound plays, and the state machine resets.
- Recognition fails: the bubble shows a plain message; the audio stays for 14 days.
- Polish fails or is slow: the deterministic text is used.
- Insertion fails: the text is copied and the bubble says so.
- Key listener lost: the bubble asks the user to check Accessibility and reopen FlowShip.
