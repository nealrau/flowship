// node --test test/
// The logo at every size and frame: valid indices on a transparent ground,
// clear corners, no recording red, deterministic, and a loop that closes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LOGO_FRAMES, LOGO_FPS, LOGO_SIZES, LOGO_STILL, drawLogo, logoPose, renderLogo } from '../src/logo.ts';
import { C, PALETTE_SIZE, palettes } from '../src/palette.ts';
import { CLEAR, Raster } from '../src/raster.ts';

const draw = (size, frame, fill = 7) => {
  const fb = new Raster(size, size, fill);
  drawLogo(fb, size, frame);
  return fb;
};
const same = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);

test('logo: timing is a short stepped loop', () => {
  assert.deepEqual([...LOGO_SIZES], [16, 32, 64]);
  assert.ok(LOGO_FPS >= 4 && LOGO_FPS <= 6, 'subtle: 4 to 6 fps');
  assert.ok(Number.isInteger(LOGO_FRAMES) && LOGO_FRAMES > 1);
  assert.equal(LOGO_STILL, 0);
});

for (const size of LOGO_SIZES) {
  test(`logo ${size}: every frame is palette indices on a clear ground`, () => {
    for (let f = 0; f < LOGO_FRAMES; f++) {
      const fb = draw(size, f);
      let opaque = 0;
      for (const c of fb.data) {
        if (c === CLEAR) continue;
        assert.ok(c < PALETTE_SIZE, `frame ${f}: index ${c}`);
        assert.notEqual(c, C.live, 'the logo never uses live red');
        opaque++;
      }
      // a real mark, not a smudge and not a filled square
      const share = opaque / (size * size);
      assert.ok(share > 0.25 && share < 0.75, `frame ${f}: covers ${(share * 100).toFixed(0)} percent`);
      for (const [x, y] of [[0, 0], [size - 1, 0], [0, size - 1], [size - 1, size - 1]]) {
        assert.equal(fb.get(x, y), CLEAR, `frame ${f}: corner ${x},${y} is transparent`);
      }
    }
  });

  test(`logo ${size}: deterministic, loops, and moves only a little`, () => {
    const frames = [];
    for (let f = 0; f < LOGO_FRAMES; f++) {
      const a = draw(size, f, 1).data;
      const b = draw(size, f, 9).data;
      assert.ok(same(a, b), `frame ${f} does not depend on what was in the raster`);
      frames.push(a);
    }
    assert.ok(same(draw(size, LOGO_FRAMES).data, frames[0]), 'one loop later is frame 0');
    assert.ok(same(draw(size, -1).data, frames[LOGO_FRAMES - 1]), 'negative frames wrap');
    assert.ok(new Set(frames.map((d) => d.join(','))).size > 1, 'the animated logo moves');
    // the seam is an ordinary step, not a snap back
    const changed = (p, q) => p.reduce((n, v, i) => n + (v !== q[i] ? 1 : 0), 0);
    let largest = 0;
    for (let f = 1; f < LOGO_FRAMES; f++) largest = Math.max(largest, changed(frames[f - 1], frames[f]));
    // (the seam lands the bob, flag and crest together, as the mid-loop step does)
    assert.ok(changed(frames[LOGO_FRAMES - 1], frames[0]) <= largest * 1.1 + 4, 'loop seam');
    // the bob is one pixel and every pose index stays in range
    for (let f = 0; f < LOGO_FRAMES; f++) {
      const p = logoPose(size, f);
      assert.ok(p.bob === 0 || p.bob === 1);
    }
  });

  test(`logo ${size}: RGBA keeps the background transparent in both lightings`, () => {
    const idx = draw(size, 0).data;
    for (const name of ['day', 'dusk']) {
      const { width, height, rgba } = renderLogo(size, 0, name);
      assert.equal(width, size);
      assert.equal(height, size);
      const allowed = new Set(palettes[name].map((h) => h.slice(1).toUpperCase()));
      for (let i = 0; i < idx.length; i++) {
        const o = i * 4;
        if (idx[i] === CLEAR) {
          assert.equal(rgba[o + 3], 0, `pixel ${i} is transparent`);
          continue;
        }
        assert.equal(rgba[o + 3], 255);
        const hex = ((rgba[o] << 16) | (rgba[o + 1] << 8) | rgba[o + 2]).toString(16).padStart(6, '0').toUpperCase();
        assert.ok(allowed.has(hex), `${name} pixel ${i} is #${hex}`);
      }
    }
    assert.ok(same([...renderLogo(size).rgba], [...renderLogo(size, LOGO_STILL, 'day').rgba]), 'defaults: still frame, day');
  });
}

test('logo: drawLogo refuses a raster of the wrong size', () => {
  assert.throws(() => drawLogo(new Raster(32, 32), 64, 0));
});
