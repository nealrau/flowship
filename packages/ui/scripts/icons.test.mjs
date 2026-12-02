// Structural checks for the pixel icon sources.
//
//   node --test packages/ui/scripts/icons.test.mjs
//
// Node built-ins only. Node strips the TypeScript types when it loads the
// .ts sources, so the grids are tested exactly as the app ships them.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { icons, iconNames } from '../src/icons/icons.ts';
import { tray, trayStates } from '../src/icons/tray.ts';
import { appIcon, appIconPalette, favicon } from '../src/icons/app-icon.ts';

const REQUIRED = [
  'mic', 'mic-off', 'mic-live', 'stop', 'cancel', 'check', 'warning', 'info', 'error',
  'keyboard', 'fn-key', 'escape-key', 'command-key', 'globe', 'settings', 'sliders', 'history',
  'dictionary', 'snippet', 'style', 'scribe', 'agent', 'code', 'folder', 'folder-open', 'file',
  'file-diff', 'play', 'pause', 'search', 'copy', 'clipboard', 'trash', 'undo', 'redo',
  'external', 'download', 'upload', 'arrow-up', 'arrow-down', 'arrow-left', 'arrow-right',
  'chevron-up', 'chevron-down', 'chevron-left', 'chevron-right', 'plus', 'minus', 'menu',
  'close', 'sun', 'moon', 'laptop', 'lock', 'shield', 'key', 'eye', 'eye-off', 'offline',
  'chip', 'bolt', 'language', 'user', 'mail', 'app-window', 'link', 'refresh', 'power',
  'sound-on', 'sound-off', 'bell', 'pin', 'ship', 'branch', 'terminal', 'polish', 'calendar',
  'shopping-bag', 'browser', 'shell', 'shortcut',
  // Requested later by the user: the repository link on the site and in About.
  'github',
];

const cells = (grid) => grid.flatMap((row, y) => [...row].map((ch, x) => ({ x, y, ch })));
const silhouette = (grid) => grid.map((row) => row.replace(/[12]/g, '#')).join('\n');

test('every icon is exactly 16 rows of 16 characters drawn from ".", "1", "2"', () => {
  for (const name of iconNames) {
    const grid = icons[name];
    assert.equal(grid.length, 16, `${name}: expected 16 rows, got ${grid.length}`);
    grid.forEach((row, y) => {
      assert.equal(row.length, 16, `${name} row ${y}: expected 16 chars, got ${row.length}`);
      assert.match(row, /^[.12]{16}$/, `${name} row ${y}: only ".", "1", "2" are allowed`);
    });
  }
});

test('every icon keeps the 1 px padding ring empty (live area is 14 x 14)', () => {
  for (const name of iconNames) {
    for (const { x, y, ch } of cells(icons[name])) {
      if (x === 0 || y === 0 || x === 15 || y === 15) {
        assert.equal(ch, '.', `${name}: pixel at x ${x}, y ${y} breaks the padding`);
      }
    }
  }
});

test('every icon draws at least one pixel', () => {
  for (const name of iconNames) {
    const tones = new Set(cells(icons[name]).map((c) => c.ch));
    assert.ok(tones.has('1') || tones.has('2'), `${name}: empty grid`);
  }
});

test('icon names are kebab-case and every required icon exists', () => {
  for (const name of iconNames) assert.match(name, /^[a-z0-9]+(-[a-z0-9]+)*$/, `${name}: not kebab-case`);
  const missing = REQUIRED.filter((n) => !iconNames.includes(n));
  assert.deepEqual(missing, [], `missing icons: ${missing.join(', ')}`);
});

test('no two icons share a silhouette', () => {
  const seen = new Map();
  for (const name of iconNames) {
    const key = silhouette(icons[name]);
    assert.ok(!seen.has(key), `${name} has the same shape as ${seen.get(key)}`);
    seen.set(key, name);
  }
});

test('the three mode marks differ in shape, not only in name', () => {
  const marks = ['scribe', 'agent', 'code'].map((n) => new Set(cells(icons[n]).filter((c) => c.ch !== '.').map((c) => `${c.x},${c.y}`)));
  for (let i = 0; i < marks.length; i++) {
    for (let j = i + 1; j < marks.length; j++) {
      const a = marks[i], b = marks[j];
      const shared = [...a].filter((p) => b.has(p)).length;
      const union = new Set([...a, ...b]).size;
      assert.ok(shared / union < 0.35, `mode marks ${i} and ${j} overlap ${Math.round((100 * shared) / union)}%`);
    }
  }
});

test('menu bar icons are 18 x 18 template grids and states differ in shape', () => {
  assert.deepEqual([...trayStates].sort(), ['idle', 'listening']);
  for (const state of trayStates) {
    const grid = tray[state];
    assert.equal(grid.length, 18, `${state}: expected 18 rows`);
    grid.forEach((row, y) => assert.match(row, /^[.1]{18}$/, `${state} row ${y}: 18 chars of "." or "1"`));
  }
  const diff = cells(tray.idle).filter((c, i) => c.ch !== cells(tray.listening)[i].ch).length;
  assert.ok(diff >= 12, `idle and listening differ by only ${diff} pixels`);
});

test('app icon is 32 x 32 and favicon is 16 x 16, both using only palette keys', () => {
  const keys = Object.keys(appIconPalette).map((k) => k.replace(/[.*+?^${}()|[\]\\-]/g, '\\$&')).join('');
  const valid = (n) => new RegExp(`^[${keys}]{${n}}$`);
  assert.equal(appIcon.length, 32);
  appIcon.forEach((row, y) => assert.match(row, valid(32), `app icon row ${y}`));
  assert.equal(favicon.length, 16);
  favicon.forEach((row, y) => assert.match(row, valid(16), `favicon row ${y}`));
  for (const [k, v] of Object.entries(appIconPalette)) {
    assert.equal(k.length, 1, `palette key "${k}" must be one character`);
    if (v !== null) assert.match(v, /^#[0-9A-F]{6}$/, `palette ${k}: ${v}`);
  }
  const used = new Set([...appIcon.join(''), ...favicon.join('')]);
  const colors = [...used].filter((k) => appIconPalette[k]);
  assert.ok(colors.length <= 11, `app icon uses ${colors.length} colors, keep it to 7 brand colors plus 4 shades`);
});

// --- rendering and built assets ------------------------------------------------
import { readFileSync, existsSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gridRects, gridPath } from '../src/icons/paths.ts';

test('merged path rectangles cover every pixel of each tone exactly once', () => {
  for (const name of iconNames) {
    for (const tone of ['1', '2']) {
      const covered = new Map();
      for (const { x, y, w, h } of gridRects(icons[name], tone)) {
        for (let yy = y; yy < y + h; yy++) for (let xx = x; xx < x + w; xx++) {
          const key = `${xx},${yy}`;
          assert.ok(!covered.has(key), `${name} tone ${tone}: pixel ${key} covered twice`);
          covered.set(key, true);
        }
      }
      const expected = cells(icons[name]).filter((c) => c.ch === tone).map((c) => `${c.x},${c.y}`);
      assert.deepEqual([...covered.keys()].sort(), expected.sort(), `${name} tone ${tone}: coverage differs from the grid`);
    }
  }
  // Identical runs on consecutive rows grow into one taller rectangle.
  assert.equal(gridPath(['11.', '11.', '.1.'], '1'), 'M0 0h2v2h-2zM1 2h1v1h-1z');
});

const repo = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..');
const tauri = join(repo, 'apps', 'desktop', 'src-tauri', 'icons');

// Minimal reader for the 8-bit RGBA, filter-0 PNGs that scripts/lib/png.mjs writes.
function readPng(path) {
  const buf = readFileSync(path);
  let pos = 8;
  let width = 0, height = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.toString('ascii', pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      assert.equal(data[8], 8, `${path}: bit depth`);
      assert.equal(data[9], 6, `${path}: color type RGBA`);
    }
    if (type === 'IDAT') idat.push(data);
    pos += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    assert.equal(raw[y * (width * 4 + 1)], 0, `${path}: unexpected filter type`);
    rgba.set(raw.subarray(y * (width * 4 + 1) + 1, (y + 1) * (width * 4 + 1)), y * width * 4);
  }
  const at = (x, y) => [...rgba.subarray((y * width + x) * 4, (y * width + x) * 4 + 4)];
  return { width, height, rgba, at };
}

const BUILT = [
  [join(tauri, 'source', 'app-icon-1024.png'), 1024],
  [join(tauri, 'icon.png'), 512],
  [join(tauri, '128x128@2x.png'), 256],
  [join(tauri, '128x128.png'), 128],
  [join(tauri, '32x32.png'), 32],
  ...trayStates.flatMap((s) => [[join(tauri, 'tray', `tray-${s}.png`), 18], [join(tauri, 'tray', `tray-${s}@2x.png`), 36]]),
  [join(repo, 'apps', 'site', 'public', 'favicon-32.png'), 32],
];

test('built PNGs exist at their documented sizes (run build-icons.mjs first)', () => {
  for (const [path, size] of BUILT) {
    assert.ok(existsSync(path), `${path} is missing: run node packages/ui/scripts/build-icons.mjs`);
    const png = readPng(path);
    assert.deepEqual([png.width, png.height], [size, size], path);
  }
});

test('menu bar PNGs are template images: opaque black or fully transparent', () => {
  for (const [path] of BUILT.filter(([p]) => p.includes(`${join('icons', 'tray')}`))) {
    const { rgba } = readPng(path);
    for (let i = 0; i < rgba.length; i += 4) {
      const px = [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
      assert.ok(px[3] === 0 || (px[0] === 0 && px[1] === 0 && px[2] === 0 && px[3] === 255), `${path}: pixel ${i / 4} is ${px}`);
    }
  }
});

test('the 1024 source matches the 32 px art at 26x with a transparent macOS margin', () => {
  const png = readPng(join(tauri, 'source', 'app-icon-1024.png'));
  const hex = (h) => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16), 255];
  for (let gy = 0; gy < 32; gy++) {
    for (let gx = 0; gx < 32; gx++) {
      const key = appIcon[gy][gx];
      const want = appIconPalette[key] ? hex(appIconPalette[key]) : [0, 0, 0, 0];
      const got = png.at(96 + gx * 26 + 13, 96 + gy * 26 + 13);
      assert.deepEqual(got[3] === 0 ? [0, 0, 0, 0] : got, want, `art pixel ${gx},${gy}`);
    }
  }
  for (const [x, y] of [[0, 0], [95, 512], [512, 95], [928, 512], [512, 928], [1023, 1023]]) assert.equal(png.at(x, y)[3], 0, `margin ${x},${y} should be transparent`);
});

test('favicon.svg is a crisp 16 px grid', () => {
  const svg = readFileSync(join(repo, 'apps', 'site', 'public', 'favicon.svg'), 'utf8');
  assert.match(svg, /viewBox="0 0 16 16"/);
  assert.match(svg, /shape-rendering="crispEdges"/);
  assert.doesNotMatch(svg, /<image|href=|<script/i, 'favicon must be pure vector paths');
});
