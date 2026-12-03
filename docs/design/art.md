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

- **Props:** `scene` (one of the ids above), `theme` (`"auto"`, `"day"`, or `"dusk"`, default `"auto"`), `className`, an optional `alt` that replaces the scene's description, `fit` (`"pixel"` or `"fill"`, default `"pixel"`), and `parallax` (default false; see Parallax below).
- **Scaling:** the canvas is the scene's native size and is scaled with CSS (`image-rendering: pixelated`) by the largest whole number of device pixels per art pixel that fits the container's width. Counting device pixels rather than CSS pixels keeps every art pixel square on Retina and fractional-scale screens while allowing finer steps. To bound the height too, give the container a `max-height`. Below 1x the scene shrinks to fit rather than overflow.
- **Small screens:** whole steps can be coarse on a phone. In a 328 px column at 2x, the hero renders 192 px wide because the next step (384 px) would overflow. Pass `fit="fill"` there to fill the width at a fractional scale; edges stay hard, but a few art pixels come out one device pixel wider than their neighbors.
- **Copy placement:** `scenes.hero.copySpace` is in native pixels; multiply by the rendered scale to place the headline and button over the calm sky.
- **Theme:** with `"auto"`, a `data-theme` attribute on `<html>` wins (`dark` or `dusk` picks dusk, `light` or `day` picks day); otherwise the scene follows `prefers-color-scheme`. Both are watched, and a switch re-colors the current frame without restarting it.
- **Motion:** frames advance on `requestAnimationFrame`, quantized to the scene's fps. Playback pauses when the scene is off screen (IntersectionObserver) or the tab is hidden, and resumes where it left off.
- **Motion switch and reduced motion:** when motion is not allowed the scene renders its still frame once and stops. A page's own switch wins: `<html data-motion="off">` stops every scene and logo, and `data-motion="on"` lets them move even when the reader's system asks for reduced motion (an explicit choice on the page). With neither, the art follows `prefers-reduced-motion: reduce`. Both are watched, so a change takes effect immediately (`motionAllowed` and `watchMotion` in `motion.ts`).
- **Accessibility:** the wrapper has `role="img"` and an `aria-label` from the scene's alt text; the canvas itself is hidden from assistive technology.

## Parallax

Every scene is drawn as a few depth layers, back to front, that together make exactly its frame (each scene still renders every frame byte for byte as it did before it was split; a test holds it to hashes recorded then). As the page scrolls, far layers lag a little, the hero's clouds part, and with a mouse or trackpad a few layers lean toward the pointer. Everything moves in whole art pixels, so the art stays crisp, and nothing moves when motion is off.

| Scene | Layers, back to front (depth) |
|---|---|
| `hero` | sky with the sun and dusk stars (0.15), far cloud strips (0.12, part 10 px, lean 1), big clouds and streaks (0.09, part 24 px, lean 2), sea base (0.04), headland with the lighthouse and cottage (0.05), water texture and glitter (0.04), boat (0), gulls (0.07, lean 1) |
| `download` | sky and dusk stars (0.15), lighthouse rock and its beam (0.06), sea (0.06), ship and pennant (0.03), pier with the cart, crate and lantern (0) |
| `scribe` | wall with the porthole and speaking tube (0.04), desk with the logbook, inkwell and book stack (0.02), voice ripples (0.04, riding with the tube), lamp (0) |
| `agent` | sky and clouds (0.12), sea with the far headland (0.06), deck and the deckhand at work (0) |
| `code` | the night beyond the round window, painted wider than the glass (0.12), panelled wall with the window frame and star chart (0.04), console and desk (0) |
| `local` | night sky, moon and stars (0.15), far hills (0.08), the cottage's hill (0) |

**Depth** is art pixels of lag per art pixel the scene's box has scrolled up: a layer at 0.15 trails 15 px behind after 100 art pixels of scroll, capped at `LAYER_PAD` (24 px). Travel counts from the top of the page for a box in the first screen, and from the moment a box rises above the bottom of the screen for one further down (`scrollTravel`). Layers that sit on the same plane share a depth (the lighthouse rock rides with the sea, so it never sinks into it). **Parting** layers split at an x into a left and a right part that move apart over the box's first `DISPERSE_SPAN` (1200 CSS px) of travel. **Lean** (at most `MAX_LEAN`, 2 px) needs a fine pointer and walks one art pixel per scene frame toward the pointer's side of the screen.

**Layer images.** `renderLayers(id, frame, palette, into?)` returns `{ scene, frame, palette, width, height, pad, layers }`. Each layer is `{ id, depth, disperse, side, lean, source, split, rgba, changed }`, where `rgba` is the scene's size plus `pad` on every side, transparent where the layer has nothing, and the scene's pixel (0, 0) is the image's (`pad`, `pad`). A layer's image is everything it painted as it stood when it finished drawing (later layers cut no holes), padded with copies of its own edge pixels, so a far layer can slide out from under a near one without a gap. Pass the previous result as `into` to reuse its buffers; `changed` is then false for a layer that is byte for byte the same, so it need not be repainted. Static backdrops are built once and split by step with `splitSteps` (scene.ts), which lifts each step out as a sprite of the pixels it painted; the raster records which layer wrote each pixel (`track`, `setLayer`).

**Offsets.** `parallaxOffsets(layers, { travel, scale, pointer })` gives one `{ x, y }` per layer in whole art pixels; `parallaxLayers(id)` lists the layers in the same order. In React, `useScrollParallax(ref, scene, scale, { enabled })` returns the live offsets for the element in `ref` (scale is CSS px per art pixel). It re-renders only when a layer crosses a whole art pixel, returns all zeros whenever motion is off or `enabled` is false, and starts again from the current scroll position when turned back on. Its moving state lives in a `ParallaxTracker`, a plain class that outlasts effect restarts. Draw layer `i` inside a box with `overflow: hidden`, `(width x height) * scale` CSS px in size, at `((x - pad) * scale, (y - pad) * scale)`.

```tsx
import { PixelScene } from '@flowship/art';

<PixelScene scene="hero" parallax />            // one canvas per layer, moved as the page scrolls
```

With `parallax`, PixelScene draws one canvas per layer and moves them with `useScrollParallax`; at rest, and whenever motion is off, it looks exactly like the plain scene.

The package ships TypeScript source with explicit `.ts` and `.tsx` import extensions. Vite handles it as is; Next.js needs `transpilePackages: ['@flowship/art']`. React 19 is a peer dependency. Code that has no React, such as a build script that writes Open Graph images, can import `renderScene(id, frame, palette)` from `@flowship/art/render`, which returns `{ width, height, rgba }`.

## Logo

An original two-masted ship under square sail, coming toward us and turned a little to our left: we see the bow nearly head on and a little of the starboard side receding to the right, with the main mast's sails stepping out behind the fore mast's. Light comes from the upper left, so the sails are lit on the left and shaded toward the right, the port bow face is lit, and the receding side sits in shade.

**Monochrome.** The logo is white, black and greys only: no sea blue, no gold, no pennant yellow, no `live`. It has its own grey ramp per theme (`LOGO_GREYS` in `logo.ts`, neutral greys with equal red, green and blue), not the scene palette, so the rest of the site and the app keep their colors while the mark stays grey. Depth comes from the ramp: white sails, a light grey shade band, a mid grey leech and outline, a dark hull with a light rail and a mid grey wale, the darkest grey for the hull bottom and the gunports, a pale grey sea and a darker reflection. Dusk lifts the darks so the hull still reads on the night page and drops the sea toward the page.

**Big pixels.** There are two drawings, each placed by hand on its own grid, and every size shows one of them at a whole-number scale, so every pixel is a crisp square of 2 or 3 CSS px from the nav size up:

| Size | Drawing | Used for |
|---|---|---|
| 16 px | 16 px drawing at 1x | the smallest favicon (a browser halving the 32 px favicon gets exactly this) |
| 32 px | 16 px drawing at 2x | the nav and sidebar badge, the favicon |
| 64 px | 32 px drawing at 2x | the footer badge |
| 96 px | 32 px drawing at 3x | the docs renders and the share card |

What is drawn: blocky square sails, three tiers on each mast in the 32 px drawing and in the 16 px one, each a white block with a grey shade band, a mid grey edge and a dark yard row; two masts with a small speech-bubble pennant at the fore truck (the only nod to the app); a jib and bowsprit at 32 px, a bowsprit at 16 px; a hull that steps up toward the stern in level runs, with a light gunwale highlight, a grey wale with three or two gunports, a dark side and a darkest bottom, the lit sliver of the port bow and the stem post; a calm grey sea, one foam line along the waterline and a stepped reflection.

**Animation** (off unless `animated`): 12 frames at 6 fps. The ship bobs one pixel (six frames up, six down), the pennant changes pose every two frames (three at 16 px), and the foam shimmers every three (six at 16 px). Every period divides 12, so the loop closes. Readers who prefer reduced motion see the static frame, which is frame 0.

### Badge

`LogoBadge` is the logo for the nav, the sidebar and the footer: the ship and the name in capitals on a raised pixel plate. The name is `brand.json`'s `name` through `toUpperCase()` ("FLOWSHIP"; `brand.json` and prose keep "FlowShip"), drawn from the wordmark's own 7-pixel capital alphabet (`wordmark.ts`): 1 pixel strokes, slab serifs on the letters with a single left stem (B, D, E, F, L, P, R) and on I, a nod to the Inkstep Display serif, and plain edge stems on the rest. Drawing the letters as pixels rather than setting a font means every letter pixel is a whole number of screen pixels.

| Size | Letter and plate pixel | Ship | Badge (CSS px) | For |
|---|---|---|---|---|
| `md` | 3 px | 32 px (16 px drawing at 2x) | 201 x 54 | site nav, desktop sidebar |
| `lg` | 4 px | 64 px (32 px drawing at 2x) | 288 x 92 | site footer |
| `xl` | 6 px | 96 px (32 px drawing at 3x) | 432 x 138 | share card, large placements |

The plate is seen slightly from above and to the left: a front face with a 1 plate pixel border and cut corners, a white highlight inside the top and left edges and a grey shade inside the bottom and right, a 2 plate pixel extrusion on the bottom and right (a grey side and a darker underside, outlined), and a 1 plate pixel hard drop shadow. By day the face is a light grey with a near-black border and near-black letters; at dusk the face is a dark grey with a near-white border and near-white letters. All greys.

`badge.ts` is pure: `badgeLayout(size, text)` places the ship and the name in whole plate pixels, and `drawBadge(size, palette, text, frame)` draws the whole badge at one image pixel per CSS pixel (pass `null` for the frame to leave the ship out). The component draws the plate and the name into one canvas and lays a live `ShipLogo` over it, so the ship can animate and follow the theme; the badge is one image named by the brand name as written.

```tsx
import { LogoBadge, LogoLockup, ShipLogo } from '@flowship/art';

<LogoBadge size="md" />                         // nav and sidebar
<LogoBadge size="lg" animated />                // footer
<ShipLogo size={32} />                          // the icon alone: the 16 px drawing at 2x
<ShipLogo size={96} animated />                 // the 32 px drawing at 3x
<LogoLockup size={32} />                        // ship and name, no plate (2 px letter pixels)
```

- `LogoBadge` props: `size` (`"md"`, `"lg"` or `"xl"`; default `"md"`), `theme`, `animated`, `className`.
- `ShipLogo` props: `size` (16, 32, 64 or 96; default 32), `scale` (a further whole-number CSS scale; default 1), `theme` (`"auto"`, `"day"`, `"dusk"`; same rules as `PixelScene`), `animated` (default false), `className`, and `title`, the accessible name, which defaults to the brand name. Pass `title=""` when something beside it already names it; the canvas then hides from assistive technology.
- `LogoLockup` props: `size`, `scale`, `theme`, `animated`, `className`. The ship and the wordmark side by side with no plate, at 2 CSS px per letter pixel beside a 16 or 32 px ship (narrow enough for the 192 px onboarding column) and 4 beside a 64 or 96 px one.
- Pure, for Node: `renderLogo(size, frame = 0, palette = "day")` returns `{ width, height, rgba }` at the display size with alpha 0 where the logo is clear (also exported from `@flowship/art/logo`, with `drawLogo`, `logoToRgba`, `logoPose`, `LOGO_SCALE`, `LOGO_GREYS` and the timing constants); `wordmark`, `wordmarkText` and `wordmarkRgba` from `@flowship/art/wordmark`.

Committed renders (all transparent, regenerated with `node scripts/logo.mjs` and `node scripts/badge.mjs`, which also write review sheets to `preview/`):

| File | What |
|---|---|
| `docs/images/logo-icon-96@4x.png` | the icon logo (the ship alone), 96 px, day, at 4x |
| `docs/images/logo-icon-96-dusk@4x.png` | the same at dusk |
| `docs/images/logo-96@4x.png`, `logo-96-dusk@4x.png` | 96 px (32 px drawing at 3x), day and dusk, at 4x |
| `docs/images/logo-64@4x.png`, `logo-64-dusk@4x.png` | 64 px (32 px drawing at 2x), day and dusk, at 4x |
| `docs/images/logo-badge-lg-light@2x.png`, `logo-badge-lg-dark@2x.png` | the `lg` badge, day and dusk, at 2x |
| `docs/images/logo-badge-md-light@2x.png`, `logo-badge-md-dark@2x.png` | the `md` badge, day and dusk, at 2x |
| `apps/site/public/logo-badge.png` | the `lg` badge, day, 1x |
| `apps/site/public/logo-32.png` | 32 px (16 px drawing at 2x), day |
| `apps/site/public/favicon-logo.png` | the favicon: the 32 px logo, day |
| `apps/desktop/public/favicon-logo.png` | a copy of the site one |

The desktop app icon (`apps/desktop/src-tauri/icons`) uses the ship mark. It is the 32 px drawing (the 16 px drawing at the smallest sizes) at whole-number scales, on a grey plate drawn like the badge, built by `packages/ui/scripts/build-icons.mjs` straight from `renderLogo` and `PLATE_COLORS`. The menu bar icons are the same ship reduced to one bit. See `docs/design/icons.md`. `favicon-logo.png` is the only favicon.

## Share card

`apps/site/public/og.png` is exactly 1200 x 630, regenerated with `node scripts/og.mjs`. It is the hero's still frame in the day palette at 3x. The hero is 384 x 216, so the bottom six rows of deep water are cropped, and the calm left edge is extended 16 art pixels with each row's own band color: 400 x 210 art pixels at 3x, no smoothing. In the hero's calm sky sits the `xl` badge, drawn by `badge.ts` exactly as the site draws its badge, and under it the first line of the tagline ("Talk, it types.") at 2x, in ink from Inkstep Display's own glyph bitmaps with its kerning (the font package's `loadCut` and `layout`), so the card needs no browser and no font file. The badge is grey; the scene keeps its colors.

## Dither fade

`DitherFade` (`DitherFade.tsx`, pure helpers in `fade.ts`) is a band that dissolves into a color through an ordered 4 x 4 Bayer dither in whole art pixels. Laid over the bottom of a scene with `to="paper"` (the default), it melts the scene into the page: each column's first row is untouched, every Bayer level takes a couple of rows, and the last row is solid page, so the section below starts on plain paper with no edge. Give it the scene's `scale` (CSS px per art pixel) and `offsetX` (the CSS x of the scene's left edge relative to the band) so the pattern sits on the scene's own pixels. With `from`, it is an opaque band from one color to the other. Colors are palette names (relit for day and dusk), `#RRGGBB`, or the page's tokens as `var(--paper)`, read for the current theme. `direction` is `"down"` (the default) or `"up"`.

`ragged` makes the edge organic: every column fades over its own height, from `base` rows in the middle of what is on screen rising by up to `edge` rows toward both visible edges, plus smooth seeded value noise (two octaves, `wavelength` columns per wave) of up to `noise` rows; `zones` cap the height over scene columns that must stay clear, eased in over `ramp` columns. It is deterministic, and the edge bias follows the visible columns, so a cropped scene still fades further at its own sides. The hero uses base 24, edge 56, noise 16 (about 24 rows under the boat, 64 to 96 toward the sides), with the boat's columns (226 to 300) capped at 18 rows and the sun's path (166 to 226) at 30. The footer's top band dissolves the page's `--paper` into the footer's `--paper-sunken`.

## Ornaments

Small original sprites from FlowShip's world, 8 to 24 art pixels each, to set in margins, beside headings and along the footer (`ornaments.ts`, `Ornament.tsx`):

| Name | What | Idle loop |
|---|---|---|
| `paperBoat` | a folded paper boat on a ripple | bobs, the ripple drifts |
| `bottle` | a message in a bottle, floating | bobs |
| `gull`, `gulls` | one gull, or two at different phases | flap a few beats, then glide |
| `buoy` | a striped buoy | bobs, its light blinks |
| `compass` | a compass rose | a glint runs up the north point |
| `rope` | a coil of rope | still |
| `anchor` | an anchor | bobs |
| `lighthouse` | a small lighthouse | the beam steps round |
| `sparkles` | two sparkles | twinkle |
| `bubble` | FlowShip's speech bubble | three dots light in turn, like typing |

They use the scene palette, relit for day and dusk, plus one role of their own: the outline is ink by day and a light edge (paperSunken) at dusk, so they read on the bare page in both themes; marks inside light shapes stay ink. `live` is never used. Loops run at 4 fps and rest on their still frame when motion is off.

```tsx
import { Ornament } from '@flowship/art';

<Ornament name="buoy" scale={2} depth={0.03} className="pointer-events-none absolute -left-12 top-2 hidden sm:block" />
```

- Props: `name`, `scale` (whole CSS px per art pixel, default 2), `theme`, `animated` (default true), `depth` (parallax lag, 0 by default; try 0.02 to 0.06; it translates the sprite, never the layout, at most `ORNAMENT_MAX_LAG` art pixels), `className`, `style`, and `title` (ornaments are decorative unless given one).
- Placements that work: two or three around the hero to modes transition (a buoy and the paper boat low in the side margins, gulls over the top of the modes heading's margin); one beside each section heading, in the margin, never over text (a compass by Specs, the anchor by Local, the bubble by the modes heading, the lighthouse by Download); a few along the footer (the sea strip already carries the ship, gulls, a bottle, a buoy, the paper boat and a lighthouse). Position them absolutely inside a relative wrapper so they never shift the layout, leave room below for the parallax lag, and hide them below 640 px (`hidden sm:block`) where the margins are tight.

## Footer art

The footer's name is `WordmarkBanner` (`banner.ts`): tall display capitals, 13 art pixels high, with slab serifs, 3 pixel stems, 2 pixel bars and cut corners (letters it does not draw fall back to the small wordmark capitals doubled). Unlike the logo, it is in color, like the hero's sunset: each letter takes a solid step along a gold, orange, coral and rose ramp across the word, with a pale warm highlight along the top and left of every stroke, a shade along the bottom and right, a 3 pixel extrusion toward the lower right in deeper hues of the letter's own color (dithered where steps meet), a dark outline, and a teal cast shadow from the sea. Dusk brightens the faces and deepens the browns. The dusk faces measure 9.7 to 14.8 contrast on the night footer; by day the faces are close to the footer's color, so the ink outline (13.8) is what carries the word. It fills its box at the largest whole number of CSS px per art pixel that fits (at most 12), and its box clips, so it never widens the page.

`SeaStrip` (`strip.ts`) is a long, low slice of the hero's world as wide as its container: a sunset sky that dissolves in from above through a Bayer dither and steps down to the horizon glow, a half-set sun with a dithered halo and orange and gold glints on the water, a sea that deepens from the pale horizon to slate with drifting ripples and foam, the ship (the logo's 16 px drawing in its own colors) sailing slowly across with a wake, gulls drifting the other way, a sparkle, a bottle, a buoy and the paper boat riding the swell, and a lighthouse on a grassy rock at the far end. 44 rows; the footer shows it at 3 CSS px per art pixel from 640 px up and 2 below. The loop rests on its first frame when motion is off.

## Laptop

`Laptop` (`laptop.ts`, `Laptop.tsx`) is an original drawing of a thin, wedge-shaped laptop for the specs section, 158 x 138 art pixels: open a little past upright, seen from the front and a little to the left and from above, laid out from a small 3D model through one camera with literal sines and cosines (so every engine draws the same pixels). A plain silver body from its own grey ramp per lighting (darker and cooler at dusk), a thin black border round the screen, five rows of dark keys and a space bar row, a trackpad, a contact shadow, and on the screen the hero's sunset over a strip of sea with FlowShip's speech bubble holding a small waveform. No logo, no marks, no text. The waveform pulses at 6 fps over 16 frames and rests on frame 0 when motion is off.

```tsx
import { Laptop } from '@flowship/art';

<Laptop scale={2} />   // 316 x 276 CSS px; title="" when the spec chart beside it says it all
```

## Working on the art

- `node scripts/preview.mjs` renders frame 0 and a mid frame of every scene in both palettes to `packages/art/preview/<scene>-<palette>-<frame>.png` at 3x. Pass scene ids to narrow it, `--frames 0,40` for specific frames, `--strip 8` for a strip of consecutive frames, and `--scale 4` for another scale. The folder is gitignored.
- `node --test test/` (86 tests) checks that every scene paints every pixel of every frame with a valid palette index, renders identically on a second pass in reverse order, closes its loop without a snap, maps to exactly the palette in both lightings, uses `live` only in Scribe, and keeps its copy space plain. It also checks that the day palette contains every UI color and that dusk keeps `ink` darkest and its lights bright. For the logo: every size is a drawing at a whole-number scale (2x or more from 32 px up), the greys are neutral and step down from sail to hull in both themes, every frame is valid role indices on a transparent ground with clear corners, deterministic, with a closed loop, and every screen pixel copies its drawing pixel. For the badge: the plate's corners, border, bevel, extrusion and shadow, greys only, the wordmark's alphabet and the brand name in capitals, at least 3 CSS px per letter pixel on `md` and 4 on `lg`, the `md` badge inside the nav bar and the sidebar, the name on the plate's pixel grid, and the same image with or without the live ship. For parallax: every scene's frames unchanged since the split (hashes in `test/fixtures/scene-hashes.json`), the layer images stacked at rest equal to the scene in both palettes, edge padding, buffer reuse and the `changed` flags, scroll travel, offsets in whole pixels within the padding, and the tracker resting at zero whenever motion is off and starting again from the current scroll. For the page art: the dither fade's dissolve (no hard edge, solid last row, the pattern on the scene's columns, colors per lighting), every ornament in both lightings with a closed idle loop and no `live`, the banner's capitals, ramp and dusk contrast, the sea strip at any width, and the laptop's size, colors and pulsing loop.
- The engine: `palette.ts` (the 32 roles), `raster.ts` (indexed framebuffer; rect, lines, Bresenham, midpoint circle and ellipse, polygon fill, Bayer dither, string-grid sprites, seeded PRNG and hash), `kit.ts` (sky bands, shaded clouds, halos, gulls, speech-bubble corners, arcs), `scenes/*.ts`, `render.ts`, `logo.ts` (the logo's two drawings as grey-role layer grids and its grey ramps), `wordmark.ts` (the capital alphabet), `badge.ts` (the plate and the badge layout), `theme.ts` (which palette to use), `motion.ts` (whether the art may move), `player.ts` (the stepped, pausing animation loop), `layers.ts` (parallax layer images, offsets and the tracker), `useScrollParallax.ts`, `fade.ts` and `DitherFade.tsx`, `ornaments.ts` and `Ornament.tsx`, `banner.ts` and `WordmarkBanner.tsx`, `strip.ts` and `SeaStrip.tsx`, `laptop.ts` and `Laptop.tsx`, `PixelScene.tsx`, `ShipLogo.tsx` and `LogoBadge.tsx`.
- To add a scene, export an object with `id`, `width`, `height`, `frames`, `fps`, `still`, `alt`, an optional `copySpace`, its `layers` (each `{ id, depth, disperse?, splitX?, lean?, draw(fb, frame) }`, back to front) and `draw(fb, frame)` that draws them in order (`drawLayers`), then register it in `scenes/index.ts`. Make every period divide `frames`, cache static parts with `once` (and `splitSteps` when one backdrop feeds several layers), keep anything that reads the pixels beneath it in a layer drawn after what it reads, and run the preview and the tests. If you change how a scene looks on purpose, re-record its hash in `test/fixtures/scene-hashes.json`.

## Open notes

- Night interiors (Scribe, Code) and the cottage are night in both lightings; dusk makes them moodier rather than changing the hour.
- The hero's integer scaling means it is full-bleed only at widths that are multiples of 384 device pixels. Between those, the site should let the paper page show around it. The upper sky is the page color in both themes, so the scene's edge only shows from the lower sky bands down.
- Scene stills are chosen by eye. If a section's copy changes, check that the still frame still tells the right story.
