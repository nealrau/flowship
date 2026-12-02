#!/usr/bin/env node
// Builds FlowShip's raster brand assets from the hand-drawn pixel grids.
//
//   node packages/ui/scripts/build-icons.mjs
//
// Sources (packages/ui/src/icons):
//   app-icon.ts  32 x 32 app icon and 16 x 16 favicon, indexed palette
//   tray.ts      18 x 18 menu bar template icons
//
// Outputs:
//   apps/desktop/src-tauri/icons/source/app-icon-1024.png  1024, macOS inset
//   apps/desktop/src-tauri/icons/icon.png                  512, macOS inset
//   apps/desktop/src-tauri/icons/128x128@2x.png            256
//   apps/desktop/src-tauri/icons/128x128.png               128
//   apps/desktop/src-tauri/icons/32x32.png                 32, full bleed
//   apps/desktop/src-tauri/icons/tray/tray-<state>.png     18, template
//   apps/desktop/src-tauri/icons/tray/tray-<state>@2x.png  36, template
//   apps/site/public/favicon.svg                           crisp 16 grid
//   apps/site/public/favicon-32.png                        favicon at 2x
//
// Every raster is a nearest-neighbour scale by a whole number, so pixels stay
// square and sharp. Node built-ins only.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng } from '../../../scripts/lib/png.mjs';
import { appIcon, appIconPalette, favicon } from '../src/icons/app-icon.ts';
import { tray, trayStates } from '../src/icons/tray.ts';
import { gridPath } from '../src/icons/paths.ts';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..', '..');
const tauriIcons = join(root, 'apps', 'desktop', 'src-tauri', 'icons');
const sitePublic = join(root, 'apps', 'site', 'public');

const rgba = (hex) => [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16), 255];

/** Paint a character grid into a transparent canvas: whole-number scale, integer offset. */
function rasterize(grid, colorOf, canvas, scale, offset = 0) {
  const { width, pixels } = canvas;
  grid.forEach((row, gy) => {
    [...row].forEach((ch, gx) => {
      const color = colorOf(ch);
      if (!color) return;
      for (let y = 0; y < scale; y++) {
        for (let x = 0; x < scale; x++) {
          pixels.set(color, ((offset + gy * scale + y) * width + offset + gx * scale + x) * 4);
        }
      }
    });
  });
}

function canvas(size) {
  return { width: size, height: size, pixels: new Uint8Array(size * size * 4) };
}

const written = [];
function write(path, data) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, data);
  written.push(`${relative(root, path)} (${data.length} bytes)`);
}

const paletteColor = (ch) => (appIconPalette[ch] ? rgba(appIconPalette[ch]) : null);

// --- app icon ----------------------------------------------------------------
// macOS app icons sit on a 1024 canvas with the tile at about 824 px, centred,
// and a transparent margin for the system shadow. 824 / 32 is not a whole
// number, so the art uses the closest whole scale (26 -> 832 px tile) and
// smaller sizes use the closest whole scale that keeps the same feel.
const APP_SIZES = [
  { file: join(tauriIcons, 'source', 'app-icon-1024.png'), size: 1024, scale: 26 }, // 832 tile, 81%
  { file: join(tauriIcons, 'icon.png'), size: 512, scale: 13 }, // 416 tile, 81%
  { file: join(tauriIcons, '128x128@2x.png'), size: 256, scale: 6 }, // 192 tile, 75%
  { file: join(tauriIcons, '128x128.png'), size: 128, scale: 3 }, // 96 tile, 75%
  { file: join(tauriIcons, '32x32.png'), size: 32, scale: 1 }, // full bleed, 1:1
];
const ART = appIcon.length;
for (const { file, size, scale } of APP_SIZES) {
  const c = canvas(size);
  const offset = (size - ART * scale) / 2;
  if (!Number.isInteger(offset)) throw new Error(`${file}: tile does not centre on whole pixels`);
  rasterize(appIcon, paletteColor, c, scale, offset);
  write(file, encodePng(size, size, c.pixels));
}

// --- menu bar template icons --------------------------------------------------
// Template images are black plus alpha only; macOS supplies the color.
const BLACK = [0, 0, 0, 255];
for (const state of trayStates) {
  const grid = tray[state];
  for (const [suffix, scale] of [['', 1], ['@2x', 2]]) {
    const size = grid.length * scale;
    const c = canvas(size);
    rasterize(grid, (ch) => (ch === '1' ? BLACK : null), c, scale);
    write(join(tauriIcons, 'tray', `tray-${state}${suffix}.png`), encodePng(size, size, c.pixels));
  }
}

// --- site favicon -----------------------------------------------------------------
// One <path> per palette color, built from merged pixel runs.
const paths = Object.entries(appIconPalette)
  .filter(([, hex]) => hex)
  .map(([key, hex]) => [hex, gridPath(favicon, key)])
  .filter(([, d]) => d)
  .map(([hex, d]) => `  <path fill="${hex}" d="${d}"/>`);
const svg = [
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16" shape-rendering="crispEdges">',
  '  <title>FlowShip</title>',
  ...paths,
  '</svg>',
  '',
].join('\n');
write(join(sitePublic, 'favicon.svg'), Buffer.from(svg));

const fav = canvas(32);
rasterize(favicon, paletteColor, fav, 2);
write(join(sitePublic, 'favicon-32.png'), encodePng(32, 32, fav.pixels));

console.log(`wrote ${written.length} files:\n  ${written.join('\n  ')}`);
