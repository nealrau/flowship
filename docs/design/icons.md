# Pixel icons

FlowShip draws every icon itself, by hand, on a pixel grid. There is no icon font, no icon library (no lucide, heroicons, radix icons), no CDN image, and no emoji anywhere in the product. Icons are plain data in TypeScript, rendered by one small React component. The same pipeline builds the app icon (a white ship on a black plate) and the menu bar icons.

## Where things live

| Path | What it is |
|---|---|
| `packages/ui/src/icons/icons.ts` | The 169 icon grids: a typed record of name to 16 strings of 16 characters. |
| `packages/ui/src/icons/PixelIcon.tsx` | `PixelIcon`, the React component. |
| `packages/ui/src/icons/paths.ts` | Grid to SVG path data (pixel runs merged into rectangles). Shared by the component and the scripts. |
| `packages/ui/src/icons/app-icon.ts` | The app icon: the white ship marks, the black plate, and each size's grid. |
| `packages/ui/src/icons/tray.ts` | 18 x 18 menu bar template icons: `idle` and `listening`. |
| `packages/ui/src/icons/cursor.ts` | Flow's pixel mouse: 24 x 24 sprite frames, legend, hotspot, and frame counts. |
| `packages/ui/src/icons/FlowCursor.tsx` | `FlowCursor`, the React component that draws a cursor frame, and `FlowActionSprite`, which draws a frame of an action animation. |
| `packages/ui/src/icons/cursor-actions.ts` | Flow's action animations: 24 x 24 sprites put together from hand-drawn motifs, each with its hotspot, frame rate, and loop or one-shot. |
| `packages/ui/src/icons/flow-actions.ts` | The action kinds (`FlowActionKind`), and for each its sprite, the still it shows on the way, its 16 px icon, and a short word. |
| `packages/ui/src/icons/index.ts` | Barrel export for all of the above. |
| `packages/ui/scripts/build-icons.mjs` | Writes every icon file the desktop app ships: the PNGs, `icon.icns`, `icon.ico`, and the tray PNGs. |
| `packages/ui/scripts/app-icon-raster.mjs` | Renders the app icon from `app-icon.ts`, and encodes the ICNS and ICO containers. |
| `packages/ui/scripts/preview-icons.mjs` | Writes contact sheets to `packages/ui/preview/` (gitignored, review only). |
| `packages/ui/scripts/icons.test.mjs` | `node --test` checks for every grid and every built file. |

Everything runs on Node built-ins (Node 22.18 or newer strips the TypeScript types on load, Node 26 is the project version) plus `scripts/lib/png.mjs`. Nothing to install.

## The grid

Each icon is 16 strings of 16 characters:

```ts
mic: [
  '................',
  '......111.......',
  '.....1...1......',
  // 13 more rows
],
```

- `.` is empty, `1` is tone 1, `2` is tone 2.
- **Padding.** The outer ring of pixels stays empty, so the live area is the inner 14 x 14. The test suite fails if any pixel touches the edge.
- **Stroke.** 1 px. 2 px only for emphasis: the glyphs inside `warning`, `info`, `error`, and `help`, and the `search` handle.
- **Solid glyphs.** Media transport is solid so it reads at a glance inside a button: `play`, `pause`, and `stop` share an 8 x 8 box, and the `record` dot is a 10 px circle because a circle looks smaller than a square of the same width. The `mic-live` capsule is solid on purpose. `github` is solid because GitHub's mark is: a disc with the cat cut out, so the page color shows through in both themes. The `mode-ghost` glyph is a solid ghost with two eyes knocked out, so it reads as a figure and not a no-entry sign. The `ship` mark is dense too, because it follows the logo's 16 px drawing pixel for pixel.
- **Stepped corners.** Boxes drop their corner pixel (a 1 px stepped radius), matching the stepped focus ring in `color.md`. Square corners are kept only where the object is square in life: `stop`, the `chip` body, the `shortcut` keys.
- **Circles** use symmetric step patterns, read as runs from the top edge toward the side: 14 px is 6, 2, 2, 6; 12 px is 4, 2, 2, 4; 10 px is 4, 1, 1, 4; 11 px (odd, for a center pixel) is 5, 2, 1, 5.
- **Diagonals** are either clean 45 degree single-pixel steps or a constant run length along the whole edge (2:1 on `play`, the `warning` triangle, `send`, and the bottom edge of the `agent` cursor). Never mixed runs on a straight edge. Parallel 45 degree lines sit at least three diagonals apart, or their corners touch and the pair reads as a smear.
- **Centering.** Even-width shapes center on the true middle, between columns 7 and 8. Shapes that need a single center pixel (a 1 px stem, a plus, a caret) center on column 7 and row 7, half a pixel up and left of true center, and every icon in the set makes the same choice.
- **Optical size.** Circles fill 14 x 14. Boxes, windows, and keycaps are 12 to 14 wide with stepped corners. Landscape objects (envelope, keyboard, laptop) are about 14 x 10, portrait ones (file, mic, nib) about 10 x 14. Thin glyphs such as chevrons are smaller (5 x 9) so their weight matches the rest.
- **No anti-aliasing.** A pixel is on or off. Render only at whole multiples of 16.

## Tones

| Tone | Character | Renders as |
|---|---|---|
| 1 | `1` | `currentColor` |
| 2 | `2` | `var(--pixel-icon-2, currentColor)` |

Two tones at most. Without the variable, tone 2 falls back to `currentColor`, so every icon is correct in one color. The app icons are the one exception: they carry their own colors (see The ghost and the app icons below). Fourteen icons use tone 2:

- `mic-live` (the capsule) and `record` (the dot) take `live`, and only while the microphone is open. That follows rule 1 of `color.md`: if something is vermilion, the mic is open.
- `mode-watch` (the screen ring) can take `mark`, matching the yellow ring drawn around the screen in Watch mode.
- `mode-rogue` (the crossed bones) can take any accent except `live`.
- `scribe` (the shaded vane), `agent` (the cursor's bevel) and `code` (the computer's top and side faces) take their mode's accent where a page sets it: sepia, moss and slate, with tone 1 in ink. The site's mode tabs do this. The desktop `ModeMark` colors the whole mark in the pigment instead.
- `runs-local` (the check on the screen) and `runs-cloud` (the arrow) can take a quiet pigment. See Where it runs below.
- `client-claude` and `client-openai` (the tile and the bubble) take `ember`, and `client-other` (the back window) takes `ink-muted`. See Connection marks below.
- `dictate` (the waveform beside the text caret) takes white on the notch and the neutral ink elsewhere, as the rest of the glyph does: dictation never takes a pigment. See Voice modes below.
- `ship` (the shaded half of each sail) follows `currentColor` by default, which makes the shaded halves solid. Set `--pixel-icon-2: var(--ink-muted)` to get the logo's light and shade.

```css
.dictation-pill[data-state="listening"] {
  --pixel-icon-2: var(--live);
}
```

## Voice modes

What the person's voice is for shows everywhere it can be seen (the notch's listening wings, the dictation popup, Settings > Keyboard, Home > How to dictate), always as an icon with a short label, mapped in one place (`apps/desktop/src/components/voice-mode.tsx`, `voiceVisual`):

| Mode | Icon | Label | Tint |
|---|---|---|---|
| Dictation (hold fn) | `dictate`: a text caret with a waveform | Dictating | neutral ink, white on the notch |
| Flow (fn + Control, "Hey Flow") | `agent`: Flow's own cursor mark | Flow | `mark` yellow, the waveform too |
| Edit by voice (fn + Option) | `voice-edit`: a pen over a line of text | Editing | neutral ink |

When "Hey Flow" turns a dictation into a request mid-utterance the badge cross-fades from Dictating to Flow in 180 ms (at once with Reduce Motion). On the notch the listening wings are 80 pt (`MODE_WING`), room for the icon and "Dictating" without running under the camera housing.



```tsx
import { PixelIcon } from '@flowship/ui';

<PixelIcon name="mic" />                          // 16 px, decorative
<PixelIcon name="mic-live" size={32} title="Listening" />
<PixelIcon name="settings" className="text-ink-muted" />
```

Everything is exported from the barrel `packages/ui/src/icons/index.ts`, which the package entry re-exports (`export * from './icons/index';`), so import from `@flowship/ui`. Avoid a bare `@flowship/ui/icons`: the `"./*"` export pattern maps it to a directory, which not every resolver expands to its index file.

- `name` is the typed `IconName` union, so a misspelled name fails the type check.
- `size` is in CSS pixels and must be a multiple of 16. Anything else is rounded to the nearest multiple (minimum 16) with one console warning per size, so pixels never blur.
- The SVG has `viewBox="0 0 16 16"` and `shape-rendering="crispEdges"`.
- **Accessibility.** Without `title` the icon is decorative: `aria-hidden="true"`. With `title` it becomes `role="img"`, labelled by a `<title>` element. For icon-only buttons, prefer an `aria-label` on the button itself and leave the icon decorative.
- **DOM size.** One `<path>` per tone. Each run of pixels in a row becomes a rectangle, and identical runs on consecutive rows merge into taller rectangles. Across the set that averages 13.0 subpaths per icon, with at most two elements.
- Other props (`style`, `data-*`, `ref`) pass through to the `<svg>`.
- Outside React, use `pixelIconPaths(name)` or `gridPath(grid, '1')` from `paths.ts`.

## Mode marks

The three modes are told apart by silhouette first and pigment second, like their orbs:

| Mode | Icon | Silhouette |
|---|---|---|
| Scribe | `scribe` | A feather quill with its nib to the lower left: a rachis between the lit vane and the shaded vane (tone 2), and an ink stroke under the nib. |
| Agent | `agent` | Flow's arrow cursor, the kite of the cursor sprite with its bevel in tone 2, with two line eyes: a little character. |
| Code | `code` | A computer at a three-quarter angle: a front face with a prompt, top and side faces in tone 2, on a keyboard slab. |

The test suite checks that no two marks share more than 35 percent of their pixels.

## Agent modes

Agent mode has four permission modes and two execution modes, one icon each:

- `mode-manual`: an open raised palm. Manual mode: Flow asks before every action.
- `mode-auto`: a ship's helm wheel (rim, spokes, handles past the rim), tying autopilot to the ship mark. Auto mode: a classifier runs safe steps and pauses unsafe ones.
- `mode-rogue`: a pirate flag on a pole, its crossed bones in tone 2. Rogue mode: never pauses, like bypassing permissions.
- `mode-custom`: a rule list with two switch toggles, one on and one off. Custom mode. It reads as toggles, unlike the knobs on lines in `sliders`.
- `mode-watch`: an eye inside a square screen ring, with the ring in tone 2 so it can take the Watch mode yellow. Watch execution: Flow works on screen while you watch.
- `mode-ghost`: a ghost, a domed head, two tall eyes knocked out, and a hem with three notches. Ghost execution: Flow works in the background. It is solid by design: at 16 px an outlined head read as a no-entry sign.

## Connection marks

Connect an app groups its setups by app family (`setupGroups` in `apps/desktop/src/lib/mcp-setup.ts`), and each group card carries one of these marks. They are FlowShip's own drawings. They do not redraw, trace, or imitate any company's logo, symbol, or mascot, so no asterisks, starbursts, knots, or rosettes. The group's name says which apps it covers.

- `client-claude`: a stepped rounded tile with a bold capital C knocked out of it.
- `client-openai`: a speech bubble with a small `>_` prompt knocked out of it, for chat and code together.
- `client-other`: two overlapping app windows, the front one in ink and the back one in tone 2.

The tile and the bubble are tone 2 inside a tone 1 outline. Their letter and prompt are knocked out, not drawn, so they still read when tone 2 falls back to `currentColor`. Set tone 2 to `ember` for the first two, and to `ink-muted` for the third:

```tsx
<PixelIcon name="client-claude" size={32} className="text-ink [--pixel-icon-2:var(--ember)]" />
<PixelIcon name="client-other" size={32} className="text-ink [--pixel-icon-2:var(--ink-muted)]" />
```

`ember` (`#C06A1A` light, `#C86D1E` dark) is used for nothing else. `scripts/contrast.mjs` checks the fill against paper and raised paper, and the ink outline against the fill, at 3:1 or better in both themes (`docs/design/color.md`).

## Where it runs

An icon-only marker beside a feature or mode title says at a glance whether the work stays on the Mac or goes to the cloud. Code and plugins are cloud; basic Agent is local. There is no text next to it, only a hover tooltip, so each marker reads by shape alone:

- `runs-local`: a laptop with a solid check on its screen, "stays on your Mac".
- `runs-cloud`: a cloud with a solid arrow rising into it, "goes to the internet".

They are drawn to read apart from each other and from `laptop`, `offline`, `wifi`, `globe`, `upload` and `download` at 16 px; the contact sheet lines them up. A first cloud with a dotted trail under it read as an umbrella at 16 px, so the arrow now rises from the cloud's own base.

Suggested tone 2: `moss` for `runs-local` and `slate` for `runs-cloud`. Both pass 3:1 as graphics on paper and on raised cards, in both themes, and `scripts/contrast.mjs` checks them. Green reads as safe at home and blue grey as sky. The pairing also matches the modes, since basic Agent (moss) is local and Code (slate) is cloud. `docs/design/color.md` currently keeps moss and slate to the mode orbs and switcher ticks, so adopting this means widening those two rows. Otherwise leave tone 2 as `currentColor`: the shapes do the work.

```tsx
<PixelIcon name="runs-local" title="Runs on your Mac" className="text-ink [--pixel-icon-2:var(--moss)]" />
<PixelIcon name="runs-cloud" title="Uses the cloud" className="text-ink [--pixel-icon-2:var(--slate)]" />
```

Give each marker a `title` (or an `aria-label` on its trigger), because no visible text says what it means.

## The icons

| Group | Icons |
|---|---|
| Voice | `mic` `mic-off` `mic-live` `record` `waveform` `sound-on` `sound-off` |
| Playback | `play` `pause` `stop` `skull` (the Kill Switch, drawn on red beside Stop) |
| Status | `check` `cancel` `warning` `info` `error` `help` `spinner` |
| Mode marks | `scribe` `agent` `code` |
| Agent modes | `mode-manual` `mode-auto` `mode-rogue` `mode-custom` `mode-watch` `mode-ghost` |
| Connections | `client-claude` `client-openai` `client-other` |
| Where it runs | `runs-local` `runs-cloud` |
| Brand | `ship` (the FlowShip mark: the logo's two-masted ship, from its 16 px drawing) |
| Keys | `keyboard` `fn-key` `escape-key` `command-key` `shift-key` `option-key` `control-key` `return-key` `shortcut` |
| Writing | `style` (feather pen) `polish` (broom, instead of a magic wand) `edit` `text-cursor` `dictionary` `context` (contact card: what Flow knows) `snippet` `language` `bubble` |
| Navigation | `arrow-up` `arrow-down` `arrow-left` `arrow-right` `chevron-up` `chevron-down` `chevron-left` `chevron-right` `external` `link` |
| Actions | `plus` `minus` `close` `menu` `more` `drag` `search` `filter` `refresh` `undo` `redo` `copy` `clipboard` `trash` `download` `upload` `send` `pin` |
| Files | `folder` `folder-open` `file` `file-diff` `package` `branch` (source code in general) `github` (only as the link to FlowShip's repository on GitHub) |
| Time | `history` `clock` `calendar` `bell` |
| Flow's actions | `act-click` `act-double-click` `act-right-click` `act-choose` `act-drag` (a closed hand) `act-scroll` (a wheel mouse with arrows) `act-hover` (Flow's arrow with a glint) `act-web-search` (a lens over a globe) `act-hear` (sound arcs into an ear) `act-wait` (an hourglass) `act-paused` (an open hand, "after you"). See Flow's action animations below for the kinds that borrow other icons. |
| Windows | `app-window` `browser` `sidebar` `terminal` `shell` `notch` (the top of a MacBook screen with its notch, for Flow's notch settings) |
| Appearance | `sun` `moon` `laptop` (light, dark, follow the system) |
| System | `settings` `sliders` `power` `chip` (local processing) `bolt` `wifi` `offline` `globe` `lock` `unlock` `shield` `key` `eye` `eye-off` `user` `accessibility` `mail` `shopping-bag` (app store) |

`cancel` is a cross in a circle (abandon this dictation). `close` is a bare cross (dismiss a window or sheet). `spinner` is three quarters of a ring: rotate it in 90 degree steps (`steps(4)`) so it stays on the pixel grid.

## The ghost and the app icons

In Ghost mode the screen shows one small indicator: the ghost, and the app Flow is using. `appIconFor(id, name?)` in `packages/ui/src/icons/apps.ts` maps a macOS bundle id, a Windows executable name (or path) or a display name to one of these icons, and always returns one: `app-generic` when the app has no icon of its own. A web app used inside a browser (Gmail) is found by name before the browser's id. `appIconNames` lists them for tests. **Callers must use `appIconFor` and `appIconNames`, never pick app icons by the `app-` prefix**: `app-window` is a general icon, not an app icon.

`app-google` is a chunky pixel letter G in one color, blue (2 to 3 px strokes, open on the right above a short bar), found by the id or the name `google`. It is not Google's logo: the letter in four colors would be, so it has one. It sits before the words on the two Sign in with Google buttons (the site's pricing section and the app's Account section), decorative and hidden from screen readers because the words already say Google.

How ids and names are matched: `id` is a macOS bundle id or a Windows executable name or path, and a known id always wins. Only the last segment of a path counts, except that a macOS path is read through its outermost `.app` folder (`/Applications/Safari.app/Contents/MacOS/Safari` is Safari), helper executables such as `msedgewebview2.exe` always give `app-generic`, and bundle ids match on whole dot-separated parts, so a folder called `Claude` or an id ending in `monochrome` means nothing. `name` is the app's display name, never a window title, matched whole (also without a `Microsoft`, `Apple`, `Google` or `Mozilla` prefix), so `Release Notes` and `Word Count` get `app-generic`. A web app's name (Gmail) counts only when the id is a browser's id or empty. The function never throws and never returns a name outside `appIconNames`. `node packages/ui/scripts/preview-icons.mjs` writes `packages/ui/preview/apps.png` with all of them, light and dark, at 4x, 2x and 1x.

### Colors

Each app icon has its own colors, so the app is found by color before its shape is read. The grid of an app icon uses `1` for the ink (`currentColor`) and the letters `a` to `d` for the icon's own colors. `iconPalettes` in `icons.ts` lists them per icon: the first color paints `a`, the next `b`, and so on. `PixelIcon` draws them as fixed fills over the ink, so an app icon looks the same in every place it is used. Tone `2` is not used in app icons.

The rules:

- **Four colors at most** for one icon, counting the ink.
- **Big chunky pixels.** Color fills whole shapes. A detail is 2 px wide where the drawing allows it.
- **Colors that fit the app, never its logo.** The swatches are FlowShip's own (21 of them, named at the end of `icons.ts`: red, rose, pink, coral, orange, amber, yellow, green, sea, teal, blue, indigo, violet, purple, plum, brown, grey, white, black, sky, mint). An icon takes the colors people know the app by, in a drawing that is not the app's mark: Chrome is three rings, not three segments; Slack is a hash with colored crossings, not four pills; Figma is a frame with four colored handles; Google is a letter in one color.
- **Reads on both papers.** At least three quarters of the pixels on an icon's outer edge stand out by 3:1 or more from the light paper (`#F5F0E6`) and from the dark paper (`#171512`). Yellow, white, sky, mint and black cannot do that, so they are used inside a shape or on a small part of its edge. A test checks every icon.
- **FlowShip's own logo, app icon and menu bar icons stay monochrome.** Only the icons of other apps are colored.

**Every icon is original.** Each one draws the idea of the app, never its official logo. Where two apps share an idea they are told apart by a simple honest mark. Where an idea could only be recognized by imitating a trademarked shape, a different idea was chosen (listed after the table). One line per icon, the idea it is drawn from:

| Icon | Idea |
|---|---|
| `mode-ghost` | A drifting sheet: a round head with two round eyes set low, and a body that trails off to the lower left in a wavy tail. |
| `app-safari` | A compass: a blue disc with a needle, red at the top and white at the bottom. |
| `app-chrome` | A lens: a red ring, a yellow ring and a blue center. |
| `app-firefox` | An orange flame with a yellow heart on a violet disc. |
| `app-edge` | Two waves, mint and white, on a blue disc. |
| `app-arc` | An arch inside an arch, coral over indigo. |
| `app-mail` | A blue envelope with a white flap line and a red unread badge. |
| `app-gmail` | A white envelope with a red frame and a bold red flap, found by name when a browser is the app. |
| `app-outlook` | A blue envelope with a solid teal block in its lower corner, the calendar reduced to one mark so it reads at 1x. |
| `app-messages` | A green speech bubble with three white dots. |
| `app-whatsapp` | A sea green chat bubble with one bold white check mark (delivered). |
| `app-teams` | Two people, indigo in front and purple behind. |
| `app-slack` | A plum hash mark, the channel sign, with teal and yellow crossings. |
| `app-discord` | An indigo headset with a pink microphone boom, for voice chat. |
| `app-zoom` | A solid blue video camera. |
| `app-facetime` | A green video camera with a white smiling face. |
| `app-music` | A pair of beamed notes in rose. |
| `app-spotify` | A green disc with black sound level bars. |
| `app-photos` | A picture: blue sky, a yellow sun and green hills. |
| `app-app-store` | A blue shopping bag with a white download arrow. |
| `app-claude` | A coral speech bubble with a white letter C. |
| `app-chatgpt` | A speech bubble in the ink with sea green lines of text. |
| `app-codex` | A window in the ink with teal code brackets and an orange slash. |
| `app-terminal` | A black screen in a grey frame with a green prompt and cursor. |
| `app-vs-code` | A pair of blue curly braces with a teal dot between them. |
| `app-xcode` | A hammer, the build tool: a blue head on a brown handle. |
| `app-finder` | A blue window with a sky blue sidebar and a white list. |
| `app-file-explorer` | A folder: amber back, yellow front. |
| `app-system-settings` | A grey gear with a black hub. |
| `app-notes` | A note page with a yellow top band and amber lines. |
| `app-calendar` | A month page with a red header and a grid of grey days, today in red. |
| `app-reminders` | A to-do list with blue, red and orange check boxes. |
| `app-maps` | A green map with a sky blue river and a red pin. |
| `app-textedit` | A white text page in a grey frame with a blue cursor on its last line. |
| `app-preview` | A white page in a teal frame showing a small picture: a yellow sun and green hills. |
| `app-pages` | A white text page in an orange frame with a brown pen across it. |
| `app-numbers` | A green tile holding a white bar chart. |
| `app-keynote` | A blue slide screen with white lines, on a stand. |
| `app-word` | A blue text page: a bold white heading bar and white lines of text. |
| `app-excel` | A green spreadsheet: a header row, two columns and white rows, one block of cells in mint. |
| `app-powerpoint` | An orange slide beside a column of thumbnails, with white title bars. |
| `app-notion` | A page built from blocks: ink, red, blue and amber. |
| `app-figma` | A blue design frame with red, purple, green and blue handles on its four corners. |
| `app-google` | A chunky letter G in blue. |
| `app-generic` | A grid of four tiles, three in the ink and one grey: any app. |

Logo-like shapes avoided: Spotify (the logo is three curved arcs) is a disc with sound bars; Claude and ChatGPT are speech bubbles with a letter C or lines of text, not a starburst or a knot; Gmail is a flap, not the M envelope; Figma is a design frame with handles, not five rounded shapes; Chrome is a lens, not three colored segments; Finder is a window with a sidebar, not a split face; Notion is a page of blocks, not a boxed letter N; App Store is a bag with an arrow, not the three-tool A; WhatsApp is a bubble with a check mark, not a bubble with a handset; Outlook is an envelope with a calendar block, not an O tile; Word is a text page and PowerPoint a slide frame, not a W or a pie; the ghost is a drifting sheet with a tail, not a domed body with a notched hem. Cursor has no icon of its own and gets `app-generic`.

## Brand artwork

### App icon

The app icon is minimal on purpose: a white ship on a black plate, and nothing else. No greys, no bevel, no shadow, no water. The ship is a mark of its own, drawn for the icon on a unit grid in one color: two masts with blocky square sails (a top sail and a course on each), a pennant on the main mast, a bowsprit, and the hull. It echoes the two-masted logo from `@flowship/art`, which stays detailed and grey on the site and in the docs; the icon has to read at 16 px in a Finder list as well as at 1024 in the Dock, and one flat color does that.

`packages/ui/src/icons/app-icon.ts` holds both marks (`APP_ICON_MARKS`: the large one, 16 x 13 units, and a small one, 12 x 9, for 16 to 48 px), the plate for each grid (`APP_ICON_ARTS`), and the two colors (`APP_ICON_COLORS`: plate `#000000`, ship `#FFFFFF`). The plate is a square with stepped corners, the pixel-drawn version of the macOS rounded square. Every size is a whole-number scale of one grid, and nothing is resampled:

| Size | Grid | Plate | Mark | Scale |
|---|---|---|---|---|
| 16, 32, 48 | 16 units | 14 units, corners step 2, 1 | small | 1x, 2x, 3x |
| 24 (Windows) | 24 units | 20 units, corners step 2, 1 | small | 1x |
| 64, 128, 256, 512, 1024 | 32 units | 26 units, corners step 5, 3, 2, 1, 1 | large | 2x, 4x, 8x, 16x, 32x |

At 1024 the plate is 832 px, the 824 px body of the macOS icon grid, inside a 96 px transparent margin where the system draws its own shadow. The tests check that every size lands on whole pixels, that each mark is one connected shape centered across its plate with a unit of black around it, and that the icon holds only black, white, and clear pixels.

`build-icons.mjs` writes every file the desktop app uses into `apps/desktop/src-tauri/icons/`:

| File | Contents |
|---|---|
| `source/app-icon-1024.png` | 1024 |
| `icon.png` | 512 |
| `128x128@2x.png`, `128x128.png`, `32x32.png` | 256, 128, 32 (listed in `tauri.conf.json`) |
| `icon.icns` | macOS: 16 and 32 as legacy RLE entries (`is32` with `s8mk`, `il32` with `l8mk`), and PNG entries for 16@2x, 32@2x, 128, 128@2x, 256, 256@2x, 512, 512@2x |
| `icon.ico` | Windows: the app, the taskbar, and the NSIS installer. PNG entries at 16, 24, 32, 48, 64, 256 |

Do not run `tauri icon`. The build writes the `.icns` and `.ico` itself, and `tauri icon` would resample the pixels smoothly and overwrite these files with blurred copies. The tests decode both containers and compare every image with the renders pixel for pixel, and macOS's own `iconutil` decodes the `.icns` to the same pixels.

### Menu bar icons

`tray.ts` holds two 18 x 18 template grids: the logo's ship reduced to one bit, with its spars and hull black and its sail panels cut out. The build writes `tray-idle.png`, `tray-idle@2x.png`, `tray-listening.png`, and `tray-listening@2x.png` (18 and 36 px) to `apps/desktop/src-tauri/icons/tray/`, where `src/tray.rs` embeds them. They are pure black plus transparency, so macOS tints them for light, dark, and highlighted menu bars (`TrayIconBuilder::icon_as_template(true)`).

The system picks the color, so the state has to change the shape:

- **idle:** the ship over a calm waterline.
- **listening:** the ship riding a two-row sound wave.

The test suite fails if the two states differ by fewer than 12 pixels, or if any tray PNG has a pixel that is not opaque black or fully transparent.

### Favicon

The site favicon belongs to `@flowship/art`. `packages/art/scripts/logo.mjs` writes `apps/site/public/favicon-logo.png` (the 32 px logo), and `apps/site/index.html` links it. This pipeline no longer writes a favicon.

## Flow's pixel mouse

While Agent mode works on the computer, Flow shows its own cursor. In Watch mode it moves inside the yellow ring drawn around the screen. In Ghost mode it moves on its own while the user keeps working with their own pointer. So it must never be mistaken for the macOS pointer:

- **A light body in both themes.** The macOS pointer is a black arrow with a white outline. Flow's is paper with an ink outline, and the outline and body do not flip in the dark theme, because a dark arrow with a light outline would be the macOS pointer.
- **No stem.** The arrowhead's tail carries Flow's four-point star, the Agent mark, in moss, and a moss bevel runs inside the right edge.
- **Pixel steps,** never smooth curves.

Each frame is hand drawn on a 24 x 24 grid in `cursor.ts`. Render at whole multiples only: `scale` 1 is 24 CSS px, 2 is 48.

| Key | Role | Token | Light | Dark |
|---|---|---|---|---|
| `k` | Outline | `--ink`, pinned | `#1D1A16` | `#1D1A16` |
| `w` | Body | `--paper-raised`, pinned | `#FBF8F1` | `#FBF8F1` |
| `m` | Star, bevel, ripple | `--moss` | `#55703D` | `#97B27D` |
| `y` | Bright star core, tip glint, ripple | `--mark` | `#F2D257` | `#E4C24E` |

Live vermilion is never used. Each color can be overridden with `--flow-cursor-outline`, `--flow-cursor-body`, `--flow-cursor-accent`, and `--flow-cursor-glint`. Without those overrides, the outline and body use their pinned light values, and the accent and glint follow `--moss` and `--mark`.

| State | Frames | What changes |
|---|---|---|
| `move` | 1 | The default pointer. |
| `point` | 1 | Pointing at a target: the star brightens with a mark core and the tip glints. |
| `click` | 2 | The arrow is pressed 1 px down and right. Frame 0 draws two ripple rings around the hotspot (radius 2 in moss, radius 4 alternating moss and mark). Frame 1 draws the outer ring (radius 6, alternating). Moss carries the ripple on light screens and mark carries it on dark ones. |
| `think` | 3 | The star twinkles: small, medium, then large and bright. |

**Hotspot.** `FLOW_CURSOR_HOTSPOT` is `{ x: 6, y: 6 }`, the arrow tip, in grid pixels. It is the same in every state, so the overlay can switch states without the cursor jumping. Click frames leave the hotspot pixel itself clear, because that is where the click lands.

```tsx
import { FlowCursor, flowCursorHotspot } from '@flowship/ui';

const tip = flowCursorHotspot(2); // { x: 12, y: 12 } at scale 2
<FlowCursor
  state="click"
  frame={tick}
  scale={2}
  style={{ position: 'fixed', left: target.x - tip.x, top: target.y - tip.y }}
/>
```

`frame` wraps around the state's frame count (`FLOW_CURSOR_FRAME_COUNTS`), so a ticking counter works. The SVG sets `pointer-events: none` and is decorative unless given a `title`. The overlay owns the animation. Suggested timing: about 90 ms per click frame, played once, and about 180 ms per think frame, looped. The yellow screen ring is drawn by the overlay too, not by the sprite.

## Flow's action animations

So a person can see at a glance what Flow is doing, its cursor plays a short pixel animation for each kind of action. The native side tags every cursor event (`cursor.kind` on 'agent-visual') and every task step ('agent-task' step `action`) with the kind (`ActionKind`, src-tauri agent/types.rs); done and failed come from the task's own events. The sprites are 24 x 24 frames on the cursor's grid with the cursor's legend, put together in `cursor-actions.ts` from small hand-drawn motifs (the bare arrow, the star, ripple rings, key caps, a hand, a lens, an hourglass), so they read as one family. Most keep Flow's arrow with a badge where the star sits, so the cursor is still Flow's own.

| Kind | Lands (sprite) | On the way | Icon |
|---|---|---|---|
| `click` | Press in, a ripple at the exact point, rest with the star lit. Once, 250 ms. | Arrow, star lit | `act-click` |
| `double-click` | Two presses, the second with both rings. Once, 286 ms. | Arrow, star lit | `act-double-click` |
| `right-click` | A ripple opening to the right, a mouse with its right button lit. Once, 300 ms. | The mouse badge | `act-right-click` |
| `type` | The cursor becomes a text caret; tiny keys tap below it and the caret flickers. Loop. The overlay also flickers a mark bar under the field. | Arrow with the key caps | `text-cursor` |
| `keys` | A key cap pressed twice. Once, 333 ms. The overlay shows the combo as key caps (cmd + S) beside the cursor for 600 ms. | The key cap | `command-key` |
| `choose` | A tick runs down a list and lands, lit. Once, 333 ms. | The list | `act-choose` |
| `drag` | An open hand reaches; a closed hand holds while it moves; it lets go with a puff. Once, 250 ms. | Open hand | `act-drag` |
| `scroll-up`, `-down`, `-left`, `-right` | A wheel mouse whose wheel turns, with motion lines the way the page moves. Loop. | First frame | `act-scroll` |
| `hover` | The star lights and the tip glints. Once, 250 ms. | Arrow, star lit | `act-hover` |
| `read` | A scan bar runs down lines in the badge; the overlay sweeps one subtle mark line down the screen. Loop. | First frame | `eye` |
| `think` | The base `think` frames, unchanged. | | `agent` |
| `zoom` | The cursor becomes a lens whose glint travels. Loop. | First frame | `search` |
| `search` | A small lit lens passes over a globe. Loop. | First frame | `act-web-search` |
| `web-read` | A page's lines roll up under a mark line. Loop. | First frame | `globe` |
| `hear` | Sound arcs travel into an ear. Loop. | First frame | `act-hear` |
| `draw` | The cursor becomes a pencil that wiggles over a short stroke. Loop. | First frame | `edit` |
| `wait` | An hourglass runs. Loop. | First frame | `act-wait` |
| `paused` | A small open hand, "after you", waves. Loop. | First frame | `act-paused` |
| `done` | A check with a small burst. Once, 300 ms. | | `check` |
| `failed` | A short shake with a mark "!". Once, 286 ms. | | `warning` |

**Hotspots.** Each sprite has its own (`flowActionSprites[name].hotspot`): the arrow tip (6, 6) wherever the arrow stays, the caret's middle (6, 9), the palm (12, 12), the lens centre (6, 6), the pencil tip (6, 9). Place a sprite with `flowActionHotspot(name, scale)`; the point Flow acts on stays put when the look changes.

**Timing.** One-shots play once in under 400 ms (`FLOW_ACTION_ONE_SHOT_MS`) and rest on their last frame; loops repeat while the action lasts and hold still on their first frame after `FLOW_ACTION_LOOP_MS` (2.4 s). Frames are swapped on timers, never a frame loop, and nothing is awaited by the task: the animation runs beside the action. Reduce Motion and Ghost mode's calm cursor show the still with no timer. The overlay shows the action's still while the cursor glides toward it, plays the sprite when it lands, and between actions thinks, or shows the step Flow is doing in place (reading, looking closely, searching the web, reading a page, hearing, drawing, waiting, paused, done, failed).

The notch's card shows the kind's icon beside Flow's step line, and the companion shows it in its bubble beside the working line. `#/flow-preview` in the browser preview shows every kind side by side: the sprite playing, its still on the way, every frame, and its icon in the step line and the bubble; `?reduced` shows the stills.

## Commands

```sh
node packages/ui/scripts/build-icons.mjs      # app icon (PNGs, icns, ico) and menu bar icons
node packages/ui/scripts/preview-icons.mjs    # contact sheets (icons, mode marks, connection marks, where it runs, brand, cursor) in packages/ui/preview/
node --test packages/ui/scripts/icons.test.mjs
```

To run them through pnpm, add these to `packages/ui/package.json`:

```json
"build:icons": "node scripts/build-icons.mjs",
"preview:icons": "node scripts/preview-icons.mjs",
"test:icons": "node --test scripts/icons.test.mjs"
```

The tests check that:

- every grid is exactly 16 strings of 16 characters, using only `.`, `1`, and `2` (an app icon: `.`, `1` and `a` to `d`)
- exactly the app icons have a palette, of four colors at most counting the ink, and the grid's letters match it
- every app icon reads on the light and on the dark paper (three quarters of its edge pixels at 3:1 or more)
- the padding ring is empty
- names are kebab-case, and every required icon exists
- no two icons share a silhouette
- the three mode marks overlap by less than 35 percent
- the tray grids are 18 x 18 and the two states differ in shape
- the merged path rectangles cover every pixel exactly once
- every app icon size lands on whole pixels, and the large plate follows the macOS icon grid
- the plates are closed, the icon is greys only with no half-transparent pixels, and its ship is the logo pixel for pixel
- every built PNG exists at its documented size and matches its render, and the tray PNGs are valid template images
- `icon.icns` holds every macOS slot (its legacy 16 and 32 px entries decode to the renders) and `icon.ico` holds six matching PNG entries
- the 1024 source keeps a transparent macOS margin around the plate
- every cursor frame is a 24 x 24 grid drawn only from the legend, with the documented frame counts
- the cursor hotspot is the arrow tip, click frames press 1 px away from it, and the ripple is centred on it
- every cursor frame is distinct, nothing is live vermilion, and the outline and body stay pinned in both themes
- every action sprite frame is a 24 x 24 grid from the cursor legend with an outline and a body, and no frame repeats the one before it
- every action sprite has a hotspot on the grid and a frame rate, one-shots take 400 ms at most and a loop's cycle fits its cap, and sprites that keep the arrow keep its tip on the arrow's hotspot
- every action kind has a sprite, a still for the way there, and an icon that exists

The built-file checks read what `build-icons.mjs` wrote, so run the build before the tests.

## Adding or changing an icon

1. Draw the grid in `icons.ts`, in the group it belongs to. Keep the padding ring empty and follow the stroke, corner, and diagonal rules above.
2. Run the preview and look at it at 1x, in both themes, next to its neighbours. Check that it reads at 16 px and matches their weight.
3. Run the tests. The new name joins the `IconName` type automatically.
4. If the change touches `app-icon.ts` or `tray.ts`, or the logo in `@flowship/art` changes, run the build and commit the regenerated files.

## Review notes

The set was reviewed on contact sheets in three passes, plus later additions:

1. **First pass.** Drew all 102 icons, then cut the solid transport glyphs from 10 x 10 to 8 x 8 (a 10 px solid square outweighed every outline icon). Gave `stop` square corners, because at 8 px stepped corners made it read as a dot. Enlarged `key`. Redrew `language` with larger glyphs. Gave `undo` and `redo` larger heads. Replaced a busy diagonal `link` with a horizontal one, and an arrow-like `send` with a notched paper plane. Replaced a cramped `$` in `shell`, and swapped `snippet`'s inner lines (which read as `=`) for empty braces.
2. **Second pass.** Centered `control-key` vertically, made the `filter` spout symmetric, and tested five slash placements for `offline`. Shifted the app icon's mast and sail two columns left so the sail sits over the hull. Raised the bow with a sheer line so the hull reads as a boat rather than a tray. Rebuilt the favicon on a borderless tile, because two dots in a 16 px bubble read as a face.
3. **Third pass.** Regrouped the source so pairs sit together (`eye` and `eye-off`, `wifi` and `offline`, `sun`, `moon`, and `laptop`), then confirmed every grid survived byte for byte.
4. **Added on request.** `github`, a pixel version of GitHub's mark, drawn to a grid supplied and reviewed by the user. It is used only to link to the repository, so `branch` stays the icon for source code in general. It is heavier than the outline icons by design, like the mark it stands for.
5. **Monochrome app icon.** Following the logo feedback (white, blacks, greys), the colored speech-bubble boat was retired. The app icon is now the logo's ship on the badge's grey plate, built from `renderLogo` so it cannot drift from the logo. The menu bar icons are the same ship in one bit, over calm water when idle and a sound wave while listening. I compared corner steps (4, 2, 1, 1 against 5, 3, 2, 1, 1) and face sizes (22 against 24 plate pixels) at every size. The rounder corner and the 24 pixel face match the macOS body size best, at the cost of a slightly smaller ship.
6. **The `ship` icon follows the logo.** Redrawn from the logo's 16 px drawing (`renderLogo` at 16) without the sea. Spars, edges, hull and pennant are tone 1, the shaded half of each sail is tone 2, and the lit half is clear. The logo fills the whole 16 px square, so the icon drops the 2 px bowsprit and one hull row to keep the 1 px padding. Of the rows I could drop (keel, lower hull, wale, pennant), the lower hull row keeps both the speech-bubble pennant and a tapered keel. I checked both places it appears at their real sizes and backgrounds, light and dark: onboarding's last step (16 px, ink, beside muted text) and Settings, About (32 px, ink on the quiet panel).
7. **Minimal app icon (D78).** On the request for a minimalistic icon with a black back and a white logo, the grey plate, its bevel and shadow, and the detailed grey ship were replaced by one white ship on one black plate. Thresholding the logo to one color came out noisy (outlines and shading turned into stray specks), so the ship was redrawn for the icon: two masts, blocky sails separated by single-unit gaps where the yards are, a pennant, a bowsprit, and a hull, with a smaller drawing for 16 to 48 px. Checked at 16, 24, 32, 48, 64, and 1024 on a mid grey page.
7. **New mode marks.** At the user's request the nib, star and prompt became a quill, a cursor character and a computer. The quill is cut from a leaf profile along a 45 degree rachis, so its outline stays continuous. The cursor borrows the kite and bevel of Flow's cursor sprite, so the Agent mark and the on-screen cursor are one character. The computer's first drafts spilled past the padding, so its depth is one top row and one side column. I checked all three at 16 and 32 px, light and dark, in every coloring they get: ink with the accent as tone 2 (the site tabs), plain `currentColor`, the desktop `ModeMark` in pigment (switcher, history, approvals, onboarding), the moss `agent` icons in Agent mode, and paper on ink in the primary button.
9. **Colored app icons.** At the owner's request the app icons got their own colors: a palette of up to four colors per icon, counting the ink, from 21 swatches of FlowShip's own. The outline drawings were redrawn as filled shapes, because a 1 px colored outline is too thin to carry a color at 16 px. Yellow and white fail on the light paper and black on the dark one, so each icon keeps a readable color or the ink on its edge; a test measures that on both papers. Two things changed after the first sheet: the pen on Pages was ink and vanished against its white page on the dark paper (now brown), and the Google letter stays in one color, because four colors would make it the logo. FlowShip's own logo, app icon and menu bar icons stay monochrome.
8. **Connection marks.** Three original marks for the app families in Connect an app, with `ember` added to the tokens for them. The tile and bubble are filled and their C and prompt are knocked out, so they survive one-color rendering. A stray knocked-out column in the first bubble draft made `>_` read as a box, and was filled in. I checked them at 16 and 32 px, light and dark, on paper and on a raised card, with ember and with `currentColor`.
9. **Where it runs.** `runs-local` and `runs-cloud`, icon-only markers for feature and mode titles. A check beat a house on the laptop screen: at 16 px the house turned into a blob. The cloud lost its dotted trail, which made it read as an umbrella. I checked both beside a title at 16 and 32 px, light and dark, tinted and in `currentColor`, and in a row with the look-alikes.

Known weak spots, worth another look in context:

- `offline`: the slash through two arcs is the busiest glyph in the set.
- `shortcut`: two linked squares is abstract. It may need a label wherever it appears.
- `language`: the 文 glyph is only 7 px, so it reads as the translate pictogram more than as a character.
- `control-key` and `chevron-up` are the same caret at two sizes, which is true to the keyboard symbol but easy to mix up.
- `globe`: two latitudes plus a meridian is dense at 1x.
- `history`: its counterclockwise arrowhead is small next to the clock hands.
- `style` and `scribe` are both feather pens. `style` is a slim outline feather, `scribe` a full two-tone quill with an ink stroke. They read apart side by side, but `style` could take a different subject.
