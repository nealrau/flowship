# Sound

FlowShip's sounds are original and synthesized: no audio files, no samples, nothing borrowed. One recipe file, `packages/ui/src/sound/recipes.ts`, drives every surface:

- the app's dictation sounds, rendered natively by the Swift engine (`sound.play`) so they start within a few milliseconds of the microphone going live;
- the gallery's Sound section, where each sound can be auditioned;
- the marketing site, where sound is off by default behind a pixel speaker toggle and only ever follows a click or key press.

## The pixel rules, applied to sound

| Visual rule | Sound equivalent |
|---|---|
| Quantized palette | Every pitch is a real note on the equal-tempered scale (G5, C6, E6, and so on). |
| Stepped motion | Volume moves in steps: attack in two steps over 4 ms, release in four steps over 24 ms. No smooth ramps. |
| Hard edges, warm paper | Square and triangle waves, the chiptune palette, with a lowpass on square waves so they never bite. |
| Calm | Short (18 to 210 ms), quiet (gain 0.035 to 0.16), and never on hover or autoplay. |

## The set

| Name | Notes | When |
|---|---|---|
| start | G5 then C6, square | The microphone is live. Plays only after the engine reports samples flowing, so the sound never lies. |
| stop | C6 then G5, square | Recording stopped. |
| lock | C6, E6, G6, triangle | Hands-free latched. |
| cancel | E5, E5, triangle | Esc cancelled the dictation. |
| error | A3 then F3, triangle | Something went wrong. |
| done | E6, square, very quiet | Text inserted at the cursor. |
| tick | A5, triangle | Site and gallery only: a small selection. |
| open | D5 then A5, triangle | Site and gallery only: a panel opens. |

Start rises and stop falls by the same interval (a fourth), so the pair reads as "open, close" without words. Sounds can be turned off in Settings, and the app follows the system volume.
