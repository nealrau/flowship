# Flow's voices

Flow says its Agent replies aloud. You pick one of five voices and shape how it sounds. This page says what each control does to the sound, how the settings are saved, and what was measured.

## The five voices

All five run on this Mac on one local model, Hailer (Phonon 31M voices). They are told apart by pitch, pace and tone, measured on the sample line:

| Voice | Accent | Character | Middle pitch | Sample line |
|---|---|---|---|---|
| Hadley | American | Settled and kind, bright and clear. | about 180 Hz | 6.6 s |
| Preston | American | Low and steady, calm and focused. | about 126 Hz | 5.8 s |
| Hugh | British | Soft and close, with a lively lilt. | about 150 Hz | 6.0 s |
| Bryony | British | Warm and brisk, with a light lift. | about 187 Hz | 5.9 s |
| Zoey | American | Playful and upbeat, quick and high. | about 197 Hz | 5.8 s |

The Mac voice is not one of the five. It stands in while the voices download and whenever a voice cannot speak, and it can be chosen on its own. Flow only uses an Enhanced or Premium Mac voice, never a compact one.

## The controls

Settings, Agent, Voice. Each voice keeps its own four values, and each slider has a reset.

| Control | Range | Default | What it does |
|---|---|---|---|
| Pace | 0.8x to 1.6x | 1.2x | Plays the reply slower or faster without moving its pitch. |
| Pitch | 3 semitones lower to 3 higher | the voice's own | Moves the whole voice down or up. The pace stays as set. |
| Expressiveness | calm to lively | as the voice is | Calm flattens the melody and evens out the loudness. Lively widens both. |
| Volume | 10% to 100% | 100% | How loud Flow speaks. |

Type a line in the box and press Play (or Enter) to hear it in the chosen voice with the sliders as they stand. Every Preview button says the same line. With the box empty, they say the sample line. Stop, or Esc, ends it.

A slider you move counts for the next preview at once, and is saved for that voice when you let go.

## How each control acts on the sound

Phonon 31M has no pitch, style or emotion input. Its controls are a sampling temperature, a random seed, and a duration setting. So only part of the shaping happens inside the model, and the rest is done to the audio as it streams out of the voice worker (`crates/flowship-voice/src/shape.rs`). The mapping from the sliders is in `apps/desktop/src-tauri/src/voice/delivery.rs`.

- **Pace** is the player's rate. The Swift helper's time-pitch unit (and the matching player on Windows) plays the audio faster or slower and keeps its pitch. This is unchanged from before.
- **Pitch** is done in the worker. It reads the audio a little faster or slower with a windowed-sinc resampler, which moves the pitch and makes the audio shorter or longer by the same factor (2^(semitones/12)). The app then sets the player's rate to pace divided by that factor, so the reply takes the same time as before. Like any resampling, it moves the voice's tone with its pitch, which is why the range stops at 3 semitones.
- **Expressiveness** is three things at once. The middle of the slider leaves all three as the model makes them.
  - The model's temperature: 0.1 at the calm end, 0.3 in the middle (the model's own), 0.7 at the lively end. This is the one real model parameter. On its own it changes detail from moment to moment but hardly changes how far the pitch moves (measured: the spread stayed between 3.2 and 3.6 semitones from temperature 0 to 1.1).
  - The melody (`range`, 0.35 to 1.8). The worker measures the voice's pitch every 10 ms and pushes it away from the voice's middle pitch, or pulls it toward it, by reading the audio faster where the voice rises and slower where it falls. A shift is never more than 3.5 semitones at any moment. A side effect: lifted syllables get slightly shorter and lowered ones slightly longer, and a whole reply can come out a few percent longer or shorter.
  - The loudness (`dynamics`, 0.7 to 1.4). Voiced sound louder or quieter than the voice's usual level is moved further from it or closer, by at most 5 dB.
- **Volume** is a plain gain in the worker.

A soft limit keeps shaped audio inside full scale. With every control at its default the worker passes the model's audio through untouched.

### The Mac voice

The Mac voice follows pace, pitch and volume (`AVSpeechUtterance` rate, `pitchMultiplier` and `volume`). It has no control for expressiveness, so that slider is off while the Mac voice is chosen. When the Mac voice stands in for a voice that is not ready, it uses that voice's pace, pitch and volume.

### What was left out, and why

- Classifier-free guidance (`cfg_coef`): this model needs each voice's source recording for it, and the voices ship as embeddings only. The worker refuses it.
- The model's duration setting (`duration_delta`): it does change how fast the model speaks (the sample line ran from 4.9 s to 8.8 s), but it does the same job as Pace over a smaller range, and changing it makes the model prepare the voice again before the next reply.
- The random seed: it gives a different reading of the same line, about as different as a change of temperature. It is not a control a person can aim.

## What Flow says for what it writes

The caption shows a reply without its markdown. The voice gets the words a person would say for it, made in `crates/flowship-core/src/spoken/` (`say`): pure rules, no network, no model, about 3 microseconds for a sentence. Examples:

| Written | Said |
|---|---|
| Due Dec 18, 2026 at 3:05 PM | Due December eighteenth, twenty twenty six at three oh five P M |
| $5.99, $1.5M, $10/month | five dollars and ninety nine cents, one point five million dollars, ten dollars per month |
| 72°F, 9.8 m/s^2, 16 GB | seventy two degrees Fahrenheit, nine point eight meters per second squared, sixteen gigabytes |
| x^2 + 3x = 10, sqrt(16), 10^-3 | X squared plus three X equals ten, the square root of sixteen, ten to the negative three |
| SO4 2-, Ca2+, H2O | S O four, two minus, C A two plus, H two O |
| src/main.rs, sam@example.com | source slash main dot R S, sam at example dot com |
| Cmd+Shift+4, v0.2.5, GPT-4 | command shift four, version zero point two point five, G P T four |
| API, NASA, SQL, JPEG | A P I, NASA, sequel, jay peg |
| Dr. Smith, Oak St., e.g. | Doctor Smith, Oak Street, for example |
| Henry VIII, World War II | Henry the eighth, World War two |

Every spoken stretch remembers which written words it came from, so the caption marks "72°F" while "seventy two degrees Fahrenheit" is heard.

Measured on a list of 153 hard words and sentences (names, science, code, numbers, formulas) in three voices, said by the real worker and written down by the app's own speech model (2026-12-18):

| | Words wrong | Lines with no mistake |
|---|---|---|
| Before | 9.9% (256 of 2,580) | 324 of 459 |
| Spoken form | 3.7% (96 of 2,580) | |
| Spoken form and respellings | 2.9% (74 of 2,580) | 409 of 459 |

Some of what is left is the listener: it writes "8,100,000,000" with three zeros too many and drops "plus plus" after C in every voice.

Words the Phonon voices get wrong are respelled for them in `lexicon.tsv`, and only there: the Mac voice knows them. A respelling is on only when it was measured to help. `off` lines were measured and did not help enough, and `try` lines are ideas nobody has measured. The words that are on were then said in a new sentence each, in five voices: with "anode", which did worse there and was turned off, 43 of 85 readings were understood before and 81 after. Still said wrong: Siobhan, Vercel and Supabase; no spelling tried fixed them.

## Tones

Each sentence gets a tone from its words (`spoken::tone_of`), or the one the caller gives (`voice::say_and_wait`, for Lessons). At the middle of Expressiveness:

| Tone | When | Pitch | Melody | Pace | Pauses between clauses | Quiet after it |
|---|---|---|---|---|---|---|
| Plain | no sign of anything else | as set | as set | as set | as made | 180 ms |
| Warm | greetings, thanks, something worked | +0.3 semitones | x 1.12 | as set | as made | 170 ms |
| Calm | a problem, bad news | -0.4 | x 0.82 | x 0.93 | x 1.2 | 260 ms |
| Curious | a question | +0.5 | x 1.2 | as set | as made | 220 ms |
| Teaching | an explanation | as set | x 1.1 | x 0.95 | x 1.3 | 260 ms, and a short pause before the key term |
| Bright | praise, encouragement | +0.6 | x 1.25 | x 1.03 | as made | 160 ms |

Expressiveness scales all of it: at the calm end a tone changes only the pauses, and at the lively end it goes half as far again. A plain sentence is exactly what the sliders say.

The Mac voice takes the pace and pitch of a tone when every sentence of the reply shares it.

The same six neutral sentences in each tone, at the default tuning (2026-12-18). Range is how far the pitch moves, from its 10th to its 90th percentile:

| Tone | Hadley | Hugh | Zoey |
|---|---|---|---|
| Plain | 8.8 semitones, 275 words a minute | 13.5, 298 | 8.4, 315 |
| Warm | 9.4, 276 | 14.2, 294 | 9.3, 314 |
| Calm | 6.7, 254 | 11.6, 277 | 6.7, 290 |
| Curious | 9.9, 276 | 15.0, 290 | 9.3, 313 |
| Teaching | 9.2, 258 | 14.6, 271 | 8.7, 285 |
| Bright | 10.2, 284 | 14.1, 297 | 9.5, 323 |

Warm and Curious differ from each other mostly on paper: their pitch changes are near the smallest step this measurement can tell apart. Hugh's Bright is no livelier than his Warm. No tone made the words harder to understand: on the list of hard words, Hadley had 2.6 to 2.9% of words wrong in each tone, against 2.7% when plain.

## Speed

A reply is made sentence by sentence, ahead of the sound, and the player gets the next one before the last has ended (`voice.begin` with `after`), so no time passes between them but the pause the tone asks for. The worker takes the model's own silence off both ends. A stop drops everything that waits.

Old and new measured in turn on the same load, with other builds running (2026-12-18, Apple M6, through the worker and the helper, played silently, median of 12; cold, of 10):

| | Before | Now |
|---|---|---|
| Asking to the first audible sound, warm | 143 ms | 113 ms |
| The same from a closed worker | 143 ms | 152 ms |
| From the end of one reply to the start of the next | 49 ms | 0 ms |
| Silence heard between two sentences | 608 ms | 243 ms |

A line made with `prepare_line` starts 18 ms after it is asked for, and a stop takes under 1 ms to reach every queued reply (`cargo test -p flowship phonon_follows_without_a_gap -- --ignored --nocapture`, silent). A task starts the worker when it begins, so a reply seldom meets a closed one.

The worker gathers 180 ms of audio before it lets the first piece go, counting the model's own opening silence. The model hands its first pieces over unevenly: in 360 recorded replies, starting on 120 ms ran dry 21 times, on 150 ms three times, and on 180 ms never.

Shaping does not wait for the whole reply. Measuring the melody needs 24 ms of audio ahead of the point being shaped, and the model makes 80 ms at a time, so the first piece of a reply goes out with the model's first piece.

Time from asking for a reply to the start of its audio (not yet its first audible sound), before sentences and tones, through the worker, the helper and the audio output, warm (median of 12 replies, several runs, Apple M6, dev build):

| | First sound |
|---|---|
| Before voice shaping | 28 to 38 ms |
| Now, default tuning | 28 to 39 ms |
| Now, every control moved | 28 to 42 ms |

Measure it with `cargo test -p flowship phonon_first_sound -- --ignored --nocapture` (set `FLOWSHIP_PHONON_DIR`, `FLOWSHIP_ENGINE_PATH`, and `FLOWSHIP_VOICE_TUNED=1` for the last row).

## Measurements

The sample line through the real worker, each control at its ends (2026-12-06). Pitch is the median, spread is the standard deviation of the pitch in semitones.

| Voice | Default | Calm | Lively | Pitch low | Pitch high | Volume 10% |
|---|---|---|---|---|---|---|
| Hadley | 178 Hz, spread 3.4 | spread 1.8 | spread 5.1 | 150 Hz | 212 Hz | level x 0.1 |
| Preston | 117 Hz, spread 3.9 | spread 3.1 | spread 4.7 | 102 Hz | 136 Hz | level x 0.1 |
| Hugh | 149 Hz, spread 4.5 | spread 3.7 | spread 5.3 | 128 Hz | 162 Hz | level x 0.1 |
| Bryony | 179 Hz, spread 2.8 | spread 2.1 | spread 4.7 | 151 Hz | 213 Hz | level x 0.1 |
| Zoey | 198 Hz, spread 3.1 | spread 1.5 | spread 5.1 | 168 Hz | 235 Hz | level x 0.1 |

Pace and pitch through the player, a short line with Hadley: pace 0.8 played in 1.94 s and pace 1.6 in 1.05 s; at pace 1.2 the line played in 1.35 s with the pitch at its own, 3 semitones up, and 3 semitones down (`cargo test -p flowship phonon_pace_and_pitch -- --ignored --nocapture`).

The Mac voice, rendered to a file with `flowship-engine voice`: pace 0.8, 1.2 and 1.6 gave 6.8 s, 3.9 s and 2.2 s; pitch 3 semitones down and up gave 166 Hz and 204 Hz against 174 Hz; volume 10% gave about a twelfth of the level.

The two low voices, Preston and Hugh, take less of the calm end than the others: their pitch is harder to follow, so less of it is moved.

## How the settings are saved

`voices.tuning` in the settings file maps a voice id to `{ pace, pitch, expressiveness, volume }`. A voice with no entry uses the defaults. Values outside their range are brought in when the file is read.

A settings file from before tunings had one pace for every voice (`voicePace`). The first time it is read, that pace goes to every voice, once (`voices.paceCarried`). `voicePace` is still written, as the chosen voice's pace.

## For developers

- `voice::say_and_wait(app, text, tone)` says one line and resolves true when it was spoken to its end. `voice::prepare_line(app, text, tone)` makes the next line meanwhile.
- Measure pronunciation with `apps/desktop/src-tauri/examples/voice_roundtrip.rs` and its list: it says each line with the real worker, writes down what the app's own speech model heard, and counts the words that differ. Nothing is played. Hear the words without a voice with `echo "72°F" | cargo run -q -p flowship-core --example say`.
- Worker protocol: `trim`, `pauses` and `pauseAfterMs` set the quiet parts (`crates/flowship-voice/src/pauses.rs`). `speak` also takes `temperature`, `pitch`, `range`, `dynamics`, `gain` and `center` (the voice's middle pitch in Hz). All are optional, and without them a reply is exactly what the model makes. See the top of `crates/flowship-voice/src/main.rs`.
- Helper protocol: `voice.begin` takes `after` and `voice.chunk` takes `rate`. `voice.speak` takes `pitch` and `volume`; an older helper ignores them. See `docs/engine-protocol.md`.
- `voice_preview` takes `voiceId`, an optional `text`, and an optional `tuning`.
