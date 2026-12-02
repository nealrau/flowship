// node --test test/
// Parallax layers: every scene split into depth layers that rebuild it
// exactly (and match the frames recorded before the split), padded layer
// images, offsets in whole art pixels, and the tracker behind the hook.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import {
  DISPERSE_SPAN,
  LAYER_PAD,
  MAX_LEAN,
  ParallaxTracker,
  parallaxLayers,
  parallaxOffsets,
  renderLayers,
  scrollTravel,
} from '../src/layers.ts';
import { renderIndexed, renderScene } from '../src/render.ts';
import { sceneIds, scenes } from '../src/scenes/index.ts';

const fixture = JSON.parse(readFileSync(new URL('./fixtures/scene-hashes.json', import.meta.url), 'utf8')).scenes;

test('every scene draws exactly the frames recorded before it was split into layers', () => {
  for (const id of sceneIds) {
    const scene = scenes[id];
    assert.ok(scene.layers && scene.layers.length >= 3, `${id} has depth layers`);
    assert.equal(scene.frames, fixture[id].frames);
    const h = createHash('sha1');
    for (let f = 0; f < scene.frames; f++) h.update(renderIndexed(id, f).data);
    assert.equal(h.digest('hex'), fixture[id].sha1, `${id}: every frame unchanged`);
  }
});

test('stacked at rest, the layer images are exactly the scene', () => {
  for (const id of sceneIds) {
    const scene = scenes[id];
    const step = Math.max(1, Math.floor(scene.frames / 12));
    let prev;
    for (const palette of ['day', 'dusk']) {
      for (let f = 0; f < scene.frames; f += step) {
        const lf = renderLayers(id, f, palette, prev);
        prev = lf;
        const ref = renderScene(id, f, palette).rgba;
        const { width: PW, pad: P } = lf;
        for (let y = 0; y < scene.height; y++) {
          for (let x = 0; x < scene.width; x++) {
            const o = ((y + P) * PW + x + P) * 4;
            let px = null;
            for (const l of lf.layers) if (l.rgba[o + 3]) px = l.rgba;
            if (!px) assert.fail(`${id} ${palette} frame ${f}: ${x},${y} is not covered`);
            const r = (y * scene.width + x) * 4;
            if (px[o] !== ref[r] || px[o + 1] !== ref[r + 1] || px[o + 2] !== ref[r + 2]) {
              assert.fail(`${id} ${palette} frame ${f}: ${x},${y} differs`);
            }
          }
        }
      }
    }
  }
});

test('parallax layers: back to front, parting layers split in two, lean capped', () => {
  for (const id of sceneIds) {
    const plan = parallaxLayers(id);
    const scene = scenes[id];
    assert.equal(parallaxLayers(id), plan, 'memoized');
    assert.equal(new Set(plan.map((l) => l.id)).size, plan.length, `${id}: unique ids`);
    for (const l of plan) {
      assert.ok(l.depth >= 0 && l.depth <= 0.2, `${id} ${l.id} depth ${l.depth}`);
      assert.ok(l.lean >= 0 && l.lean <= MAX_LEAN);
      assert.ok(l.source >= 0 && l.source < scene.layers.length);
      if (l.side !== 0) assert.ok(l.disperse > 0 && l.split > 0 && l.split < scene.width);
    }
    // something moves with the page in every scene, and something lags
    assert.ok(plan.some((l) => l.depth === 0) && plan.some((l) => l.depth > 0), id);
  }
  const hero = parallaxLayers('hero').map((l) => l.id);
  assert.deepEqual(hero.slice(0, 5), ['sky', 'farClouds-left', 'farClouds-right', 'clouds-left', 'clouds-right']);
  assert.deepEqual(parallaxLayers('download').map((l) => l.id), ['sky', 'shore', 'sea', 'ship', 'pier']);
});

test('layer images: padded with their own edge pixels, reused, and flagged when unchanged', () => {
  const a = renderLayers('download', 24, 'day');
  assert.equal(a.pad, LAYER_PAD);
  assert.equal(a.width, 320 + 2 * LAYER_PAD);
  assert.equal(a.height, 144 + 2 * LAYER_PAD);
  const sky = a.layers[0].rgba;
  const at = (x, y) => [...sky.subarray((y * a.width + x) * 4, (y * a.width + x) * 4 + 4)].join(',');
  // the padding above, left of and right of the sky repeats its edge pixels
  for (const x of [LAYER_PAD, LAYER_PAD + 100, a.width - LAYER_PAD - 1]) assert.equal(at(x, 0), at(x, LAYER_PAD));
  assert.equal(at(0, LAYER_PAD + 50), at(LAYER_PAD, LAYER_PAD + 50));
  assert.equal(at(a.width - 1, LAYER_PAD + 50), at(a.width - LAYER_PAD - 1, LAYER_PAD + 50));
  assert.equal(at(0, 0), at(LAYER_PAD, LAYER_PAD), 'corners repeat the corner pixel');
  // the pier layer is clear above the pier
  assert.equal(a.layers[4].rgba[(LAYER_PAD * a.width + LAYER_PAD) * 4 + 3], 0);
  // the same frame again into the same buffers: nothing changed, and the buffers are reused
  const b = renderLayers('download', 24, 'day', a);
  assert.ok(b.layers.every((l, i) => l.rgba === a.layers[i].rgba));
  assert.ok(b.layers.every((l) => !l.changed));
  // a palette change repaints every layer; a new frame repaints only what moved
  assert.ok(renderLayers('download', 24, 'dusk', b).layers.every((l) => l.changed));
  const c = renderLayers('download', 25, 'dusk', renderLayers('download', 24, 'dusk'));
  assert.equal(c.layers.find((l) => l.id === 'sea').changed, false, 'the sea is still');
  assert.ok(c.layers.find((l) => l.id === 'pier').changed, 'the cargo moves');
});

test('scroll travel: page scroll in the first screen, rise above the fold further down', () => {
  assert.equal(scrollTravel(64, 0, 900), 0);
  assert.equal(scrollTravel(-236, 300, 900), 300, 'a box in the first screen: the page scroll');
  assert.equal(scrollTravel(1200, 0, 900), 0, 'below the fold: not yet');
  assert.equal(scrollTravel(950, 2000, 900), 0);
  assert.equal(scrollTravel(700, 2000, 900), 200, 'risen 200 px above the bottom of the screen');
  assert.equal(scrollTravel(-100, 3000, 900), 1000);
});

test('offsets: whole art pixels, far layers lag up to the pad, clouds part, lean follows the pointer', () => {
  const plan = parallaxLayers('hero');
  const idx = (id) => plan.findIndex((l) => l.id === id);
  const rest = parallaxOffsets(plan, { travel: 0, scale: 2 });
  assert.ok(rest.every((o) => Object.is(o.x, 0) && Object.is(o.y, 0)), 'at rest, and never -0');
  const mid = parallaxOffsets(plan, { travel: 200, scale: 2 });
  assert.equal(mid[idx('sky')].y, Math.round(0.15 * 100));
  assert.equal(mid[idx('boat')].y, 0, 'the boat moves with the page');
  assert.ok(mid.every((o) => Number.isInteger(o.x) && Number.isInteger(o.y)));
  assert.ok(mid[idx('sky')].y > mid[idx('sea')].y, 'farther lags more');
  const far = parallaxOffsets(plan, { travel: 50000, scale: 2 });
  assert.ok(far.every((o) => o.y <= LAYER_PAD), 'never past the padding');
  assert.equal(far[idx('clouds-left')].x, -24);
  assert.equal(far[idx('clouds-right')].x, 24);
  const half = parallaxOffsets(plan, { travel: DISPERSE_SPAN / 2, scale: 4 });
  assert.equal(half[idx('clouds-right')].x, 12, 'half parted at half the span');
  const right = parallaxOffsets(plan, { travel: 0, scale: 2, pointer: 1 });
  const left = parallaxOffsets(plan, { travel: 0, scale: 2, pointer: -1 });
  assert.equal(right[idx('clouds-left')].x, 2);
  assert.equal(left[idx('gulls')].x, -1);
  assert.equal(right[idx('sky')].x, 0, 'the sky does not lean');
  assert.ok(parallaxOffsets(plan, { travel: 0, scale: 2, pointer: 9 }).every((o) => Math.abs(o.x) <= MAX_LEAN), 'pointer clamped');
});

test('tracker: rests at zero whenever motion is off, and starts again from the current scroll', () => {
  const plan = parallaxLayers('hero');
  const t = new ParallaxTracker(plan);
  assert.equal(t.offsets, t.rest);
  const moving = t.update(true, 400, 2);
  assert.deepEqual(moving, parallaxOffsets(plan, { travel: 400, scale: 2 }));
  assert.equal(t.update(true, 400, 2), moving, 'nothing moved a whole pixel: the same array');
  // switched off after moving: every offset is zero (this used to keep the last offsets)
  const off = t.update(false, 400, 2);
  assert.ok(off.every((o) => o.x === 0 && o.y === 0));
  assert.equal(off, t.rest);
  // switched back on somewhere else: recomputed from the current scroll, not stale
  assert.deepEqual(t.update(true, 120, 2), parallaxOffsets(plan, { travel: 120, scale: 2 }));
  assert.deepEqual(t.update(true, 0, 2), t.rest);
  // a zero scale (not measured yet) rests too
  t.update(true, 400, 2);
  assert.equal(t.update(true, 400, 0), t.rest);
});

test('tracker: lean walks one art pixel per step and is dropped when motion turns off', () => {
  const plan = parallaxLayers('hero');
  const clouds = plan.findIndex((l) => l.id === 'clouds-left');
  const t = new ParallaxTracker(plan);
  assert.equal(t.walk(1), true, 'a 2 px lean needs a second step');
  assert.equal(t.update(true, 0, 2)[clouds].x, 1);
  assert.equal(t.walk(1), false, 'arrived');
  assert.equal(t.update(true, 0, 2)[clouds].x, 2);
  assert.equal(t.walk(1), false, 'nothing left to walk');
  t.walk(-1);
  assert.equal(t.update(true, 0, 2)[clouds].x, 1, 'one pixel back toward the left');
  assert.equal(t.update(false, 0, 2), t.rest);
  assert.equal(t.update(true, 0, 2)[clouds].x, 0, 'motion off dropped the lean');
});
