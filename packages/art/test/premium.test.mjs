// node --test test/
// The FLOWSHIP PREMIUM logo: the badge plus the word PREMIUM in the same pixel
// letters. Three variants, whole pixels only, the PlanBadge's rainbow, and
// colors that pass the contrast rules in both themes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BADGE, PLATE_COLORS, drawBadge } from '../src/badge.ts';
import {
  PREMIUM_BORDER, PREMIUM_COLORS, PREMIUM_FILL, PREMIUM_GREY, PREMIUM_NAME, PREMIUM_PLATE, PREMIUM_TEXT, PREMIUM_WORD,
  drawPremiumLogo, premiumColors, premiumLayout, spacedWordmark,
} from '../src/premium.ts';
import { WORDMARK_INK, wordmark } from '../src/wordmark.ts';

const here = dirname(fileURLToPath(import.meta.url));
const variants = ['A', 'B', 'C'];
const palettes = ['day', 'dusk'];
const sizes = ['md', 'lg', 'xl'];

const hexAt = (img, x, y) => {
  const o = (y * img.width + x) * 4;
  if (!img.rgba[o + 3]) return null;
  return `#${((img.rgba[o] << 16) | (img.rgba[o + 1] << 8) | img.rgba[o + 2]).toString(16).padStart(6, '0').toUpperCase()}`;
};
const lum = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

test('the sources are valid: seven hue steps, a dark fill, greys for the rest', () => {
  assert.equal(PREMIUM_COLORS.length, PREMIUM_WORD.length, 'one hue per letter');
  assert.equal(new Set(PREMIUM_COLORS).size, PREMIUM_COLORS.length, 'every step is its own hue');
  for (const c of [...PREMIUM_COLORS, PREMIUM_FILL]) assert.match(c, /^#[0-9A-F]{6}$/);
  for (const palette of palettes) {
    assert.match(PREMIUM_GREY[palette], /^#[0-9A-F]{6}$/);
    const g = PREMIUM_GREY[palette];
    assert.ok(g.slice(1, 3) === g.slice(3, 5) && g.slice(3, 5) === g.slice(5, 7), `${palette} grey is neutral`);
    assert.equal(PREMIUM_PLATE[palette].face, PREMIUM_FILL);
  }
});

test('the rainbow is the PlanBadge rainbow, so the Premium mark and the logo are one family', () => {
  const src = readFileSync(join(here, '..', '..', 'ui', 'src', 'PlanBadge.tsx'), 'utf8');
  const colors = [...src.match(/PLAN_BADGE_COLORS = \[([^\]]+)\]/)[1].matchAll(/#[0-9a-fA-F]{6}/g)].map((m) => m[0].toUpperCase());
  assert.deepEqual([...PREMIUM_COLORS], colors);
  assert.equal(src.match(/PLAN_BADGE_FILL = '(#[0-9a-fA-F]{6})'/)[1].toUpperCase(), PREMIUM_FILL);
});

test('the logo spells FLOWSHIP PREMIUM in the wordmark letters', () => {
  assert.equal(PREMIUM_NAME, 'FLOWSHIP');
  assert.equal(PREMIUM_WORD, 'PREMIUM');
  assert.equal(PREMIUM_TEXT, 'FLOWSHIP PREMIUM');
  // with the normal spacing, the letters are exactly the wordmark's
  for (const text of [PREMIUM_NAME, PREMIUM_WORD]) {
    const a = spacedWordmark(text, 1);
    const b = wordmark(text);
    assert.equal(a.width, b.width);
    assert.deepEqual([...a.ink], [...b.ink]);
  }
  // C spaces PREMIUM out to the name's width without changing a letter
  assert.equal(spacedWordmark(PREMIUM_WORD, premiumLayout('C', 'md').track).width, wordmark(PREMIUM_NAME).width);
});

for (const palette of palettes) {
  for (const size of sizes) {
    for (const variant of variants) {
      test(`${variant} ${size} ${palette}: integer scale, every letter pixel is a whole block of its color`, () => {
        const img = drawPremiumLogo(variant, size, palette, 0);
        const l = img.layout;
        const u = l.unit;
        assert.equal(u, BADGE[size].unit);
        assert.equal(img.width, l.width);
        assert.equal(img.height, l.height);
        assert.equal(l.width % u, 0);
        assert.equal(l.height % u, 0);
        for (const r of [l.name, l.word, ...(l.tag ? [l.tag] : [])]) {
          for (const v of [r.x, r.y, r.width, r.height]) assert.equal(v % u, 0, `${variant} ${size}: ${JSON.stringify(r)} is on the plate grid`);
          assert.ok(r.x + r.width <= l.width && r.y + r.height <= l.height);
        }
        // FLOWSHIP and the ship keep the badge's size in every variant
        assert.equal(l.ship.size, BADGE[size].ship);
        assert.equal(l.name.width, wordmark(PREMIUM_NAME).width * u);
        // each ink pixel of PREMIUM is a u by u block in its hue (A, B) or its grey (C); gaps are never that color
        const word = spacedWordmark(PREMIUM_WORD, l.track);
        const ink = (i) => (variant === 'C' ? PREMIUM_GREY[palette] : PREMIUM_COLORS[i]);
        for (let by = 0; by < word.height; by++) {
          for (let bx = 0; bx < word.width; bx++) {
            const on = word.ink[by * word.width + bx] === 1;
            for (let k = 0; k < u * u; k++) {
              const c = hexAt(img, l.word.x + bx * u + (k % u), l.word.y + by * u + Math.floor(k / u));
              if (on) assert.equal(c, ink(word.letter[bx]), `${variant} ${size} ${palette}: letter pixel ${bx},${by}`);
              else assert.notEqual(c, variant === 'C' ? PREMIUM_GREY[palette] : PREMIUM_COLORS[word.letter[bx] === -1 ? 0 : word.letter[bx]]);
            }
          }
        }
        // FLOWSHIP in the theme's ink, same bitmap as the wordmark
        const name = wordmark(PREMIUM_NAME);
        for (let by = 0; by < name.height; by++) {
          for (let bx = 0; bx < name.width; bx++) {
            if (name.ink[by * name.width + bx]) assert.equal(hexAt(img, l.name.x + bx * u, l.name.y + by * u), WORDMARK_INK[palette]);
          }
        }
      });
    }
  }

  test(`${palette}: outside the ship only the allowed colors are used, and nothing is half transparent, at every size`, () => {
    for (const size of sizes) {
      for (const variant of variants) {
        const allowed = new Set(premiumColors(variant, palette));
        const img = drawPremiumLogo(variant, size, palette, 0);
        const s = img.layout.ship;
        for (let y = 0; y < img.height; y++) {
          for (let x = 0; x < img.width; x++) {
            const a = img.rgba[(y * img.width + x) * 4 + 3];
            assert.ok(a === 0 || a === 255);
            if (x >= s.x && x < s.x + s.size && y >= s.y && y < s.y + s.size) continue;
            const c = hexAt(img, x, y);
            if (c) assert.ok(allowed.has(c), `${variant} ${size} ${palette} ${x},${y} is ${c}`);
          }
        }
        if (variant === 'C') {
          for (const c of allowed) assert.ok(c.slice(1, 3) === c.slice(3, 5) && c.slice(3, 5) === c.slice(5, 7), `C is all grey, ${c}`);
        }
      }
    }
  });

  test(`${palette}: variant A leaves the normal badge untouched, at every size`, () => {
    for (const size of sizes) {
      const a = drawPremiumLogo('A', size, palette, 0);
      const badge = drawBadge(size, palette, PREMIUM_NAME, 0);
      for (let y = 0; y < badge.height; y++) {
        for (let x = 0; x < badge.width; x++) assert.equal(hexAt(a, x, y), hexAt(badge, x, y), `${size} ${x},${y}`);
      }
    }
  });

  test(`${palette}: every letter is the wordmark's own letter, placed by the layout, in all three variants`, () => {
    for (const size of sizes) {
      for (const variant of variants) {
        const img = drawPremiumLogo(variant, size, palette, 0);
        const l = img.layout;
        const u = l.unit;
        let x0 = 0;
        [...PREMIUM_WORD].forEach((ch, i) => {
          const glyph = wordmark(ch); // the wordmark's own letter, not the one the drawing code used
          for (let by = 0; by < glyph.height; by++) {
            for (let bx = 0; bx < glyph.width; bx++) {
              const want = glyph.ink[by * glyph.width + bx] === 1;
              const c = hexAt(img, l.word.x + (x0 + bx) * u, l.word.y + by * u);
              const color = variant === 'C' ? PREMIUM_GREY[palette] : PREMIUM_COLORS[i];
              assert.equal(c === color, want, `${variant} ${size} ${palette} ${ch} ${bx},${by}`);
            }
          }
          x0 += glyph.width + l.track;
        });
        assert.equal(x0 - l.track, l.word.width / u, `${variant} ${size}: the letters fill the word's width exactly`);
      }
    }
  });

  test(`${palette}: the dark plate's and the strip's border is seen against the fill and the surface it sits on`, () => {
    const border = PREMIUM_PLATE[palette].border;
    assert.equal(border, PREMIUM_BORDER);
    // surfaces from scripts/contrast.mjs: paper, raised and sunken (the sidebar), and the badge's own face
    const surfaces = palette === 'day' ? ['#F5F0E6', '#FBF8F1', '#ECE5D6'] : ['#171512', '#211E19', '#100E0C'];
    const onPlate = [PLATE_COLORS[palette].face];
    assert.ok(contrast(border, PREMIUM_FILL) >= 3, `border on the fill ${contrast(border, PREMIUM_FILL).toFixed(2)}`);
    for (const surface of [...surfaces, ...onPlate]) {
      assert.ok(contrast(border, surface) >= 3, `${palette}: border on ${surface} ${contrast(border, surface).toFixed(2)}`);
    }
    // and the drawing really uses it: A's plate on the page, B's strip on the badge's face
    for (const size of sizes) {
      const a = drawPremiumLogo('A', size, palette, 0);
      const t = a.layout.tag;
      assert.equal(hexAt(a, t.x + Math.floor(t.width / 2), t.y), border, `A ${size} plate border`);
      const b = drawPremiumLogo('B', size, palette, 0);
      const st = b.layout.tag;
      assert.equal(hexAt(b, st.x + Math.floor(st.width / 2), st.y), border, `B ${size} strip border`);
      assert.equal(hexAt(b, st.x + Math.floor(st.width / 2), st.y - 1), PLATE_COLORS[palette].face, `B ${size} the strip sits on the badge's face`);
    }
  });

  test(`${palette}: the colors pass the contrast rules`, () => {
    // letters on the dark fill: text contrast (4.5) for every hue, in both themes
    for (const c of PREMIUM_COLORS) assert.ok(contrast(c, PREMIUM_FILL) >= 4.5, `${c} on the fill: ${contrast(c, PREMIUM_FILL).toFixed(2)}`);
    // C: the grey step on the plate's face, and the name's ink on it
    const face = PLATE_COLORS[palette].face;
    assert.ok(contrast(PREMIUM_GREY[palette], face) >= 4.5, `grey on face ${contrast(PREMIUM_GREY[palette], face).toFixed(2)}`);
    assert.ok(contrast(WORDMARK_INK[palette], face) >= 7);
    // and the grey step is a visible step from the ink, not the same color
    assert.ok(contrast(PREMIUM_GREY[palette], WORDMARK_INK[palette]) >= 1.5);
  });
}

test('an unknown variant throws, like an unknown size', () => {
  assert.throws(() => premiumLayout('D', 'md'), /variant/);
  assert.throws(() => drawPremiumLogo('D', 'md', 'day', 0), /variant/);
  assert.throws(() => premiumLayout('A', 'sm'));
  assert.throws(() => drawPremiumLogo('A', 'sm', 'day', 0));
});

test('B centers PREMIUM and C spaces it with whole letter pixels: a letter change that breaks that fails here', () => {
  const name = wordmark(PREMIUM_NAME).width;
  const word = wordmark(PREMIUM_WORD).width;
  assert.ok(name >= word);
  assert.equal((name - word) % 2, 0, `B centers PREMIUM by ${(name - word) / 2} letter pixels: must be whole`);
  assert.equal((name - word) % (PREMIUM_WORD.length - 1), 0, 'C adds the same whole spacing between every pair of letters');
  for (const size of sizes) {
    const b = premiumLayout('B', size);
    assert.equal(b.word.x - b.name.x, ((name - word) / 2) * b.unit);
    assert.equal(premiumLayout('C', size).track, 1 + (name - word) / (PREMIUM_WORD.length - 1));
    assert.equal(Number.isInteger(premiumLayout('C', size).track), true);
  }
});

test('the sidebar: B and C fit its content width at md, A is for wide places', () => {
  // The width is read from the sidebar's own classes: w-[270px], px-3 on the nav, px-1 around the logo.
  const src = readFileSync(join(here, '..', '..', '..', 'apps', 'desktop', 'src', 'routes', 'main', 'sidebar.tsx'), 'utf8');
  const width = Number(src.match(/flex w-\[(\d+)px\] shrink-0 flex-col/)[1]);
  assert.match(src, /px-3 pt-4/, 'the nav still pads 12 px a side');
  // The row holds SidebarLogo, which draws the normal badge (Free) or Premium variant B (Premium), both at md.
  assert.match(src, /flex shrink-0 items-center px-1">\s*<SidebarLogo \/>/, 'the logo still sits in a px-1 row');
  const logo = readFileSync(join(here, '..', '..', '..', 'apps', 'desktop', 'src', 'routes', 'main', 'account', 'plan-logo.tsx'), 'utf8');
  assert.match(
    logo,
    /function SidebarLogoFor[^]*?<PremiumLogo variant="B" size="md" \/> : <LogoBadge size="md" \/>/,
    'the sidebar draws variant B or the normal badge, both at md',
  );
  const SIDEBAR = width - 2 * 12 - 2 * 4;
  assert.equal(SIDEBAR, 238);
  assert.ok(premiumLayout('B', 'md').width <= SIDEBAR);
  assert.ok(premiumLayout('C', 'md').width <= SIDEBAR);
  assert.ok(premiumLayout('A', 'md').width > SIDEBAR);
  // the nav bar is 64 px: A fits it
  assert.ok(premiumLayout('A', 'md').height <= 56);
  // the stacked variants are the same width as the normal badge
  assert.equal(premiumLayout('B', 'md').width, drawBadge('md', 'day', PREMIUM_NAME, null).width);
});
