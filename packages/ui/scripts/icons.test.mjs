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
import { APP_ICON_PLATES, APP_ICON_SIZES, appIconFootprint, appIconPlate } from '../src/icons/app-icon.ts';
import {
  appIconLayout, renderAppIcon, logoDrawing, ICNS_ENTRIES, ICNS_PNG_SIZES, ICO_SIZES, icnsUnrle, PLATE_ROLE_COLORS,
} from './app-icon-raster.mjs';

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

// --- app icon ---------------------------------------------------------------------
test('every app icon size from 16 to 1024 lands on whole pixels', () => {
  assert.deepEqual(APP_ICON_SIZES.map((s) => s.size), [16, 24, 32, 48, 64, 128, 256, 512, 1024]);
  for (const { size, art, scale } of APP_ICON_SIZES) {
    assert.ok(Number.isInteger(scale) && scale >= 1, `${size}: scale ${scale}`);
    const layout = appIconLayout(size); // throws if any offset is fractional
    if (art === 'bare') continue;
    const footprint = appIconFootprint(APP_ICON_PLATES[art]) * scale;
    assert.ok(footprint <= size, `${size}: plate ${footprint} px overflows the canvas`);
    assert.equal(layout.plateOffset * 2 + footprint, size, `${size}: plate is centred`);
  }
});

test('the large plate follows the macOS icon grid', () => {
  const plate = APP_ICON_PLATES.large;
  const body = (plate.face + plate.depth) * plate.unit * 16; // face and extrusion at 1024
  assert.ok(Math.abs(body - 824) <= 16, `body ${body} px should be about the template's 824 px`);
  const { plateOffset } = appIconLayout(1024);
  assert.ok(plateOffset >= 64, `margin ${plateOffset} px leaves room for the system shadow`);
});

test('plates are closed: every face pixel is walled in by the border or the slab', () => {
  for (const [name, plate] of Object.entries(APP_ICON_PLATES)) {
    const rows = appIconPlate(plate);
    const at = (x, y) => rows[y]?.[x] ?? '.';
    rows.forEach((row, y) => [...row].forEach((role, x) => {
      if (!'fhd'.includes(role)) return;
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) assert.notEqual(at(x + dx, y + dy), '.', `${name}: face pixel ${x},${y} touches the outside`);
    }));
    assert.ok(rows.join('').includes('x') === plate.shadow > 0, `${name}: shadow drawn only when asked for`);
  }
});

test('the app icon is greys only, with no anti-aliasing', () => {
  for (const { size } of APP_ICON_SIZES) {
    const px = renderAppIcon(size);
    for (let i = 0; i < px.length; i += 4) {
      assert.ok(px[i + 3] === 0 || px[i + 3] === 255, `${size}: pixel ${i / 4} is half transparent`);
      if (px[i + 3]) assert.ok(px[i] === px[i + 1] && px[i + 1] === px[i + 2], `${size}: pixel ${i / 4} is not a neutral grey`);
    }
  }
  for (const hex of Object.values(PLATE_ROLE_COLORS)) assert.match(hex, /^#([0-9A-F]{2})\1\1$/i, `${hex} is not neutral`);
});

test('the ship on the app icon is the logo, pixel for pixel, at a whole-number scale', () => {
  for (const size of [16, 32, 48, 64, 1024]) {
    const { ship } = appIconLayout(size);
    const art = logoDrawing(ship.drawing);
    const px = renderAppIcon(size);
    for (let y = 0; y < ship.drawing; y++) {
      for (let x = 0; x < ship.drawing; x++) {
        const s = (y * ship.drawing + x) * 4;
        if (!art[s + 3]) continue;
        for (const [dx, dy] of [[0, 0], [ship.scale - 1, ship.scale - 1]]) {
          const o = ((ship.y + y * ship.scale + dy) * size + ship.x + x * ship.scale + dx) * 4;
          assert.deepEqual([...px.subarray(o, o + 4)], [...art.subarray(s, s + 4)], `${size}: logo pixel ${x},${y}`);
        }
      }
    }
  }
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
function readPng(source) {
  const path = typeof source === 'string' ? source : 'buffer';
  const buf = typeof source === 'string' ? readFileSync(source) : source;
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
];

const samePixels = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);

test('built PNGs exist at their documented sizes and match the renders (run build-icons.mjs first)', () => {
  for (const [path, size] of BUILT) {
    assert.ok(existsSync(path), `${path} is missing: run node packages/ui/scripts/build-icons.mjs`);
    const png = readPng(path);
    assert.deepEqual([png.width, png.height], [size, size], path);
    if (!path.includes(join('icons', 'tray'))) assert.ok(samePixels(png.rgba, renderAppIcon(size)), `${path} is stale: rebuild`);
  }
});

test('icon.icns holds every macOS slot, and its legacy entries decode to the renders', () => {
  const buf = readFileSync(join(tauri, 'icon.icns'));
  assert.equal(buf.toString('ascii', 0, 4), 'icns');
  assert.equal(buf.readUInt32BE(4), buf.length, 'icns length field');
  const entries = new Map();
  for (let p = 8; p < buf.length;) {
    const len = buf.readUInt32BE(p + 4);
    entries.set(buf.toString('ascii', p, p + 4), buf.subarray(p + 8, p + len));
    p += len;
  }
  assert.deepEqual([...entries.keys()].sort(), [...ICNS_ENTRIES].sort());
  for (const [tag, size] of Object.entries(ICNS_PNG_SIZES)) {
    const png = readPng(entries.get(tag));
    assert.deepEqual([png.width, png.height], [size, size], tag);
    assert.ok(samePixels(png.rgba, renderAppIcon(size)), `${tag} differs from the ${size} px render`);
  }
  for (const [rgbTag, maskTag, size] of [['is32', 's8mk', 16], ['il32', 'l8mk', 32]]) {
    const want = renderAppIcon(size);
    const n = size * size;
    let next = 0;
    for (let c = 0; c < 3; c++) {
      const { bytes, next: after } = icnsUnrle(entries.get(rgbTag), n, next);
      next = after;
      for (let i = 0; i < n; i++) if (want[i * 4 + 3]) assert.equal(bytes[i], want[i * 4 + c], `${rgbTag} channel ${c} pixel ${i}`);
    }
    const mask = entries.get(maskTag);
    assert.equal(mask.length, n, `${maskTag} size`);
    for (let i = 0; i < n; i++) assert.equal(mask[i], want[i * 4 + 3], `${maskTag} pixel ${i}`);
  }
});

test('icon.ico holds 16 to 256 px as PNG entries that match the renders', () => {
  const buf = readFileSync(join(tauri, 'icon.ico'));
  assert.deepEqual([buf.readUInt16LE(0), buf.readUInt16LE(2), buf.readUInt16LE(4)], [0, 1, ICO_SIZES.length]);
  ICO_SIZES.forEach((size, i) => {
    const e = 6 + i * 16;
    assert.equal(buf[e] || 256, size, `entry ${i} width`);
    assert.equal(buf.readUInt16LE(e + 6), 32, `entry ${i} bit depth`);
    const data = buf.subarray(buf.readUInt32LE(e + 12), buf.readUInt32LE(e + 12) + buf.readUInt32LE(e + 8));
    const png = readPng(data);
    assert.deepEqual([png.width, png.height], [size, size]);
    assert.ok(samePixels(png.rgba, renderAppIcon(size)), `ico ${size} differs from the render`);
  });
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

test('the 1024 source keeps a transparent macOS margin around the plate', () => {
  const png = readPng(join(tauri, 'source', 'app-icon-1024.png'));
  const { plateOffset } = appIconLayout(1024);
  for (const [x, y] of [[0, 0], [plateOffset - 1, 512], [512, plateOffset - 1], [1023 - plateOffset + 1, 512], [512, 1023 - plateOffset + 1], [1023, 1023]]) {
    assert.equal(png.at(x, y)[3], 0, `margin ${x},${y} should be transparent`);
  }
});

// --- Flow's pixel mouse ----------------------------------------------------------
import {
  flowCursorSprites, flowCursorStates, flowCursorLegend, FLOW_CURSOR_FRAME_COUNTS, FLOW_CURSOR_HOTSPOT, FLOW_CURSOR_SIZE,
} from '../src/icons/cursor.ts';

const cursorFrames = () => flowCursorStates.flatMap((s) => flowCursorSprites[s].map((grid, i) => ({ s, i, grid })));

test('Flow cursor frames are 24 x 24 grids drawn only from the legend', () => {
  assert.equal(FLOW_CURSOR_SIZE, 24);
  assert.deepEqual([...flowCursorStates].sort(), ['click', 'move', 'point', 'think']);
  const keys = Object.keys(flowCursorLegend).join('');
  for (const { s, i, grid } of cursorFrames()) {
    assert.equal(grid.length, 24, `${s}[${i}]: expected 24 rows`);
    grid.forEach((row, y) => assert.match(row, new RegExp(`^[.${keys}]{24}$`), `${s}[${i}] row ${y}`));
    const used = new Set(grid.join(''));
    for (const ink of ['k', 'w', 'm']) assert.ok(used.has(ink), `${s}[${i}] is missing ${ink}`);
  }
});

test('Flow cursor frame counts match the sprites: move 1, point 1, click 2, think 3', () => {
  assert.deepEqual({ ...FLOW_CURSOR_FRAME_COUNTS }, { move: 1, point: 1, click: 2, think: 3 });
  for (const s of flowCursorStates) assert.equal(flowCursorSprites[s].length, FLOW_CURSOR_FRAME_COUNTS[s], s);
});

test('the hotspot is the arrow tip, and click frames press 1 px away from it', () => {
  const { x, y } = FLOW_CURSOR_HOTSPOT;
  for (const { s, i, grid } of cursorFrames()) {
    const at = (dx, dy) => grid[y + dy][x + dx];
    if (s === 'click') {
      assert.equal(at(0, 0), '.', `click[${i}]: the hotspot itself stays clear`);
      assert.equal(at(1, 1), 'k', `click[${i}]: the pressed tip sits 1 px down and right`);
      continue;
    }
    assert.equal(at(0, 0), 'k', `${s}[${i}]: tip pixel at the hotspot`);
    for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [-1, -1], [1, -1]]) assert.equal(at(dx, dy), '.', `${s}[${i}]: nothing beyond the tip at ${dx},${dy}`);
  }
  // The ripple is centred on the hotspot: ring points straight left of it at radius 2 and 6.
  assert.match(flowCursorSprites.click[0][y][x - 2], /[my]/, 'inner ring at radius 2');
  assert.match(flowCursorSprites.click[1][y][x - 6], /[my]/, 'outer ring at radius 6');
});

test('every Flow cursor frame is distinct, and never uses live vermilion', () => {
  const seen = new Map();
  for (const { s, i, grid } of cursorFrames()) {
    const key = grid.join('\n');
    assert.ok(!seen.has(key), `${s}[${i}] repeats ${seen.get(key)}`);
    seen.set(key, `${s}[${i}]`);
  }
  for (const [k, ink] of Object.entries(flowCursorLegend)) {
    for (const hex of [ink.light, ink.dark]) {
      assert.match(hex, /^#[0-9A-F]{6}$/, `${k}: ${hex}`);
      assert.ok(!['#C4331B', '#FF5F45'].includes(hex.toUpperCase()), `${k} uses live vermilion`);
    }
  }
});

test('the cursor body stays light in both themes so it never looks like the macOS pointer', () => {
  for (const k of ['k', 'w']) {
    assert.equal(flowCursorLegend[k].followsTheme, false, `${k} must not follow the theme`);
    assert.equal(flowCursorLegend[k].light, flowCursorLegend[k].dark, `${k} is pinned`);
  }
  assert.equal(flowCursorLegend.m.token, '--moss');
  assert.deepEqual([flowCursorLegend.m.light, flowCursorLegend.m.dark], ['#55703D', '#97B27D']);
});
