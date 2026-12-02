# Pixel icons

FlowShip draws every icon itself, by hand, on a pixel grid. There is no icon font, no icon library (no lucide, heroicons, radix icons), no CDN image, and no emoji anywhere in the product. Icons are plain data in TypeScript, rendered by one small React component, and the same data drives the app icon, the menu bar icons, and the site favicon.

## Where things live

| Path | What it is |
|---|---|
| `packages/ui/src/icons/icons.ts` | The 109 icon grids: a typed record of name to 16 strings of 16 characters. |
| `packages/ui/src/icons/PixelIcon.tsx` | `PixelIcon`, the React component. |
| `packages/ui/src/icons/paths.ts` | Grid to SVG path data (pixel runs merged into rectangles). Shared by the component and the scripts. |
| `packages/ui/src/icons/app-icon.ts` | 32 x 32 app icon and 16 x 16 favicon, with their indexed palette. |
| `packages/ui/src/icons/tray.ts` | 18 x 18 menu bar template icons: `idle` and `listening`. |
| `packages/ui/src/icons/cursor.ts` | Flow's pixel mouse: 24 x 24 sprite frames, legend, hotspot, and frame counts. |
| `packages/ui/src/icons/FlowCursor.tsx` | `FlowCursor`, the React component that draws a cursor frame. |
| `packages/ui/src/icons/index.ts` | Barrel export for all of the above. |
| `packages/ui/scripts/build-icons.mjs` | Writes the Tauri PNGs, the 1024 source, the tray PNGs, and the favicons. |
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
- **Stroke.** 1 px. 2 px only for emphasis: the glyphs inside `warning`, `info`, `error`, and `help`, the `search` handle, and the 2 x 2 tips of the `agent` star.
- **Solid glyphs.** Media transport is solid so it reads at a glance inside a button: `play`, `pause`, and `stop` share an 8 x 8 box, and the `record` dot is a 10 px circle because a circle looks smaller than a square of the same width. The `code` cursor and the `mic-live` capsule are solid on purpose. `github` is solid because GitHub's mark is: a disc with the cat cut out, so the page color shows through in both themes. The `mode-ninja` hood is solid so it reads as a mask, not a no-entry sign.
- **Stepped corners.** Boxes drop their corner pixel (a 1 px stepped radius), matching the stepped focus ring in `color.md`. Square corners are kept only where the object is square in life: `stop`, the `chip` body, the `shortcut` keys.
- **Circles** use symmetric step patterns, read as runs from the top edge toward the side: 14 px is 6, 2, 2, 6; 12 px is 4, 2, 2, 4; 10 px is 4, 1, 1, 4; 11 px (odd, for a center pixel) is 5, 2, 1, 5.
- **Diagonals** are either clean 45 degree single-pixel steps or a constant run length along the whole edge (2:1 on `play`, the `warning` triangle, `send`, and the `scribe` nib). Never mixed runs on a straight edge. Parallel 45 degree lines sit at least three diagonals apart, or their corners touch and the pair reads as a smear.
- **Centering.** Even-width shapes center on the true middle, between columns 7 and 8. Shapes that need a single center pixel (a 1 px stem, a plus, a caret) center on column 7 and row 7, half a pixel up and left of true center, and every icon in the set makes the same choice.
- **Optical size.** Circles fill 14 x 14. Boxes, windows, and keycaps are 12 to 14 wide with stepped corners. Landscape objects (envelope, keyboard, laptop) are about 14 x 10, portrait ones (file, mic, nib) about 10 x 14. Thin glyphs such as chevrons are smaller (5 x 9) so their weight matches the rest.
- **No anti-aliasing.** A pixel is on or off. Render only at whole multiples of 16.

## Tones

| Tone | Character | Renders as |
|---|---|---|
| 1 | `1` | `currentColor` |
| 2 | `2` | `var(--pixel-icon-2, currentColor)` |

Two tones at most. Without the variable, tone 2 falls back to `currentColor`, so every icon is correct in one color. Four icons use tone 2:

- `mic-live` (the capsule) and `record` (the dot) take `live`, and only while the microphone is open. That follows rule 1 of `color.md`: if something is vermilion, the mic is open.
- `mode-watch` (the screen ring) can take `mark`, matching the yellow ring drawn around the screen in Watch mode.
- `mode-rogue` (the crossed bones) can take any accent except `live`.

```css
.dictation-pill[data-state="listening"] {
  --pixel-icon-2: var(--live);
}
```

## Using PixelIcon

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
| Scribe | `scribe` | A fountain pen nib: narrow neck, flared shoulders, breather hole, slit to the point. |
| Agent | `agent` | A four-point star with concave sides and solid 2 x 2 tips. |
| Code | `code` | A prompt chevron with a solid block cursor. |

The test suite checks that no two marks share more than 35 percent of their pixels.

## Agent modes

Agent mode has four permission modes and two execution modes, one icon each:

- `mode-manual`: an open raised palm. Manual mode: Flow asks before every action.
- `mode-auto`: a ship's helm wheel (rim, spokes, handles past the rim), tying autopilot to the ship mark. Auto mode: a classifier runs safe steps and pauses unsafe ones.
- `mode-rogue`: a pirate flag on a pole, its crossed bones in tone 2. Rogue mode: never pauses, like bypassing permissions.
- `mode-custom`: a rule list with two switch toggles, one on and one off. Custom mode. It reads as toggles, unlike the knobs on lines in `sliders`.
- `mode-watch`: an eye inside a square screen ring, with the ring in tone 2 so it can take the Watch mode yellow. Watch execution: Flow works on screen while you watch.
- `mode-ninja`: a ninja hood with an open eye band and two slits. Ninja execution: Flow works in the background. It is solid by design: at 16 px an outlined head with a band read as a no-entry sign.

## The icons

| Group | Icons |
|---|---|
| Voice | `mic` `mic-off` `mic-live` `record` `waveform` `sound-on` `sound-off` |
| Playback | `play` `pause` `stop` |
| Status | `check` `cancel` `warning` `info` `error` `help` `spinner` |
| Mode marks | `scribe` `agent` `code` |
| Agent modes | `mode-manual` `mode-auto` `mode-rogue` `mode-custom` `mode-watch` `mode-ninja` |
| Brand | `ship` (the FlowShip mark: a ship whose sail is a speech bubble) |
| Keys | `keyboard` `fn-key` `escape-key` `command-key` `shift-key` `option-key` `control-key` `return-key` `shortcut` |
| Writing | `style` (feather pen) `polish` (broom, instead of a magic wand) `edit` `text-cursor` `dictionary` `snippet` `language` `bubble` |
| Navigation | `arrow-up` `arrow-down` `arrow-left` `arrow-right` `chevron-up` `chevron-down` `chevron-left` `chevron-right` `external` `link` |
| Actions | `plus` `minus` `close` `menu` `more` `drag` `search` `filter` `refresh` `undo` `redo` `copy` `clipboard` `trash` `download` `upload` `send` `pin` |
| Files | `folder` `folder-open` `file` `file-diff` `package` `branch` (source code in general) `github` (only as the link to FlowShip's repository on GitHub) |
| Time | `history` `clock` `calendar` `bell` |
| Windows | `app-window` `browser` `sidebar` `terminal` `shell` |
| Appearance | `sun` `moon` `laptop` (light, dark, follow the system) |
| System | `settings` `sliders` `power` `chip` (local processing) `bolt` `wifi` `offline` `globe` `lock` `unlock` `shield` `key` `eye` `eye-off` `user` `accessibility` `mail` `shopping-bag` (app store) |

`cancel` is a cross in a circle (abandon this dictation). `close` is a bare cross (dismiss a window or sheet). `spinner` is three quarters of a ring: rotate it in 90 degree steps (`steps(4)`) so it stays on the pixel grid.

## Brand artwork

### App icon

A small sailing ship whose sail is a speech bubble, with three dots inside, afloat on a calm slate sea. It sits on a warm paper tile with a 1 px ink border and stepped rounded corners: the corner steps are 5, 3, 2, 1, 1 pixels in from the edge, which reads as a squircle at every size. The source is a 32 x 32 indexed grid in `app-icon.ts`.

| Key | Color | Source | Use |
|---|---|---|---|
| `k` | `#1D1A16` | ink | Border, outlines, mast, the three dots |
| `p` | `#F5F0E6` | paper | Tile and sky |
| `w` | `#FBF8F1` | paper-raised (extra shade) | The speech bubble sail |
| `s` | `#87663F` | sepia | Hull |
| `e` | `#C9A06C` | sepia, dark theme value (extra shade) | Plank under the gunwale |
| `l` | `#4C5B63` | slate | Sea |
| `h` | `#9DAEB7` | slate, dark theme value (extra shade) | Waterline and wave glints |
| `m` | `#55703D` | moss | Pennant |
| `y` | `#F2D257` | mark | Listed, not used |
| `r` | `#C4331B` | live | Listed, never used: vermilion means the mic is open |

The extra shades come from the existing token table, so the icon stays inside the UI palette.

Every output is a nearest-neighbour scale by a whole number:

| File | Canvas | Scale | Tile |
|---|---|---|---|
| `apps/desktop/src-tauri/icons/source/app-icon-1024.png` | 1024 | 26x | 832 px, centred, 96 px transparent margin |
| `apps/desktop/src-tauri/icons/icon.png` | 512 | 13x | 416 px |
| `apps/desktop/src-tauri/icons/128x128@2x.png` | 256 | 6x | 192 px |
| `apps/desktop/src-tauri/icons/128x128.png` | 128 | 3x | 96 px |
| `apps/desktop/src-tauri/icons/32x32.png` | 32 | 1x | full bleed |

The macOS template puts an 824 px tile on a 1024 canvas. 824 is not a whole multiple of 32, so the art uses 26x (832 px). The smaller files use the closest whole scale, so their tiles run 75 to 81 percent of the canvas, and 32 x 32 is full bleed because no smaller tile can be drawn crisply.

**The .icns** is made later with the Tauri CLI from the 1024 source:

```sh
pnpm --filter desktop tauri icon src-tauri/icons/source/app-icon-1024.png
```

`tauri icon` resamples smoothly and overwrites `32x32.png`, `128x128.png`, `128x128@2x.png`, and `icon.png` with blurred versions. Run `build:icons` again afterwards to restore the crisp PNGs. The 16 and 32 px entries inside the .icns come out of that resampling too, so Finder list view will look slightly soft until a nearest-neighbour iconset is added.

### Menu bar icons

`tray.ts` holds two 18 x 18 template grids. The build writes `tray-idle.png`, `tray-idle@2x.png`, `tray-listening.png`, and `tray-listening@2x.png` (18 and 36 px) to `apps/desktop/src-tauri/icons/tray/`. They are pure black plus transparency, so macOS tints them for light, dark, and highlighted menu bars. Load them as template images (in Tauri 2, `TrayIconBuilder::icon_as_template(true)`, or `set_icon_as_template(true)` when swapping the icon).

The system picks the color, so the state has to change the shape:

- **idle:** the ship with an outlined bubble sail and three quiet dots.
- **listening:** the sail fills in solid, with a level meter (short, tall, short bars) cut out of it.

The test suite fails if the two states differ by fewer than 12 pixels, or if any tray PNG has a pixel that is not opaque black or fully transparent.

### Favicon

`apps/site/public/favicon.svg` is the 16 x 16 favicon grid as one `<path>` per palette color, with `shape-rendering="crispEdges"`. `favicon-32.png` is the same grid at 2x. The favicon is the ship redrawn for 16 px on a borderless paper tile. A bare glyph would vanish on dark tab bars. An ink border would cost two pixels of an already tiny drawing.

```html
<link rel="icon" href="/favicon.svg" type="image/svg+xml" />
<link rel="icon" href="/favicon-32.png" sizes="32x32" type="image/png" />
```

## Flow's pixel mouse

While Agent mode works on the computer, Flow shows its own cursor. In Watch mode it moves inside the yellow ring drawn around the screen. In Ninja mode it moves on its own while the user keeps working with their own pointer. So it must never be mistaken for the macOS pointer:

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

## Commands

```sh
node packages/ui/scripts/build-icons.mjs      # app icon, tray, favicons
node packages/ui/scripts/preview-icons.mjs    # contact sheets (icons, brand, cursor) in packages/ui/preview/
node --test packages/ui/scripts/icons.test.mjs
```

To run them through pnpm, add these to `packages/ui/package.json`:

```json
"build:icons": "node scripts/build-icons.mjs",
"preview:icons": "node scripts/preview-icons.mjs",
"test:icons": "node --test scripts/icons.test.mjs"
```

The tests check that:

- every grid is exactly 16 strings of 16 characters, using only `.`, `1`, and `2`
- the padding ring is empty
- names are kebab-case, and every required icon exists
- no two icons share a silhouette
- the three mode marks overlap by less than 35 percent
- the tray grids are 18 x 18 and the two states differ in shape
- the app icon and favicon use only palette keys, and no more than 11 colors
- the merged path rectangles cover every pixel exactly once
- every built PNG exists at its documented size, and the tray PNGs are valid template images
- the 1024 source matches the 32 px art pixel for pixel, inside a transparent margin
- `favicon.svg` is a crisp 16 px vector
- every cursor frame is a 24 x 24 grid drawn only from the legend, with the documented frame counts
- the cursor hotspot is the arrow tip, click frames press 1 px away from it, and the ripple is centred on it
- every cursor frame is distinct, nothing is live vermilion, and the outline and body stay pinned in both themes

The built-file checks read what `build-icons.mjs` wrote, so run the build before the tests.

## Adding or changing an icon

1. Draw the grid in `icons.ts`, in the group it belongs to. Keep the padding ring empty and follow the stroke, corner, and diagonal rules above.
2. Run the preview and look at it at 1x, in both themes, next to its neighbours. Check that it reads at 16 px and matches their weight.
3. Run the tests. The new name joins the `IconName` type automatically.
4. If the change touches `app-icon.ts` or `tray.ts`, run the build and commit the regenerated files.

## Review notes

The set was reviewed on contact sheets in three passes, plus one later addition:

1. **First pass.** Drew all 102 icons, then cut the solid transport glyphs from 10 x 10 to 8 x 8 (a 10 px solid square outweighed every outline icon). Gave `stop` square corners, because at 8 px stepped corners made it read as a dot. Enlarged `key`. Redrew `language` with larger glyphs. Gave `undo` and `redo` larger heads. Replaced a busy diagonal `link` with a horizontal one, and an arrow-like `send` with a notched paper plane. Replaced a cramped `$` in `shell`, and swapped `snippet`'s inner lines (which read as `=`) for empty braces.
2. **Second pass.** Centered `control-key` vertically, made the `filter` spout symmetric, and tested five slash placements for `offline`. Shifted the app icon's mast and sail two columns left so the sail sits over the hull. Raised the bow with a sheer line so the hull reads as a boat rather than a tray. Rebuilt the favicon on a borderless tile, because two dots in a 16 px bubble read as a face.
3. **Third pass.** Regrouped the source so pairs sit together (`eye` and `eye-off`, `wifi` and `offline`, `sun`, `moon`, and `laptop`), then confirmed every grid survived byte for byte.
4. **Added on request.** `github`, a pixel version of GitHub's mark, drawn to a grid supplied and reviewed by the user. It is used only to link to the repository, so `branch` stays the icon for source code in general. It is heavier than the outline icons by design, like the mark it stands for.

Known weak spots, worth another look in context:

- `offline`: the slash through two arcs is the busiest glyph in the set.
- `shortcut`: two linked squares is abstract. It may need a label wherever it appears.
- `language`: the 文 glyph is only 7 px, so it reads as the translate pictogram more than as a character.
- `control-key` and `chevron-up` are the same caret at two sizes, which is true to the keyboard symbol but easy to mix up.
- `globe`: two latitudes plus a meridian is dense at 1x.
- `history`: its counterclockwise arrowhead is small next to the clock hands.
