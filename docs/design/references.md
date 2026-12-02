# Design references and the principles taken from them

The brief mentions attached screenshots of cofounder.co and vega.io. They did not arrive with the session, so both sites were viewed live on 2026-12-02 in the built-in browser, along with claude.com for the type reference. Only principles were taken. No layout, artwork, copy, or font file was copied.

## cofounder.co: illustrated pixel scenes carry the page

Observed: the first screen is one full-bleed pixel painting (sky, clouds, a large tree, a meadow, and a laptop resting on the grass). The headline and buttons sit in the open sky, where the art is quiet. Below the fold the page turns to warm paper with ink type, generous space, and plain product mockups. Pixel art comes back only as small accents, such as a single flower in a diagram.

Principles for FlowShip:
1. One scene does the hero's work. The product object lives inside the scene, not floating over it.
2. Copy goes where the art leaves calm space. The art is composed around the copy, not covered by it.
3. After the hero, art is punctuation. Each section gets at most one scene, and the rest is paper, ink, and real product UI.
4. Hierarchy comes from tone more than size: a headline can drop its second clause into a muted ink instead of adding a smaller label above it.

## vega.io: type and interface tone

Observed (computed styles): display headlines in PP Mondwest, a bitmap-inspired serif, at 56/61.6; navigation, buttons, and the announcement bar in Fusion Pixel 12 at 14/20; body copy in Geist at 16/24 in a warm grey (rgb 98 96 91) on near-white (rgb 250 250 249). Retro window chrome with striped title bars frames product moments, and small pixel clouds and a pixel daisy decorate the hero.

Principles for FlowShip:
1. Two voices: a characterful serif for display, a pixel mono for interface labels. Body paragraphs stay in a highly readable face.
2. Interface chrome can be pixel-literal (hard 1px borders, stepped corners, striped title bars) while text stays calm.
3. Warm greys, never cool. Near-white backgrounds have a little yellow in them.

## claude.com: the serif half of the type mix

Observed: headlines in anthropicSerif at 56/64.4, a warm humanist book serif with moderate contrast and soft brackets; interface in anthropicSans; ivory text (rgb 250 249 245) on warm near-black (rgb 20 20 19) in dark presentation.

Principle for FlowShip: the display cut should feel like a warm book serif first and a pixel font second: humanist proportions, moderate contrast (2-pixel stems, 1-pixel hairlines), stepped brackets, and soft terminals. The mono cut borrows the pixel-UI voice of vega.io but keeps humanist touches (slab serifs on i, l, r) so it reads warmly in the terminal.

## User direction added during the build

No emojis anywhere, and no external icon dependency. Every icon is a custom pixel icon drawn on the FlowShip grid (see `packages/ui/src/icons`).
