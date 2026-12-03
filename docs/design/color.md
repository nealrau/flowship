# Color

One theme, in light and dark. Paper and ink do almost all of the work. One accent, **live**, means "the microphone is listening" and appears nowhere else. Modes are told apart by orb shape and motion first; their pigments are a quiet second signal.

All values live in `packages/ui/src/tokens.css`. Contrast was measured with the WCAG 2.x relative-luminance formula (script: `scripts/contrast.mjs`). Text pairs need 4.5:1, and graphical objects need 3:1 (WCAG 1.4.11).

## Tokens and their jobs

| Token | Light | Dark | Job |
|---|---|---|---|
| `paper` | `#F5F0E6` | `#171512` | The page and window background. Warm, slightly yellow, like uncoated stock, so long sessions feel calm instead of clinical. |
| `paper-raised` | `#FBF8F1` | `#211E19` | Cards, panels, the speech bubble body. One step closer to the light, never a shadow. |
| `paper-sunken` | `#ECE5D6` | `#100E0C` | Wells: inputs, the terminal, code blocks, history rows on hover. Reads as pressed into the page. |
| `ink` | `#1D1A16` | `#F2EADB` | Primary text, pixel borders, icons. Warm near-black, never pure black, so it sits on paper like printed ink. |
| `ink-muted` | `#5B5246` | `#B9AE9B` | Secondary text and the quiet second clause of a headline. |
| `ink-faint` | `#6A6053` | `#968B79` | Placeholders, timestamps, disabled labels. Still passes 4.5:1, because placeholders carry meaning. |
| `rule` | `#D8CDB9` | `#3A342B` | Hairline dividers only. Decorative, so it is deliberately low contrast; real boundaries use `ink`. |
| `live` | `#C4331B` | `#FF5F45` | The microphone is open. Used for: the speech bubble while listening, the record dot, the menu bar glyph while recording, the Fn practice meter in onboarding. Nothing else, ever. Vermilion because recording lights are red in every culture that has tape recorders. |
| `mark` | `#F2D257` | `#E4C24E` | Highlighter yellow behind ink text for warnings and errors. A paper-and-ink metaphor (someone marked this line) that keeps red free to mean only "live". |
| `sepia` | `#87663F` | `#C9A06C` | Scribe's pigment: dried ink. Only in the Scribe orb and its switcher tick. |
| `moss` | `#55703D` | `#97B27D` | Agent's pigment: a living helper. In the Agent orb and its switcher tick, and as the tone 2 of the `runs-local` marker (local Agent is the default, so the color lines up). |
| `slate` | `#4C5B63` | `#9DAEB7` | Code's pigment: a grey-green terminal stone. In the Code orb and its switcher tick, and as the tone 2 of the `runs-cloud` marker (Code runs on the user's provider). |
| `ember` | `#C06A1A` | `#C86D1E` | Connection marks only: the tone 2 fill of `client-claude` and `client-openai` on the Connect an app cards. A warm orange kept a hue step from `live` (about 28 degrees against 8) so it never reads as recording. Never text, never UI chrome, never a state. |

Text on `mark` is always the light-theme `ink` (`#1D1A16`) in both themes, because yellow is light in both.

## Measured contrast

| Pair | Light | Dark | Needed |
|---|---|---|---|
| ink on paper | 15.26 | 15.24 | 4.5 |
| ink on paper-sunken | 13.82 | 16.11 | 4.5 |
| ink-muted on paper | 6.75 | 8.32 | 4.5 |
| ink-muted on paper-sunken | 6.11 | 8.80 | 4.5 |
| ink-faint on paper | 5.42 | 5.44 | 4.5 |
| ink-faint on paper-sunken | 4.91 | 5.75 | 4.5 |
| live against paper (graphic) | 4.5 | 6.05 | 3.0 |
| paper text on live | 4.82 | 6.05 | 4.5 |
| ink text on mark | 11.66 | 10.01 | 4.5 |
| sepia / moss / slate against paper (graphic) | 4.62 / 4.90 / 6.20 | 7.57 / 7.79 / 7.96 | 3.0 |
| ember against paper / raised (graphic) | 3.48 / 3.72 | 4.91 / 4.48 | 3.0 |
| ink outline on an ember fill (graphic) | 4.39 | 3.10 | 3.0 |

## Rules

1. **Live is sacred.** If something is vermilion, the mic is open. Errors use `mark`, never `live`. Links and focus use `ink`.
2. **No gradients in UI.** Depth comes from the three paper steps and 1-pixel ink borders. (Purple and blue gradients are banned outright; FlowShip has no gradients at all outside illustrations.)
3. **Focus** is a 2-pixel `ink` outline offset by 2 pixels, stepped at the corners. It never relies on color alone.
4. **Modes:** shape and motion first (Scribe: a quill-nib orb that ripples with your voice; Agent: a four-point star orb that steps through plan stages; Code: a square cursor orb that blinks and scans). Pigment second.
5. **Illustrations** use their own quantized 32-color palette (`packages/art/src/palette.ts`) so scenes can have sky and grass. The UI palette above is a strict subset of what any scene may use next to UI. Illustrations never use `live` except where a scene shows a recording light.
6. **Dark theme** is not an inversion. Paper becomes warm night (`#171512`), ink becomes warm ivory, and `live` brightens so it still reads as a lamp.
7. **Ember is only for connection marks.** It fills the `client-claude` and `client-openai` marks (tone 2, set with `--pixel-icon-2: var(--ember)`) inside their ink outline, and appears nowhere else. Those marks are FlowShip's own drawings, never a vendor's logo. In dark it stays deep instead of brightening, so the ivory outline still holds 3:1 against it.

## Addendum: the Code terminal and diffs

Inside the Code terminal and the diff view, the three pigments double as ANSI-like token colors (sepia for warnings and paths, moss for additions and success, slate for metadata), always next to a textual marker (+, -, !, $) so color never carries meaning alone. Each passes 4.5:1 on `paper-sunken` in both themes. Vermilion stays reserved for the live microphone; errors in the terminal use `mark` highlights.

## Addendum: Watch mode

While Flow controls the Mac in Watch mode, a ring in `mark` yellow frames the screen edge (stepped, dithered inward, never a gradient). It means "Flow is in control; press Esc to stop". Flow's pixel cursor uses ink outline, paper fill, and the Agent pigment `moss`, so it never reads as the user's own cursor and never borrows `live`.
