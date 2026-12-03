// node --test test/
// The specs laptop: an original drawing, transparent around it, the body in
// neutral greys, no live red, a pulsing waveform that loops.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LAPTOP_FRAMES, LAPTOP_HEIGHT, LAPTOP_STILL, LAPTOP_WIDTH, drawLaptop, renderLaptop } from '../src/laptop.ts';
import { C, palettes } from '../src/palette.ts';
import { CLEAR, Raster } from '../src/raster.ts';

test('laptop: 120 to 160 art px wide, crisp, transparent around it', () => {
  assert.ok(LAPTOP_WIDTH >= 120 && LAPTOP_WIDTH <= 160);
  for (const palette of ['day', 'dusk']) {
    const img = renderLaptop(LAPTOP_STILL, palette);
    assert.equal(img.width, LAPTOP_WIDTH);
    assert.equal(img.height, LAPTOP_HEIGHT);
    let opaque = 0;
    for (let i = 3; i < img.rgba.length; i += 4) {
      assert.ok(img.rgba[i] === 0 || img.rgba[i] === 255, 'no partial alpha');
      if (img.rgba[i]) opaque++;
    }
    const share = opaque / (LAPTOP_WIDTH * LAPTOP_HEIGHT);
    assert.ok(share > 0.3 && share < 0.85, `${palette}: covers ${(share * 100).toFixed(0)} percent`);
    for (const [x, y] of [[0, 0], [LAPTOP_WIDTH - 1, 0]]) assert.equal(img.rgba[(y * LAPTOP_WIDTH + x) * 4 + 3], 0, 'the top corners are clear');
  }
});

test('laptop: never uses live red, and the screen shows the bubble and the waveform', () => {
  const fb = new Raster(LAPTOP_WIDTH, LAPTOP_HEIGHT);
  drawLaptop(fb, 0);
  const seen = new Set(fb.data);
  assert.ok(!seen.has(C.live));
  for (const c of [C.paperRaised, C.ink, C.mark, C.amber, C.sky1, C.sea2]) assert.ok(seen.has(c), `uses ${c}`);
  // the body is drawn in its own grey roles (outside the scene palette)
  assert.ok([...seen].some((c) => c !== CLEAR && c >= palettes.day.length));
});

test('laptop: the waveform pulses on a closed loop', () => {
  const frame = (f) => {
    const fb = new Raster(LAPTOP_WIDTH, LAPTOP_HEIGHT);
    drawLaptop(fb, f);
    return fb.data.join(',');
  };
  const first = frame(0);
  assert.equal(frame(LAPTOP_FRAMES), first);
  const all = new Set();
  for (let f = 0; f < LAPTOP_FRAMES; f++) all.add(frame(f));
  assert.ok(all.size > 1, 'it moves');
  assert.throws(() => drawLaptop(new Raster(10, 10), 0));
});
