// node --test test/
// The footer's art: the colored banner (tall display capitals, raised) and
// the sunset sea strip, in both lightings and at any width.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { BANNER_COLORS, BANNER_DEPTH, BANNER_ROWS, bannerMark, contrast, drawBanner } from '../src/banner.ts';
import { STRIP_ROWS, drawStrip, stripFrames } from '../src/strip.ts';

const opaque = (img) => {
  let n = 0;
  for (let i = 3; i < img.rgba.length; i += 4) if (img.rgba[i]) n++;
  return n;
};

test('banner: tall display capitals, raised, colored across the word', () => {
  const m = bannerMark('FLOWSHIP');
  assert.equal(m.height, BANNER_ROWS);
  assert.ok(BANNER_ROWS >= 11 && BANNER_ROWS <= 15);
  assert.equal(m.letters, 8);
  for (const palette of ['day', 'dusk']) {
    const img = drawBanner('FLOWSHIP', palette);
    assert.equal(img.height, BANNER_ROWS + BANNER_DEPTH + 2 + 2, 'room for the depth, the shadow and the outline');
    assert.ok(opaque(img) > m.width * 4);
    // many colors: a ramp across the letters, highlights, stepped extrusion, outline, shadow
    const colors = new Set();
    for (let i = 0; i < img.rgba.length; i += 4) if (img.rgba[i + 3]) colors.add(`${img.rgba[i]},${img.rgba[i + 1]},${img.rgba[i + 2]}`);
    assert.ok(colors.size >= 16, `${palette}: ${colors.size} colors`);
    // the first and last letters take different faces
    const at = (x, y) => `${img.rgba[(y * img.width + x) * 4]},${img.rgba[(y * img.width + x) * 4 + 1]}`;
    assert.notEqual(at(3, 7), at(img.width - 12, 7));
  }
  // letters it does not draw still render (the small capitals, doubled)
  assert.ok(opaque(drawBanner('ZQ', 'day')) > 0);
});

test('banner: the dusk faces stand out on the night page; by day the ink outline holds them', () => {
  for (const face of BANNER_COLORS.dusk.ramp) assert.ok(contrast(face, '#100E0C') >= 7, face);
  assert.ok(contrast(BANNER_COLORS.day.outline, '#ECE5D6') >= 7);
});

test('sea strip: any width, both lightings, a closed loop', () => {
  for (const cols of [64, 125, 256, 480, 640]) {
    for (const palette of ['day', 'dusk']) {
      const s = drawStrip(cols, 0, palette);
      assert.equal(s.width, Math.max(64, cols));
      assert.equal(s.height, STRIP_ROWS);
      // the sea is solid across the bottom row; the top row only dissolves in
      let bottom = 0;
      for (let x = 0; x < s.width; x++) if (s.rgba[((s.height - 1) * s.width + x) * 4 + 3]) bottom++;
      assert.equal(bottom, s.width);
      let top = 0;
      for (let x = 0; x < s.width; x++) if (s.rgba[x * 4 + 3]) top++;
      assert.ok(top <= Math.ceil(s.width / 4) + 1, 'the sky dissolves in at the top');
    }
    const frames = stripFrames(cols);
    assert.equal(frames % 48, 0);
    assert.deepEqual([...drawStrip(cols, frames, 'day').rgba], [...drawStrip(cols, 0, 'day').rgba], 'one loop later is frame 0');
    assert.notDeepEqual([...drawStrip(cols, 12, 'day').rgba], [...drawStrip(cols, 0, 'day').rgba], 'it moves');
  }
});
