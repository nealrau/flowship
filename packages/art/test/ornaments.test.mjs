// node --test test/
// The dither fade (an ordered Bayer dissolve in whole art pixels) and the
// ornaments (small sprites with idle loops, in both lightings).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FADE_ROWS, ditherFade, ditherFadeRgba, fadeCoverage, resolveColor } from '../src/fade.ts';
import { ORNAMENTS, ORNAMENT_NAMES, drawOrnament, renderOrnament } from '../src/ornaments.ts';
import { C, palettes } from '../src/palette.ts';
import { CLEAR, Raster } from '../src/raster.ts';

const rowDensity = (mask, cols, y) => mask.subarray(y * cols, (y + 1) * cols).reduce((a, b) => a + b, 0) / cols;

test('dither fade: no hard edge, solid page at the bottom, density never falls', () => {
  assert.ok(FADE_ROWS >= 24 && FADE_ROWS <= 48);
  for (const rows of [24, 32, 48]) {
    const cols = 64;
    const mask = ditherFade(cols, rows);
    assert.equal(rowDensity(mask, cols, 0), 0, 'the first row leaves the scene untouched');
    assert.equal(rowDensity(mask, cols, rows - 1), 1, 'the last row is solid page');
    // an ordered dither steps row by row through its 4 x 4 pattern, so compare whole 4-row blocks
    const block = (b) => [0, 1, 2, 3].reduce((a, k) => a + rowDensity(mask, cols, b * 4 + k), 0);
    for (let b = 1; b < rows / 4; b++) assert.ok(block(b) >= block(b - 1), `block ${b}`);
    // an ordered dither, not a hard step: every row density a 4 x 4 pattern allows shows up on the way
    const levels = new Set();
    for (let y = 0; y < rows; y++) levels.add(rowDensity(mask, cols, y));
    assert.deepEqual([...levels].sort(), [0, 0.25, 0.5, 0.75, 1]);
    // up runs the other way: solid at the top, clear at the bottom
    const up = ditherFade(cols, rows, 0, 'up');
    assert.equal(rowDensity(up, cols, 0), 1);
    assert.equal(rowDensity(up, cols, rows - 1), 0);
    const upBlock = (b) => [0, 1, 2, 3].reduce((a, k) => a + rowDensity(up, cols, b * 4 + k), 0);
    for (let b = 1; b < rows / 4; b++) assert.ok(upBlock(b) <= upBlock(b - 1), `up block ${b}`);
  }
  assert.ok(fadeCoverage(0, 32) < 1 / 16 && fadeCoverage(31, 32) > 15 / 16);
});

test('dither fade: the pattern is keyed to art columns, so it lines up with a scene', () => {
  const rows = 32;
  const wide = ditherFade(20, rows, 0);
  const shifted = ditherFade(12, rows, 4);
  for (let y = 0; y < rows; y++) {
    for (let x = 0; x < 12; x++) assert.equal(shifted[y * 12 + x], wide[y * 20 + x + 4]);
  }
  // negative columns (a scene cropped on the left) work too
  const neg = ditherFade(8, rows, -3);
  const ref = ditherFade(8, rows, 1);
  for (let y = 0; y < rows; y++) for (let x = 0; x < 4; x++) assert.equal(neg[y * 8 + x + 4], ref[y * 8 + x]);
});

test('dither fade: colors from the palette in each lighting, transparent where it shows the scene', () => {
  assert.deepEqual(resolveColor('paper', 'day'), [0xf5, 0xf0, 0xe6]);
  assert.deepEqual(resolveColor('paper', 'dusk'), [0x17, 0x15, 0x12]);
  assert.deepEqual(resolveColor('#102030', 'day'), [0x10, 0x20, 0x30]);
  assert.throws(() => resolveColor('notAColor', 'day'));
  const over = ditherFadeRgba(16, 32, 0, 'down', null, resolveColor('paper', 'dusk'));
  const mask = ditherFade(16, 32);
  for (let i = 0; i < mask.length; i++) {
    if (mask[i]) assert.deepEqual([...over.subarray(i * 4, i * 4 + 4)], [0x17, 0x15, 0x12, 255]);
    else assert.equal(over[i * 4 + 3], 0);
  }
  const band = ditherFadeRgba(16, 32, 0, 'down', resolveColor('sea4', 'day'), resolveColor('paper', 'day'));
  for (let i = 3; i < band.length; i += 4) assert.equal(band[i], 255, 'with a from color the band is opaque');
});

test('ornaments: the set, each 8 to 24 art px, with a sane idle loop', () => {
  for (const name of ['paperBoat', 'bottle', 'gull', 'gulls', 'buoy', 'compass', 'rope', 'anchor', 'lighthouse', 'sparkles', 'bubble']) {
    assert.ok(ORNAMENT_NAMES.includes(name), name);
  }
  for (const name of ORNAMENT_NAMES) {
    const o = ORNAMENTS[name];
    assert.equal(o.name, name);
    const big = Math.max(o.width, o.height);
    assert.ok(big >= 8 && big <= 24, `${name} is ${o.width} x ${o.height}`);
    assert.ok(o.fps >= 2 && o.fps <= 6, `${name}: a slow loop`);
    assert.ok(Number.isInteger(o.frames) && o.frames >= 1 && o.still >= 0 && o.still < o.frames);
    assert.ok(o.alt.length > 5);
  }
});

for (const name of ORNAMENT_NAMES) {
  test(`ornament ${name}: renders in both lightings, loops, never uses live red`, () => {
    const o = ORNAMENTS[name];
    const frames = [];
    for (let f = 0; f < o.frames; f++) {
      const fb = new Raster(o.width, o.height, 9);
      drawOrnament(fb, name, f);
      frames.push(fb.data.join(','));
      let opaque = 0;
      for (const c of fb.data) {
        if (c === CLEAR) continue;
        opaque++;
        assert.notEqual(c, C.live, 'no live red');
      }
      assert.ok(opaque >= 4 && opaque < o.width * o.height, `frame ${f}: a sprite on a clear ground (${opaque})`);
    }
    const again = new Raster(o.width, o.height, 3);
    drawOrnament(again, name, o.frames);
    assert.equal(again.data.join(','), frames[0], 'one loop later is frame 0');
    if (o.frames > 1) assert.ok(new Set(frames).size > 1, 'the idle loop moves');
    for (const palette of ['day', 'dusk']) {
      const img = renderOrnament(name, o.still, palette);
      const allowed = new Set(palettes[palette].map((h) => h.toUpperCase()));
      let seen = 0;
      for (let i = 0; i < img.width * img.height; i++) {
        const a = img.rgba[i * 4 + 3];
        assert.ok(a === 0 || a === 255);
        if (!a) continue;
        seen++;
        const hex = `#${((img.rgba[i * 4] << 16) | (img.rgba[i * 4 + 1] << 8) | img.rgba[i * 4 + 2]).toString(16).padStart(6, '0').toUpperCase()}`;
        assert.ok(allowed.has(hex), `${palette} ${hex}`);
      }
      assert.ok(seen > 0);
    }
  });
}

test('ornaments: the outline is ink by day and a light edge at dusk', () => {
  const day = renderOrnament('anchor', 0, 'day');
  const dusk = renderOrnament('anchor', 0, 'dusk');
  const first = (img) => {
    for (let i = 0; i < img.width * img.height; i++) if (img.rgba[i * 4 + 3]) return `#${((img.rgba[i * 4] << 16) | (img.rgba[i * 4 + 1] << 8) | img.rgba[i * 4 + 2]).toString(16).padStart(6, '0').toUpperCase()}`;
    return null;
  };
  assert.equal(first(day), palettes.day[C.ink]);
  assert.equal(first(dusk), palettes.dusk[C.paperSunken]);
  assert.throws(() => drawOrnament(new Raster(4, 4), 'anchor', 0));
});
