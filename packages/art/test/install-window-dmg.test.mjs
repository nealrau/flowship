// node --test test/
// The disk image's background file (docs/design/install-window.md): the two resolution TIFF holds both sizes, and the
// disk image settings in the Tauri config are the art's constants (scripts/check-install-window.mjs, which also
// runs in `pnpm check`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { decodePng } from '../../../scripts/lib/png.mjs';
import { tiffImages, tiffSizes } from '../../../scripts/lib/tiff.mjs';
import { INSTALL_WINDOW } from '../src/install-window.ts';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..', '..');
const dmg = join(root, 'apps', 'desktop', 'src-tauri', 'dmg');

test('the background TIFF holds the 1x and the 2x image', () => {
  const sizes = tiffSizes(readFileSync(join(dmg, 'background.tiff')));
  assert.deepEqual(sizes, [[INSTALL_WINDOW.width, INSTALL_WINDOW.height], [INSTALL_WINDOW.width * 2, INSTALL_WINDOW.height * 2]]);
});

test('every pixel of the TIFF equals the PNG it was made from, and a changed pixel is noticed', () => {
  const images = tiffImages(readFileSync(join(dmg, 'background.tiff')));
  assert.equal(images.length, 2);
  for (const [k, name] of [[0, 'background.png'], [1, 'background@2x.png']]) {
    const png = decodePng(readFileSync(join(dmg, name)));
    assert.deepEqual([images[k].width, images[k].height], [png.width, png.height]);
    assert.ok(Buffer.from(images[k].rgba).equals(Buffer.from(png.rgba)), `${name} and the TIFF show the same picture`);
    const changed = Buffer.from(png.rgba);
    changed[(png.height >> 1) * png.width * 4 + 8] ^= 1;
    assert.ok(!Buffer.from(images[k].rgba).equals(changed), 'one changed pixel makes them differ');
  }
});

test('a file that is not a TIFF, or has no second image, is told apart', () => {
  assert.throws(() => tiffSizes(Buffer.from('this is a png, not a tiff')));
  const whole = readFileSync(join(dmg, 'background.tiff'));
  // The same file with its first directory's "next image" pointer cut: one image left.
  const cut = Buffer.from(whole);
  const little = cut.toString('ascii', 0, 2) === 'II';
  const first = little ? cut.readUInt32LE(4) : cut.readUInt32BE(4);
  const count = little ? cut.readUInt16LE(first) : cut.readUInt16BE(first);
  if (little) cut.writeUInt32LE(0, first + 2 + count * 12);
  else cut.writeUInt32BE(0, first + 2 + count * 12);
  assert.deepEqual(tiffSizes(cut), [[INSTALL_WINDOW.width, INSTALL_WINDOW.height]]);
});

test('the Tauri config, the files and the art agree (scripts/check-install-window.mjs)', () => {
  const out = execFileSync('node', [join(root, 'scripts', 'check-install-window.mjs')], { encoding: 'utf8' });
  assert.match(out, /The install window is wired/);
});
