#!/usr/bin/env node
// The install window: the background of the Mac disk image (docs/design/install-window.md).
//
//   node packages/art/scripts/install-window.mjs
//
// Writes, from the code in packages/art/src/install-window.ts:
//   apps/desktop/src-tauri/dmg/background.png     660 by 400
//   apps/desktop/src-tauri/dmg/background@2x.png  1320 by 800, the same art at twice the size
//   apps/desktop/src-tauri/dmg/background.tiff    both of them in one two resolution image (macOS only: it needs
//                                                 `tiffutil`); the disk image points at this file, so Finder draws the
//                                                 sharp one on a Retina screen
//   packages/art/preview/install-window.png       review sheet with stand-ins for Finder's icons and names
//                                                 (gitignored)
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng } from '../../../scripts/lib/png.mjs';
import { INSTALL_WINDOW, iconArea, nameArea, renderInstallWindow } from '../src/install-window.ts';
import { wordmark } from '../src/wordmark.ts';

const here = dirname(fileURLToPath(import.meta.url));
const dmgDir = join(here, '..', '..', '..', 'apps', 'desktop', 'src-tauri', 'dmg');

mkdirSync(dmgDir, { recursive: true });
for (const [scale, file] of [[1, 'background.png'], [2, 'background@2x.png']]) {
  const img = renderInstallWindow(scale);
  writeFileSync(join(dmgDir, file), encodePng(img.width, img.height, img.rgba));
  console.log(`wrote apps/desktop/src-tauri/dmg/${file} (${img.width} x ${img.height})`);
}

// ---- The two resolution image the disk image uses. `tiffutil` is a macOS tool; on another system the committed file stays.
if (process.platform === 'darwin') {
  execFileSync('tiffutil', ['-cathidpicheck', 'background.png', 'background@2x.png', '-out', 'background.tiff'], { cwd: dmgDir, stdio: 'ignore' });
  console.log('wrote apps/desktop/src-tauri/dmg/background.tiff (660 x 400 and 1320 x 800 in one file)');
} else if (existsSync(join(dmgDir, 'background.tiff'))) {
  console.log('background.tiff not rebuilt (tiffutil is a macOS tool); the committed file stays');
} else {
  throw new Error('background.tiff is missing and tiffutil needs a Mac: run this script on a Mac');
}

// ---- The review sheet: the window as a person sees it, with stand-ins for what Finder draws.
class Canvas {
  constructor(w, h, fill) {
    this.width = w;
    this.height = h;
    this.rgba = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) this.rgba.set([...fill, 255], i * 4);
  }
  rect(x, y, w, h, c) {
    for (let j = Math.max(0, y); j < Math.min(this.height, y + h); j++) for (let i = Math.max(0, x); i < Math.min(this.width, x + w); i++) this.rgba.set([...c, 255], (j * this.width + i) * 4);
  }
  blit(img, x0, y0) {
    for (let y = 0; y < img.height; y++) this.rgba.set(img.rgba.subarray(y * img.width * 4, (y + 1) * img.width * 4), ((y0 + y) * this.width + x0) * 4);
  }
  text(str, cx, y, k, c) {
    const m = wordmark(str.toUpperCase());
    const x0 = Math.round(cx - (m.width * k) / 2);
    for (let j = 0; j < m.height; j++) for (let i = 0; i < m.width; i++) if (m.ink[j * m.width + i]) this.rect(x0 + i * k, y + j * k, k, k, c);
  }
}

/** One window at `scale`, with a stand-in icon, a stand-in name and the system's text color. */
function windowShot(scale, textColor) {
  const img = renderInstallWindow(scale);
  const c = new Canvas(img.width, img.height, [0, 0, 0]);
  c.blit(img, 0, 0);
  for (const [which, label, tile] of [['app', 'FLOWSHIP', [0, 0, 0]], ['folder', 'APPLICATIONS', [90, 120, 170]]]) {
    const a = iconArea(which);
    // A square the size of the icon, with a lighter inner square so its edge reads against the page.
    c.rect(a.x * scale, a.y * scale, a.width * scale, a.height * scale, tile.every((v) => v === 0) ? [0, 0, 0] : [150, 150, 150]);
    c.rect((a.x + 16) * scale, (a.y + 16) * scale, (a.width - 32) * scale, (a.height - 32) * scale, [200, 200, 200]);
    const n = nameArea(which);
    // The name: 2 points per letter pixel (14 points tall), centered, 6 points under the icon.
    c.text(label, (n.x + n.width / 2) * scale, (n.y + 8) * scale, 2 * scale, textColor);
  }
  return c;
}

const PAD = 24;
const cell = (scale) => INSTALL_WINDOW.width * scale;
// Left column: 1x with black names, 1x with white names. Right column: 2x with black names, 2x with white names.
const colH = INSTALL_WINDOW.height * 2 * 2 + PAD;
const sheet = new Canvas(PAD * 3 + cell(1) + cell(2), PAD * 2 + colH, [48, 48, 48]);
const shots = [
  [windowShot(1, [0, 0, 0]), PAD, PAD, 'black names, 1x'],
  [windowShot(1, [255, 255, 255]), PAD, PAD + INSTALL_WINDOW.height + PAD, 'white names, 1x'],
  [windowShot(2, [0, 0, 0]), PAD * 2 + cell(1), PAD, 'black names, 2x'],
  [windowShot(2, [255, 255, 255]), PAD * 2 + cell(1), PAD + INSTALL_WINDOW.height * 2 + PAD, 'white names, 2x'],
];
for (const [shot, x, y] of shots) sheet.blit(shot, x, y);
const out = join(here, '..', 'preview', 'install-window.png');
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, encodePng(sheet.width, sheet.height, sheet.rgba));
console.log(`wrote packages/art/preview/install-window.png (${sheet.width} x ${sheet.height})`);
