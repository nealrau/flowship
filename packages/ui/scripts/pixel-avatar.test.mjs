// The pixel avatar's math as pure functions: the area average, the palette,
// and the letter tile.
//
//   node --test packages/ui/scripts/pixel-avatar.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { AVATAR_FONT, AVATAR_GRID, AVATAR_TILE, avatarInitial, avatarSize, centerSquare, downsample, letterGrid, letterTile, quantize } from '../src/components/pixel-avatar-math.ts';

/** A w by h image filled by `color(x, y)` -> [r, g, b, a]. */
function image(w, h, color) {
  const out = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) out.set(color(x, y), (y * w + x) * 4);
  return out;
}
const cell = (grid, x, y, size = AVATAR_GRID) => [...grid.slice((y * size + x) * 4, (y * size + x) * 4 + 4)];

test('downsample averages each cell over the pixels it covers', () => {
  // 64 by 64: left half black, right half white; one cell straddles nothing, so cells are pure.
  const half = downsample(image(64, 64, (x) => (x < 32 ? [0, 0, 0, 255] : [255, 255, 255, 255])), 64, 64);
  assert.equal(half.length, 16 * 16 * 4);
  assert.deepEqual(cell(half, 0, 0), [0, 0, 0, 255]);
  assert.deepEqual(cell(half, 15, 15), [255, 255, 255, 255]);
  // A checkerboard of single pixels averages to the middle grey in every cell.
  const checks = downsample(image(64, 64, (x, y) => ((x + y) % 2 ? [255, 255, 255, 255] : [0, 0, 0, 255])), 64, 64);
  for (let y = 0; y < 16; y++) for (let x = 0; x < 16; x++) assert.deepEqual(cell(checks, x, y), [128, 128, 128, 255]);
});

test('downsample weights colors by alpha, so transparent pixels do not darken a cell', () => {
  const grid = downsample(image(32, 32, (x) => (x % 2 ? [200, 100, 50, 255] : [0, 0, 0, 0])), 32, 32);
  assert.deepEqual(cell(grid, 3, 3), [200, 100, 50, 128]);
  const empty = downsample(image(32, 32, () => [9, 9, 9, 0]), 32, 32);
  assert.deepEqual(cell(empty, 0, 0), [0, 0, 0, 0]);
});

test('downsample handles a source smaller than the grid and an odd size', () => {
  const small = downsample(image(4, 4, (x, y) => [x * 60, y * 60, 0, 255]), 4, 4);
  assert.deepEqual(cell(small, 0, 0), [0, 0, 0, 255]);
  assert.deepEqual(cell(small, 15, 15), [180, 180, 0, 255]);
  const odd = downsample(image(50, 37, () => [10, 20, 30, 255]), 50, 37);
  for (let i = 0; i < odd.length; i += 4) assert.deepEqual([...odd.slice(i, i + 4)], [10, 20, 30, 255]);
  assert.throws(() => downsample(new Uint8ClampedArray(4), 2, 2));
});

test('quantize snaps colors to 4 even levels and alpha to on or off', () => {
  const out = quantize(new Uint8ClampedArray([0, 42, 43, 255, 127, 128, 213, 200, 250, 10, 99, 127]));
  assert.deepEqual([...out], [0, 0, 85, 255, 85, 170, 255, 255, 0, 0, 0, 0]);
  const levels = new Set();
  const all = quantize(image(16, 16, (x, y) => [x * 16, y * 16, (x * y) % 256, 255]), 4);
  for (let i = 0; i < all.length; i += 4) for (let c = 0; c < 3; c++) levels.add(all[i + c]);
  assert.deepEqual([...levels].sort((a, b) => a - b), [0, 85, 170, 255]);
  assert.deepEqual([...quantize(new Uint8ClampedArray([100, 100, 100, 255]), 2)], [0, 0, 0, 255]);
  assert.throws(() => quantize(new Uint8ClampedArray(4), 1));
});

test('letterGrid draws the first letter or digit doubled and centered on 16 by 16', () => {
  for (const ch of Object.keys(AVATAR_FONT)) {
    const glyph = AVATAR_FONT[ch];
    assert.equal(glyph.length, 7, ch);
    assert.ok(glyph.every((row) => row.length === 5 && /^[#.]+$/.test(row)), ch);
  }
  assert.equal(Object.keys(AVATAR_FONT).length, 36, 'a to z and 0 to 9');
  const t = letterGrid('t');
  assert.equal(t.length, 16);
  assert.ok(t.every((row) => row.length === 16));
  // T: the top bar is rows 1 and 2, columns 3 to 12; the stem is columns 7 and 8 down to row 14.
  assert.deepEqual(t[1].map((on, x) => (on ? x : -1)).filter((x) => x >= 0), [3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  assert.equal(t[14][7] && t[14][8], true);
  assert.equal(t[14][6] || t[14][9], false);
  // Nothing on the border rows and columns that the glyph never reaches.
  for (let i = 0; i < 16; i++) assert.ok(!t[0][i] && !t[15][i] && !t[i][0] && !t[i][15]);
  assert.deepEqual(letterGrid('T'), t, 'case does not matter');
  assert.ok(letterGrid('_').flat().every((on) => !on), 'no glyph, an empty grid');
});

test('the letter tile uses the two fixed greys, and the initial skips what is not a letter or digit', () => {
  assert.equal(avatarInitial('_sam'), 's');
  assert.equal(avatarInitial('__'), '');
  assert.equal(avatarInitial(null), '');
  const tile = letterTile('s');
  const colors = new Set();
  for (let i = 0; i < tile.length; i += 4) colors.add(tile.slice(i, i + 4).join(','));
  assert.deepEqual([...colors].sort(), [[...AVATAR_TILE.fill, 255].join(','), [...AVATAR_TILE.letter, 255].join(',')].sort());
});

test('sizes are whole multiples of 16, and photos are cropped to the centered square', () => {
  assert.equal(avatarSize(undefined), 48);
  assert.equal(avatarSize(40), 48);
  assert.equal(avatarSize(20), 16);
  assert.equal(avatarSize(4), 16);
  assert.equal(avatarSize(32), 32);
  assert.deepEqual(centerSquare(120, 80), { sx: 20, sy: 0, side: 80 });
  assert.deepEqual(centerSquare(96, 96), { sx: 0, sy: 0, side: 96 });
});
