#!/usr/bin/env node
// The FLOWSHIP PREMIUM logo sheet: three variants, light and dark, at the
// sidebar's real size (md, 1x) and at twice that size (md at 2x), drawn
// without a browser by the same code the component uses (premium.ts).
//
//   node packages/art/scripts/premium.mjs
//
// Writes packages/art/preview/premium-logo.png (gitignored, review only).
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng, scaleRgba } from '../../../scripts/lib/png.mjs';
import { drawPremiumLogo, premiumLayout } from '../src/premium.ts';
import { wordmark, WORDMARK_INK } from '../src/wordmark.ts';

const here = dirname(fileURLToPath(import.meta.url));
export const SIDEBAR_CONTENT_WIDTH = 238; // 270 px sidebar, px-3 and px-1 (apps/desktop/src/routes/main/sidebar.tsx)

const pages = { day: [245, 240, 230], dusk: [23, 21, 18] };
const variants = ['A', 'B', 'C'];

class Canvas {
  constructor(w, h, fill) {
    this.width = w;
    this.height = h;
    this.rgba = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) this.rgba.set([...fill, 255], i * 4);
  }
  rect(x, y, w, h, c) {
    for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) this.rgba.set([...c, 255], (j * this.width + i) * 4);
  }
  blit(img, x0, y0) {
    for (let y = 0; y < img.height; y++) {
      for (let x = 0; x < img.width; x++) {
        const s = (y * img.width + x) * 4;
        if (img.rgba[s + 3]) this.rgba.set(img.rgba.subarray(s, s + 4), ((y0 + y) * this.width + x0 + x) * 4);
      }
    }
  }
}

const label = (canvas, str, x, y, color) => {
  const mark = wordmark(str.toUpperCase());
  for (let j = 0; j < mark.height; j++) for (let i = 0; i < mark.width; i++) if (mark.ink[j * mark.width + i]) canvas.rect(x + i, y + j, 1, 1, color);
};

const rows = [];
for (const palette of ['day', 'dusk']) {
  for (const scale of [1, 2]) {
    for (const v of variants) {
      const img = drawPremiumLogo(v, 'md', palette);
      rows.push({ palette, scale, v, img: scale === 1 ? img : scaleRgba(img.width, img.height, img.rgba, scale) });
    }
  }
}

const PAD = 14;
const LABEL_H = 14;
const colW = Math.max(...rows.map((r) => r.img.width)) + PAD * 2;
const rowsPer = { 1: variants.length, 2: variants.length };
// Layout: left half light, right half dark; each half: a 1x block (three variants stacked) then a 2x block.
const halfW = colW;
const blockH = (scale) => variants.reduce((h, v) => h + premiumLayout(v, 'md').height * scale + LABEL_H + PAD, 0);
const H = PAD + blockH(1) + blockH(2) + PAD;
const sheet = new Canvas(halfW * 2, H, pages.day);
sheet.rect(halfW, 0, halfW, H, pages.dusk);

for (const [side, palette] of [[0, 'day'], [1, 'dusk']]) {
  const ink = WORDMARK_INK[palette].slice(1).match(/../g).map((h) => parseInt(h, 16));
  const x0 = side * halfW + PAD;
  let y = PAD;
  for (const scale of [1, 2]) {
    for (const v of variants) {
      const row = rows.find((r) => r.palette === palette && r.scale === scale && r.v === v);
      label(sheet, `${v} ${palette === 'day' ? 'light' : 'dark'} ${scale}x ${row.img.width / scale} by ${row.img.height / scale}`, x0, y, ink);
      y += LABEL_H;
      sheet.blit(row.img, x0, y);
      y += row.img.height + PAD;
    }
  }
}

const out = join(here, '..', 'preview', 'premium-logo.png');
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, encodePng(sheet.width, sheet.height, sheet.rgba));
console.log(`wrote packages/art/preview/premium-logo.png (${sheet.width} x ${sheet.height})`);
for (const v of variants) {
  const l = premiumLayout(v, 'md');
  console.log(`${v}: ${l.width} x ${l.height} px at the sidebar's size (${l.width <= SIDEBAR_CONTENT_WIDTH ? 'fits' : 'does not fit'} ${SIDEBAR_CONTENT_WIDTH} px)`);
}
