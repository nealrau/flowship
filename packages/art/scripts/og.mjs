#!/usr/bin/env node
// The social share card: apps/site/public/og.png, exactly 1200 x 630.
//
// The hero scene (day palette, its still frame) at 3x. The hero is 384 x 216,
// so at 3x it is 1152 x 648: the bottom 6 rows of deep water are cropped, and
// the calm left edge is extended 16 pixels with each row's own band color, so
// the card is 400 x 210 art pixels times 3 with no smoothing anywhere.
//
// In the hero's calm sky: the logo badge at its xl size (the ship and the
// name in capitals on the grey plate, 6 px per plate and letter pixel, drawn
// by badge.ts like the site's badge), and under it the first line of the
// tagline at 2x, set in Inkstep Display from the font's own glyph bitmaps
// (packages/font/src), with its kerning, in ink. The logo is monochrome; the
// scene keeps its colors.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import brand from '../../../brand.json' with { type: 'json' };
import { encodePng } from '../../../scripts/lib/png.mjs';
import { loadCut, layout } from '../../font/scripts/lib/font.mjs';
import { drawBadge } from '../src/badge.ts';
import { wordmarkText } from '../src/wordmark.ts';
import { palettes } from '../src/palette.ts';
import { renderIndexed } from '../src/render.ts';
import { scenes } from '../src/scenes/index.ts';

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, '..', '..', '..', 'apps', 'site', 'public', 'og.png');

const W = 1200;
const H = 630;
const S = 3; // art pixel size
const EXTEND = 16; // art columns added on the left
const ART_W = W / S; // 400
const ART_H = H / S; // 210

const rgb = (hex) => [Number.parseInt(hex.slice(1, 3), 16), Number.parseInt(hex.slice(3, 5), 16), Number.parseInt(hex.slice(5, 7), 16)];
const day = palettes.day.map(rgb);
const card = new Uint8Array(W * H * 4);
const fill = (x, y, w, h, [r, g, b]) => {
  for (let yy = Math.max(0, y); yy < Math.min(H, y + h); yy++) {
    for (let xx = Math.max(0, x); xx < Math.min(W, x + w); xx++) card.set([r, g, b, 255], (yy * W + xx) * 4);
  }
};

// 1. the hero, extended left by each row's dominant band color, cropped at the bottom
const hero = renderIndexed('hero', scenes.hero.still);
for (let y = 0; y < ART_H; y++) {
  const counts = new Map();
  for (let x = 0; x < 40; x++) {
    const c = hero.get(x, y);
    counts.set(c, (counts.get(c) ?? 0) + 1);
  }
  const band = [...counts.entries()].sort((a, b) => b[1] - a[1])[0][0];
  for (let ax = 0; ax < ART_W; ax++) {
    const c = ax < EXTEND ? band : hero.get(ax - EXTEND, y);
    fill(ax * S, y * S, S, S, day[c]);
  }
}

// 2. the logo badge, xl, in the calm sky
const BADGE_X = 66;
const BADGE_Y = 36;
const badge = drawBadge('xl', 'day', wordmarkText(brand.name), 0);
for (let y = 0; y < badge.height; y++) {
  for (let x = 0; x < badge.width; x++) {
    const i = (y * badge.width + x) * 4;
    if (badge.rgba[i + 3] === 0) continue;
    fill(BADGE_X + x, BADGE_Y + y, 1, 1, [badge.rgba[i], badge.rgba[i + 1], badge.rgba[i + 2]]);
  }
}

// 3. the tagline, drawn from Inkstep Display's bitmaps in ink
const cut = loadCut('display');
const ink = day[0];
function text(str, x0, baseline, px) {
  const { items, width } = layout(cut, str);
  for (const { glyph, x } of items) {
    for (const [gx, gy] of glyph.pixels) fill(x0 + (x + gx) * px, baseline - (gy + 1) * px, px, px, ink);
  }
  return width * px;
}
const line = `${brand.tagline.split('.')[0]}.`;
const TEXT_X = BADGE_X + badge.layout.text.x;
text(line, TEXT_X, BADGE_Y + badge.height + 44, 2);

mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, encodePng(W, H, card));
console.log(`wrote ${out} (${W} x ${H}): badge ${badge.width} x ${badge.height} / "${line}"`);
