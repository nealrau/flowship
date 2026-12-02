// node --test test/
// The badge: a plate with cut corners, a 1 plate pixel border, a bevel, a
// 2 plate pixel extrusion and a hard shadow; the name in capitals from the
// wordmark's pixel alphabet; everything in neutral greys and whole pixels.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import brand from '../../../brand.json' with { type: 'json' };
import { BADGE, PLATE, PLATE_COLORS, badgeLayout, drawBadge, drawPlate } from '../src/badge.ts';
import { LOGO_SCALE } from '../src/logo.ts';
import { WORDMARK_CHARS, WORDMARK_INK, WORDMARK_ROWS, wordmark, wordmarkRgba, wordmarkText } from '../src/wordmark.ts';

const at = (img, x, y) => {
  const o = (y * img.width + x) * 4;
  const a = img.rgba[o + 3];
  if (!a) return null;
  return `#${((img.rgba[o] << 16) | (img.rgba[o + 1] << 8) | img.rgba[o + 2]).toString(16).padStart(6, '0').toUpperCase()}`;
};
const grey = (hex) => hex.slice(1, 3) === hex.slice(3, 5) && hex.slice(3, 5) === hex.slice(5, 7);

for (const palette of ['day', 'dusk']) {
  const col = PLATE_COLORS[palette];
  const w = 60;
  const h = 24;
  const img = drawPlate(w, h, palette);

  test(`plate ${palette}: size grows by the depth and the shadow`, () => {
    assert.equal(img.width, w + PLATE.depth + PLATE.shadow);
    assert.equal(img.height, h + PLATE.depth + PLATE.shadow);
  });

  test(`plate ${palette}: only its own neutral greys, opaque or fully clear`, () => {
    for (const hex of Object.values(col)) assert.ok(grey(hex), `${hex} is grey`);
    const allowed = new Set(Object.values(col));
    for (let i = 0; i < img.width * img.height; i++) {
      const a = img.rgba[i * 4 + 3];
      assert.ok(a === 0 || a === 255, 'no partial alpha');
      if (a) assert.ok(allowed.has(at(img, i % img.width, Math.floor(i / img.width))));
    }
  });

  test(`plate ${palette}: cut corners, border, bevel, extrusion, shadow`, () => {
    // the corner is cut one plate pixel, and the border follows the cut
    assert.equal(at(img, 0, 0), null);
    assert.equal(at(img, 1, 0), col.border);
    assert.equal(at(img, 0, 1), col.border);
    assert.equal(at(img, 1, 1), col.highlight);
    // a 1 pixel border, then the highlight bevel, then the face
    assert.equal(at(img, 20, 0), col.border);
    assert.equal(at(img, 20, 1), col.highlight);
    assert.equal(at(img, 20, 2), col.face);
    assert.equal(at(img, 1, 10), col.highlight);
    // the bottom and right carry the shade inside the border
    assert.equal(at(img, 20, h - 2), col.shade);
    assert.equal(at(img, w - 2, 10), col.shade);
    assert.equal(at(img, 20, h - 1), col.border);
    // the extrusion: a grey side and a darker underside, each outlined
    assert.equal(at(img, w, 10), col.side);
    assert.equal(at(img, w + 1, 10), col.border);
    assert.equal(at(img, 20, h), col.under);
    assert.equal(at(img, 20, h + 1), col.border);
    // the hard shadow sits beyond the extrusion, below and to the right
    assert.equal(at(img, 20, img.height - 1), col.shadow);
    assert.equal(at(img, img.width - 1, 12), col.shadow);
    // nothing at the far corners
    assert.equal(at(img, img.width - 1, 0), null);
    assert.equal(at(img, 0, img.height - 1), null);
  });
}

test('wordmark: the brand name in capitals, 7 pixel letters', () => {
  assert.equal(wordmarkText(brand.name), brand.name.toUpperCase());
  assert.equal(wordmarkText('FlowShip'), 'FLOWSHIP');
  for (const ch of WORDMARK_CHARS) {
    const one = wordmark(ch);
    assert.equal(one.height, WORDMARK_ROWS, `${ch} is ${WORDMARK_ROWS} rows`);
  }
  for (const ch of 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') assert.ok(WORDMARK_CHARS.includes(ch), `draws ${ch}`);
  const name = wordmark('FLOWSHIP');
  assert.equal(name.width, 45);
  // every letter has ink in its top and bottom rows: caps sit on one line
  const rows = (m, y) => m.ink.subarray(y * m.width, (y + 1) * m.width).some(Boolean);
  assert.ok(rows(name, 0) && rows(name, WORDMARK_ROWS - 1));
  // a character the alphabet does not know is a space, not an error
  assert.equal(wordmark('A?B').width, wordmark('A B').width);
  // RGBA: ink or clear, in the theme's ink, whole letter pixels
  const big = wordmarkRgba(name, 3, 'dusk');
  assert.equal(big.width, 135);
  assert.equal(big.height, 21);
  const inks = new Set();
  for (let i = 0; i < big.width * big.height; i++) if (big.rgba[i * 4 + 3]) inks.add(at(big, i % big.width, Math.floor(i / big.width)));
  assert.deepEqual([...inks], [WORDMARK_INK.dusk]);
});

test('badge sizes: big letter pixels, a crisp ship, and room in the nav and the sidebar', () => {
  assert.equal(BADGE.md.ship, 32);
  assert.equal(BADGE.lg.ship, 64);
  assert.ok(BADGE.md.unit >= 3, 'nav letters: at least 3 CSS px per letter pixel');
  assert.ok(BADGE.lg.unit >= 4, 'footer letters: at least 4 CSS px per letter pixel');
  for (const size of ['md', 'lg', 'xl']) assert.ok(LOGO_SCALE[BADGE[size].ship].px >= 2, `${size} ship is a drawing at 2x or more`);
  const text = wordmarkText(brand.name);
  const md = badgeLayout('md', text);
  assert.ok(md.height <= 56, `md is ${md.height} px tall, inside a 64 px nav bar`);
  assert.ok(md.width <= 238, `md is ${md.width} px wide, inside the 270 px sidebar`);
  for (const size of ['md', 'lg', 'xl']) {
    const l = badgeLayout(size, text);
    const u = l.unit;
    assert.equal(l.width % u, 0);
    assert.equal(l.height % u, 0);
    // the name sits on the plate's pixel grid, inside the face, beside the ship
    assert.equal(l.text.x % u, 0);
    assert.equal(l.text.y % u, 0);
    assert.ok(l.text.x >= l.ship.x + l.ship.size, 'name after the ship');
    assert.ok(l.text.x + l.text.width <= (l.face.w - PLATE.border) * u);
    assert.ok(l.ship.y >= PLATE.border * u && l.ship.y + l.ship.size <= (l.face.h - PLATE.border) * u);
    assert.equal(l.text.height, WORDMARK_ROWS * u);
  }
});

test('badge image: greys only, transparent around the slab, the same with or without a live ship', () => {
  const text = wordmarkText(brand.name);
  for (const palette of ['day', 'dusk']) {
    for (const size of ['md', 'lg']) {
      const full = drawBadge(size, palette, text, 0);
      const bare = drawBadge(size, palette, text, null);
      assert.equal(full.width, full.layout.width);
      assert.equal(full.height, full.layout.height);
      for (let y = 0; y < full.height; y++) {
        for (let x = 0; x < full.width; x++) {
          const c = at(full, x, y);
          if (c) assert.ok(grey(c), `${size} ${palette} ${x},${y} is ${c}`);
          const s = full.layout.ship;
          const inShip = x >= s.x && x < s.x + s.size && y >= s.y && y < s.y + s.size;
          if (!inShip) assert.equal(c, at(bare, x, y), 'outside the ship the two images agree');
        }
      }
      assert.equal(at(full, 0, 0), null);
      assert.equal(at(full, full.width - 1, 0), null);
    }
  }
});
