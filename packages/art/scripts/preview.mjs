#!/usr/bin/env node
// Render preview PNGs of every scene in both palettes at 3x.
//
//   node scripts/preview.mjs                    frame 0 and a mid frame of every scene
//   node scripts/preview.mjs hero scribe        only these scenes
//   node scripts/preview.mjs --frames 0,40      these frames instead
//   node scripts/preview.mjs --strip 8          also a strip of 8 consecutive frames from frame 0
//   node scripts/preview.mjs --scale 4          a different integer scale
//
// Output: packages/art/preview/<scene>-<palette>-<frame>.png (gitignored).
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng, scaleRgba } from '../../../scripts/lib/png.mjs';
import { renderScene } from '../src/render.ts';
import { sceneIds, getScene } from '../src/scenes/index.ts';

const here = dirname(fileURLToPath(import.meta.url));
const outDir = join(here, '..', 'preview');
mkdirSync(outDir, { recursive: true });

const args = process.argv.slice(2);
const opt = (name) => {
  const i = args.indexOf(name);
  if (i < 0) return undefined;
  const v = args[i + 1];
  args.splice(i, 2);
  return v;
};
const scale = Number(opt('--scale') ?? 3);
const framesArg = opt('--frames');
const strip = Number(opt('--strip') ?? 0);
const startArg = opt('--start');
const only = args.filter((a) => !a.startsWith('--'));
const ids = only.length ? sceneIds.filter((id) => only.includes(id)) : sceneIds;

const palettes = ['day', 'dusk'];
let written = 0;
for (const id of ids) {
  const scene = getScene(id);
  const frames = framesArg ? framesArg.split(',').map(Number) : [0, Math.floor(scene.frames / 2)];
  for (const palette of palettes) {
    for (const frame of frames) {
      const { width, height, rgba } = renderScene(id, frame, palette);
      const big = scaleRgba(width, height, rgba, scale);
      writeFileSync(join(outDir, `${id}-${palette}-${frame}.png`), encodePng(big.width, big.height, big.rgba));
      written++;
    }
    if (strip > 0) {
      const start = Number(startArg ?? 0);
      const s = Math.min(scale, 2);
      const tiles = [];
      for (let k = 0; k < strip; k++) tiles.push(renderScene(id, start + k, palette));
      const cols = Math.min(strip, 4);
      const rows = Math.ceil(strip / cols);
      const gap = 2;
      const tw = scene.width;
      const th = scene.height;
      const W = cols * tw + (cols - 1) * gap;
      const H = rows * th + (rows - 1) * gap;
      const sheet = new Uint8Array(W * H * 4).fill(255);
      tiles.forEach((t, k) => {
        const ox = (k % cols) * (tw + gap);
        const oy = Math.floor(k / cols) * (th + gap);
        for (let y = 0; y < th; y++) {
          sheet.set(t.rgba.subarray(y * tw * 4, (y + 1) * tw * 4), ((oy + y) * W + ox) * 4);
        }
      });
      const big = scaleRgba(W, H, sheet, s);
      writeFileSync(join(outDir, `${id}-${palette}-strip-${start}.png`), encodePng(big.width, big.height, big.rgba));
      written++;
    }
  }
}
console.log(`wrote ${written} preview images to ${outDir}`);
