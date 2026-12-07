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

## Speed

Shaping does not wait for the whole reply. Measuring the melody needs 24 ms of audio ahead of the point being shaped, and the model makes 80 ms at a time, so the first piece of a reply goes out with the model's first piece.

Time from asking for a reply to its first sound, through the worker, the helper and the audio output, warm (median of 12 replies, several runs, Apple M6, dev build):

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

- Worker protocol: `speak` takes `temperature`, `pitch`, `range`, `dynamics`, `gain` and `center` (the voice's middle pitch in Hz). All are optional, and without them a reply is exactly what the model makes. See the top of `crates/flowship-voice/src/main.rs`.
- Helper protocol: `voice.speak` takes `pitch` and `volume`; an older helper ignores them. See `docs/engine-protocol.md`.
- `voice_preview` takes `voiceId`, an optional `text`, and an optional `tuning`.
