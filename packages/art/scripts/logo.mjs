#!/usr/bin/env node
// Logo renders, all with transparent backgrounds.
//
// Review images (gitignored), in packages/art/preview/:
//   logo-<size>-<palette>@<k>x.png   each size, enlarged for review
//   logo-sheet.png                   every size at 1x, 2x and 4x on paper and on night
//   logo-<size>-loop.png             the 12 animation frames on paper
//
// Commit-ready files for the docs and the site (every size is one of the two
// drawings at a whole-number scale, so the files below are pixel-exact):
//   docs/images/logo-icon-96@4x.png    the icon logo (the ship alone), 96 px, day, at 4x
//   docs/images/logo-icon-96-dusk@4x.png  the same at dusk
//   docs/images/logo-96@4x.png         the 96 px logo (32 px drawing at 3x), day, at 4x (384 px)
//   docs/images/logo-96-dusk@4x.png    the same at dusk
//   docs/images/logo-64@4x.png         the 64 px logo (32 px drawing at 2x), day, at 4x (256 px)
//   docs/images/logo-64-dusk@4x.png    the same at dusk
//   apps/site/public/logo-32.png       the 32 px logo (16 px drawing at 2x), day, 1x
//   apps/site/public/favicon-logo.png  the favicon: the 32 px logo, day (a browser
//                                      halving it gets the 16 px drawing exactly)
//   apps/desktop/public/favicon-logo.png  a copy of the site one
//   plugins/flowship/icon.png          the Claude Code plugin icon: the 64 px logo at 8x (512 px)
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng, scaleRgba } from '../../../scripts/lib/png.mjs';
import { LOGO_FRAMES, LOGO_SIZES, renderLogo } from '../src/logo.ts';

const here = dirname(fileURLToPath(import.meta.url));
const pkg = join(here, '..');
const repo = join(pkg, '..', '..');
const preview = join(pkg, 'preview');

const write = (path, width, height, rgba) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, encodePng(width, height, rgba));
};
const scaled = (size, frame, palette, k) => {
  const { width, height, rgba } = renderLogo(size, frame, palette);
  return scaleRgba(width, height, rgba, k);
};

// review: each size enlarged
const reviewScale = { 16: 16, 32: 8, 64: 4, 96: 4 };
for (const size of LOGO_SIZES) {
  for (const palette of ['day', 'dusk']) {
    const k = reviewScale[size];
    const img = scaled(size, 0, palette, k);
    write(join(preview, `logo-${size}-${palette}@${k}x.png`), img.width, img.height, img.rgba);
  }
}

// review: a sheet of every size at 1x, 2x, 4x on the two page colors
{
  const pages = { day: [245, 240, 230], dusk: [23, 21, 18] };
  const pad = 8;
  const cells = [];
  for (const size of LOGO_SIZES) for (const k of [1, 2, 4]) cells.push({ size, k });
  const rowW = cells.reduce((w, c) => w + c.size * c.k + pad, pad);
  const rowH = 96 * 4 + pad * 2;
  const W = rowW;
  const H = rowH * 2;
  const sheet = new Uint8Array(W * H * 4);
  Object.entries(pages).forEach(([palette, bg], r) => {
    for (let y = r * rowH; y < (r + 1) * rowH; y++) for (let x = 0; x < W; x++) sheet.set([...bg, 255], (y * W + x) * 4);
    let ox = pad;
    for (const { size, k } of cells) {
      const img = scaled(size, 0, palette, k);
      const oy = r * rowH + rowH - pad - img.height;
      for (let y = 0; y < img.height; y++) {
        for (let x = 0; x < img.width; x++) {
          const i = (y * img.width + x) * 4;
          if (img.rgba[i + 3]) sheet.set(img.rgba.subarray(i, i + 4), ((oy + y) * W + ox + x) * 4);
        }
      }
      ox += img.width + pad;
    }
  });
  write(join(preview, 'logo-sheet.png'), W, H, sheet);
}

// review: the animation loop, frame by frame
for (const size of LOGO_SIZES) {
  const k = reviewScale[size] / 2;
  const gap = 2;
  const W = LOGO_FRAMES * (size + gap) - gap;
  const strip = new Uint8Array(W * size * 4);
  for (let i = 0; i < W * size; i++) strip.set([245, 240, 230, 255], i * 4);
  for (let f = 0; f < LOGO_FRAMES; f++) {
    const { rgba } = renderLogo(size, f, 'day');
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const i = (y * size + x) * 4;
        if (rgba[i + 3]) strip.set(rgba.subarray(i, i + 4), (y * W + f * (size + gap) + x) * 4);
      }
    }
  }
  const big = scaleRgba(W, size, strip, k);
  write(join(preview, `logo-${size}-loop.png`), big.width, big.height, big.rgba);
}

// commit-ready files
const out = [
  [join(repo, 'docs/images/logo-icon-96@4x.png'), scaled(96, 0, 'day', 4)],
  [join(repo, 'docs/images/logo-icon-96-dusk@4x.png'), scaled(96, 0, 'dusk', 4)],
  [join(repo, 'docs/images/logo-96@4x.png'), scaled(96, 0, 'day', 4)],
  [join(repo, 'docs/images/logo-96-dusk@4x.png'), scaled(96, 0, 'dusk', 4)],
  [join(repo, 'docs/images/logo-64@4x.png'), scaled(64, 0, 'day', 4)],
  [join(repo, 'docs/images/logo-64-dusk@4x.png'), scaled(64, 0, 'dusk', 4)],
  [join(repo, 'apps/site/public/logo-32.png'), scaled(32, 0, 'day', 1)],
  [join(repo, 'apps/site/public/favicon-logo.png'), scaled(32, 0, 'day', 1)],
  [join(repo, 'apps/desktop/public/favicon-logo.png'), scaled(32, 0, 'day', 1)],
  // The Claude Code plugin's directory icon: the 64 px logo at 8x (512 px).
  [join(repo, 'plugins/flowship/icon.png'), scaled(64, 0, 'day', 8)],
];
for (const [path, img] of out) write(path, img.width, img.height, img.rgba);
console.log(`wrote logo previews to ${preview} and:\n${out.map(([p]) => `  ${p}`).join('\n')}`);
