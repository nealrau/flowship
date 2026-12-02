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
- `packages/art`: `PixelScene` for the framed section scenes, and `render.ts` with the scene registry for the full-bleed views (see `SceneView` below).
- `packages/font`: Inkstep Display and Inkstep Mono from `dist/inkstep.css`.

## Site components

All in `apps/site/src`.

- **SceneView** (`components/scene-view.tsx`): draws a scene with the art package's renderer at a scale of whole device pixels per art pixel, and crops it around a focal point like `object-fit: cover`. PixelScene never crops (it fits the width and lets the page show around the scene), so the hero and the download banner use SceneView to stay edge to edge at any width, and its layout callback lets the copy sit inside the scene's `copySpace`. Like PixelScene it follows the theme (day or dusk), plays stepped at the scene's fps, pauses off screen and in hidden tabs, shows the scene's still frame under reduced motion, and exposes the scene's alt text with `role="img"`. A scene id that does not exist yet renders as a calm block of the expected aspect ratio.
- **FramedScene** (`components/framed-scene.tsx`): PixelScene inside a stepped ink frame with a hard shadow, at most 512 + 2 px wide so desktop screens land on exactly 2 CSS px per art pixel, with `fit="fill"` below 640 px as the art doc recommends for narrow screens.
- **PxLink, PxButton, PxWindow** (`components/px.tsx`): the stepped-frame controls. The focus ring and the hard shadow live on a wrapper, because the frame's `clip-path` would cut off an outline. PxWindow is a small product window with a striped title bar drawn from 1 px rules.
- **Icon** (`components/icon.tsx`): renders `PixelIcon` at 16 px, hidden from assistive technology because every icon sits next to a label. An icon the set has not drawn yet renders nothing.
- **SoundToggle** (`components/sound-toggle.tsx`): the navigation's speaker switch, off by default and remembered under the shared `flowship-sound` key. The icon set has no speaker, so the switch draws its own speaker on the same 16 px grid rules (as StatusOrb draws its own star); it should move to a shared `speaker` icon if one is added.
- **DemoBubble** (`components/speech-bubble.tsx`): a mirror of the app's speech bubble (`apps/desktop/src/components/speech-bubble.tsx`), built from the same orb, waveform, and dot loader, since the site cannot import from the desktop app.
- **ScribeDemo** (`components/scribe-demo.tsx`): the hold-to-talk simulation. It is labelled as a simulation that never uses the microphone, shows the raw words while held, then the dropped words struck through and the cleaned sentence inserted into a small Notes window.
- **SmartModeExamples** (`components/smart-mode.tsx`): written before-and-after pairs for names from context (Ashley to Ashlee, with the Mail context shown) and Prompt Mode in an AI chat app.
- **Snippet** (`components/snippet.tsx`): copyable commands (clone, checksum, quarantine removal).

## Sound map

Sounds are off by default and play only from a click or a key press.

| Sound | When |
|---|---|
| `tick` | Navigation links, the mobile menu, copy buttons, download and GitHub links, turning sound on |
| `open` | Switching mode tabs (a mode panel opens) |
| `start` | Pressing the demo's hold-to-talk button |
| `stop` | Releasing it |
| `done` | The demo inserts its sentence |

## Accessibility

Header, main, footer, and two named navigation landmarks; a skip link; section regions named by their headings; the tabs pattern with roving focus; the demo works by pointer, by holding Space, and by Enter or an assistive-technology click (which plays the sentence through); polite live regions for the demo and the copy buttons; alt text from each scene; reduced motion respected by every animated part; token colors only (pairs measured in `color.md`); no horizontal scroll at 375 px.
