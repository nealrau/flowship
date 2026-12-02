# Site components

The marketing site (`apps/site`) is built from the shared FlowShip pieces (tokens and the pixel theme, pixel icons, the orb, the waveform, the dot loader, the sound recipes, the Inkstep fonts, and the pixel scenes) plus a small set of site components. Interface ideas were sourced from 21st.dev through the 21st.dev MCP server: `search` first, then `get_component` for each component actually used. Components were taken as parts and ideas, never as whole templates, and everything was restyled to the pixel system: hard edges, `.px-frame` and `.px-frame-lg` stepped corners, `.px-shadow` hard shadows, token colors only, stepped motion, no blur, no gradients, no rounded pills. No npm dependency was added; every icon library, framer-motion, motion/react, GSAP, Radix, and Base UI import in the sources was dropped.

## 21st.dev components

Licenses are as listed on each component's 21st.dev page (checked 2026-12-02). Where a page lists no license, or a license with file-level copyleft (MPL-2.0), only the idea was used and the site code was written from scratch, with no code copied. All eight retrieved components are used.

| Component | Author | URL | License | Where used | What changed |
|---|---|---|---|---|---|
| Hero Section ("Hero with media figure") | redrob-labs | https://21st.dev/@redrob-labs/components/hero | MIT | `apps/site/src/sections/hero.tsx` | Kept the shape: one statement, one lede, one action, and the second path as a plain link, never a second button; motion withheld under reduced motion. The background film became the full-bleed pixel scene, with the copy placed inside the scene's `copySpace`. The "mark" slot above the statement was dropped (no labels above headings); the statement's second clause drops into muted ink instead. Its icon helper and CSS were replaced by pixel buttons and tokens. |
| Feature Tab Switcher (Feature 11, from Hirael) | Mohammad Shehadeh | https://21st.dev/@mohammadshehadeh/components/feature-11 | MIT | `apps/site/src/sections/modes.tsx` | Kept: a short header, tabs that carry a title and a one-line summary, a panel that previews the feature, arrow keys that move between tabs with the panel following. Radix Tabs and lucide icons were replaced by a hand-written WAI-ARIA tab set (roving tabindex, arrows, Home and End, `#scribe`, `#agent`, `#code` deep links). Tabs sit in a row above full-width panels so the Scribe demo has room; each tab shows its mode's orb shape (drop, star, cursor) and a pigment tick (sepia, moss, slate) per `color.md`. |
| Multi-Platform Download Grid (download-01) | shadcnspace | https://21st.dev/@shadcnspace/components/download-01 | none listed ("no-license") | `apps/site/src/sections/download.tsx` | Idea only, no code copied: one card per build with an icon box, a title, a line on who it is for, and its own button. Four cards for FlowShip's real builds (Mac stable, dev channel, Windows experimental, all releases) instead of nine platforms; in-repo pixel icons instead of remote brand logos; no stagger animation; no "Platforms" badge above the heading; stepped frames instead of rounded cards and pill buttons. |
| Footer Two (footer-2, from Tailark) | meschacirung | https://21st.dev/@meschacirung/components/footer-2 | MIT | `apps/site/src/sections/footer.tsx` | Kept: a brand block beside grouped link columns, a rule, and a bottom row. `next/link` became plain anchors; the six social SVGs were removed in favor of one pixel GitHub link; "All rights reserved" became the license line; columns were rewritten for FlowShip; the rule is a dotted pixel rule. |
| Snippet | shugar | https://21st.dev/@shugar/components/snippet | MPL-2.0 | `apps/site/src/components/snippet.tsx` (open source and download sections) | Idea only, written from scratch, no MPL code copied: command lines with a `$` prompt, a copy control beside them, a short "copied" confirmation. FlowShip's version uses a sunken stepped frame and Inkstep Mono, a labelled button instead of a clickable icon, a polite live region instead of a fade animation, a select-the-text fallback when the clipboard is unavailable, and wrapping for long commands. |
| Dictation Button (from chatcn) | aadixc0de | https://21st.dev/@aadixc0de/components/dictation-button | MIT | `apps/site/src/components/scribe-demo.tsx` | Ideas kept: one control with idle, listening, and transcribing states, `aria-pressed` while listening, and a polite live region that announces each change. Changed: hold-to-talk (pointer, finger, or Space) instead of a toggle, Enter or an assistive-technology click plays the sentence through, the app's pixel speech bubble instead of a popover, and a scripted sentence with a visible before and after. The Base UI popover, injected chatcn CSS, and icon set were not used. |
| How It Works Steps (how-it-works-09) | ln-dev7 | https://21st.dev/@ln-dev7/components/how-it-works-09 | none listed ("no-license") | `apps/site/src/sections/local.tsx` | Idea only, no code copied: numbered markers joined by one connector line, typography doing the work. Square pixel markers, a dotted pixel connector, four steps that stack on phones, no kicker label above the heading, no call-to-action button. |
| Spec Sheet | isaiahbjork | https://21st.dev/@isaiahbjork/components/spec-sheet | none listed ("no-license") | `apps/site/src/sections/specs.tsx` | Idea only, no code copied: a semantic table with scoped row headers, a hidden caption, short notes under a value, and a layout that holds on narrow screens. One column of values instead of three variants, so no variant picker or "differences only" switch; no animation or theme libraries. |

Searches run: hero with a download button, feature tabs, download sections, footers with link columns, terminal snippets with copy, push-to-talk buttons, how-it-works steps, and spec lists.

## Shared pieces the site imports

These live in other packages and are used as they are; the site does not edit them.

- `packages/ui/src/theme.css` and `tokens.css`: colors in light and dark, the integer pixel type scale, `.px-frame`, `.px-frame-lg`, `.px-shadow`, `.px-rule`, `.px-crisp`, the focus outline, and the reduced-motion rule.
- `packages/ui/src/icons`: `PixelIcon` and the icon grids; `app-icon.ts` for the favicon grid.
- `packages/ui/src/components`: `VoiceOrb` (the mode orbs and the demo bubble), `Waveform` (the demo's simulated level), `DotLoader` with `DOT_FRAMES` (the bubble's writing state).
- `packages/ui/src/lib/simulated-level.ts`: the speech-like level that drives the demo. Nothing on the site touches the microphone.
- `packages/ui/src/sound`: `useSoundPreference(false)` and `playSound` with the shared recipes.
- `packages/art`: `PixelScene` for the Local section's framed scene; `render.ts` with the scene registry, and `renderLayers`, `parallaxLayers`, and `useScrollParallax` for the banners and the mode windows (see `SceneView` below).
- `packages/font`: Inkstep Display and Inkstep Mono from `dist/inkstep.css`.

## Site components

All in `apps/site/src`.

- **SceneView** (`components/scene-view.tsx`): draws a scene with the art package's renderer at a scale of whole device pixels per art pixel, and crops it around a focal point like `object-fit: cover`. PixelScene never crops (it fits the width and lets the page show around the scene), so the hero and the download banner use SceneView to stay edge to edge at any width, and its layout callback lets the copy sit inside the scene's `copySpace`. Like PixelScene it follows the theme (day or dusk), plays stepped at the scene's fps, pauses off screen and in hidden tabs, shows the scene's still frame under reduced motion, and exposes the scene's alt text with `role="img"`. A scene id that does not exist yet renders as a calm block of the expected aspect ratio.
- **FramedScene** (`components/framed-scene.tsx`): PixelScene inside a stepped ink frame with a hard shadow, at most 512 + 2 px wide so desktop screens land on exactly 2 CSS px per art pixel, with `fit="fill"` below 640 px as the art doc recommends for narrow screens. Used in the Local section.
- **WindowScene** (`components/framed-scene.tsx`): the scene inside each mode panel's scene window. It is SceneView with `parallax` at `parallaxStrength={0.15}`, so the depth layers drift at 15 percent of the art's depths (Motion, row 13).
- **PxLink, PxButton, PxWindow** (`components/px.tsx`): the stepped-frame controls. The focus ring and the hard shadow live on a wrapper, because the frame's `clip-path` would cut off an outline. PxWindow is a small product window with a striped title bar drawn from 1 px rules.
- **Icon** (`components/icon.tsx`): renders `PixelIcon` at 16 px, hidden from assistive technology because every icon sits next to a label. An icon the set has not drawn yet renders nothing.
- **SoundToggle** (`components/sound-toggle.tsx`): the navigation's sound switch with the shared `sound-on` and `sound-off` icons, off by default and remembered under the shared `flowship-sound` key.
- **MotionToggle** (`components/motion-toggle.tsx`): the Motion switch beside it, with the shared `pause` and `play` icons (see Motion below).
- **DemoBubble** (`components/speech-bubble.tsx`): a mirror of the app's speech bubble (`apps/desktop/src/components/speech-bubble.tsx`), built from the same orb, waveform, and dot loader, since the site cannot import from the desktop app.
- **ScribeDemo** (`components/scribe-demo.tsx`): the hold-to-talk simulation. It is labelled as a simulation that never uses the microphone, shows the raw words while held, then the dropped words struck through and the cleaned sentence inserted into a small Notes window.
- **SmartModeExamples** (`components/smart-mode.tsx`): written before-and-after pairs for names from context (Ashley to Ashlee, with the Mail context shown) and Prompt Mode in an AI chat app.
- **Snippet** (`components/snippet.tsx`): copyable commands (clone, checksum, quarantine removal).

## Sound map

Sounds are off by default and play only from a click or a key press, never on hover, scroll, load, typing, or a popup that opened by itself.

| Sound | When |
|---|---|
| `tick` | Navigation links, choosing a menu item, the phone menu's links, copy buttons, download and GitHub links, flipping the Sound or Motion switch |
| `open` | Switching mode tabs (a panel opens), reopening a window from its launcher, opening Flow's greeting by clicking Flow, opening the phone menu |
| `start` | Pressing the demo's hold-to-talk button |
| `stop` | Releasing it |
| `done` | The demo inserts its sentence |

## Motion

Built to `docs/design/motion.md` (Part C). The interface moves on a 50 ms frame in whole CSS pixels with stepped timing only; art moves on its own 6 fps clock in whole art pixels. Copy is readable on the first frame; nothing animates in.

| Recipe | What the site does | Where |
|---|---|---|
| 1, 3. Window chrome, focus, stacking | Stepped frame, 24 px title bar with a title cell, stripes and the hard shadow only on the focused window (others: `ink-muted` title, `ink-faint` controls, content never dimmed). Press anywhere or move focus inside to raise, in the same frame. Two windows per desk; on screens of 1024 px and wider they overlap by design, below that they stack. | `components/desk.tsx`, mode panels in `sections/modes.tsx` (scene windows `logbook.png`, `deckhand.png`, `chartroom.png`; demos `Hold to talk`, `Flow’s plan`, `Code: ~/notes`) |
| 2. Open and close | Close is instant and leaves a launcher icon in the window's place, which takes focus; three reverse outlines run toward it afterwards. Reopening draws four 1 px outlines from the launcher to the window (50 ms each), then shows and focuses it. | `components/desk.tsx`, `lib/motion.ts` (`outlineFrames`, `zoomRects`) |
| 4. Drag, shade, maximize | Title bar drag with a 4 px threshold, whole pixels, at least 48 px kept on the desk, Esc puts it back; the focused title moves 8 px per arrow key (32 px with Shift). Shade (minus control or double-click on the title) rolls the body up in four steps, body `inert`. Maximize: dithered veil, outlines to the target, fixed at up to 1,280 px with a 48 px inset (16 px on phones); Esc, the veil, or the same control restores at once with focus kept on the control; focus trapped and page scroll held while maximized. | `components/desk.tsx`, `site.css` |
| 5. Story popup | Flow, an original 9 x 10 brass deckhand sprite in the art palette, stands on the hero boat's bow and bobs with it (it reads the scene's frame). After the hero has been half visible for 1.5 s, Flow waves once and a "..." bubble appears; nothing opens by itself in the first viewport. Clicking Flow opens a window titled `flow` with outlines from Flow; the greeting types at 30 cps with punctuation beats; a click, Enter, or Space shows it all; the two choices appear one frame apart. "Not now", the close control, or Esc closes it, returns focus to Flow, and is remembered for the session (`sessionStorage`). | `components/hero-flow.tsx`, `sections/hero.tsx` |
| 6. Typing and the caret | The Code terminal types at 30 cps (what you said) then 50 cps (the task), Flow's plan at 30 cps; both start at 40 percent visible, rest off screen and in hidden tabs, and skip on click, Enter, or Space. The untyped rest holds its space, so nothing moves. A block caret follows the text, blinks five times when done, then rests solid. Full text for screen readers from the start. Follow-up blocks drop in 100 ms apart. | `components/typing.tsx`, `lib/motion.ts` (`useTypewriter`, `useInView`) |
| 7, 8. Buttons, cards, links | Raised buttons lift 1 px with the shadow held in place and press 2 px into it; flat buttons change fill; static cards do not react; external-link marks nudge 1 px up and right, the back-to-top arrow 4 px up, the popup's arrow 4 px right. All instant except the 2-frame nudges. | `site.css`, links in the hero, open source, download, footer |
| 9. Menus | From 1,024 px wide, Modes and Download menus: 50 ms mouse intent, instant switching once open, 8 px bridge, 150 ms grace, dither in (150 ms) and out (100 ms), other items to `ink-muted`, framed items with the caret glyph, a confirm blink before the link runs, full keyboard support. | `sections/nav.tsx` |
| 10. Compact menu | Below 1,024 px the links fold into the Menu button (below 640 px it also holds the Sound and Motion switches, so the bar keeps room for the logo): dithered veil, panel revealed top to bottom in four steps, focus kept inside, page held still, instant close with focus back on the Menu button. | `sections/nav.tsx` |
| 11. Tooltips | 400 ms hover intent, at once within 800 ms of another, at once on keyboard focus, hoverable, 100 ms grace, hidden at once on Esc, blur, press, or scroll, one frame of 50 percent dither, flips below near the bar. For icon-only controls: window controls, Sound, Motion, Flow. | `components/tooltip.tsx` |
| 13. Scroll parallax | The hero and download banners draw their scenes as depth layers (`renderLayers`, one canvas per layer, repainting only layers that changed) and move them with `useScrollParallax`: far layers lag as the banner scrolls up (at most 24 art px), the hero's clouds part sideways over the first 1,200 px, and a few layers lean up to 2 art px toward a fine pointer. The mode panels' scene windows use the same layers at 15 percent of the art's depths (`parallaxStrength`), so they only drift: measured across a full pass through the viewport, 0 to 3 art px for the logbook and 0 to 8 for the deckhand and chart room, well inside the 24 art px layer padding. These scenes have no leaning layers. Offsets are whole art pixels, the still frame comes first with every layer at rest (stacked, the layers are exactly the flat frame), and nothing changes size, so there is no layout shift. With motion off or reduced, every layer stays at rest. | `components/scene-view.tsx` (`parallax`, `parallaxStrength`), `components/framed-scene.tsx` (`WindowScene`), `sections/hero.tsx`, `sections/download.tsx`, `sections/modes.tsx` |
| 14, 15. Hero and idle art | Copy static from the first paint; the scene shows its still frame and starts playing about 100 ms after mount. One ambient loop per region: the mode tab orbs and the demo's resting orb hold still. | `components/scene-view.tsx`, `sections/modes.tsx`, `components/speech-bubble.tsx` |
| C5. Motion switch | Next to Sound. Pauses every loop: scenes (SceneView, and PixelScene through `html[data-motion]`), the parallax layers (back at rest), Flow, the caret, typing (shown finished), outlines, and CSS steps (`html[data-motion="off"]` is treated like reduced motion). On by default, starts paused when the OS asks for reduced motion, remembered under `flowship-motion`. | `lib/motion.ts`, `components/motion-toggle.tsx`, `site.css` |

Reduced motion (the OS setting) and the switch share one code path (`motionAllowed()`, read live): windows open and close at once, shade and maximize are instant, the popup shows its full text and both buttons, typing shows finished with a solid caret, staged blocks appear together, arrows do not nudge, menus and tooltips appear and leave at once, scenes and Flow hold their still frames. States (focus, stacking, hover, press) keep working.

### For the shared packages

These live in the site today and would sit better in shared code; nothing in `packages/` was edited:

- `outlineFrames`, `zoomRects`, the typewriter, and the Motion switch store (`apps/site/src/lib/motion.ts`) match the spec's reference code and could move to `packages/ui`.
- The tooltip and the window chrome (`components/tooltip.tsx`, `components/desk.tsx`) are general enough for `packages/ui`.
- The Motion switch writes `data-motion="on"` on `<html>` when the visitor turns motion on themselves, which the art package reads as overriding the OS setting, and `"off"` whenever motion is not allowed. `PixelScene`, its player, and `useScrollParallax` all follow it, so the site no longer needs its earlier workarounds (keying the hook's host on the motion state, and swapping framed scenes for a still SceneView).

## Accessibility

Header, main, footer, and two named navigation landmarks; a skip link; section regions named by their headings; the tabs pattern with roving focus; the demo works by pointer, by holding Space, and by Enter or an assistive-technology click (which plays the sentence through); polite live regions for the demo and the copy buttons; alt text from each scene; reduced motion respected by every animated part; token colors only (pairs measured in `color.md`); no horizontal scroll at 375 px.
