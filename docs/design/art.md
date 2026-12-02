# Art

FlowShip's illustrations are original pixel scenes, authored as code in `packages/art` (`@flowship/art`). There are no image files: every scene is palette-indexed data and procedural drawing on a small canvas, so it stays crisp at any size, re-lights for dark mode, and lives in the repo like any other source.

## Concept

The name gives us the world. Flow is water, wind, and voice; the ship is the app that carries your words. Every scene is set in one calm nautical world at the edge of the day, and the ship's sail is a speech bubble: your voice is what moves things.

From cofounder.co we took one principle (see `references.md`): a single illustrated scene carries a section, and copy sits in the calm space the art leaves for it. Nothing else was taken. There is no laptop on grass, no big tree, no ladybug, no skyline in a meadow; the scenes, motifs, and palette here are our own.

The audience would rather talk than type, so the art is warm and unhurried: low sun, lamplight, slow clouds, small stepped motions that loop without drawing attention to themselves.

## Rules the art keeps

1. **One palette.** 32 indexed colors shared by every scene. The day palette contains the ten UI colors from `color.md` exactly.
2. **Two lightings, same indices.** Day is golden hour. Dusk is the same world a little after sunset, used on the dark site. It is a re-lighting, not an inversion: surfaces darken and warm, and anything that emits light (lamps, windows, the lighthouse, the screen, the recording light) stays bright.
3. **No smooth gradients.** Transitions are flat stepped bands, entered through Bayer 4x4 ordered dither at 25, 50, and 75 percent. Water uses the same dither stretched two pixels wide so it reads as ripples. There are no purple or blue gradients; night skies are a flat deep slate, stepped once toward the horizon (and once more for the Milky Way in the chart room window).
4. **Live means the mic is open.** `live` appears only in the Scribe scene, on the speaking tube's recording light. A test enforces this.
5. **Copy space is plain.** Scenes that hold copy declare a `copySpace` rectangle, and a test checks that only sky and water ever appear inside it, in every frame.
6. **Stepped, looping, deterministic motion.** Scenes play at 6 fps. Every motion's period divides the scene's frame count, so the last frame flows into the first. Frames depend only on the frame number, never on the previous frame, and use plain arithmetic and `Math.sqrt` (no trig, no `Math.hypot`, no `**`), whose results the language pins down exactly, so browsers and Node should produce the same pixels.
7. **One pixel density.** Each scene is drawn at 1x; one art pixel is always one square. On the site, show scenes at the same integer scale where layout allows, so a pixel in the hero is the same size as a pixel in the sections below it.

## Palette

`packages/art/src/palette.ts` is the source of truth. Index names are lighting roles, not UI tokens: `paper` is "the page", so it is `#F5F0E6` by day and the dark page `#171512` at dusk, which lets a sky melt into the site in both themes.

| Index | Role | Day | Dusk | Job |
|---|---|---|---|---|
| 0 | ink | `#1D1A16` (UI ink) | `#100E0C` (dark UI paper-sunken) | Outlines and the darkest darks. |
| 1 | inkMuted | `#5B5246` (UI ink-muted) | `#2D2721` | Soft outlines, rope, distant birds, deep shadow. |
| 2 | paper | `#F5F0E6` (UI paper) | `#171512` (dark UI paper) | The page itself: the open sky where copy sits. |
| 3 | paperRaised | `#FBF8F1` (UI paper-raised) | `#E3D6BD` | Lit light material: the sail, logbook pages, the lighthouse tower, stars. |
| 4 | paperSunken | `#ECE5D6` (UI paper-sunken) | `#B3A389` | Light material in shade: sail folds, page edges, foam. |
| 5 | sky1 | `#F4E6CB` | `#211E19` (dark UI paper-raised) | Sky, first step down from the page. |
| 6 | sky2 | `#F2D8AE` | `#2E261E` | Sky, middle. |
| 7 | sky3 | `#EFC690` | `#47321F` | Sky near the horizon. |
| 8 | glow | `#E9AE72` | `#7A4628` | Horizon glow; at dusk, the ember left by the sun. |
| 9 | sun | `#FFF3CC` | `#D98A44` | The sun disc and the brightest glints on water. |
| 10 | cloudLit | `#FCEBCD` | `#8E5C3B` | Cloud undersides lit by the low sun. |
| 11 | cloudMid | `#EDC6A0` | `#523C2C` | Cloud body. |
| 12 | cloudShade | `#D7A88E` | `#35291F` | Cloud tops in shade. |
| 13 | haze | `#C9AE92` | `#3B2F26` | Far land seen through haze. |
| 14 | sea1 | `#E3CDA6` | `#5A3C27` | Water at the horizon, reflecting the glow. |
| 15 | sea2 | `#B8B39B` | `#3A3128` | Water, far. |
| 16 | sea3 | `#8E9D93` | `#2B2A26` | Water, middle. |
| 17 | sea4 | `#6B7D7A` | `#222527` | Water, near. |
| 18 | slate | `#4C5B63` (UI slate) | `#1B2124` | Code pigment. Deep water, night sky, screen grid. |
| 19 | seaDeep | `#36434A` | `#131719` | Deepest water, night sky, screen background. |
| 20 | moss | `#55703D` (UI moss) | `#2E3B24` | Agent pigment. Grass, foliage. |
| 21 | mossDark | `#3B4F2D` | `#1E2618` | Foliage in shade. |
| 22 | mossLight | `#8DA066` | `#46552F` | Sunlit grass. |
| 23 | woodLight | `#C69A68` | `#6F5236` | Lit planks, rope, crates. |
| 24 | sepia | `#87663F` (UI sepia) | `#4F3B26` | Scribe pigment. Wood, dried ink. |
| 25 | umber | `#5A3F2A` | `#33251A` | Dark wood, hulls, cabin walls. |
| 26 | umberDark | `#3A2A1E` | `#221A13` | Wood in deep shadow, night interiors. |
| 27 | brass | `#C1953F` | `#8A6A33` | The speaking tube, the deckhand, the compass. |
| 28 | brassLight | `#EDD493` | `#CFAE68` | Brass highlight. |
| 29 | mark | `#F2D257` (UI mark) | `#E4C24E` (dark UI mark) | Lamp light, lit windows, the cursor. |
| 30 | amber | `#E39B49` | `#CC8340` | Lamp halo and flame. |
| 31 | live | `#C4331B` (UI live) | `#FF5F45` (dark UI live) | The recording light, and nothing else. |

Three re-lighting tricks do a lot of work:

- **Stars that only come out at dusk.** Stars are painted in `paperRaised` over `paper`. By day the two are a hair apart and the stars vanish; at dusk they shine. They are kept out of every copy space.
- **A corona that works both ways.** The sun's halo is `glow` stepped over the lower sky: a deeper orange ring by day, a brighter ember at dusk. Both read as light around the sun.
- **Emissive indices hold.** `mark`, `amber`, `live`, `sun`, and `paperRaised` stay light at dusk, so lamps, windows, the screen, and the sail are the brightest things in dark mode, as they should be.

## Scenes

| Scene | Size | Frames | Loop | Still frame | Copy space (native px) | Section |
|---|---|---|---|---|---|---|
| `hero` | 384 x 216 | 2304 | 6 min 24 s | 0 | x 0, y 0, w 173, h 108 | First screen |
| `scribe` | 256 x 160 | 72 | 12 s | 40 | none | Scribe |
| `agent` | 256 x 160 | 96 | 16 s | 46 | none | Agent |
| `code` | 256 x 160 | 144 | 24 s | 30 | none | Code |
| `download` | 320 x 144 | 120 | 20 s | 24 | x 0, y 0, w 128, h 144 | Download |
| `local` | 256 x 128 | 48 | 8 s | 14 | none | How local processing works |

All scenes play at 6 fps. The still frame is what a reader who prefers reduced motion sees, chosen as the moment that tells the scene's story best.

### hero

Open water as the sun goes down. A small sailboat whose sail is a speech bubble, with a few lines of dried-ink words and a blinking caret, drifts on a calm sea. A layered cumulus bank and thin streaks sit to the right, low strips cross the sun, a green headland carries a striped lighthouse and the keeper's cottage, and gulls cross in front of the clouds so they read in both lightings. The left 45 percent of the upper half is plain sky for the headline and the download button.

Alt: "A small sailboat whose sail is a speech bubble drifts on a calm sea as the sun goes down, past a lighthouse on a green headland, with gulls overhead."

Motion: the horizon strips drift right one pixel every 6 frames and wrap (that sets the long loop); the big clouds breathe a few pixels back and forth on slow stepped waves; the boat bobs 1 px every 8 frames; the pennant flutters; the caret blinks; glints in the sun's path shimmer in pixel steps; water ripples shift a pixel on staggered phases; gulls flap for a few beats, then glide; the lighthouse flashes every 4 seconds. At dusk the stars blink now and then.

### scribe

The captain's cabin desk at night. Voice arrives through a brass speaking tube as stepped ripples, and the open logbook writes itself word by word, its quill resting in the inkwell. A small red recording light sits on the tube: the only use of `live` in the art. A hanging lantern lights the desk, and the porthole shows a moonlit sea with a lighthouse blinking on the horizon.

Alt: "A lamplit cabin desk at night beside a porthole. Sound ripples flow from a brass speaking tube with a small red recording light, and an open logbook writes itself line by line, its quill resting in the inkwell."

Motion: a word appears every 2 frames, the newest in sepia while it settles; a ripple leaves the horn every 4 frames while words arrive; when the page is full it turns in five steps, which is how the loop closes (the left page always shows the finished page); the lamp flame and its stepped light rings flicker; stars and the far lighthouse blink in the porthole.

### agent

A small brass deckhand with a diving-helmet head, dark glass, and two lamp-lit eyes does light chores on deck. It opens the hatch, hauls a crate up on the pulley to look it over, turns to tick the list pinned to the mast, lowers the crate back, and closes the hatch. The list turns to a fresh sheet and the deck is as it began. The crate carries a stenciled four-point star, the Agent mark, and a tidy map table sits to the right.

Alt: "A small brass deckhand with a round porthole face works on deck: it opens a hatch, hauls a crate up on a pulley, and ticks a checklist pinned to the mast, beside a tidy map table."

Motion: the pulley's spokes step round while the line moves; the crate rises and falls 2 px a frame; arms alternate reach and pull; three moss ticks appear in turn; the sheet flips; the far water and the mast lantern breathe.

### code

The chart room at night. A brass console screen with a faint dotted grid fills with lines of tiny glyphs (keywords in `mark`, strings in `amber`) behind a stepped block cursor. A round window shows the Milky Way and turning stars, a star chart is pinned to the wall, and on the desk sit a brass keyboard, a rolled chart, a brass key (you bring your own), a mug of tea, and a compass.

Alt: "A ship chart room at night. A brass console screen with a faint grid fills with lines of tiny glyphs behind a blinking block cursor, beside a round window full of stars, a pinned star chart, a compass, a brass key, and a mug of tea."

Motion: one glyph is typed per frame; when a line is done the cursor blinks, then the text scrolls up one row in a single step; the twelve-line program repeats, which closes the loop; stars twinkle; the compass needle settles a pixel either side of north; steam rises from the mug.

### download

A wooden pier as the day turns. The ship has come in, and a crate stamped with a down-arrow comes down on the cargo line onto a waiting cart, which rolls it ashore and comes back for the next one. The lighthouse beam steps round and a lantern burns on the end post. The left 40 percent is plain sky and water for the download button.

Alt: "A ship with a speech-bubble sail has come in to a wooden pier. A crate stamped with a down-arrow is lowered onto a cart on the dock while a lighthouse beam turns and a lantern burns on the end post."

Motion: the crate descends 3 px a frame from above the frame, lands, and the empty hook rides back up; the cart rolls off the right edge and returns empty, so the next crate always arrives to the same quiet dock; the beam turns in eight steps (long when side-on, a flare when it faces us, faint when it faces away) and never reaches the copy space; the lantern flickers and its light wavers in the water; the pennant flutters.

### local

A small cottage on a hill at night where everything happens inside. One window shows a voice ripple, one a page filling with lines, and the attic a little gear turning. The chimney is cold, and there are no wires, no aerial, and no smoke: nothing leaves the house.

Alt: "A small cottage on a hill at night with warm lit windows. Inside one window a voice ripple pulses, in another a page fills with lines, and in the attic a little gear turns. No wires or aerials leave the house."

Motion: the ripple steps outward, the page gains a line every 4 frames and starts again, the gear turns in 22.5 degree steps, and the stars twinkle.

## The component

```tsx
import { PixelScene } from '@flowship/art';

<PixelScene scene="hero" theme="auto" className="hero-art" />
```

- **Props:** `scene` (one of the ids above), `theme` (`"auto"`, `"day"`, or `"dusk"`, default `"auto"`), `className`, an optional `alt` that replaces the scene's description, and `fit` (`"pixel"` or `"fill"`, default `"pixel"`).
- **Scaling:** the canvas is the scene's native size and is scaled with CSS (`image-rendering: pixelated`) by the largest whole number of device pixels per art pixel that fits the container's width. Counting device pixels rather than CSS pixels keeps every art pixel square on Retina and fractional-scale screens while allowing finer steps. To bound the height too, give the container a `max-height`. Below 1x the scene shrinks to fit rather than overflow.
- **Small screens:** whole steps can be coarse on a phone. In a 328 px column at 2x, the hero renders 192 px wide because the next step (384 px) would overflow. Pass `fit="fill"` there to fill the width at a fractional scale; edges stay hard, but a few art pixels come out one device pixel wider than their neighbors.
- **Copy placement:** `scenes.hero.copySpace` is in native pixels; multiply by the rendered scale to place the headline and button over the calm sky.
- **Theme:** with `"auto"`, a `data-theme` attribute on `<html>` wins (`dark` or `dusk` picks dusk, `light` or `day` picks day); otherwise the scene follows `prefers-color-scheme`. Both are watched, and a switch re-colors the current frame without restarting it.
- **Motion:** frames advance on `requestAnimationFrame`, quantized to the scene's fps. Playback pauses when the scene is off screen (IntersectionObserver) or the tab is hidden, and resumes where it left off.
- **Reduced motion:** with `prefers-reduced-motion: reduce`, the scene renders its still frame once and stops. The preference is watched, so changing it takes effect immediately.
- **Accessibility:** the wrapper has `role="img"` and an `aria-label` from the scene's alt text; the canvas itself is hidden from assistive technology.

The package ships TypeScript source with explicit `.ts` and `.tsx` import extensions. Vite handles it as is; Next.js needs `transpilePackages: ['@flowship/art']`. React 19 is a peer dependency. Code that has no React, such as a build script that writes Open Graph images, can import `renderScene(id, frame, palette)` from `@flowship/art/render`, which returns `{ width, height, rgba }`.

## Logo

An original two-masted ship (a brig) in three-quarter view, bow toward us and sailing right, toward the wordmark. Light comes from the upper left. Depth comes from layers, back to front: the sea with a far swell, the ship, the pennant riding with the ship, and a foreground crest of foam over the foot of the hull, with a stepped cast shadow falling to the lower right. The pennant at the main truck is a small speech bubble, the only nod to the app; everything else is a ship. It never uses `live` red.

| Size | For | What is drawn |
|---|---|---|
| 64 x 64 | Hero, footer, README (shown at 2x, 128 px) | Three square sails per mast plus a jib, a deck wedge, a gold wale with five gunports, a raked stem and bowsprit, a stern lantern, a far swell, foam crest, stepped shadow |
| 32 x 32 | Nav (1x and 2x) | Two sails per mast, a jib with a dark leech so it separates from the sails behind, rail cap over a dark bulwark line over the wale with three ports, a solid shadow band |
| 16 x 16 | Favicon | One sail per mast, rail highlight, a mid-gold wale with three ports, one row of foam |

Each size is drawn on its own grid, not scaled from the master: at 32 and 16 the stacks keep a one-pixel gap so the masts read apart, and the stripe drops to a mid gold so the gunwale highlight leads.

Ramps, three to four steps per material, outlines in the darker step of the same material rather than black:

- **Canvas:** paperRaised highlight on the upper-left of each belly, paperSunken body, woodLight toward the right leech, sepia under the foot (the shadowed underside) and along the shaded leech. The lit leech is outlined in woodLight so a sail still reads on paper.
- **Hull:** a crisp rail-cap highlight (paperRaised toward the stern, brassLight amidships), sepia and umber below, umberDark along the keel and the shaded stem; the wale is brassLight and brass with umberDark ports.
- **Water:** sea1 crest lines, sea2, sea3, sea4, a slate shadow; foam in paperRaised and paperSunken.
- **Pennant:** mark with an amber underside.

The logo sits on a transparent ground in both lightings: at dusk the sails, the gold wale, the foam and the pennant carry it against the night page.

**Animation** (off unless `animated`): 12 frames at 6 fps. The ship bobs one pixel (six frames up, six down), the pennant changes pose every two frames, and the crest rolls every three (at 64 in 3 px steps of a 12 px pattern, at 32 in 2 px steps of an 8 px pattern, at 16 between two states). Every period divides 12, so the loop closes. Readers who prefer reduced motion see the static frame, which is frame 0.

```tsx
import { LogoLockup, ShipLogo } from '@flowship/art';

<ShipLogo size={32} />                          // nav, 1x
<ShipLogo size={32} scale={2} />                // nav on large screens
<ShipLogo size={64} scale={2} animated />       // hero or footer
<LogoLockup size={32} />                        // ship plus "FlowShip" for the nav
<LogoLockup size={64} />                        // footer
```

- `ShipLogo` props: `size` (16, 32 or 64; default 32), `scale` (whole CSS pixels per art pixel; default 1), `theme` (`"auto"`, `"day"`, `"dusk"`; same rules as `PixelScene`), `animated` (default false), `className`, and `title`, the accessible name, which defaults to the brand name. Pass `title=""` when visible text already names it; the canvas then hides from assistive technology.
- `LogoLockup` props: `size`, `scale`, `theme`, `animated`, `className`. The name comes from `brand.json` and is real text set in `"Inkstep Display", serif` at a pixel-exact size (20 px beside a 32 px ship, 40 px beside a 64 px one). It inherits the surrounding text color, so it follows the site theme, and the ship inside it is decorative.
- Pure, for Node: `renderLogo(size, frame = 0, palette = "day")` returns `{ width, height, rgba }` with alpha 0 where the logo is clear (also exported from `@flowship/art/logo`, with `drawLogo`, `logoToRgba` and the timing constants).

Committed renders (all transparent, regenerated with `node scripts/logo.mjs`, which also writes review sheets to `preview/`):

| File | What |
|---|---|
| `docs/images/logo-64@4x.png` | 64 px master, day, 256 px |
| `docs/images/logo-64-dusk@4x.png` | 64 px master, dusk, 256 px |
| `apps/site/public/logo-32.png` | 32 px logo, day, 1x |
| `apps/site/public/favicon-logo.png` | 16 px favicon drawing, day, at 2x (32 px) |

The site's own `favicon.svg` is a separate drawing that the site owns; these files sit beside it.

## Share card

`apps/site/public/og.png` is exactly 1200 x 630, regenerated with `node scripts/og.mjs`. It is the hero's still frame in the day palette at 3x. The hero is 384 x 216, so the bottom six rows of deep water are cropped, and the calm left edge is extended 16 art pixels with each row's own band color: 400 x 210 art pixels at 3x, no smoothing. In the hero's calm sky sit the 64 px logo at 2x, the brand name at 3x font pixels, and the first line of the tagline ("Talk, it types.") at 2x. Both strings come from `brand.json` and are drawn in ink from Inkstep Display's own glyph bitmaps with its kerning (the font package's `loadCut` and `layout`), so the card needs no browser and no font file.

## Working on the art

- `node scripts/preview.mjs` renders frame 0 and a mid frame of every scene in both palettes to `packages/art/preview/<scene>-<palette>-<frame>.png` at 3x. Pass scene ids to narrow it, `--frames 0,40` for specific frames, `--strip 8` for a strip of consecutive frames, and `--scale 4` for another scale. The folder is gitignored.
- `node --test test/` (47 tests) checks that every scene paints every pixel of every frame with a valid palette index, renders identically on a second pass in reverse order, closes its loop without a snap, maps to exactly the palette in both lightings, uses `live` only in Scribe, and keeps its copy space plain. It also checks that the day palette contains every UI color and that dusk keeps `ink` darkest and its lights bright, and, for the logo at every size and frame, valid indices on a transparent ground, clear corners, no `live`, determinism, a closed loop, and RGBA that is transparent exactly where the logo is clear.
- The engine: `palette.ts` (the 32 roles), `raster.ts` (indexed framebuffer; rect, lines, Bresenham, midpoint circle and ellipse, polygon fill, Bayer dither, string-grid sprites, seeded PRNG and hash), `kit.ts` (sky bands, shaded clouds, halos, gulls, speech-bubble corners, arcs), `scenes/*.ts`, `render.ts`, `logo.ts` (the logo's palette-indexed layer grids), `theme.ts` (which palette to use), `player.ts` (the stepped, pausing animation loop), `PixelScene.tsx`, and `ShipLogo.tsx`.
- To add a scene, export an object with `id`, `width`, `height`, `frames`, `fps`, `still`, `alt`, an optional `copySpace`, and `draw(fb, frame)`, then register it in `scenes/index.ts`. Make every period divide `frames`, cache static layers with `once`, and run the preview and the tests.

## Open notes

- Night interiors (Scribe, Code) and the cottage are night in both lightings; dusk makes them moodier rather than changing the hour.
- The hero's integer scaling means it is full-bleed only at widths that are multiples of 384 device pixels. Between those, the site should let the paper page show around it. The upper sky is the page color in both themes, so the scene's edge only shows from the lower sky bands down.
- Scene stills are chosen by eye. If a section's copy changes, check that the still frame still tells the right story.
