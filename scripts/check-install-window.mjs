#!/usr/bin/env node
// Check: the disk image's install window is what the art makes (idea 15, the install window; docs/design/install-window.md).
// Reads the Tauri config and the files; builds nothing.
//
//   - the DMG settings (window size and the two icon positions) are the constants in packages/art/src/install-window.ts
//   - the icon size is the art's 128 (Tauri's DMG tool sets that itself; the config has no key for it, so a key
//     added by mistake is refused as well)
//   - every key in the DMG settings is one that this Tauri version's config schema knows
//   - the background the DMG uses exists, is the two resolution TIFF, holds two images of 660 by 400 and 1320 by 800
//     pixels, and every pixel of each equals the matching PNG file (read with a small decoder here, so it holds on any
//     system and any macOS version); the two PNGs are exactly what the art code draws. The TIFF is made by
//     `tiffutil -cathidpicheck` (a macOS tool); its bytes are not compared, because the tool writes its own version
//     and a colour profile
//   - the volume (named after the product) and the app are called FlowShip
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { INSTALL_WINDOW, renderInstallWindow } from '../packages/art/src/install-window.ts';
import { decodePng, encodePng } from './lib/png.mjs';
import { tiffImages } from './lib/tiff.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const app = join(root, 'apps/desktop/src-tauri');
const json = (path) => JSON.parse(readFileSync(path, 'utf8'));

const problems = [];
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) problems.push(what);
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

const main = json(join(app, 'tauri.conf.json'));
const mac = json(join(app, 'tauri.macos.conf.json'));
const brand = json(join(root, 'brand.json'));
const dmg = mac.bundle?.macOS?.dmg ?? main.bundle?.macOS?.dmg ?? {};
const W = INSTALL_WINDOW;

// If the bundler's window size turns out to include the title bar (so the picture's bottom is cut off in Finder), the
// window must be taller than the art by the title bar's height: set this ONE number to that height (about 28) together
// with `bundle.macOS.dmg.windowSize.height` in tauri.macos.conf.json. The icon positions stay as they are.
const TITLE_BAR_POINTS = 0;
check(same(dmg.windowSize, { width: W.width, height: W.height + TITLE_BAR_POINTS }), `the DMG window is ${W.width} by ${W.height + TITLE_BAR_POINTS}, the art's size${TITLE_BAR_POINTS ? ` plus ${TITLE_BAR_POINTS} for the title bar` : ''}`);
check(same(dmg.appPosition, W.app), `the app icon is at (${W.app.x}, ${W.app.y}), the art's spot`);
check(same(dmg.applicationFolderPosition, W.folder), `the Applications folder is at (${W.folder.x}, ${W.folder.y}), the art's spot`);
check(W.iconSize === 128 && (dmg.iconSize === undefined || dmg.iconSize === W.iconSize), "the art is made for 128 point icons (Tauri's config has no key for the icon size: the bundler's DMG tool sets it, to be confirmed in Finder)");

// Only keys this Tauri version knows: the schema that ships with the CLI in the offline cache is the reference.
const schemaPath = join(root, 'apps/desktop/node_modules/@tauri-apps/cli/config.schema.json');
if (existsSync(schemaPath)) {
  const known = Object.keys(json(schemaPath).definitions.DmgConfig.properties);
  const unknown = Object.keys(dmg).filter((k) => !known.includes(k));
  check(unknown.length === 0, `every DMG key is known to this Tauri version (${known.join(', ')})${unknown.length ? `; unknown: ${unknown.join(', ')}` : ''}`);
} else {
  console.log('note the Tauri CLI schema is not installed here (pnpm install); the DMG keys were not compared with it');
}

// The background.
const background = dmg.background;
check(background === 'dmg/background.tiff', 'the DMG background is dmg/background.tiff, the two resolution image');
const file = join(app, background ?? 'missing');
check(existsSync(file), 'the background file exists');
if (existsSync(file)) {
  let images = [];
  try {
    images = tiffImages(readFileSync(file));
  } catch (e) {
    console.log(`     ${e.message}`);
  }
  check(same(images.map((i) => [i.width, i.height]), [[W.width, W.height], [W.width * 2, W.height * 2]]), 'the TIFF holds two images, 660 by 400 and 1320 by 800');
  [1, 2].forEach((scale, k) => {
    const name = scale === 1 ? 'background.png' : 'background@2x.png';
    const png = decodePng(readFileSync(join(app, 'dmg', name)));
    const tiff = images[k];
    check(Boolean(tiff) && tiff.width === png.width && tiff.height === png.height && Buffer.from(tiff.rgba).equals(Buffer.from(png.rgba)), `every pixel of the TIFF's ${scale === 1 ? 'first' : 'second'} image equals ${name}`);
  });
  console.log('note the TIFF is made by tiffutil -cathidpicheck (macOS) from the two PNGs; its bytes are not compared, only what it shows');
}
for (const [scale, name] of [[1, 'background.png'], [2, 'background@2x.png']]) {
  const img = renderInstallWindow(scale);
  const path = join(app, 'dmg', name);
  check(existsSync(path) && readFileSync(path).equals(Buffer.from(encodePng(img.width, img.height, img.rgba))), `dmg/${name} is exactly what the art code draws (pnpm --filter @flowship/art install-window rewrites it)`);
}

// The names.
check(main.productName === brand.name && brand.name === 'FlowShip', 'the product is called FlowShip, so the disk image volume and the app inside are FlowShip');
check(Array.isArray(main.bundle?.targets) && main.bundle.targets.includes('dmg'), 'the bundle targets include dmg');

if (problems.length) {
  console.log(`\n${problems.length} problem(s). The install window does not match the art.`);
  process.exit(1);
}
console.log('\nThe install window is wired. How it looks in Finder is for the owner to see on a Mac (docs/design/install-window.md).');
