// node --test test/
// The logo: two drawings shown at whole-number scales, every frame role
// indices on a transparent ground, monochrome greys in both themes,
// deterministic, and a loop that closes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  LOGO_DRAWINGS,
  LOGO_FPS,
  LOGO_FRAMES,
  LOGO_GREYS,
  LOGO_ROLES,
  LOGO_SCALE,
  LOGO_SIZES,
  LOGO_STILL,
  drawLogo,
  logoPose,
  renderLogo,
} from '../src/logo.ts';
import { CLEAR, Raster } from '../src/raster.ts';

const draw = (drawing, frame, fill = 7) => {
  const fb = new Raster(drawing, drawing, fill);
  drawLogo(fb, drawing, frame);
  return fb;
};
const same = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);
const rgbOf = (hex) => {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

test('logo: sizes are whole-number scales of two drawings, on a short stepped loop', () => {
  assert.deepEqual([...LOGO_SIZES], [16, 32, 64, 96]);
  assert.deepEqual([...LOGO_DRAWINGS], [16, 32]);
  for (const size of LOGO_SIZES) {
    const { drawing, px } = LOGO_SCALE[size];
    assert.ok(LOGO_DRAWINGS.includes(drawing));
    assert.ok(Number.isInteger(px) && px >= 1);
    assert.equal(drawing * px, size, `${size} px is the ${drawing} px drawing at ${px}x`);
  }
  // big pixels: everything from the nav size up is at least 2x
  for (const size of [32, 64, 96]) assert.ok(LOGO_SCALE[size].px >= 2, `${size} px uses pixels of 2 CSS px or more`);
  assert.ok(LOGO_FPS >= 4 && LOGO_FPS <= 6, 'subtle: 4 to 6 fps');
  assert.ok(Number.isInteger(LOGO_FRAMES) && LOGO_FRAMES > 1);
  assert.equal(LOGO_STILL, 0);
});

test('logo: monochrome, neutral greys only, a ramp per theme', () => {
  for (const theme of ['day', 'dusk']) {
    const greys = LOGO_GREYS[theme];
    assert.equal(greys.length, LOGO_ROLES.length, `${theme}: one grey per role`);
    for (const hex of greys) {
      const [r, g, b] = rgbOf(hex);
      assert.ok(r === g && g === b, `${theme} ${hex} is a neutral grey`);
    }
  }
  // depth: the sail is lighter than its shade, the shade lighter than the hull, in both themes
  const role = (ch) => LOGO_ROLES.indexOf(ch);
  for (const theme of ['day', 'dusk']) {
    const v = (ch) => rgbOf(LOGO_GREYS[theme][role(ch)])[0];
    assert.ok(v('W') > v('w') && v('w') > v('L') && v('L') > v('s') && v('s') > v('u') && v('u') > v('U'), `${theme} ramp steps down`);
  }
  // the dusk hull stays lighter than the night page (#171512) so the ship reads
  const dusk = (ch) => rgbOf(LOGO_GREYS.dusk[role(ch)])[0];
  assert.ok(dusk('U') > 0x30);
});

for (const drawing of LOGO_DRAWINGS) {
  test(`logo drawing ${drawing}: every frame is role indices on a clear ground`, () => {
    for (let f = 0; f < LOGO_FRAMES; f++) {
      const fb = draw(drawing, f);
      let opaque = 0;
      for (const c of fb.data) {
        if (c === CLEAR) continue;
        assert.ok(c < LOGO_ROLES.length, `frame ${f}: index ${c}`);
        opaque++;
      }
      // a real mark, not a smudge and not a filled square
      const share = opaque / (drawing * drawing);
      assert.ok(share > 0.25 && share < 0.75, `frame ${f}: covers ${(share * 100).toFixed(0)} percent`);
      for (const [x, y] of [[0, 0], [drawing - 1, 0], [0, drawing - 1], [drawing - 1, drawing - 1]]) {
        assert.equal(fb.get(x, y), CLEAR, `frame ${f}: corner ${x},${y} is transparent`);
      }
    }
  });

  test(`logo drawing ${drawing}: deterministic, loops, and moves only a little`, () => {
    const frames = [];
    for (let f = 0; f < LOGO_FRAMES; f++) {
      const a = draw(drawing, f, 1).data;
      const b = draw(drawing, f, 9).data;
      assert.ok(same(a, b), `frame ${f} does not depend on what was in the raster`);
      frames.push(a);
    }
    assert.ok(same(draw(drawing, LOGO_FRAMES).data, frames[0]), 'one loop later is frame 0');
    assert.ok(same(draw(drawing, -1).data, frames[LOGO_FRAMES - 1]), 'negative frames wrap');
    assert.ok(new Set(frames.map((d) => d.join(','))).size > 1, 'the animated logo moves');
    const changed = (p, q) => p.reduce((n, v, i) => n + (v !== q[i] ? 1 : 0), 0);
    let largest = 0;
    for (let f = 1; f < LOGO_FRAMES; f++) largest = Math.max(largest, changed(frames[f - 1], frames[f]));
    // (the seam lands the bob, the pennant and the foam together, as the mid-loop step does)
    assert.ok(changed(frames[LOGO_FRAMES - 1], frames[0]) <= largest * 1.1 + 4, 'loop seam');
    for (let f = 0; f < LOGO_FRAMES; f++) {
      const p = logoPose(drawing, f);
      assert.ok(p.bob === 0 || p.bob === 1);
    }
  });
}

for (const size of LOGO_SIZES) {
  test(`logo ${size}: RGBA is the drawing in whole pixels, greys on a transparent ground`, () => {
    const { drawing, px } = LOGO_SCALE[size];
    const idx = draw(drawing, 0).data;
    for (const theme of ['day', 'dusk']) {
      const { width, height, rgba } = renderLogo(size, 0, theme);
      assert.equal(width, size);
      assert.equal(height, size);
      const allowed = new Set(LOGO_GREYS[theme]);
      for (let y = 0; y < size; y++) {
        for (let x = 0; x < size; x++) {
          const o = (y * size + x) * 4;
          const src = idx[Math.floor(y / px) * drawing + Math.floor(x / px)];
          if (src === CLEAR) {
            assert.equal(rgba[o + 3], 0, `pixel ${x},${y} is transparent`);
            continue;
          }
          assert.equal(rgba[o + 3], 255);
          const hex = `#${((rgba[o] << 16) | (rgba[o + 1] << 8) | rgba[o + 2]).toString(16).padStart(6, '0').toUpperCase()}`;
          assert.ok(allowed.has(hex), `${theme} pixel ${x},${y} is ${hex}`);
          assert.equal(hex, LOGO_GREYS[theme][src], 'each screen pixel copies its drawing pixel');
        }
      }
    }
    assert.ok(same([...renderLogo(size).rgba], [...renderLogo(size, LOGO_STILL, 'day').rgba]), 'defaults: still frame, day');
  });
}

test('logo: drawLogo refuses a raster of the wrong size', () => {
  assert.throws(() => drawLogo(new Raster(32, 32), 16, 0));
});
