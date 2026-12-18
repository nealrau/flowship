# flowship-engine protocol

`flowship-engine` is FlowShip's Swift helper process. It owns everything that needs Apple's Swift-only frameworks: microphone capture (AVAudioEngine), on-device speech recognition (Speech, SpeechAnalyzer), the interface sounds, Flow's spoken replies (AVSpeechSynthesizer, and playback of audio made by Hailer (the Phonon voices) in Rust), and the on-device language model (FoundationModels). The Rust core starts it as a Tauri sidecar and talks to it over stdio, one JSON object per line.

Source: `apps/desktop/engine`. Measured results: `apps/desktop/engine/BENCHMARK.md`. Protocol version: 1 (reported by `hello`).

## Transport

- Rust starts the binary with no arguments. stdin carries requests; stdout carries responses and events; stderr carries human-readable logs (set `FLOWSHIP_ENGINE_LOG=debug` for more).
- Framing: UTF-8, one JSON object per line, terminated by `\n`. The engine writes compact JSON with sorted keys and never writes anything else to stdout. Line breaks inside strings are escaped, so a line is always a whole message.
- Every request runs concurrently with the others. A slow request (polish, recognition) never blocks a quick one (devices, sounds). **Responses can arrive out of order**; match them by `id`.

### Messages

Request (Rust to engine):

```json
{"id": 7, "method": "llm.polish", "params": {"text": "um hello"}}
```

`id` is an integer chosen by Rust and echoed back (any JSON scalar is accepted). `params` may be omitted or null when a method takes none.

Success:

```json
{"id": 7, "result": {"text": "Hello.", "latencyMs": 412}}
```

Failure:

```json
{"id": 7, "error": {"code": "timeout", "message": "Polish took longer than 2500 ms."}}
```

`code` is a stable snake_case identifier for Rust to match on; `message` is for logs and the UI. Some errors add a `data` object (listed per method below).

Event (engine to Rust, no id):

```json
{"event": "level", "data": {"sessionId": "3f2c...", "rms": 0.42, "peak": 0.31}}
```

A line that is not valid JSON gets `{"id": null, "error": {"code": "parse_error", ...}}`. A JSON value that is not an object, or an object without `method`, gets `invalid_request`. Unknown methods get `unknown_method`. A `params` value of the wrong type gets `invalid_params`, and so does a parameter of the wrong type: the engine never silently ignores a malformed parameter.

### Lifecycle

1. Spawn the binary. It is ready as soon as it runs; there is no ready event. Send `hello` first to learn versions and capabilities.
2. Optionally send `prewarm` when the app launches or the user starts dictating, so the first dictation does not pay for loading models.
3. To quit, send `shutdown`: the engine replies `{}`, stops any recording (the WAV is finalized), and exits with status 0.
4. If stdin closes, the engine lets requests already running finish (up to 10 s), stops any recording, and exits 0.
5. SIGTERM, SIGINT, and SIGHUP stop any recording and exit 0. If stdout is closed (the parent died), the engine exits 0 on its next write. SIGPIPE is ignored.
6. Requests that arrive after shutdown has begun get `shutting_down`.

## Methods

Parameters in camelCase. "Default" means the value used when the parameter is missing or null.

### hello

No params. Result:

| Field | Type | Meaning |
|---|---|---|
| `version` | string | Engine version, for example "0.1.0" |
| `protocolVersion` | int | 1 |
| `macOS` | string | For example "27.2.1" |
| `appleIntelligence` | string | `available`, `notEnabled`, `notReady`, or `unsupported` |
| `appleIntelligenceReason` | string, optional | Human explanation when not available |
| `speech.installedLocales` | [string] | BCP 47 ids usable right now (either transcriber), for example "en-US" |
| `speech.supportedLocales` | [string] | Ids that can be installed with `speech.install` |
| `speech.defaultTranscriber` | string | `hybrid` |
| `speech.speechTranscriber` | object | `installedLocales`, `supportedLocales` for SpeechTranscriber |
| `speech.dictationTranscriber` | object | `installedLocales`, `supportedLocales` for DictationTranscriber |
| `contextSize` | int | On-device model context window in tokens (8192 on macOS 27 on recent chips; 4096 on macOS 26) |
| `sounds` | [string] | Names accepted by `sound.play` |

### audio.devices

No params. Result: `{ "devices": [{ "id", "name", "isDefault", "transport" }] }`.

- `id` is the CoreAudio device UID, stable across reboots and reconnects. Pass it as `deviceId` to `audio.start`.
- `transport` is one of `builtIn`, `usb`, `bluetooth`, `aggregate`, `virtual`, `continuity`, `display`, `wired`, `airplay`, `other`, `unknown`. Bluetooth microphones take time to wake and switch headphones to a lower-quality mode, so the UI may want to say so.
- Listing devices needs no permission.

### audio.start

Starts recording right away. Only one recording at a time.

| Param | Type | Default | Meaning |
|---|---|---|---|
| `locale` | string | `"auto"` | BCP 47 id such as "en-US", a bare language such as "en" (first installed region), or "auto" (see Locales) |
| `contextualStrings` | [string] | `[]` | Names and terms to recognize (up to 200 are used) |
| `partials` | bool | `true` | Emit `partial` events |
| `sounds` | bool | `true` | Play `start` when live, `stop` on stop, `cancel` on cancel |
| `volume` | number 0..1 | `1` | Volume for those sounds |
| `engine` | string | `"apple"` | `apple` (record and recognize, used only when the person chose Apple speech) or `record-only` (record only: the open-model path, FlowShip's default since D74) |
| `deviceId` | string | automatic | A UID from `audio.devices`. Without one the engine picks the default input, except that a Bluetooth default gives way to the built-in microphone (see Microphone) |
| `agc` | bool | `true` | Apply automatic gain (see Automatic gain) |
| `transcriber` | string | `"hybrid"` | `hybrid`, `speech`, or `dictation` (see Transcribers) |
| `testInputPath` | string | none | Tests only: a 16 kHz mono WAV played into the capture pipeline at 1x speed in 100 ms buffers instead of the microphone (no permission check, no device). Accepted only when the engine runs with `FLOWSHIP_ENGINE_TEST_INPUT=1`, otherwise `invalid_params`. Used by `open_model_key_release_to_text` to time stop-to-text through the real recorder. |

Result: `{ "sessionId": "<uuid>", "device": "MacBook Pro Microphone", "transport": "builtIn" }`: the recording and the microphone it uses.

The microphone permission is checked first and the engine never triggers the system prompt from here. The locale is resolved before the microphone opens, so a missing locale fails immediately instead of after the user has spoken.

Errors: `permission_not_determined` (call `permissions.requestMicrophone`), `permission_denied` (also used for restricted), `locale_not_installed` (`data.locale`; call `speech.install`), `locale_unsupported` (`data.locale`), `device_not_found`, `busy` (a recording is already running), `no_input_device`, `audio_engine_error`, `audio_file_error`, `invalid_params`.

Events while recording, all carrying `sessionId`:

| Event | Data | When |
|---|---|---|
| `recording` | `{sessionId}` | Once, when real samples are flowing. Show the live state (and, with `sounds`, the engine plays `start`) only now. Devices that wake up deliver exact digital silence first; that is skipped, but `recording` fires after at most one second of input regardless. |
| `level` | `{sessionId, rms, peak}` | About 30 per second. `rms`: loudness in dBFS mapped from -60..0 dB to 0..1, smoothed (fast attack, slower release). `peak`: the window's absolute sample peak, linear 0..1, not smoothed. Both are measured before automatic gain, so the meter shows how loud the speaker really is. Whisper-level speech reads about 0.25. |
| `partial` | `{sessionId, text}` | With `partials` and the apple engine: the text so far (finalized segments plus the current guess), whenever it changes. From SpeechTranscriber in hybrid mode. |
| `sessionError` | `{sessionId, code, message}` | `code` is `device_lost` when the microphone disappeared and could not be restarted. The recording so far is kept; stop or cancel the session as usual. |

When the devices change mid-recording (a headset put in or taken out, the default input changed, a microphone unplugged), the engine makes its choice again (see Microphone) and moves only when the choice changed, keeping the same file, with no event and no sound. When the device's format changes, the recording follows the new format.

### audio.route

Result: `{ open, recording, device?, transport?, next, nextTransport, starts, moves }`: whether the microphone is open now and on which device, what a recording would use now, and how many times the input engine started and moved. Nothing changes.

### audio.monitor

| Param | Type | Meaning |
|---|---|---|
| `action` | string | `start` or `stop` |

For `flowship --audio-check`. `start` listens to every audio device's CoreAudio properties (sample rate, running somewhere, processor overload, stream configuration, streams, data source, buffer size) and the default devices and device list, and returns `{ watching, devices: [{name, transport, sampleRate}] }`. `stop` stops listening and returns `{ events: [{ms, device, transport, what, value, input}] }`. It only listens; nothing on any device changes.

### audio.pretendHeadset

For `flowship --audio-check`: with the microphone open, the engine decides again as if a Bluetooth headset had become the default input (the real devices, one pretend default). Result: `{ moved, open, device? }`; `moved` must be false. No device changes.

### engine.status

Result: `audio.route`'s fields plus `{ liveView, hearCaptures, output }`: whether a live view stream runs, how many captures of the Mac's sound run, and whether the shared output runs. For `flowship --transition-test`; nothing changes.

### sound.status

Result: `{ running, starts }`: whether the shared output is running and how many times it has started.

### audio.stop

| Param | Type | Default | Meaning |
|---|---|---|---|
| `sessionId` | string | the active session | Session to stop |

Result:

| Field | Type | Meaning |
|---|---|---|
| `text` | string | Final transcript. `""` with `record-only`. |
| `audioPath` | string | The WAV (see Audio files) |
| `durationMs` | int | Length of the recorded audio |
| `locale` | string | Locale used (the requested value for `record-only`) |
| `engine` | string | `apple` or `record-only` |
| `transcriber` | string | What actually ran: `hybrid`, `speech`, or `dictation` (apple engine only) |
| `latencyMs` | int | From receiving `audio.stop` to the final text |

Errors: `unknown_session`. `speech_error` or `speech_timeout` (recognition did not finish within 15 s) carry `data: {audioPath, durationMs, engine}`: the audio is kept so the app can retry with `transcribe.file` or another engine.

The microphone is released before recognition finishes, so the next `audio.start` can begin while the previous transcript is still being finalized.

### audio.cancel

| Param | Type | Default |
|---|---|---|
| `sessionId` | string | the active session |

Result: `{ "audioPath": "..." }`. Recognition is discarded; the audio is kept for a possible undo (the app deletes it later). Errors: `unknown_session`.

### audio.split

| Param | Type | Default |
|---|---|---|
| `sessionId` | string | the active session |

Cuts a `record-only` recording without stopping the microphone, for the wake word listener: what was recorded since the last cut moves to `<sessionId>-<n>.wav` (n counts from 1), and recording goes on into `<sessionId>.wav`. No sample is lost or doubled between pieces. The microphone, its indicator and the `recording` event are untouched.

Result: `{ "audioPath": "...", "durationMs": 1600 }`, the piece just cut. Errors: `unknown_session` (no such recording, or it has ended), `invalid_params` (a recording with the apple engine), `audio_file_error`.

### transcribe.file

Transcribes an audio file through the same streaming recognizer as live capture.

| Param | Type | Default | Meaning |
|---|---|---|---|
| `path` | string | required | WAV, AIFF, CAF, M4A: anything AVAudioFile opens; any rate or channel count. `~` is expanded. |
| `locale` | string | `"auto"` | As in `audio.start` |
| `contextualStrings` | [string] | `[]` | As in `audio.start` |
| `transcriber` | string | `"hybrid"` | As in `audio.start` |
| `agc` | bool | `false` | Apply automatic gain first. Files written by `audio.start` already have it. |

Result: `{ text, latencyMs, locale, transcriber, durationMs }`. `latencyMs` covers the whole request (reading and recognizing the file). Errors: `file_not_found`, `audio_file_error`, `locale_not_installed`, `locale_unsupported`, `speech_error`.

### sound.play

| Param | Type | Default |
|---|---|---|
| `name` | string | required: `start`, `stop`, `lock`, `cancel`, `error`, or `done` |
| `volume` | number 0..1 | `1` (scales the recipe's own gain) |

Result: `{}` as soon as the sound is scheduled. A new sound interrupts one still playing. Errors: `invalid_params` (unknown name), `sound_error` (no audio output). See Sounds.

### voice.list

No params. Result: `{ voices: [{ identifier, name, language, quality }], defaultLanguage }`, the Mac's installed voices without novelty and Personal Voice entries. `quality` is `default`, `enhanced`, or `premium`.

### voice.speak

Says text with a Mac voice. A new reply (either kind) cuts off the one playing.

| Param | Type | Default |
|---|---|---|
| `id` | string | required; echoed in this reply's events |
| `text` | string | required |
| `rate` | number | `1`: the pace, as a multiple of the default speaking rate (clamped to 0.5..2) |
| `pitch` | number | `1`: a multiple of the voice's own pitch (clamped to 0.5..2; `AVSpeechUtterance.pitchMultiplier`) |
| `volume` | number | `1`: a share of full volume (clamped to 0..1; `AVSpeechUtterance.volume`) |
| `voice` | string | the system voice (below); an AVSpeechSynthesisVoice identifier picks one |
| `language` | string | the system language (`defaultLanguage`) |

`pitch` and `volume` carry the voice's tuning (docs/voices.md). An engine from before them ignores both and speaks at the voice's own pitch and full volume; nothing else changes.

Result: `{ voice }`, the identifier that will speak, as soon as speaking is scheduled. Without `voice`, the engine uses the system voice for the language when it is Enhanced or Premium, otherwise the best installed Enhanced or Premium voice for the language (Premium first), otherwise the system voice. Events: `voiceStart`, then `voiceWord` for each word, then `voiceDone` or `voiceStopped` (see Spoken replies).

### voice.begin

Starts a reply whose audio comes from the caller (Hailer's voices, made by the `flowship-voice` worker and forwarded by the app). Cuts off whatever is playing, unless `after` is true.

| Param | Type | Default |
|---|---|---|
| `id` | string | required; echoed in this reply's events |
| `sampleRate` | number | `24000` (8000 to 96000) |
| `rate` | number | `1`: the playback rate (clamped to 0.5..2), applied with a time-pitch unit so the voice keeps its pitch. The app sends the pace divided by 2^(semitones/12) when the worker moved the pitch, because that audio is shorter or longer by the same factor (docs/voices.md) |
| `after` | bool | `false`; `true` waits behind the streamed reply that plays and follows it with no gap. With nothing playing it starts at once |

Result: `{}` once the output is running. Errors: `invalid_params` (sample rate), `voice_error` (no audio output).

### voice.chunk

One piece of the reply started by `voice.begin`, played right after the piece before it. Send the next chunk only after this one's answer, because requests run concurrently.

| Param | Type | Default |
|---|---|---|
| `id` | string | required; the id given to `voice.begin` |
| `pcm` | string | none: base64 16-bit little-endian mono samples at `sampleRate` |
| `rate` | number | none: a new playback rate from this piece on. It takes hold when the audio before has gone through |
| `final` | bool | `false`; `true` marks the end (it may carry the last samples or none) |

Result: `{}` once the samples are scheduled. Playback starts with the first chunk (`voiceStart`), and `voiceDone` follows once everything up to the final chunk has played. Errors: `voice_stopped` when the reply is no longer playing (a stop, or a newer reply), which tells the caller to stop making audio for it.

### voice.stop

No params. Stops the Mac voice, the streamed reply and every one waiting behind it at once; each reports `voiceStopped`. Result: `{}`.

### screen.permission, screen.requestPermission

No params. Result: `{ granted }`, whether FlowShip has Screen Recording. `requestPermission` shows the system prompt the first time it is called and only reports afterwards; FlowShip calls it once, the first time `look` is used.

### screen.look

Captures one window with ScreenCaptureKit (only that window, so Flow's overlay is never in it) and reads it with Vision text recognition at the fast level.

| Param | Type | Default |
|---|---|---|
| `pid` | int | required: the window's process |
| `frame` | `[x, y, width, height]` | required: the window's frame in screen points (top-left origin), to pick the window |
| `region` | `[x, y, width, height]` | none: keep only this part (an element), in screen points |
| `ocr` | bool | `true` |
| `maxEdge` | int | `1568`: longest side of the returned image, in pixels |

Result: `{ frame, image: { mime_type, width, height, data }, ocr?: [{ text, frame, confidence }], latencyMs }`. `frame` is the captured area in screen points; `data` is a base64 JPEG; OCR frames are in screen points (Vision's boxes are approximate). Errors: `screen_permission` (Screen Recording is missing), `window_not_found`, `look_failed`.

### screen.liveStart, screen.liveFrame, screen.liveStop

Flow's live view while a screen task runs (`agent/live.rs`): one window captured continuously with an SCStream at a low rate, already scaled to the picture the model sees, keeping only the newest frame in memory (never on disk). Only that window is captured, so Flow's overlay is never in it.

`screen.liveStart` points the stream at a window, or keeps it when it already shows that window at that size.

| Param | Type | Default |
|---|---|---|
| `pid` | int | required: the window's process |
| `frame` | `[x, y, width, height]` | required: the window's frame in screen points, to pick the window |
| `width`, `height` | int | `1024`, `640`: the picture's size in pixels (the window picture, long edge 1024 or less) |
| `fps` | number | `3` (0.5 to 8) |

Result: `{ running, changed }`; `changed` is true when the stream started or moved to another window. Errors: `screen_permission`, `window_not_found`.

`screen.liveFrame` returns the newest frame, waiting up to `waitMs` (default 400) for one at most `maxAgeMs` old (default 60000); `quality` is the JPEG quality (default 0.6). Result: `{ mime_type, width, height, data, ageMs, hash, frame }`: `data` is a base64 JPEG, `hash` a 64-bit difference hash in hex (frames that look alike differ in few bits), `frame` the window in screen points. Error: `no_frame`.

`screen.liveStop`: no params. Stops the stream and drops its frame. Result: `{ running: false }`.

### hear.start, hear.finish, hear.cancel

Flow's `hear` tool: the Mac's sound output, captured with ScreenCaptureKit (audio only; the stream's video is 2 by 2 pixels at one frame a second and dropped), in memory, never written to disk. The engine's own sound (spoken replies, interface sounds) is left out, and so are the processes named in `excludePids`. Needs Screen Recording.

`hear.start` params: `hold` (number, default `5`, at most `60`): the most seconds held from the start; `excludePids` (array of ints, default none): processes whose sound is left out. It answers once audio can flow, so an action after it is heard from its start. Result: `{ id, hold }`. A capture never finished is stopped and dropped by itself `hold` + 20 s after it started.

`hear.finish` params: `id` (required), `from` (default `0`) and `seconds` (default `4`), both in seconds since the capture started. It waits until the capture has run to `from` + `seconds`, stops it, and keeps only that part; buffers are placed by their presentation time, so a stretch where nothing played is silence in its place. Result: `{ sampleRate: 16000, pcm16 }`, `pcm16` being base64 16-bit little-endian mono PCM. The rest is dropped.

`hear.cancel` params: `id`. Stops the capture and drops its audio. Result: `{}`.

Event while capturing: `hearLevel` `{ id, level }`, about 30 per second, the level mapped from -60..0 dBFS to 0..1 like `level`.

Errors: `screen_permission` (Screen Recording is missing), `hear_failed`, `hear_not_found` (no such capture), `hear_cancelled` (cancelled while `hear.finish` waited).

The command line has `flowship-engine tones <hz> [<hz> ...] [--seconds 0.5] [--gap 0.4] [--volume 0.12]`: sine tones through the speakers with AVAudioEngine, for `flowship --hear-test` (a process of its own, so the listening engine does not leave them out as its own sound).

### llm.status

No params. Result: `{ availability, reason?, contextSize }` with `availability` as in `hello.appleIntelligence`.

### llm.polish

Cleans up a dictated transcript with the on-device model. The Rust side always has a deterministic fallback; on any error it should use that.

| Param | Type | Default | Meaning |
|---|---|---|---|
| `text` | string | required | Raw transcript |
| `instructions` | string | none | The user's own preferences, added to the prompt |
| `prompt` | string | none | Prompt Mode's shaping guide for the kind of request and the agent (`flowship_core::prompt::guide`, [Prompt Mode](prompt-mode.md)). When given, the text is shaped into a prompt instead of cleaned, and the answer is checked with the guide's labels and tags set aside |
| `appName` | string | none | Where the text goes ("Slack", "Mail") |
| `names` | [string] | `[]` | Names and terms to spell exactly |
| `tone` | string or null | null | `formal`, `casual`, `very-casual`, `excited` |
| `timeoutMs` | int | `2500` | Hard deadline |

Result: `{ text, latencyMs }`. Empty input returns `{"text": "", "latencyMs": 0}`.

Errors: `llm_unavailable` (`data.availability`), `timeout`, `refused` (guardrails), `invalid_output` (empty output, much longer than the input, mostly words the speaker did not say, or a dictated question returned as an answer), `context_exceeded`, `rate_limited`, `unsupported_language`, `busy`, `llm_error`, `invalid_params`.

### llm.edit

Applies a spoken instruction to selected text ("make this more formal", "translate to Spanish", "turn into bullets").

| Param | Type | Default |
|---|---|---|
| `instruction` | string | required |
| `selection` | string | required |
| `appName` | string | none |
| `timeoutMs` | int | `8000` |

Result: `{ text, latencyMs }` where `text` is only the replacement. Errors as for `llm.polish` (without the input-overlap check). The model worker adds `cut_off`: the answer ran out of room before it was finished. Nothing is returned, and the app leaves the selection as it was and says why. For `llm.polish` the same case is `too_long`, and the app types the Light cleanup with a note.

### llm.write

Only the model worker (`crates/flowship-llm`) has it: Obvious mode's short writing.

| Param | Type | Default | Meaning |
|---|---|---|---|
| `request` | string | required | What to write, or the text to translate, title or summarize |
| `task` | string | `write` | `write`, `translate`, `title`, `summary` |
| `place` | string | none | `email` (greeting and sign-off) or `chat` (no sign-off) |
| `to` | string | none | Whom it is to, in the person's words |
| `recipient` | string | none | The reader's name, when the field named one |
| `sender` | string | none | The first name for a sign-off |
| `language` | string | none | Required for `translate` |
| `items` | bool | `false` | Several items or a poem: no greeting or sign-off |
| `stream` | bool | `false` | Also send `{"id", "piece"}` as the answer is written (any `llm.*` method) |

Result: `{ text, latencyMs }`. `invalid_output` when a blank to fill in, or a day the request does not say, is left after a second try; `cut_off` as for `llm.edit`.

### llm.plan

Turns a spoken request into a plan of tool calls with guided generation. The engine never runs tools; Rust shows the plan, asks for approval where needed, and executes it.

| Param | Type | Default | Meaning |
|---|---|---|---|
| `request` | string | required | What the user asked |
| `tools` | array | required, non-empty | `{ name, description, parameters }`, where `parameters` is a JSON Schema object |
| `context` | object | `{}` | `defaultBrowser?`, `frontmostApp?`, `approvedFolders?: [string]`, `extra?: string` |
| `maxSteps` | int | `8` | Upper bound on steps |
| `timeoutMs` | int | `10000` | Hard deadline |

Result:

```json
{
  "summary": "The FlowShip docs will open in Safari and a ten-minute timer will begin.",
  "reasoning": "First open the docs URL, then start the timer.",
  "steps": [
    {"title": "Open FlowShip docs", "tool": "open_url", "args": {"url": "https://flowship.app/docs"}},
    {"title": "Start ten-minute timer", "tool": "set_timer", "args": {"minutes": 10}}
  ],
  "latencyMs": 2061
}
```

`detail` appears on a step when the model adds one. `steps` is empty when the tools cannot do the request, and `summary` says why.

How tools are constrained: each tool becomes its own step shape whose `tool` field is pinned to the tool's name (a constant guide) and whose `args` follow the tool's schema, and a step is one of those shapes. The model therefore cannot invent a tool name or pair arguments with the wrong tool; the engine still checks every name against the list and returns `invalid_plan` if one does not match.

Supported JSON Schema: `type` object (`properties`, `required`; others optional), array (`items`, `minItems`, `maxItems`), string (`enum`, `format` as a hint), integer and number (`minimum`, `maximum`), boolean, and nullable unions such as `["string", "null"]`. Anything else is generated as a string. Apple recommends three to five tools per request; every tool's schema counts against the context window.

Errors: `invalid_params` (bad tools or a schema that cannot be built), `invalid_plan`, and the `llm.polish` model errors.

### llm.shapeTask

Turns rambling speech into a structured task for an AI coding agent.

| Param | Type | Default |
|---|---|---|
| `spoken` | string | required |
| `timeoutMs` | int | `8000` |

Result: `{ goal, context, constraints: [string], doneWhen: [string], latencyMs }`. Errors as for `llm.plan`.

### permissions.microphone, permissions.requestMicrophone

No params. Result: `{ "status": "granted" | "denied" | "notDetermined" | "restricted" }`. `requestMicrophone` shows the system prompt only when the status is `notDetermined`; otherwise it returns the current status. Because the engine runs as FlowShip's child process, macOS attributes the request to FlowShip.app, so the app's Info.plist must contain `NSMicrophoneUsageDescription`.

### speech.install

Downloads and installs Apple's speech assets for a locale (both transcribers where supported). Needs network access the first time.

| Param | Type |
|---|---|
| `locale` | string, required |

Result: `{ locale, installed }`. While downloading, the engine emits `installProgress` events: `{ locale, fraction }` with `fraction` from 0 to 1, about four per second. Errors: `locale_unsupported`, `install_failed`.

### prewarm

Loads models ahead of time. Every part is optional and failures are ignored.

| Param | Type | Default | Meaning |
|---|---|---|---|
| `speech` | bool | `true` | Load the speech model(s) for `locale` and `transcriber` |
| `llm` | bool | `true` | Load the on-device language model and prepare a polish session |
| `sounds` | bool | `true` | Start the sound output engine |
| `locale` | string | `"auto"` | As in `audio.start` |
| `transcriber` | string | `"hybrid"` | As in `audio.start` |

Result: `{ speech: bool, latencyMs }` where `speech` says whether the speech model loaded. Speech models stay loaded for the life of the process.

### shutdown

No params. Replies `{}`, then stops any recording and exits with status 0.

## Error codes

| Code | Meaning |
|---|---|
| `parse_error` | The line was not JSON (`id` is null) |
| `invalid_request` | Not an object, or no `method` |
| `unknown_method` | No such method |
| `invalid_params` | Missing or mistyped parameter |
| `shutting_down` | Arrived after shutdown began |
| `internal_error` | Unexpected failure; the message has details |
| `permission_not_determined` | Microphone permission not requested yet |
| `permission_denied` | Microphone permission denied or restricted |
| `busy` | A recording is already running, or the model is busy |
| `unknown_session` | No active recording with that id |
| `device_not_found` | No input device with that UID |
| `no_input_device` | No usable microphone |
| `audio_engine_error` | AVAudioEngine could not start or select the device |
| `audio_file_error` | A WAV could not be written, or a file could not be read |
| `file_not_found` | `transcribe.file` path does not exist |
| `locale_not_installed` | Supported but not installed (`data.locale`) |
| `locale_unsupported` | Apple does not support the locale (`data.locale`) |
| `speech_error` | Recognition failed (`data` has the audio when it came from `audio.stop`) |
| `speech_timeout` | Recognition did not finish within 15 s (`data` has the audio) |
| `install_failed` | `speech.install` failed |
| `sound_error` | No audio output |
| `voice_error` | Spoken replies could not start the audio output |
| `screen_permission` | `screen.look` or `hear.start` without Screen Recording |
| `window_not_found` | `screen.look` found no such window on screen |
| `look_failed` | The capture could not be scaled or encoded |
| `hear_failed` | Listening to the Mac's sound could not start or stopped |
| `hear_not_found` | `hear.finish` for a capture that already ended |
| `hear_cancelled` | `hear.cancel` came while `hear.finish` waited |
| `voice_stopped` | `voice.chunk` for a reply that was stopped or replaced |
| `llm_unavailable` | Apple Intelligence unavailable (`data.availability`) |
| `timeout` | The request's deadline passed |
| `refused` | Guardrails declined the text |
| `invalid_output` | The model's text was rejected (see `llm.polish`) |
| `invalid_plan` | A plan step named a tool that was not offered |
| `context_exceeded` | Too long for the model's context window |
| `rate_limited` | The system model is rate limiting |
| `unsupported_language` | The model does not support the language |
| `llm_error` | Any other model failure |

## Behavior details

### Audio files

- Written to `~/Library/Caches/FlowShip/audio/<sessionId>.wav` (override the folder with `FLOWSHIP_AUDIO_DIR`). The folder is created with mode 0700, files with mode 0600.
- 16 kHz, mono, 16-bit PCM WAV with a standard 44-byte header. The header sizes are written when the session stops, is cancelled, or the engine shuts down; a crash leaves a file readable up to the last flush. The data is flushed about every 200 ms (6,400 bytes), so FlowShip can read the recording as it grows for live words (L45); the bytes of the file do not depend on the flush size.
- The file holds the audio after automatic gain (what the recognizer heard) and starts at the first real sample.
- The engine never deletes these files. The app owns cleanup (after undo windows and retries are over).

### Capture pipeline

One long-lived AVAudioEngine is the microphone: recordings attach to it and detach, and it runs on for 1.5 s after the last recording ends, so listening in pieces, a dictation during a task or the next utterance never reopens the device. Its input node is tapped in the device's native format (for example 48 kHz, one or more channels); the engine never sets a device's sample rate or buffer size and never makes an aggregate device. Each buffer is downmixed and resampled to 16 kHz mono Float32 (AVAudioConverter), metered, passed through automatic gain, appended to the WAV, and queued for the recognizer. Capture starts before the recognizer is ready; audio waits in a queue, so nothing is lost while models load. A selected device is applied to the input node's audio unit by its CoreAudio id.

### Microphone

A recording always uses one named device, never "whatever the default is": the device the person chose (`deviceId`), else the default input, except that when the default input is a Bluetooth headset and the Mac has a built-in microphone, the built-in one (opening a headset's microphone switches it to call audio, which drops and muffles its music). When devices change while the microphone is open, the same choice is made again and the engine moves only if it changed: AirPods put in or taken out leave it on the built-in microphone. `flowship-engine selfcheck` checks these rules.

### Automatic gain

Applied in 10 ms blocks to the 16 kHz signal before recognition:

1. Track a noise floor (falls quickly to quiet blocks, rises 2 dB per second). A block counts as speech when it is at least 9 dB above the floor and above -62 dBFS.
2. Follow the speech level with a fast-attack, slow-release envelope and aim it at -20 dBFS RMS.
3. Only lift, never cut: the gain stays between 0 and +20 dB, and is further capped so the noise floor never rises above -50 dBFS (silence does not become hiss).
4. Move the gain slowly (6 dB per second up, 30 dB per second down), except during the first 300 ms of speech, where it may rise at 40 dB per second so short whispered phrases get help from the first word. During pauses the gain holds, so there is no pumping.
5. Ramp the gain sample by sample within each block, and pass the result through a soft limiter: unchanged below 0.8 of full scale, a tanh knee above it that approaches but never reaches 1.0. A block's peak is also kept under 0.9 by lowering the gain immediately.

Measured: a fixture at -47.8 dBFS RMS came out at -29.7 dBFS (lift up to +20 dB), normal-level fixtures moved by at most +3 dB, and nothing reached full scale.

### Locales

`"auto"` resolves to the system locale (for example en-US), then the user's preferred languages, then en-US, using the first one installed for either transcriber. A bare language such as "en" picks the first installed region. If a locale is installed for only one transcriber, that one runs, whatever `transcriber` asked for, and the result's `transcriber` field says what ran.

### Transcribers

Apple offers two on-device transcribers, and on macOS 27.2.1 they behave differently:

| | SpeechTranscriber (`speech`) | DictationTranscriber (`dictation`) |
|---|---|---|
| Model | The newer SpeechAnalyzer model | The older dictation model |
| Contextual strings | **Ignored**: output identical with and without them | **Honored**: names and terms come out as given (fetchProfile, Ashlee, Nguyen, Zettelkasten in the benchmark) |
| Punctuation | Good | Often missing when streaming |
| Stop-to-final latency (benchmark mean) | 70 ms | 95 ms |
| Installed here | 9 English locales | en-US only |

The default, `hybrid`, runs both modules on the same audio inside one SpeechAnalyzer. SpeechTranscriber's text is kept, and only the words that line up with a contextual-string hit in DictationTranscriber's text are replaced:

1. Find contextual strings in the dictation text (one to four words whose letters and digits match a term, ignoring case and punctuation).
2. Align the two transcripts word by word (edit distance, where substituting similar spellings costs less).
3. Replace the aligned words with the term, keeping the surrounding punctuation. Up to two unmatched neighbouring words are absorbed when the dictation heard nothing there and the spelling match does not get worse ("Zatelkist and" becomes "Zettelkasten").
4. Replace only when matching words anchor both sides or the spellings are similar, and never change only the capitalization of an ordinary word (a contact named "Will" does not turn every "will" into "Will").

Without contextual strings, hybrid runs SpeechTranscriber alone. After recognition, every mode also joins split terms whose letters match a contextual string exactly ("flow ship" becomes "FlowShip", "fetch profile" becomes "fetchProfile").

Benchmark (8 English fixtures, context on): speech 12.9% WER, dictation 8.9%, hybrid 8.9% to 9.7% with SpeechTranscriber's punctuation. Details in `apps/desktop/engine/BENCHMARK.md`.

Two verified API notes: the `.shortForm` content hint makes DictationTranscriber return no final result when streaming, so the engine does not use it; and SpeechAnalyzer's preferred input format on macOS 26 and 27 is 16 kHz mono Int16.

### Sounds

Original sounds synthesized in code from the shared recipes in `packages/ui/src/sound/recipes.ts` (the source of truth for the app, gallery, and site), rendered the same way the web version renders them:

| Name | Wave | Gain | Lowpass | Notes (Hz for ms) | When |
|---|---|---|---|---|---|
| `start` | square | 0.07 | 2600 Hz | G5 783.99 for 45, C6 1046.5 for 75 | The microphone is live |
| `stop` | square | 0.07 | 2600 Hz | C6 for 45, G5 for 70 | Recording stopped |
| `lock` | triangle | 0.08 | none | C6 for 35, E6 1318.51 for 35, G6 1567.98 for 60 | Hands-free latched |
| `cancel` | triangle | 0.10 | none | E5 659.25 for 25, 45 ms silence, E5 for 25 | Dictation cancelled |
| `error` | triangle | 0.16 | none | A3 220 for 90, F3 174.61 for 120 | Something went wrong |
| `done` | square | 0.035 | 3200 Hz | E6 for 30 | Text inserted |

- Oscillators are band-limited, using the Fourier series of Web Audio's built-in square and triangle waves (square normalized by its peak as browsers do).
- The envelope is stepped, not ramped: 60% at note start, 100% at 2 ms, then 60%, 30%, 10%, and 0% at 24, 16, 8, and 0 ms before the note ends. As in `sfx.ts`, release steps never land earlier than 4 ms into a note, and steps at the same instant resolve in order.
- Notes play back to back (plus any gap). Square-wave recipes pass one lowpass biquad with Web Audio's coefficients (Q of 0.5 dB).
- All six are rendered at 48 kHz when the engine starts and played on the shared output, separate from capture. The shared output is one AVAudioEngine for the sounds and Flow's streamed voice (`voice.begin`), so the output device opens once while FlowShip plays, not per sound or reply; its mixer converts every source to the device's own format, and nothing is ducked. It starts on first use (or on `prewarm`, or when a session with `sounds` starts), pauses after 20 s of silence with no reply playing so it does not keep the audio hardware or a headset awake, and after an output device change starts again on the new default.
- With `sounds: true`, the engine plays `start`, `stop`, and `cancel` itself during sessions, so the app should not play them again. The app plays `lock`, `error`, and `done` with `sound.play`.
- `flowship-engine sounds <dir>` writes all six as WAV files for auditioning.

### Spoken replies

- One reply plays at a time. `voice.speak` and `voice.begin` cut off the reply playing, which reports `voiceStopped`; `voice.stop` stops either kind at once.
- Events, each with the reply's `id`: `voiceStart` when sound starts; `voiceWord` with `location` and `length` of the word about to be spoken, in UTF-16 code units of `text` (the same as JavaScript string indices), for Mac voices only (streamed audio has no word timing, so Rust estimates it); `voiceDone` when the whole reply has played; `voiceStopped` when it was cut off. Every reply ends with exactly one of the last two.
- Mac voices come from AVSpeechSynthesizer and stop with `stopSpeaking(at: .immediate)`. Rate `1` is `AVSpeechUtteranceDefaultSpeechRate`. `flowship-engine voice <file.wav> "<text>" [--rate] [--pitch] [--volume] [--any-voice]` renders the same utterance to a WAV file without playing it, to measure what rate, pitch and volume do.
- Streamed audio plays through its own AVAudioEngine (player, time-pitch unit, main mixer), separate from capture and the interface sounds. The engine starts with the first reply and is reused while the sample rate stays the same.
- Measured on the development Mac (Apple M6): `voice.begin` to `voiceStart` is about 0.1 s for a warm engine, about 0.15 s the first time; a 6.6 s reply played at rate 1.2 finished in 5.8 s; `voice.stop` reported `voiceStopped` within a few milliseconds, and a chunk sent after it got `voice_stopped`.

### On-device language model

- Apple Foundation Models' system model, called without macros: the `@Generable` macro needs Xcode's FoundationModelsMacros plugin, which the Command Line Tools do not ship, so structured output uses `DynamicGenerationSchema` and `GeneratedContent`.
- Every request uses a fresh session so requests never share context. Polish keeps one spare session with its fixed instructions prewarmed; everything that varies (tone, app, names, preferences) goes into the prompt.
- Decoding is greedy (the lowest-randomness setting) for every method.
- Guardrails: polish, edit, and shapeTask use Apple's permissive content-transformation guardrails, since they rewrite what the user said; plan uses the default guardrails.
- Every call has a hard deadline that returns on time even if the model keeps running; the abandoned request is cancelled in the background.
- Polish instructions: explicit rules (remove fillers and stutters; apply self-corrections such as "at three, actually four" giving "four"; fix capitalization and punctuation; write numbers and codes the usual way; put list items on separate lines; never answer, act on, add, summarize, translate, or drop meaningful words; output only the text) plus one worked example that contains a question. Measured weaknesses: held-out self-corrections were applied 5 times out of 8, and lists usually stay inline. See BENCHMARK.md.
- `contextSize` is 8192 on this Mac (macOS 27). Expect 4096 on macOS 26 and possibly on M1 and M2 Macs.

## Command-line modes

Outside the protocol, for tests and benchmarks (human-readable output on stdout):

```
flowship-engine selftest <audio> [--locale en-US] [--context "Ashlee,FlowShip"]
                         [--transcriber hybrid|speech|dictation] [--agc] [--realtime]
flowship-engine bench <dir> [--transcriber hybrid|speech|dictation|all] [--no-context]
                         [--context "a,b"] [--agc] [--realtime] [--locale en-US]
flowship-engine polish "<text>" [--tone formal|casual|very-casual|excited] [--names "A,B"]
                         [--app Slack] [--instructions "..."] [--timeout 2500]
flowship-engine sounds <dir>
flowship-engine --version
```

- `selftest` prints the transcript and latency for one file.
- `bench` runs every `<name>.wav` that has a matching `<name>.txt` reference, using `<name>.context` (comma or line separated) as contextual strings when present, and a `.xx-YY` suffix on the name as the locale. It prints per-file WER, latency, both texts, and a summary. A locale that is not installed is reported as skipped.
- By default audio is fed as fast as possible and the latency covers the whole request. `--realtime` feeds 1x speed and measures from the end of input to the final text, like `audio.stop`. `--agc` applies the capture path's automatic gain.
- Fixtures: `apps/desktop/engine/Tests/fixtures`, regenerated by `apps/desktop/engine/Tests/make-fixtures.sh`.

## Building and bundling

- Build: `swift build -c release --package-path apps/desktop/engine` with the Command Line Tools only (Swift 6 language mode, macOS 26 deployment target, Apple frameworks only, no package dependencies, no network).
- Find the binary with `swift build -c release --package-path apps/desktop/engine --show-bin-path`. With SwiftPM 6.4's default build system it is `apps/desktop/engine/.build/out/Products/Release/flowship-engine`; with `--build-system native` (deprecated) it is `.build/release/flowship-engine`.
- Times on the development Mac: clean build about 18 s, one changed file about 3 s. A build with no changes takes 0.5 to 4.8 s, because the default build system recompiles on about every other no-op build. In `build.rs`, emit `cargo:rerun-if-changed` for `apps/desktop/engine/Package.swift`, `apps/desktop/engine/Sources`, and `apps/desktop/engine/Support/Info.plist` so SwiftPM only runs when Swift sources change.
- Tauri v2 sidecars are looked up as `binaries/flowship-engine-<target triple>`, for example `apps/desktop/src-tauri/binaries/flowship-engine-aarch64-apple-darwin` (that folder is already git-ignored). `strip -x` roughly halves the size (928 KB to 467 KB).
- The binary embeds `Support/Info.plist` (bundle id `app.flowship.engine`, microphone usage string). The linker signs it ad hoc; Tauri re-signs it with the app's identity.
- Permissions belong to FlowShip.app: when the app starts the engine, macOS treats the app as responsible for microphone access, so the grant shown in System Settings is FlowShip's, and the app's own Info.plist must include `NSMicrophoneUsageDescription`.

## Not verified on the development Mac

- Spoken replies were played on the Mac's default output and checked through events and timings, not by ear. This Mac has no Enhanced or Premium voices installed (all 165 are default quality), so the preference for them fell back to the system voice (Samantha, compact) and the Enhanced and Premium branches were not exercised.
- Live microphone capture: no microphone grant and no speaker were available. Everything after the tap (conversion, live detection, levels, gain, WAV, partials, final text) was exercised with a simulated tap built from the engine's own sources.
- `permissions.requestMicrophone` (it would show a system prompt), `speech.install` (it would download assets), device selection by `deviceId`, and recovery from device changes.
- Non-English recognition: no non-English speech assets are installed, so the Spanish fixture was skipped.
