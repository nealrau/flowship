# Motion

How FlowShip moves. Three parts: (A) what vega.io actually does, measured; (B) the principles FlowShip takes from it; (C) an implementable motion spec in FlowShip's pixel rules. Read it with `references.md` (what was already taken from vega.io's type and chrome), `color.md`, `art.md`, `sound.md`, and `packages/ui/src/theme.css`.

Only patterns were taken. No code, copy, artwork, sprite, icon, or sound from vega.io is reproduced here or anywhere in FlowShip. Every recipe in Part C is original and is built from FlowShip's own tokens and primitives: `.px-frame`, `.px-frame-lg`, `.px-shadow`, `FrameLayer`, `DITHER_25`, `DITHER_50`, `useStepClock`, `useReducedMotion`, `PixelSpinner`, `Dialog`, the toast stack, and the sounds in `sound.md`.

## How this was measured

- Viewed live on 2026-12-02 in the built-in browser, desktop viewport emulated at 1440 x 900 (device pixel ratio 2). Pages: `/` (home), `/platform/agentic-search`, and `/careers` (for sound only).
- A walk of the CSSOM: 3 stylesheets, 2,782 rules, 39 `@keyframes`, 18 `prefers-reduced-motion` blocks.
- `getComputedStyle` sampled on every animation frame while hovering, pressing, focusing, opening menus, and focusing and maximizing windows. Timings below quoted as "measured" come from these samples (milliseconds since the sampler started).
- `document.getAnimations()` snapshots, and a same-origin probe frame that timed a cold load frame by frame.
- The shipped JavaScript modules were read to confirm constants that CSS cannot show (frame rates, typing speeds, delays, thresholds). Those are marked "from the module". Everything else was observed.

---

# Part A: What vega.io does

## A1. Technique

- Astro pages with React islands. The header, hero, and product showcase hydrate on load; demo sections hydrate when they come within 400 px of the viewport; the cookie notice hydrates when the browser is idle.
- No animation library. `window.gsap`, ScrollTrigger, Lenis, Lottie, Rive, Three.js, and Framer Motion markers are all absent.
- Motion is built from four things:
  1. Tailwind v4 transitions. Default 150 ms with `cubic-bezier(.4, 0, .2, 1)`. Durations in use: 75, 100, 150, 200, 300, 500, 700 ms. Curves in use: ease-out `(0, 0, .2, 1)`, "strong" `(.23, 1, .32, 1)`, "expo" `(.19, 1, .22, 1)`, linear.
  2. A small set of named keyframes (inventory in A12).
  3. `requestAnimationFrame` loops for sprite frames, clouds, parallax, typing, and progress lines. Each loop clamps its time step (50 or 100 ms) so a stalled tab never lurches forward.
  4. `IntersectionObserver` to start and pause things, the native Popover API for maximized windows, a portal dialog for the mobile menu, and Web Audio on `/careers` only.
- Pixel art ships as PNG sprite strips drawn with `image-rendering: pixelated` at `--pixel-scale: 2` (two CSS px per art pixel; 3 or 4 in places). Pixel icons are SVG with `shape-rendering: crispEdges` plus a discrete alpha filter, so edges never soften.

## A2. Page load and the hero

Cold load, timed in the probe frame (ms from navigation):

| Time | What happened |
|---|---|
| 614 | New document. Navigation already at opacity 1. |
| 625 | Headline, lede, and both hero windows at opacity 1, transform `none`. Flower strip at frame 0. Cursor blink and logo marquee registered. Seven clouds pre-positioned by zero-duration animations from an inline script that runs before hydration. |
| 675 | Web fonts loaded. No visible font-swap animation. |
| 1003 | First flower frame swap, then one every 250 ms (4 fps, 8 frames, 2 s loop). |
| 1125 | Logo marquee starts moving (500 ms `animation-delay`). |
| on view | The hero terminal types its message once, at 55 characters per second (from the module), when it is at least 40% visible. |

Findings:

- **There is no entrance choreography.** No fade-up, no stagger, no preloader. Everything readable is present on the first paint and never moves on its own.
- The first motion is ambient and peripheral: the flower behind the windows starts stepping about 250 ms after it mounts, the logos start drifting after 500 ms, and the terminal types once it is in view.
- Composition: two windows sit at the bottom of the first viewport, a terminal titled with the headline's theme (480 x 176 at this width) and a logo window titled `trusted_by.exe` that overlaps the terminal's lower right corner and sits above it. Under reduced motion the two sit side by side instead: overlap is treated as part of the motion design.

## A3. Ambient pixel art

### Sprites

From the page's sprite manifest (`#page-sprites` JSON) and the sprite module:

| Sprite | Where | Frames | fps | Loop |
|---|---|---|---|---|
| Daisy | Hero, behind the windows | 8 | 4 | 2.0 s (measured: one frame every 250 ms) |
| Plant stem | Mid-page | 10 | 4 | 2.5 s |
| Fly | Above the showcase heading | 8 | 7 | 1.1 s |
| Mole climbing, mole talking | Plant section | 6, 8 | 8 | 0.75 s, 1.0 s |
| Cookie mole | Cookie notice | 8 | 8 | 1.0 s |
| Character idle | `/careers` | 33 | 8 | 4.1 s |
| Character run | `/careers` | 4 | 10 | 0.4 s |
| Sea | `/careers` | 6 | 6 | 1.0 s |
| Clouds, hills, city, mountains | Everywhere | 1 | 0 | Moved by code, not by frames |

How a sprite plays (from the module): one strip image inside a clipping box, shifted by whole frames (`translateX(-n / frames * 100%)`, selector `[data-sprite-frame]`), never tweened. Real time accumulates per animation frame (each step clamped to 100 ms) and advances whole frames at 1000 / fps. A sprite can loop, play once, or play in reverse. It pauses when its box leaves the viewport and when the tab is hidden, and shows one fixed frame under reduced motion.

Every sprite runs between 4 and 10 fps. Nothing pixel-drawn animates at screen rate.

### Clouds

Per cloud, from the module, with positions observed in the DOM (`[data-scroll-parallax]`, `[data-scroll-disperse]`):

- **Drift:** 2 to 9 px per second, bouncing between -60 and +60 px. At 8 px/s one round trip takes 30 s.
- **Pointer parallax:** the pointer's position, normalized to -1..1 across the window, times 6 px. Each frame closes 8% of the remaining gap (about 200 ms to reach 63% of the way, 600 ms to reach 95%).
- **Scroll parallax:** the cloud rises by 0.03 to 0.5 times the distance it has travelled into the viewport.
- **Scroll disperse:** clouds slide outward, left or right, by 42 to 540 px while the page scrolls from 0 to 1,200 px. The sky opens as you leave the hero.
- **No jump on reload:** an inline script applies the same scroll math before hydration, so a reload halfway down the page does not make the clouds snap into place.
- Positions are fractional CSS pixels: the clouds move smoothly, off the pixel grid.
- All of it is skipped under reduced motion.

### Scroll-linked layers

From the modules: the hero cloud field moves at -0.4 times the scroll; the hero windows at -0.2 times the scroll, scaled by viewport height (none at 600 px tall, full at 1,400 px tall, so short screens get less parallax); the plant stem tiles at 0.5; the closing scene's four mountain layers at 0.3, 0.2, 0.1 and 0 times the section's offset. All are written once per animation frame from a passive scroll listener, with `will-change: transform` on the moving layer.

## A4. Retro windows

### Anatomy (computed)

| Part | Value |
|---|---|
| Frame | 1 px border `#151514`, fill `#fafaf9`, square corners (`.floating-frame`) |
| Title bar | 26 px tall with a 1 px rule below |
| Title | Pixel font at 14/20 with 0.025em tracking, in a cell with a 1 px rule on its right. Nudged by a sub-pixel `translate` onto the device pixel grid, recomputed by a ResizeObserver, so the pixel font never blurs (`[data-window-title]`) |
| Stripes | The rest of the bar: 1 px lines every 3 px in `#c4c4bf`, inset 4 px (`.window-stripes`) |
| Controls | 28 x 26 each with a 1 px rule on the left; pixel PNG icons for minimize, maximize, restore, copy, close; hover fill in 100 ms, darker fill while pressed |
| Focused | Hard shadow `2px 2px 0`, 25% ink |
| Unfocused | No shadow, controls at 40% opacity (`.floating-frame-unfocused`) |

### Behaviors

| Behavior | What it does | Timing |
|---|---|---|
| Appear | In-page windows (hero terminal, story popup, game window, cookie notice) mount at full opacity with no transform. Measured on the story popup: opacity 1 and transform `none` in its first sampled frame. | 0 ms |
| Focus | Pointer-down anywhere in a window raises it (z-index 10 to 20) and moves the shadow to it. The window that lost focus drops its shadow, its controls fall to 40%, and in the showcase its body fades to 65% opacity. | Raise: same frame. Dim: 150 ms (measured 2804 to 2960 ms) |
| Maximize, embedded viewer | Popover API (`popover="auto"`: top layer, light dismiss). The window scales from 0.98 to 1 while fading in. Size: min(viewport minus twice the inset, 1,280 px) at the viewport's own aspect ratio; inset 16 px on small screens, 48 px on wide ones. Backdrop: 50% ink, shown at once. The maximize control turns into a close control. | 200 ms, `cubic-bezier(.23, 1, .32, 1)` (measured 2378 to 2572 ms) |
| Maximize, showcase | Switches at once to fixed inset 48 px over the same backdrop. A placeholder holds the window's old size so the page does not reflow. | Instant |
| Restore or close | Esc, a click outside, or the control. No exit animation. Focus stays on the same control, which turns back into "Maximize". | 1 frame (measured) |
| Minimize and close in the showcase | Non-destructive: they hand focus back to the other window instead of removing anything. | Instant |
| Zoom rects (shared window component) | When a placed window snaps or maximizes, a canvas overlay draws 2 px ink outlines that travel from the old rectangle to the new one, rounded to whole pixels, with a trail of three; the window stays hidden until they finish. Skipped under reduced motion. | 10 steps of 22 ms, about 264 ms in all (from the module) |
| Drag (shared component) | The title bar is the handle: grab cursor, grabbing while pressed. Pointer capture, a 4 px threshold before moving, whole-pixel positions, at least 48 px always kept on screen. | Direct, no inertia (from the module) |
| Snap and resize (shared component) | Dropping within 6 px of the top maximizes; within 6 px of a side fills that half; a thin outline previews the target. Double-click on the title toggles maximize. Eight resize handles with matching cursors, minimum 320 x 200. | Zoom rects on snap (from the module) |
| Story popup (plant section) | A mole climbs a stem 6 px per frame at 8 fps. After its first step it stops and a small window titled with the character's name opens beside it. The message types at 30 characters per second (measured 33 ms per character, 45 characters in 1.49 s), then two buttons appear: accept and decline. Clicking the mole also opens it. | Pop: 0 ms. Buttons: the moment typing ends |
| Upgrade window (closing section) | A window types a short message. When typing ends the primary button becomes visible, the secondary 40 ms later. Both hold their space with `visibility: hidden`, so nothing shifts. | Two-beat reveal, 40 ms apart |
| Game window | Opens fixed over the page (inset 8, 32, or 64 px by width) with only a close control; focus moves into it after 100 ms. | Instant |

The windows on the pages inspected use focus, maximize, and close. The drag, snap, resize, and zoom-rect code paths ship in the shared component and are used where a window is "placed" on a surface.

## A5. Buttons, links, and small affordances

Raised buttons, measured on the header's demo button by sampling every frame:

| State | Face | Shadow | Timing |
|---|---|---|---|
| Rest | at 0, 0 | `2px 2px`, 25% ink, a separate layer behind the face | |
| Hover | moves -1, -1, so the shadow reads 3 px | stays put | 150 ms, `cubic-bezier(.4, 0, .2, 1)` (measured 2223 to 2370 ms, and back in 150 ms) |
| Press (`:active`) | moves +2, +2, onto the shadow's spot | hidden (opacity 0) | 150 ms |
| Focus-visible | 1 px ink outline, 2 px offset | unchanged | none |

- Face: CTA yellow `#ffd11b` with a 1 px inset ink ring, pixel font at 14/20.
- Flat buttons (text and icon): background to a light grey on hover and on keyboard focus, 150 ms.
- Document-style cards: the same 1 px lift over a fixed hard shadow on hover or `focus-within`.
- Announcement bar (`[data-announcement-bar]`): pale yellow `#fff263` to `#ffd11b` on hover, and its arrow slides 4 px right, both 150 ms. The text becomes a 20 s marquee only when it does not fit on a small screen; otherwise it truncates. On scroll, the bar's remaining height is written to a CSS variable, so the fixed navigation rides up with it and docks at the top.
- Links: footer links underline on hover; legal links go from grey to ink.
- Tabs inside demos: color only, 150 ms. No sliding indicator.

## A6. Navigation

Measured with a per-frame sampler on every trigger (`[data-nav-trigger]`) and panel (`[role="region"]`):

| Moment | Behavior | Timing |
|---|---|---|
| Open | Pointer moving over a trigger (mouse only; touch is ignored) opens its panel immediately. | 0 ms intent. Panel opacity 0 to 1 over 200 ms, ease-out (measured 2948 to about 3150 ms) |
| Panel motion | None. The panel stays 8 px below the bar, and an invisible 8 px bridge keeps the hover alive across the gap. | |
| Spotlight | While any trigger is hovered or focused, the others fade from ink to grey `#a6a59f`. | 150 ms |
| Switch | Moving to the next trigger swaps at once; outgoing and incoming panels crossfade. | 200 ms (measured from 3994 ms) |
| Close | 150 ms after the pointer leaves trigger and panel, the panel fades out. | 150 ms grace, then 200 ms fade (measured tail to 5356 ms) |
| Keyboard | Focus alone does not open a panel. ArrowDown opens it and focuses the first link. Left, Right, Home, and End move between triggers. Esc closes and returns focus to the trigger. Tabbing out or pressing outside closes. | |
| Items | No fill on hover; a 1 px ink border appears around the item. | 150 ms |
| Cursor | Triggers show the default arrow, like an OS menu bar, not the link hand. | |
| Mobile | A modal dialog grows from a 48 px bar to full height (`max-height`) while its backdrop fades. Focus is trapped and returned, Esc closes, page scroll locks, and the dialog unmounts 300 ms after closing so the exit can play. | 300 ms ease-out |

Focus rings: a 1 px ink outline at 2 px offset on raised buttons; the browser's own ring on menu triggers.

## A7. Tickers and typing

Logo marquee in `trusted_by.exe` (`.marquee-track`):

- Two copies of the row, the second `aria-hidden`. 5 s per logo: 60 s per loop for 12 logos, about 24 px/s at this width, linear, 500 ms delay.
- Paused whenever the window is off-screen (IntersectionObserver with a 10% margin). No pause on hover.
- Edges fade over 24 px with a gradient mask.
- Reduced motion: no movement; the logos wrap into a centered static grid.

Terminal typing (from the module; seen in the hero and the showcase):

- 55 characters per second by default, overridable per line. 1,200 ms pause between exchanges. While a "tool" runs, a spinner cycles 10 block glyphs at 90 ms each.
- A block cursor blinks on a 1 s cycle, hard on and off (`step-end`), forever.
- Typing starts when the terminal is at least 40% visible. The hero plays once; showcase terminals replay when they come back into view.
- Reduced motion: the finished text at once.

## A8. Product showcase

- Five tabs, each shown for 30 s, advancing only while the section is on screen. A 1 px progress line fills the connector between tab icons, linear, updated per frame.
- Any click on a tab or a window stops autoplay for the rest of the visit.
- Panels crossfade in 200 ms. Tab labels change color in 300 ms. Tab icons go from 50% to 100% opacity in 300 ms.
- Inside the app mockups, content blocks rise 24 px while fading in over 700 ms (`cubic-bezier(.19, 1, .22, 1)`), staggered at 0, 90, and 180 ms. Connector lines fade in over 700 ms with the same 90 ms stagger.
- An attention ring (growing to 18 px, every 1.8 s, ease-out) pulses around the next button the demo wants pressed, with that button pinned in its hover pose. The ring disappears for good once the visitor hovers the button.
- Dashed connector lines march (0.9 s, linear).
- On small screens the tab strip becomes a scroll-snap carousel.

## A9. Scrolling

- No scroll-triggered reveals of text or sections on any page inspected. Content is present at load.
- Native scrolling: no smooth-scroll library, `scroll-behavior: auto`.
- Scroll-linked effects use passive listeners and write transforms once per animation frame.
- Things **start** when visible rather than **appear** when visible: islands hydrate 400 px early, terminals type at 40% visibility, sprites and showcase autoplay run at any visibility, the marquee runs within a 10% margin.
- Embedded app frames are covered by a transparent layer until maximized on layouts narrower than 1,024 px, so a scroll gesture is never captured by the embed.

## A10. Cursor, tooltips, toasts, sound

- **Cursor:** no custom cursor, no trail. Native cursors chosen by meaning: pointer on actions, default arrow on menu triggers, grab and grabbing on draggable title bars, edge and corner resize cursors, crosshair and move inside demos. The pointer's position does move things (clouds, A3), but the cursor itself is never replaced.
- **Tooltips:** none custom. Window controls carry an `aria-label` and can carry a native `title`.
- **Toast-like notice:** the cookie notice is a small non-modal window pinned bottom right, collapsible to its title line, with an 8-frame mole peeking out beside it. It mounts without animation.
- **Sound:** only on `/careers`, off by default behind an "Enable game sounds" toggle (`aria-pressed="false"`). The audio context is created and resumed only from a gesture. It unmutes itself once, only when the visitor deliberately starts the game and has never touched the toggle (from the module). Sounds are synthesized blips of 30 to 70 ms at a peak gain of 0.035 to 0.05, with a fast linear attack, an exponential decay, and slight pitch randomization, all through a compressor (threshold -14 dB, ratio 4:1). Music stops with a short fade or a tape-stop (playback rate falling to 0.4).

## A11. Reduced motion

CSS, inside `@media (prefers-reduced-motion: reduce)`:

- Marquees stop; the duplicate logo row hides; logos wrap centered; the edge mask is removed.
- The maximize animation is removed. `@starting-style` slide-in offsets are set to 0 (fades kept). Coverage-meter blinks stop. Minigame scenes stop.
- In the careers game the hit animation (squash and knockback) becomes a color flash only, and the invulnerability blink becomes a steady 50% opacity. Motion is replaced by a cue that does not move.
- Overlap is reserved for full motion: the hero's overlapping windows are positioned absolutely only under `no-preference`.

JavaScript (the media query is read once, when the module loads):

- Clouds: no drift, no parallax, no disperse; the pre-position script exits early.
- Sprites: one fixed frame.
- Hero, plant, and closing-scene parallax: off.
- Terminals and the story popup: finished text at once.
- Zoom rects: skipped.

Gaps (still animate under reduced motion): the 700 ms demo entrances, the attention ring, the blinking cursor, the marching dashes, and every 150 to 300 ms color and opacity transition. Because the check runs once, changing the OS setting needs a reload.

## A12. Keyframe inventory

Vega's own names, listed as evidence only.

| Group | Keyframes | Properties | Timing where used |
|---|---|---|---|
| Windows | `window-maximize-in` | opacity 0 to 1, scale 0.98 to 1 | 200 ms, `cubic-bezier(.23, 1, .32, 1)` |
| Terminal | `term-blink` | opacity, hard switch at 50% | 1 s `step-end`, infinite |
| Tickers | `marquee-left`, `marquee-up` | translate 0 to -100% (vertical: -50%) | 20 to 60 s linear, infinite |
| Demo entrances | `panel-enter-up`, `panel-enter-down`, `panel-exit-up`, `panel-exit-down`, `diagram-node-enter`, `diagram-edge-enter` | translateY 24 px (nodes: 10 px) with opacity | 500 to 700 ms, `cubic-bezier(.19, 1, .22, 1)` |
| Attention | `attention-pulse`, `attention-pulse-row`, `solitaire-pulse` | ring from 0 to 18 px, row tint, outline color | 1.8 s ease-out, infinite |
| Status | `coverage-blink`, `coverage-fail`, `spin`, `pulse`, `dash-flow`, `dashdraw` | background flash, rotation, opacity, dash offset | 480 ms `steps(1, end)`; 1 s linear; 2 s; 0.5 to 0.9 s linear |
| Minigames | `arcade-ink`, `arcade-tick`, `solitaire-lift`, `solitaire-ghost` | 2 px nudge, 3 degree tick, shadow, opacity | 120 ms; 1 s `step-end` |
| Careers game | 16 `careers-*` keyframes, `cutscene-wave`, `cutscene-shake` | squash and stretch, shakes rounded to whole pixels, flashes, 330 to 480 s sky drift | 120 to 660 ms; shakes `step-end` |

Note the split. Interface transitions use smooth curves, while everything game-like (the cursor, meter blinks, an urgency tick, screen shakes) is stepped, and shakes are rounded to whole pixels with `round(..., 1px)`.

## A13. Why it feels comfortable

1. **Nothing waits.** Copy, navigation, and the first windows are at full opacity in the first frame. Motion starts after reading can start.
2. **Ambient motion is slow, small, and peripheral.** A 4 fps flower, clouds at 2 to 9 px/s, logos at about 24 px/s, pointer parallax of at most 6 px. Text never moves on its own.
3. **Few movers at once.** The first viewport holds one sprite, six clouds (two drifting), one ticker, one blinking cursor, and one typing run, all on a slow tempo.
4. **Motion has a cause.** A terminal types because it is "running", a window comes forward because you clicked it, a menu opens because you pointed at it, a popup appears because a character did something.
5. **Feedback is immediate and exits are forgiving.** Hover responds within a frame; menus survive a 150 ms slip of the pointer; sweeping along the menu bar switches menus without closing them.
6. **Short and asymmetric.** Interface motion runs 100 to 200 ms. Things that open get a small flourish; things that close vanish at once.
7. **Familiar metaphors.** Title bars, focus shadows, maximize, close, Esc, and click-outside behave like a desktop OS, so there is nothing to learn.
8. **Attention by contrast, not by motion.** The focused window carries the shadow; the others lose it, dim their controls, and in demos dim their content.
9. **Everything rests when unseen.** Sprites, typing, tickers, and autoplay pause off-screen and in background tabs.
10. **No layout shift.** Late buttons hold their space, parallax layers are pre-positioned before hydration, maximized windows leave a placeholder behind.
11. **Scroll is never hijacked.** Native scrolling, no smooth-scroll library, embeds that cannot trap the wheel.
12. **Sound is opt-in.**

Where it falls short, and where FlowShip should do better:

- Endless loops with no pause control: flower, clouds, ticker, cursor. WCAG 2.2.2 asks for a way to pause motion that runs longer than 5 s next to other content.
- Reduced motion misses the demo entrances, the attention ring, and the cursor blink, and is read only once.
- Pixel art moves on fractional pixels, so the clouds shimmer slightly as they drift.
- The story popup does not take no for an answer: from the module, declining restarts the climb, the mole falls back after 12 steps, and it asks again roughly every 2 s; scrolling away resets the whole scene.
- Menus open with no intent delay, so sweeping across the bar flashes panels.
- The ticker does not pause on hover or focus.

---

# Part B: Principles for FlowShip

1. **Readable on the first frame.** No entrance choreography for words, ever. Nothing is hidden waiting for JavaScript or for a scroll position.
2. **Every movement has a cause the visitor could name.** They pointed, pressed, opened, scrolled something into view, or a character in a scene did something.
3. **Two clocks, both stepped.** The interface moves on a 50 ms frame (20 fps) in whole CSS pixels. Art moves at 4 to 8 fps (scenes at 6) in whole art pixels. No easing curves, no sub-pixel positions.
4. **Fast in, instant out.** Feedback lands on the first frame. Opening flourishes finish within 200 ms. Closing never waits for an animation.
5. **Small amplitudes.** 1 px lift, 2 px press, 4 px nudge, 8 px rise, at most 2 art pixels of pointer parallax.
6. **One ambient loop per region.** At most one idle loop per visible region, plus whatever the visitor is using. Loops pause off-screen, in hidden tabs, and when the motion switch is off.
7. **OS manners.** Click to focus, drag by the title bar, Esc to close, close always visible, focus returns where it came from, closing never destroys work.
8. **Attention by contrast.** The focused window carries the shadow and the stripes; everything else goes quiet. No pulsing, bouncing, or shaking for attention, except a short, finite cue inside an interactive demo.
9. **Space is reserved.** Anything that appears later already has its box.
10. **Typing is a performance the visitor can skip.** A click finishes it; reduced motion shows it finished.
11. **Respect a no.** A dismissed popup stays dismissed for the session. Nothing re-asks on a timer.
12. **Sound follows the hand.** Off by default, only from a click or key press, never on hover, scroll, load, or a popup that opened by itself (`sound.md`).
13. **Reduced motion is a design, not a switch-off.** Replace movement with an instant state change that carries the same meaning, end every loop on its still frame, and give visitors an on-page motion switch.

---

# Part C: FlowShip motion spec

## C1. Clocks and tokens

**Interface clock.** One frame is 50 ms. Every interface duration is a whole number of frames, and every offset is a whole CSS pixel. This matches what most components already do (toast 200 ms in 4 steps, segmented control 200 ms in 4, stepper 300 ms in 6) and keeps them. Three use other frame lengths today and can move to the 50 ms frame when next touched: switch (150 ms in 4, to 200 ms in 4), the dialog drop (120 ms in 2, to 100 ms in 2, the `.px-drop-in` class below), and dot flow (240 ms in 4, to 200 ms in 4).

**Art clock.** Scenes play at 6 fps (`art.md`). Small sprites play at 4, 6, or 8 fps, never faster. Pointer and scroll effects on art update on the art clock and move in whole art pixels (multiples of the scene's integer scale). Drive both with `useStepClock(fps, active)`, which already pauses while the tab is hidden.

**Typing.** 50 characters per second for terminal and code text, 30 for conversation.

Add these tokens to `packages/ui/src/theme.css` (original values):

```css
:root {
  /* Interface clock: one frame. */
  --px-frame: 50ms;
  --px-2f: 100ms;
  --px-3f: 150ms;
  --px-4f: 200ms;
  --px-6f: 300ms;

  /* Waits. These are delays, not motion. */
  --px-intent: 50ms;      /* a pointer rests this long on a menu trigger before it opens */
  --px-grace: 150ms;      /* menus and tooltips wait this long before closing */
  --px-tip-delay: 400ms;  /* the first tooltip */
  --px-tip-skip: 800ms;   /* later tooltips appear at once within this window */
  --px-stagger: 100ms;    /* between siblings; never more than 5 siblings */

  --px-titlebar: 24px;
}

@theme inline {
  /* jump-start: the first step shows at once (feedback).
     jump-end: the start pose holds for one frame (entrances). */
  --ease-px-1: steps(1, jump-start);
  --ease-px-2: steps(2, jump-start);
  --ease-px-4: steps(4, jump-start);
  --ease-px-2-end: steps(2, jump-end);
  --ease-px-4-end: steps(4, jump-end);
}
```

**Allowed to animate:** `translate`, `mask-image` (discrete), `clip-path` (in steps), `visibility`, `z-index`, `background-position` of sprite strips, and opacity only in steps or as a hard 0/1 switch. **Never:** width, height, top, left, margin, blur, smooth color fades, smooth opacity fades, or any `cubic-bezier`.

## C2. Shared keyframes and helpers

These are the building blocks every recipe uses. All are original.

### Dither masks and the veil

`pixel.tsx` already exports `DITHER_25` (one pixel in four) and `DITHER_50` (a checkerboard). Add `DITHER_75` (the 50% pattern plus the top-right pixel) so each step only ever adds pixels. The same three as CSS variables:

```css
:root {
  --px-dither-25: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='2' height='2' shape-rendering='crispEdges'%3E%3Crect width='1' height='1'/%3E%3C/svg%3E");
  --px-dither-50: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='2' height='2' shape-rendering='crispEdges'%3E%3Crect width='1' height='1'/%3E%3Crect x='1' y='1' width='1' height='1'/%3E%3C/svg%3E");
  --px-dither-75: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='2' height='2' shape-rendering='crispEdges'%3E%3Crect width='1' height='1'/%3E%3Crect x='1' y='1' width='1' height='1'/%3E%3Crect x='1' width='1' height='1'/%3E%3C/svg%3E");

  /* The veil behind maximized windows and the mobile menu. Decorative: nothing under it is needed while it shows. */
  --px-veil-color: var(--ink);
  --px-veil-mask: var(--px-dither-25);
}
/* Dark (in both places tokens.css defines the dark theme): a deep veil, not a light one. */
/* --px-veil-color: var(--paper-sunken); --px-veil-mask: var(--px-dither-75); */

.px-veil {
  position: fixed;
  inset: 0;
  background-color: var(--px-veil-color);
  -webkit-mask-image: var(--px-veil-mask);
  mask-image: var(--px-veil-mask);
  -webkit-mask-size: 2px 2px;
  mask-size: 2px 2px;
}
```

This replaces vega's 50% ink backdrop with a dithered one: the page reads as "pushed back" the way old desktops greyed it, with no transparency blend.

### Keyframes

```css
/* Appear through a dither: 25, 50, 75 percent, then solid at 150 ms. Each step is held for one frame. */
@keyframes px-dither-in {
  0%      { -webkit-mask-image: var(--px-dither-25); mask-image: var(--px-dither-25); }
  33.333% { -webkit-mask-image: var(--px-dither-50); mask-image: var(--px-dither-50); }
  66.667% { -webkit-mask-image: var(--px-dither-75); mask-image: var(--px-dither-75); }
  100%    { -webkit-mask-image: none; mask-image: none; }
}
/* Leave through a dither: 50, then 25 percent, then hidden at 100 ms. */
@keyframes px-dither-out {
  0%   { -webkit-mask-image: var(--px-dither-50); mask-image: var(--px-dither-50); }
  50%  { -webkit-mask-image: var(--px-dither-25); mask-image: var(--px-dither-25); }
  100% { visibility: hidden; }
}
/* Drop into place from 4 px above: -4, -2, 0 (the existing Dialog drop, as a class). */
@keyframes px-drop-in { from { translate: 0 -4px; } to { translate: 0 0; } }
/* Rise into place from 8 px below: 8, 6, 4, 2, 0. */
@keyframes px-rise-in { from { translate: 0 8px; } to { translate: 0 0; } }
/* Reveal from the top edge down: 25, 50, 75, 100 percent. */
@keyframes px-wipe-down { from { clip-path: inset(0 0 100% 0); } to { clip-path: inset(0 0 0 0); } }
/* Chosen: inverted, plain, inverted, then the menu closes. */
@keyframes px-confirm {
  0%, 66.667% { background-color: var(--ink); color: var(--paper); }
  33.333%     { background-color: transparent; color: var(--ink); }
}

.px-dither-in  { -webkit-mask-size: 2px 2px; mask-size: 2px 2px; animation: px-dither-in var(--px-3f) steps(1, jump-end) both; }
.px-dither-out { -webkit-mask-size: 2px 2px; mask-size: 2px 2px; animation: px-dither-out var(--px-2f) steps(1, jump-end) both; }
.px-drop-in    { animation: px-drop-in var(--px-2f) steps(2, jump-end) both; }
.px-rise-in    { animation: px-rise-in var(--px-4f) steps(4, jump-end) both; }
.px-wipe-down  { animation: px-wipe-down var(--px-4f) steps(4, jump-start) both; }
.px-confirm    { animation: px-confirm var(--px-3f) steps(1, jump-end) both; }
```

Notes for the implementer:

- `steps(1, jump-end)` applies per keyframe interval, so each dither level holds for exactly one frame. It also stops WebKit (the Tauri webview on macOS) from cross-fading between mask images. Always pair `mask-*` with `-webkit-mask-*`.
- If a keyframe mask ever misbehaves in one engine, the fallback is a `data-dither="25|50|75"` attribute stepped by `useStepClock(20, ...)` with one CSS rule per value.
- Every keyframe ends on the resting state and uses `both`. `theme.css` already shortens every animation to 0.001 ms under reduced motion, so the shortcut must land on a usable end state.

### Outline frames (the zoom effect)

vega draws its zoom outlines on a canvas; FlowShip draws them as plain positioned boxes, which follow the theme without extra code. One primitive, `outlineFrames`, shows a list of 1 px ink boxes, one per frame, keeping the newest few:

```ts
// Shows each rect as a 1 px ink outline, one per 50 ms frame, keeping the newest `trail + 1`.
// Resolves when the last frame has shown. Does nothing when motion is not allowed.
export function outlineFrames(rects: DOMRect[], { trail = 2, frameMs = 50 } = {}): Promise<void> {
  if (!motionAllowed() || rects.length === 0) return Promise.resolve();
  const layer = document.createElement('div');
  layer.setAttribute('aria-hidden', 'true');
  layer.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:1000';
  document.body.append(layer);
  return new Promise((resolve) => {
    let i = 0;
    const tick = () => {
      if (i === rects.length) { layer.remove(); resolve(); return; }
      const r = rects[i++];
      const box = document.createElement('div');
      box.style.cssText = `position:absolute;left:${Math.round(r.left)}px;top:${Math.round(r.top)}px;` +
        `width:${Math.round(r.width)}px;height:${Math.round(r.height)}px;box-shadow:inset 0 0 0 1px var(--ink)`;
      layer.append(box);
      while (layer.childElementCount > trail + 1) layer.firstElementChild?.remove();
      window.setTimeout(tick, frameMs);
    };
    tick();
  });
}

// Four rects between `from` and `to` (20, 40, 60, 80 percent of the way), for open, maximize and close.
export function zoomRects(from: DOMRect, to: DOMRect, steps = 4): DOMRect[] {
  const at = (t: number) => new DOMRect(
    from.left + (to.left - from.left) * t, from.top + (to.top - from.top) * t,
    from.width + (to.width - from.width) * t, from.height + (to.height - from.height) * t);
  return Array.from({ length: steps }, (_, k) => at((k + 1) / (steps + 1)));
}
```

`motionAllowed()` is `!reducedMotion && motionSwitchOn` (see C5), read live, the way `useReducedMotion` already is.

### Typing

```ts
// Reveals `full` one character at a time; punctuation holds a beat, like speech.
// Returns `finish`, which completes at once (used for click-to-skip and cleanup).
export function typeText(full: string, show: (text: string) => void,
                         { cps = 30, onDone }: { cps?: number; onDone?: () => void } = {}): () => void {
  let i = 0;
  let timer = 0;
  let done = false;
  const complete = () => { if (!done) { done = true; onDone?.(); } };
  const finish = () => { window.clearTimeout(timer); i = full.length; show(full); complete(); };
  if (!motionAllowed()) { finish(); return () => {}; }
  const next = () => {
    i += 1;
    show(full.slice(0, i));
    if (i >= full.length) { complete(); return; }
    const c = full[i - 1];
    const hold = /[.!?]/.test(c) ? 300 : /[,;:]/.test(c) ? 150 : 0;
    timer = window.setTimeout(next, 1000 / cps + hold);
  };
  timer = window.setTimeout(next, 1000 / cps);
  return finish;
}
```

## C3. Translation table

How each measured vega pattern becomes FlowShip motion.

| vega.io (measured) | FlowShip |
|---|---|
| Hover lift -1 px over 150 ms, smooth curve | Lift -1 px, instant. A 1 px move cannot be stepped further, and a delay reads as lag. |
| Press +2 px onto the shadow, shadow fades | Press +2 px, shadow removed, instant (the existing `Button` already presses). |
| Shadow 2 px at 25% ink | The existing 2 px `ink` drop shadow (`.px-shadow`), unchanged. |
| Menu fades in over 200 ms with 0 ms intent | 50 ms intent, then a 3-frame dither-in (solid at 150 ms after opening). |
| Menu closes after 150 ms grace with a 200 ms fade | 150 ms grace, then a 2-frame dither-out (100 ms). |
| Sibling triggers fade to grey in 150 ms | Siblings switch to `ink-muted` at once. |
| Maximize: 200 ms scale 0.98 to 1 plus fade | Four zoom outlines (0 to 150 ms), window shown whole at 200 ms. |
| Zoom rects: 10 steps of 22 ms, trail of 3, 2 px | Four frames of 50 ms, trail of 3, 1 px, as DOM boxes. |
| Restore and close: instant | Instant. |
| 50% ink backdrop | Dithered veil (25% ink; 75% deep paper in dark). |
| Unfocused: shadow off, controls 40%, body 65% | Shadow off, stripes off, title `ink-muted`, controls `ink-faint`; real content is never dimmed (`color.md` contrast holds). |
| Story popup pops at 0 ms, types at 30 cps, two buttons after | Outlines from the character to the window (200 ms), types at 30 cps with punctuation beats, buttons after, skippable, remembered when declined. |
| Second button 40 ms after the first | Second button one frame (50 ms) after the first. |
| Terminal at 55 cps, cursor blinks forever | 50 cps; the caret blinks 5 times after typing ends, then rests solid. |
| Demo content rises 24 px over 700 ms, 90 ms stagger | 2-frame drop of 4 px (100 ms), 100 ms stagger, at most 5 items. |
| Attention ring every 1.8 s until hovered | Marching-ants outline for 3 cycles (2.4 s), then a still dotted outline. |
| Daisy at 4 fps, strip shifted by whole frames | The same idea: sprites at 4 to 8 fps on `useStepClock`, frames swapped, never tweened. |
| Clouds drift 2 to 9 px/s on fractional pixels | Drift in whole art pixels on the 6 fps art clock. |
| Pointer parallax 6 px, 8% per frame | At most 2 art pixels, walked 1 art pixel per art frame. |
| Marquee about 24 px/s, smooth, gradient-masked edges | 24 px/s in 1 px steps, hard crop inside a window, pauses on hover and focus. |
| Text never animates in; ambient motion starts after 250 to 500 ms | The same. |

## C4. Recipes

Each recipe gives its trigger, frames, durations in ms, stagger where there is one, reduced-motion fallback, accessibility, and sound. "Reduced" means `prefers-reduced-motion: reduce` or the motion switch turned off (C5).

### 1. Pixel window: anatomy and states

| Part | Spec |
|---|---|
| Outer | A wrapper carrying `.px-shadow` (2 px `ink` drop shadow) while focused; no shadow while unfocused. |
| Frame | `.px-frame-lg` (two-step corners), `--frame-fill: var(--paper-raised)`, 1 px `ink`. |
| Title bar | 24 px tall: an Inkstep Mono 16/16 label with 4 px above and below; 1 px `ink` rule below. |
| Title cell | Label in `ink` (focused) or `ink-muted` (unfocused), 8 px side padding, 1 px `ink` rule on its right. Decorative windows use short lowercase file-like names of FlowShip's own (for example `deckhand.txt`, `scribe.log`); real interface windows use plain names. |
| Stripes | Focused only: the rest of the bar filled with 1 px `ink-muted` lines every 2 px, 12 px tall, centered (a 1 x 2 mask tile through `maskStyle`). Unfocused: a plain bar. |
| Controls | At the right end, each 24 x 24 with a 1 px `ink` rule on its left, 16 px icons from the shared set: `minus` (shade), `app-window` (maximize), `close`. Hover fill `paper-sunken`, press fill `rule`, both instant. Icons `ink`, or `ink-faint` when unfocused (still above 4.5:1 on `paper-raised` in both themes; about 4.96:1 in dark). |
| Body | `paper-raised`, 8 to 12 px padding. Real content is never dimmed. |
| Geometry | Even widths and heights, integer positions, so centers fall on whole pixels and the pixel fonts stay crisp. |
| Accessibility | Windows the visitor opens: `role="dialog"` with `aria-labelledby` pointing at the title. Decorative compositions: `role="group"` with an `aria-label`. Controls are buttons whose labels name the window ("Close deckhand.txt"). |
| Reduced | Identical. These are states, not motion. |

### 2. Window open and close

**Open from a source** (the visitor clicked a launcher, an icon, a button, or a character):

| Frame | Time | What shows |
|---|---|---|
| 0 | 0 ms | Window laid out with `visibility: hidden`. Outline at 20% of the way from the source's rect to the window's rect. |
| 1 to 3 | 50, 100, 150 ms | Outlines at 40, 60, 80%. The newest three stay; older ones drop. |
| 4 | 200 ms | Outlines removed; window visible and focused (shadow and stripes on). |

- Implementation: `await outlineFrames(zoomRects(source, target))`, then show the window.
- Focus moves into the window: its first control, or the window itself (`tabindex="-1"`).
- Sound: `open`, if sound is on.
- Reduced: the window shows at frame 0 with no outlines.

**Pop** (the system opened it, with no meaningful source):

- The window shows at frame 0 with `.px-drop-in` (-4, -2, 0 px over 100 ms).
- Focus does not move. No sound.
- Reduced: no drop.

**Close:**

- Triggers: the close control, Esc while focus is inside, or the window's own cancel button.
- The window is removed in the same frame (0 ms). Nothing waits.
- Optional, only when the window belongs to a launcher that is still visible: three reverse outlines from the window toward the launcher at 0, 50, and 100 ms, drawn after the window is already gone. They never delay removal.
- Focus returns to the opener; if it is gone, to the next window in the stack; otherwise to the page.
- No sound of its own.

### 3. Window focus and stacking

| Moment | Spec |
|---|---|
| Raise | Pointer-down anywhere in a window (listen in the capture phase) or focus entering it raises it in the same frame. |
| Focused | Shadow, stripes, `ink` title. |
| Unfocused | No shadow, no stripes, `ink-muted` title, `ink-faint` controls. Body unchanged. |
| Stack | At most three overlapping windows. Cascade offset 24 px right and 24 px down unless a composition places them by design. Z-order follows how recently each was focused. |
| Opening a set | Back to front, 100 ms apart (2 frames), each as a pop. No outlines for sets. |
| Esc | Closes only the front window, and only if it is dismissible. |
| Reduced | The same states; sets appear all at once. |

### 4. Drag, shade, and maximize

**Drag** (decorative and playground windows):

| Moment | Spec |
|---|---|
| Handle | The title bar minus its controls. `cursor: grab`; `grabbing` while held, set on `html` during the drag so fast moves keep it. `touch-action: none` on the bar only. |
| Start | Primary pointer-down raises the window and captures the pointer. Movement starts after 4 px of travel, so a click on the title never nudges it. |
| Move | Position is the start plus the pointer's delta, rounded to whole pixels, applied in the same frame as the pointer event. No smoothing, no lag. |
| Bounds | At least 48 px of the title bar stays inside the container horizontally; the bar never goes above the container's top or below its last 24 px. |
| End | Stays where released. No inertia, no throw, no snap-back. |
| Esc while dragging | Back to the start position at once. |
| Keyboard | The title bar is focusable; arrow keys move 8 px, Shift plus arrow 32 px, within the same bounds. A hint in `aria-describedby`. |
| Double-click on the title | Toggles shade (below). |
| Reduced | Unchanged: direct manipulation is not animation. |
| Sound | None. |

**Shade** (collapse to the title bar; the `minus` control or a double-click on the title):

- The body hides from the bottom up through `clip-path` in 4 steps (75, 50, 25, 0% visible) over 200 ms, `steps(4, jump-start)`; expanding runs the same steps in reverse.
- The control carries `aria-expanded`; the body is `inert` while shaded.
- Reduced: instant.

**Maximize** (the `app-window` control):

| Frame | Time | What shows |
|---|---|---|
| 0 | 0 ms | The veil (`.px-veil`) appears. First outline from the window's rect toward the maximized rect. |
| 1 to 3 | 50 to 150 ms | Outlines at 40, 60, 80%. |
| 4 | 200 ms | Window shown maximized: fixed, inset 16 px below 768 px wide and 48 px above, at most 1,280 px wide, centered. A placeholder keeps the window's old box in the page. |

- Restore: Esc, a click on the veil, or the same control (now labelled "Restore"). Instant, no outlines. Focus stays on the control.
- While maximized: focus is trapped inside and page scroll is locked (reuse `Dialog`).
- Reduced: no outlines; veil and window appear together.

### 5. Story popup ("a character speaks")

The most playful moment on vega, made polite.

| Moment | Spec |
|---|---|
| Trigger | A scene beat: the scene has been at least 50% visible for 1.5 s and the popup was not dismissed this session. Or the visitor clicks the character, which always works. One story popup per page view, one at a time. |
| Placement | Beside the character, inside the scene's box, 24 px away from it, never inside the scene's `copySpace` (`art.md`). |
| Open | Outlines from the character's box to the popup (4 frames, window at 200 ms), as in recipe 2. |
| Title | The character's name in lowercase. |
| Body | Text types at 30 cps with punctuation beats (150 ms after `, ; :`, 300 ms after `. ! ?`). A solid 8 x 16 block caret follows the text while it types. |
| Choices | Two buttons under the text, held with `visibility: hidden` until typing ends. Then the primary appears, and the secondary one frame (50 ms) later. |
| Skip | A click on the text, or Enter or Space while the window has focus, finishes the text and shows both buttons. |
| Decline | The secondary button, the close control, or Esc. Closes at once, the character goes back to its idle loop, and the choice is stored in `sessionStorage` (inside try/catch; if storage fails, simply do not re-ask during this page view). |
| Accept | The primary button does its job, for example opening a demo window with recipe 2. |
| Leaving the view | Nothing resets. Typing pauses while hidden and continues when visible again. |
| Focus | Not moved when the popup opened itself. Moved to the window when the visitor clicked the character. |
| Screen readers | The full message sits in a visually hidden node; the typing layer is `aria-hidden`. The window is `role="dialog"` with `aria-modal="false"`. Nothing is announced character by character. |
| Sound | None when it opened itself; `open` when the visitor clicked the character (sound on). |
| Reduced | Appears with the full text and both buttons; the character holds its still frame. |

### 6. Typing and the caret

| Item | Spec |
|---|---|
| Rates | Terminal and code: 50 cps (20 ms per character). Conversation: 30 cps (33 ms). Punctuation beats as in recipe 5. 1,200 ms pause between exchanges in a scripted demo. |
| Start | When at least 40% visible (IntersectionObserver threshold 0.4) and the tab is visible. |
| Replay | Only for looping demos, only after the previous run finished, and only after the element left and re-entered the view. |
| Caret | While typing: solid. After: blinks 5 times on the existing `px-blink` (1 s, hard on and off), then rests solid: `animation: px-blink 1s steps(1, end) 5`. |
| Working | `PixelSpinner` at its 8 fps. |
| Skip | A click on the text area, or Enter, finishes at once (`typeText` returns `finish`). |
| Stagger for revealed blocks | Each block drops in with `.px-drop-in`, 100 ms apart, at most 5 blocks (the last starts at 400 ms). |
| Accessibility | As in recipe 5: full text for assistive technology, typing layer hidden from it, no live region per character. |
| Reduced | Full text at once, solid caret, blocks appear together. |
| Sound | None. Never a per-character click. |

### 7. Buttons

| State | Raised (primary, and any `raised`) | Flat (secondary, ghost) |
|---|---|---|
| Rest | Face at 0, 0 on the 2 px `ink` shadow. | Existing fills. |
| Hover (only under `(hover: hover)`) | Face -1, -1; the shadow wrapper's offset grows to 3 px so the shadow itself stays put. Fill per the existing tokens. | Fill `paper-sunken` (existing). |
| Press | Face +2, +2; shadow removed. | Face 1 px down (existing). |
| Release | Back to the hover pose. | Back to hover. |
| Focus-visible | 2 px `ink` outline, 2 px offset, on the wrapper (existing). | Same. |
| Disabled | No lift, no press, `ink-faint` label. | Same. |
| Loading | `PixelSpinner`, no lift or press, `aria-busy` (existing). | Same. |
| Timing | Instant (0 ms) for every state change. | Instant. |
| Sound | `tick` on click, primary actions only, sound on. | None. |
| Reduced | Unchanged: these are state changes, not animation. | Unchanged. |

How it maps onto the code that exists:

- `Button` (`packages/ui/src/components/button.tsx`): for lifted buttons add a hover lift of 1 px up and left on the button, and on the `FrameLayer` shadow wrapper `drop-shadow(3px 3px 0 var(--ink))` while hovered. Press must win over hover (the existing `group-active/btn:[filter:none]` and the 2 px press already handle the pressed pose).
- Site buttons (`apps/site/src/site.css`), original CSS:

```css
@media (hover: hover) {
  .px-btn-wrap--shadow:hover { filter: drop-shadow(3px 3px 0 var(--ink)); }
  .px-btn-wrap--shadow:hover > .px-btn { translate: -1px -1px; }
}
.px-btn-wrap--shadow:has(> .px-btn:active) { filter: none; }
/* Replaces the generic 1 px press for shadowed buttons; transform and translate would otherwise add up to 3 px. */
.px-btn-wrap--shadow > .px-btn:active { transform: none; translate: 2px 2px; }
```

Because the drop shadow is computed from the wrapper's content, lifting the face 1 px while growing the offset to 3 px leaves the shadow exactly where it was, which is what makes the button read as rising off the page.

### 8. Cards and links

| Item | Spec |
|---|---|
| Clickable card | Same as a raised button: 1 px lift with the shadow held in place, 2 px press, both instant. `:focus-within` lifts too, and the focus ring sits on the card's wrapper. |
| Static card | No hover response at all. Hover feedback promises a click. |
| Arrow in a card or link | Nudges 4 px right in 2 frames (2 px, then 4 px) over 100 ms: `transition: translate var(--px-2f) steps(2, jump-start)`. Back the same way. |
| External-link icon | Nudges 1 px up and 1 px right in one frame. |
| Text link | Always underlined; hover thickens the underline from 1 to 2 px (existing `.px-link`), instant. |
| Reduced | Arrows do not nudge; underlines still thicken. |
| Sound | None. |

### 9. Nav menus

For dropdown menus anywhere (the site if it grows menus, popovers in the app). The site navigation today is plain links; these rules apply the day it gains a menu.

| Moment | Spec |
|---|---|
| Open by pointer | Mouse only (`pointerType === 'mouse'`). The pointer rests 50 ms (`--px-intent`) on a trigger, then the panel opens. Once any menu is open, moving to another trigger switches at once, with no intent wait. |
| Open by keyboard | Enter, Space, or ArrowDown opens and focuses the first item; ArrowUp opens on the last item. Focus alone never opens. |
| Panel | A `px-frame` box, 8 px below the bar, with an invisible 8 px bridge so the pointer can cross the gap. Appears with `.px-dither-in` (25, 50, 75%, solid at 150 ms). No slide, no scale. |
| Spotlight | While a menu is open, the other triggers switch to `ink-muted` at once. |
| Items | Hover or focus: a 1 px `ink` stepped frame (`.px-frame` with a transparent fill) appears at once; the active item shows the `caret` glyph. |
| Choose | The item plays `.px-confirm` (inverted, plain, inverted: 150 ms), then the menu closes and the action runs. Sound `tick`. |
| Close by pointer | After 150 ms (`--px-grace`) with the pointer outside trigger, bridge, and panel: `.px-dither-out` (50%, 25%, gone at 100 ms). |
| Close by keyboard | Esc closes and returns focus to the trigger. Tab out closes. Left and Right move between triggers and open the neighbor if a menu was open; Home and End jump to the ends. |
| Close by pressing outside | At once. |
| Cursor | Triggers show the default arrow; items show the pointer. |
| Markup | Triggers carry `aria-haspopup`, `aria-expanded`, and `aria-controls`; closed panels are `inert`. |
| Reduced | Panels appear and disappear at once; the confirm becomes a single 100 ms inverted frame. |
| Sound | `tick` only on choosing. Never on open or hover. |

### 10. Mobile menu

| Moment | Spec |
|---|---|
| Trigger | The menu button below 768 px. |
| Veil | `.px-veil` appears at once. |
| Panel | A full-width `px-frame-lg` under the bar, revealed top to bottom with `.px-wipe-down` (25, 50, 75, 100% over 200 ms). Items are all there; no stagger. |
| Close | Instant: the menu button, Esc, a click on the veil, or choosing a link. Focus returns to the menu button. |
| Behavior | Focus trap and scroll lock: reuse `Dialog`. |
| Reduced | Instant open. |
| Sound | `open` on open (sound on); none on close. |

### 11. Tooltips

vega has no custom tooltips. FlowShip needs them for icon-only controls.

| Moment | Spec |
|---|---|
| Who gets one | Icon-only controls and truncated labels. Never essential instructions. |
| Show by pointer | After 400 ms of hover; at once if another tooltip closed less than 800 ms ago. |
| Show by keyboard | At once on `:focus-visible`. |
| Look | A `px-frame` box, `paper-raised` fill, 1 px `ink`, Inkstep Mono 16/16 label, 4 by 8 px padding (24 px tall), a 3-step pixel notch toward the target, 8 px from it. Prefers above; flips below near the top edge. |
| Appear | 2 frames: the 50% dither for one frame, then solid (100 ms). |
| Hide | 100 ms after the pointer leaves both target and tooltip, so the tooltip can be hovered; at once on Esc, blur, press, or scroll. |
| Accessibility | `role="tooltip"`, referenced by the target's `aria-describedby`. Hoverable, dismissible, and persistent (WCAG 1.4.13). |
| Reduced | Appears and hides at once. |
| Sound | None. |

### 12. Toasts

Refines the existing stack in `toast.tsx`, which already moves in 4 steps, pauses its timers while hovered or focused, and supports swipe to dismiss.

| Moment | Spec |
|---|---|
| Look | A small window: title bar with a short lowercase name (`saved`, `copied`, `update`), close control, one or two lines of body. Bottom right on the site, top right in the app. |
| Enter | The new front card plays `.px-rise-in` (8, 6, 4, 2, 0 px over 200 ms); cards behind shift in 4 steps (existing). |
| Stack | At most 3 visible, 8 px offset behind; only the front card carries the shadow (existing). |
| Hold | No auto-dismiss by default (existing `duration = 0`). When used: at least 6 s, longer for longer text, paused while hovered or focused (existing). |
| Dismiss | Close control, Esc while focused, or swipe (existing). Removal is instant; the gap closes in 4 steps (200 ms). |
| Announce | `aria-live="polite"` (existing). |
| Reduced | Appear and leave at once. |
| Sound | `tick` only when the toast confirms something the visitor just did (copied, saved). Never for background events. |

### 13. Scroll: play when visible, arrive, parallax

**Play when visible** (the main scroll behavior, as on vega):

| Item | Spec |
|---|---|
| Scenes and sprites | Run only while at least partly visible and the tab is visible (the existing `SceneView` already does this). Resume at the frame where they paused. |
| Typing | Starts at 40% visible (recipe 6). |
| Tickers and autoplay | Pause off-screen. |

**Arrive** (decorative windows and art only; never text, buttons, or anything a visitor needs):

| Item | Spec |
|---|---|
| Trigger | The first time the element is 25% visible. Elements already in view at load do not arrive; they are simply there. |
| Frames | Three outlines centered on the element at 50%, 75%, and 100% of its size, at 0, 50, and 100 ms (`outlineFrames`). The window shows at 150 ms. |
| Fallback | Without JavaScript, and until the observer is attached, the element is visible. Only script may mark below-the-fold elements as pending. |
| Once | Per element per page view. Never on scrolling back up. |
| Stagger | Within a group, 100 ms apart, at most 3. |
| Reduced | None. |

**Parallax** (scene layers only):

| Item | Spec |
|---|---|
| Amount | 0.1 to 0.3 of the scroll for far layers. Never on text or on windows that hold text. |
| Grid | Offsets rounded to whole art pixels (multiples of the scene's scale). |
| Rate | At most once per animation frame, from a passive scroll listener, written as `translate`. |
| No jump | Compute the offset before first paint (`useLayoutEffect`) so a reload mid-page does not jump. |
| Reduced | None. |

Anchor jumps keep `scroll-behavior: smooth` from `site.css`, which already falls back to `auto` under reduced motion. No scroll-jacking, no page snapping.

### 14. Hero entrance

| Time | What happens |
|---|---|
| 0 ms (first paint) | Navigation, headline, lede, both actions, and the scene's still frame (`art.md`) are visible. No transforms, no hidden state. |
| About 100 ms after mount | If the hero is visible and motion is allowed, the scene starts playing at 6 fps from its still frame. |
| 600 ms | The hero's one live element (for example the speech-bubble sail, or a small `scribe.log` window inside the scene) types one sample line at 30 cps. Its caret blinks 5 times, then rests. |
| Never | Fade-up, stagger, or scale-in of copy. Preloaders. Popups that open by themselves in the first viewport. |
| Reduced | Still frame, sample line already written, solid caret. |
| Sound | None. |

### 15. Idle pixel art

| Item | Spec |
|---|---|
| Rates | Scenes at 6 fps; small sprites at 4 to 8 fps; never faster than 8. |
| Amplitude | 1 to 2 art pixels for bobbing, swaying, and breathing. |
| Loops | 1.5 to 4 s, seamless: each period divides the frame count (`art.md`). |
| Variety | Rare beats (a blink, a gull crossing) every 3 to 8 s, spaced by a seeded pseudo-random sequence so frames stay reproducible. |
| Density | One ambient loop per visible region; the hero scene counts as one. |
| Pause | Off-screen (IntersectionObserver threshold 0), hidden tab, motion switch off. Resume at the paused frame. |
| Clock | `useStepClock(fps, active)` or the scene's own frame counter. Never per-frame interpolation. |
| Reduced | Still frame. |

### 16. Pointer nicety and cursors

vega's pointer nicety is that the sky answers the mouse: clouds lean a few pixels toward the pointer. FlowShip does the same in pixel steps.

**Stepped pointer parallax** (hero scene only):

| Item | Spec |
|---|---|
| Who | Fine pointers that can hover: `(hover: hover) and (pointer: fine)`. |
| Target | The pointer's position normalized to -1..1 over the viewport. Near layer: round(position x 2) art pixels; far layer: round(position x 1). Both axes. |
| Motion | On each art frame (6 fps), each layer moves at most 1 art pixel toward its target, so it visibly walks there. |
| Leave | When the pointer leaves the window, targets return to 0. |
| Reduced | None. |

**Gaze** (optional): one character has three poses (looking left, ahead, right), picked from the pointer's horizontal third, with a 150 ms hold before changing so it does not flicker at a boundary. Pose swaps happen on the art clock.

**Cursors** (never a custom cursor image, never a trail):

| Over | Cursor |
|---|---|
| Links, buttons, clickable cards, clickable characters | `pointer` |
| Menu triggers | `default` |
| Draggable title bars | `grab`, and `grabbing` while dragging |
| Resizable edges, if any | `ns-resize`, `ew-resize`, `nwse-resize`, `nesw-resize` |
| Text | `text` |
| Busy controls | `progress` (existing) |

### 17. Tickers (only if one is ever needed)

| Item | Spec |
|---|---|
| Motion | 24 px/s in whole-pixel steps: duration = track width / 24 seconds, timing `steps(<track width in px>, end)`. |
| Start | 500 ms after first becoming visible. |
| Pause | Off-screen, on hover, on focus within, and with the motion switch off. |
| Edges | Hard crop inside a window body. No gradient mask. |
| Copies | The second copy is `aria-hidden`. |
| Reduced | A static wrapped row. |

### 18. Attention cue (interactive demos only)

| Item | Spec |
|---|---|
| When | A demo is waiting for the visitor to press something specific. Never on load, never on marketing copy. |
| Look | A marching-ants 1 px outline 2 px outside the target (existing `--animate-march`, 0.8 s per cycle). |
| Limit | 3 cycles (2.4 s), then a still dotted outline. Removed on hover or focus. |
| Reduced | The still dotted outline. |

### 19. Sound

Uses the existing set in `sound.md`; nothing new is synthesized for motion.

| Event | Sound | Only when |
|---|---|---|
| A window opened by the visitor's click | `open` | Sound is on |
| Mobile menu opened | `open` | Sound is on |
| Menu item chosen, switch flipped, primary button pressed | `tick` | Sound is on |
| Toast confirming the visitor's own action | `tick` | Sound is on |
| Hover, scroll, typing, idle art, page load, popups that opened by themselves, closing | Nothing | Never |

This matches vega's only sound surface: off by default, a visible toggle, audio started from a gesture, short quiet blips.

## C5. Reduced motion and the motion switch

**Reduced motion** (`prefers-reduced-motion: reduce`):

- CSS: `theme.css` already shortens every animation and transition to 0.001 ms. So every keyframe here ends on its resting state with `both`, and every loop's last frame equals its still pose.
- JavaScript: `outlineFrames` and `typeText` return immediately when `motionAllowed()` is false; scenes, sprites, parallax, and tickers check it before starting. Read it live, so a change in the OS setting applies without a reload.

**The motion switch** (new, on the site):

- A pixel toggle next to the sound toggle, labelled "Motion", with the `pause` and `play` icons and `aria-pressed`.
- Default: on, unless the OS asks for reduced motion. Remembered in `localStorage` (inside try/catch).
- When off: sets `data-motion="off"` on `<html>`. CSS treats that exactly like reduced motion, and `motionAllowed()` returns false.
- Hover, press, and focus states keep working; they are state, not motion.
- This is what makes the endless loops (scene, sprites, caret) pausable, which WCAG 2.2.2 asks for and vega lacks.

Fallbacks at a glance:

| Recipe | Full motion | Reduced or switched off |
|---|---|---|
| Window open | Outlines, window at 200 ms | Window at once |
| Pop | 2-frame drop | At once |
| Close | Instant | Instant |
| Shade | 4 steps | Instant |
| Maximize | Veil, outlines, window at 200 ms | Veil and window at once |
| Story popup | Outlines, typed text, staged buttons | Full text and buttons at once |
| Typing | 30 or 50 cps, 5 caret blinks | Full text, solid caret |
| Buttons, cards | Instant lift and press | Same |
| Arrows | 2-frame nudge | No nudge |
| Menus | Dither in and out, confirm blink | Instant, one inverted frame |
| Mobile menu | Wipe down | Instant |
| Tooltips, toasts | Dither or rise | Instant |
| Arrive | Three outlines | None |
| Parallax, pointer parallax, gaze | Stepped | None |
| Scenes, sprites | 4 to 8 fps | Still frame |
| Ticker | 1 px steps | Static row |
| Attention cue | 3 marching cycles | Still dotted outline |

## C6. Performance and crispness checklist

- Whole pixels everywhere: interface offsets in CSS pixels, art offsets in art pixels. Round once, at the point where a value is written.
- One clock per surface (`useStepClock` or one `requestAnimationFrame` loop), paused while hidden or off-screen.
- Animate only what C1 allows. Read rectangles once at the start of a gesture; write styles once per frame.
- `will-change: transform` only on layers that move continuously (parallax), and only while they move.
- Reserve space for anything that appears later: `visibility: hidden`, never `display: none`, for staged buttons.
- Pre-position scroll-linked layers before first paint.
- Keep windows at integer positions with even sizes, so titles in Inkstep Mono never land on half pixels.
- Test in WebKit (the Tauri webview) as well as Chromium: prefix every mask property, and keep `steps(1, jump-end)` on mask keyframes.
- Run one more check after building: with every motion on, count the things moving in the first viewport. More than one ambient loop plus the hero's typing line is too many.

## C7. Build order

1. **Window chrome, focus, and stacking** (recipes 1 and 3). Every popup depends on it.
2. **Open and close with stepped outlines, plus pop** (recipe 2, `outlineFrames`).
3. **Story popup** (recipe 5) on top of **typing** (recipe 6).
4. **Buttons and cards** (recipes 7 and 8).
5. **Hero entrance, idle art, and the motion switch** (recipes 14 and 15, C5).
6. **Nav menus and tooltips** (recipes 9 and 11).
7. **Drag, shade, and maximize** (recipe 4).
8. **Toasts** (recipe 12), then arrive, pointer parallax, ticker, and the attention cue (recipes 13, 16, 17, 18).
