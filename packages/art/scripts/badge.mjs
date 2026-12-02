#!/usr/bin/env node
// LogoBadge renders, drawn without a browser by the same code the component
// uses (badge.ts): the plate, the name in capitals from the wordmark's pixel
// alphabet, and the ship from logo.ts, all at one image pixel per CSS pixel.
//
// Review (gitignored): packages/art/preview/badge-<size>-<palette>.png, enlarged on the page color.
// Committed:
//   docs/images/logo-badge-lg-light@2x.png   lg, day, 2x
//   docs/images/logo-badge-lg-dark@2x.png    lg, dusk, 2x
//   docs/images/logo-badge-md-light@2x.png   md, day, 2x
//   docs/images/logo-badge-md-dark@2x.png    md, dusk, 2x
//   apps/site/public/logo-badge.png          lg, day, 1x
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import brand from '../../../brand.json' with { type: 'json' };
import { encodePng, scaleRgba } from '../../../scripts/lib/png.mjs';
import { drawBadge } from '../src/badge.ts';
import { wordmarkText } from '../src/wordmark.ts';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..', '..');

/** The badge at 1x (one image pixel per CSS pixel), with a transparent ground. */
export function renderBadge(size, palette, frame = 0) {
  const { width, height, rgba } = drawBadge(size, palette, wordmarkText(brand.name), frame);
  return { width, height, rgba };
}

const write = (path, { width, height, rgba }) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, encodePng(width, height, rgba));
};
const onPage = (img, bg, pad) => {
  const W = img.width + pad * 2;
  const H = img.height + pad * 2;
  const out = new Uint8Array(W * H * 4);
  for (let i = 0; i < W * H; i++) out.set([...bg, 255], i * 4);
  for (let y = 0; y < img.height; y++) {
    for (let x = 0; x < img.width; x++) {
      const i = (y * img.width + x) * 4;
      if (img.rgba[i + 3]) out.set(img.rgba.subarray(i, i + 4), ((y + pad) * W + x + pad) * 4);
    }
  }
  return { width: W, height: H, rgba: out };
};

if (process.argv[1]?.endsWith('badge.mjs')) {
  const pages = { day: [245, 240, 230], dusk: [23, 21, 18] };
  for (const size of ['md', 'lg']) {
    for (const palette of ['day', 'dusk']) {
      const img = onPage(renderBadge(size, palette), pages[palette], 12);
      write(join(here, '..', 'preview', `badge-${size}-${palette}.png`), scaleRgba(img.width, img.height, img.rgba, 2));
    }
  }
  const x2 = (size, palette) => {
    const img = renderBadge(size, palette);
    return scaleRgba(img.width, img.height, img.rgba, 2);
  };
  const out = [
    [join(repo, 'docs/images/logo-badge-lg-light@2x.png'), x2('lg', 'day')],
    [join(repo, 'docs/images/logo-badge-lg-dark@2x.png'), x2('lg', 'dusk')],
    [join(repo, 'docs/images/logo-badge-md-light@2x.png'), x2('md', 'day')],
    [join(repo, 'docs/images/logo-badge-md-dark@2x.png'), x2('md', 'dusk')],
    [join(repo, 'apps/site/public/logo-badge.png'), renderBadge('lg', 'day')],
  ];
  for (const [path, img] of out) write(path, img);
  const md = renderBadge('md', 'day');
  const lg = renderBadge('lg', 'day');
  console.log(`badge md ${md.width} x ${md.height}, lg ${lg.width} x ${lg.height} (CSS px)`);
  console.log(out.map(([p]) => `  ${p}`).join('\n'));
}
