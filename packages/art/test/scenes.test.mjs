// node --test test/
// Every scene renders every frame without throwing, paints only palette
// indices, is deterministic, and closes its loop. Plus palette and copy-space
// guards that protect the design rules.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { C, PALETTE, PALETTE_SIZE, UI_COLORS, palettes } from '../src/palette.ts';
import { CLEAR, Raster } from '../src/raster.ts';
import { renderIndexed, renderScene } from '../src/render.ts';
import { sceneIds, scenes } from '../src/scenes/index.ts';

const digest = (bytes) => createHash('sha1').update(bytes).digest('hex');

/** Draw into a raster pre-filled with CLEAR, so unpainted pixels are caught. */
function drawFresh(scene, frame) {
  const fb = new Raster(scene.width, scene.height, CLEAR);
  scene.draw(fb, frame);
  return fb;
}

test('palette: 32 roles, two lightings, valid hex', () => {
  assert.equal(PALETTE.length, PALETTE_SIZE);
  assert.equal(PALETTE_SIZE, 32);
  PALETTE.forEach((entry, i) => {
    assert.equal(entry.index, i, `${entry.name} sits at its index`);
    assert.equal(C[entry.name], i, `C.${entry.name} matches`);
    assert.match(entry.day, /^#[0-9A-F]{6}$/);
    assert.match(entry.dusk, /^#[0-9A-F]{6}$/);
  });
  assert.equal(palettes.day.length, 32);
  assert.equal(palettes.dusk.length, 32);
  assert.equal(new Set(palettes.day).size, 32, 'day colors are distinct');
  assert.equal(new Set(palettes.dusk).size, 32, 'dusk colors are distinct');
});

test('palette: the day palette contains every UI color exactly', () => {
  for (const [token, hex] of Object.entries(UI_COLORS)) {
    assert.ok(palettes.day.includes(hex), `${token} ${hex} is in the day palette`);
  }
});

test('palette: dusk is a re-lighting, not an inversion', () => {
  // the page color matches the dark-theme page, and outlines stay the darkest color
  assert.equal(palettes.dusk[C.paper], '#171512');
  const lum = (hex) => {
    const n = Number.parseInt(hex.slice(1), 16);
    return 0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) + 0.0722 * (n & 255);
  };
  const darkestDusk = Math.min(...palettes.dusk.map(lum));
  assert.equal(lum(palettes.dusk[C.ink]), darkestDusk, 'ink is the darkest dusk color');
  for (const name of ['mark', 'live', 'paperRaised']) {
    assert.ok(lum(palettes.dusk[C[name]]) > 120, `${name} still reads as light at dusk`);
  }
});

for (const id of sceneIds) {
  const scene = scenes[id];

  test(`${id}: metadata is sane`, () => {
    assert.equal(scene.id, id);
    assert.ok(Number.isInteger(scene.width) && scene.width > 0);
    assert.ok(Number.isInteger(scene.height) && scene.height > 0);
    assert.ok(Number.isInteger(scene.frames) && scene.frames > 0);
    assert.ok(scene.fps >= 4 && scene.fps <= 8, 'stepped playback between 4 and 8 fps');
    assert.ok(Number.isInteger(scene.still) && scene.still >= 0 && scene.still < scene.frames);
    assert.ok(scene.alt.length > 40, 'has a real description');
    assert.doesNotMatch(scene.alt, /\u2014/, 'no em dashes');
    if (scene.copySpace) {
      const r = scene.copySpace;
      assert.ok(r.x >= 0 && r.y >= 0 && r.x + r.w <= scene.width && r.y + r.h <= scene.height);
    }
  });

  test(`${id}: every frame paints every pixel with a palette index`, () => {
    const seen = new Uint8Array(256);
    for (let f = 0; f < scene.frames; f++) {
      const fb = drawFresh(scene, f);
      for (const c of fb.data) seen[c] = 1;
      for (let i = 0; i < fb.data.length; i++) {
        if (fb.data[i] >= PALETTE_SIZE) assert.fail(`frame ${f} pixel ${i % scene.width},${Math.floor(i / scene.width)} is ${fb.data[i]}`);
      }
    }
    assert.equal(seen[CLEAR], 0);
  });

  test(`${id}: deterministic and loops cleanly`, () => {
    const forward = [];
    const fb = new Raster(scene.width, scene.height);
    for (let f = 0; f < scene.frames; f++) {
      scene.draw(fb, f);
      forward.push(digest(fb.data));
    }
    // render again backwards into a fresh raster: no frame may depend on another
    const again = new Raster(scene.width, scene.height, 7);
    for (let f = scene.frames - 1; f >= 0; f--) {
      scene.draw(again, f);
      assert.equal(digest(again.data), forward[f], `frame ${f} differs on a second pass`);
    }
    // one loop later is the same picture
    assert.equal(digest(renderIndexed(id, scene.frames).data), forward[0]);
    assert.equal(digest(renderIndexed(id, scene.frames + 5).data), forward[5 % scene.frames]);
    // it actually moves
    assert.ok(new Set(forward).size > 1, 'the scene animates');
  });

  test(`${id}: the loop seam is no bigger a step than any other`, () => {
    const a = new Raster(scene.width, scene.height);
    const b = new Raster(scene.width, scene.height);
    const changed = (p, q) => {
      let n = 0;
      for (let i = 0; i < p.data.length; i++) if (p.data[i] !== q.data[i]) n++;
      return n;
    };
    let largest = 0;
    scene.draw(a, 0);
    for (let f = 1; f < scene.frames; f++) {
      scene.draw(b, f);
      largest = Math.max(largest, changed(a, b));
      a.data.set(b.data);
    }
    scene.draw(b, 0);
    const seam = changed(a, b);
    // the seam may coincide with a few ordinary changes, but it must not be a snap back
    assert.ok(seam <= largest * 1.1 + 4, `seam changes ${seam} pixels, the largest ordinary step changes ${largest}`);
  });

  test(`${id}: renderScene maps to the palette in both lightings`, () => {
    for (const name of ['day', 'dusk']) {
      const { width, height, rgba } = renderScene(id, scene.still, name);
      assert.equal(width, scene.width);
      assert.equal(height, scene.height);
      assert.equal(rgba.length, width * height * 4);
      const allowed = new Set(palettes[name].map((h) => h.slice(1).toUpperCase()));
      for (let i = 0; i < rgba.length; i += 4) {
        const hex = ((rgba[i] << 16) | (rgba[i + 1] << 8) | rgba[i + 2]).toString(16).padStart(6, '0').toUpperCase();
        if (!allowed.has(hex)) assert.fail(`${name} pixel ${i / 4} is #${hex}`);
        assert.equal(rgba[i + 3], 255);
      }
    }
  });
}

test('live red appears only where a scene shows a recording light', () => {
  for (const id of sceneIds) {
    const scene = scenes[id];
    let uses = 0;
    for (let f = 0; f < scene.frames; f += Math.max(1, Math.floor(scene.frames / 48))) {
      const fb = drawFresh(scene, f);
      for (const c of fb.data) if (c === C.live) uses++;
    }
    if (id === 'scribe') assert.ok(uses > 0, 'the speaking tube shows its recording light');
    else assert.equal(uses, 0, `${id} must not use live`);
  }
});

test('copy space stays calm in every frame: only sky and water', () => {
  const calm = new Set([C.paper, C.sky1, C.sky2, C.sky3, C.glow, C.sea1, C.sea2, C.sea3, C.sea4, C.slate, C.seaDeep, C.haze, C.cloudShade]);
  for (const id of sceneIds) {
    const scene = scenes[id];
    const r = scene.copySpace;
    if (!r) continue;
    for (let f = 0; f < scene.frames; f += Math.max(1, Math.floor(scene.frames / 96))) {
      const fb = drawFresh(scene, f);
      for (let y = r.y; y < r.y + r.h; y++) {
        for (let x = r.x; x < r.x + r.w; x++) {
          const c = fb.get(x, y);
          if (!calm.has(c)) assert.fail(`${id} frame ${f}: ${PALETTE[c]?.name} at ${x},${y} inside the copy space`);
        }
      }
    }
  }
});

test('hero copy space is plain sky', () => {
  const r = scenes.hero.copySpace;
  for (let f = 0; f < scenes.hero.frames; f += 16) {
    const fb = drawFresh(scenes.hero, f);
    for (let y = r.y; y < r.y + r.h; y++) {
      for (let x = r.x; x < r.x + r.w; x++) {
        const c = fb.get(x, y);
        if (c !== C.paper && c !== C.sky1 && c !== C.sky2) assert.fail(`frame ${f}: ${PALETTE[c]?.name} at ${x},${y}`);
      }
    }
  }
});
