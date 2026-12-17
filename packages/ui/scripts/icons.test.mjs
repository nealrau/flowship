// Structural checks for the pixel icon sources.
//
//   node --test packages/ui/scripts/icons.test.mjs
//
// Node built-ins only. Node strips the TypeScript types when it loads the
// .ts sources, so the grids are tested exactly as the app ships them.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { icons, iconNames, iconPalettes } from '../src/icons/icons.ts';
import { tray, trayStates } from '../src/icons/tray.ts';
import { APP_ICON_ARTS, APP_ICON_MARKS, APP_ICON_SIZES, steppedSquare } from '../src/icons/app-icon.ts';
import {
  appIconLayout, renderAppIcon, ICNS_ENTRIES, ICNS_PNG_SIZES, ICO_SIZES, icnsUnrle,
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
  // The Kill Switch beside every Stop.
  'skull',
];

const cells = (grid) => grid.flatMap((row, y) => [...row].map((ch, x) => ({ x, y, ch })));
const silhouette = (grid) => grid.map((row) => row.replace(/[12]/g, '#')).join('\n');

test('every icon is exactly 16 rows of 16 characters drawn from ".", "1", "2"', () => {
  for (const name of iconNames) {
    const grid = icons[name];
    assert.equal(grid.length, 16, `${name}: expected 16 rows, got ${grid.length}`);
    grid.forEach((row, y) => {
      assert.equal(row.length, 16, `${name} row ${y}: expected 16 chars, got ${row.length}`);
      if (iconPalettes[name]) assert.match(row, /^[.1a-d]{16}$/, `${name} row ${y}: an app icon allows only ".", "1" and "a" to "d"`);
      else assert.match(row, /^[.12]{16}$/, `${name} row ${y}: only ".", "1", "2" are allowed`);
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
    tones.delete('.');
    assert.ok(tones.size > 0, `${name}: empty grid`);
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
test('every app icon size from 16 to 1024 is a whole-number scale of its grid', () => {
  assert.deepEqual(APP_ICON_SIZES.map((s) => s.size), [16, 24, 32, 48, 64, 128, 256, 512, 1024]);
  for (const { size, art, scale } of APP_ICON_SIZES) {
    assert.ok(Number.isInteger(scale) && scale >= 1, `${size}: scale ${scale}`);
    const layout = appIconLayout(size); // throws if the grid or the margin is off
    assert.equal(APP_ICON_ARTS[art].grid * scale, size);
    assert.equal(layout.plateOffset * 2 + APP_ICON_ARTS[art].face * scale, size, `${size}: plate is centred`);
  }
});

test('the large plate follows the macOS icon grid', () => {
  const art = APP_ICON_ARTS.large;
  const body = art.face * (1024 / art.grid);
  assert.ok(Math.abs(body - 824) <= 16, `body ${body} px should be about the template's 824 px`);
  const { plateOffset } = appIconLayout(1024);
  assert.ok(plateOffset >= 64, `margin ${plateOffset} px leaves room for the system shadow`);
});

test('each mark is one connected ship, centred across, and sits on the plate with room around it', () => {
  for (const [name, art] of Object.entries(APP_ICON_ARTS)) {
    const mark = APP_ICON_MARKS[art.mark];
    const width = mark[0].length;
    assert.ok(mark.every((row) => row.length === width), `${art.mark}: rows differ in length`);
    const [mx, my] = art.markAt;
    assert.equal(mx * 2 + width, art.grid, `${name}: mark is centred across`);
    const margin = (art.grid - art.face) / 2;
    mark.forEach((row, y) => [...row].forEach((ch, x) => {
      if (ch !== 'X') return;
      for (const [dx, dy] of [[0, 0], [-1, 0], [1, 0], [0, -1], [0, 1]]) {
        assert.ok(steppedSquare(mx + x + dx - margin, my + y + dy - margin, art.face, art.notch), `${name}: mark pixel ${x},${y} is too close to the plate's edge`);
      }
    }));
  }
  for (const [name, mark] of Object.entries(APP_ICON_MARKS)) {
    const on = new Set();
    mark.forEach((row, y) => [...row].forEach((ch, x) => ch === 'X' && on.add(`${x},${y}`)));
    const seen = new Set();
    const queue = [[...on][0]];
    while (queue.length) {
      const key = queue.pop();
      if (seen.has(key) || !on.has(key)) continue;
      seen.add(key);
      const [x, y] = key.split(',').map(Number);
      queue.push(`${x + 1},${y}`, `${x - 1},${y}`, `${x},${y + 1}`, `${x},${y - 1}`);
    }
    assert.equal(seen.size, on.size, `${name}: the mark falls apart into pieces`);
  }
});

test('the app icon is black and white only, with no anti-aliasing', () => {
  for (const { size } of APP_ICON_SIZES) {
    const px = renderAppIcon(size);
    for (let i = 0; i < px.length; i += 4) {
      const [r, g, b, a] = px.subarray(i, i + 4);
      assert.ok(a === 0 || (a === 255 && ((r === 0 && g === 0 && b === 0) || (r === 255 && g === 255 && b === 255))), `${size}: pixel ${i / 4} is ${[r, g, b, a]}`);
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
    for (const tone of ['1', '2', 'a', 'b', 'c', 'd']) {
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

// --- Flow's action animations (cursor-actions.ts, flow-actions.ts) ------------------------
import {
  flowActionSprites, flowActionSpriteNames, flowActionSpriteMs, FLOW_ACTION_LOOP_MS, FLOW_ACTION_ONE_SHOT_MS,
} from '../src/icons/cursor-actions.ts';
import { FLOW_ACTION_KINDS, flowActions } from '../src/icons/flow-actions.ts';

test('every action sprite frame is a 24 x 24 grid from the cursor legend, with an outline and a body', () => {
  const keys = Object.keys(flowCursorLegend).join('');
  for (const name of flowActionSpriteNames) {
    const { frames } = flowActionSprites[name];
    assert.ok(frames.length > 0, `${name}: no frames`);
    frames.forEach((grid, i) => {
      assert.equal(grid.length, 24, `${name}[${i}]: expected 24 rows`);
      grid.forEach((row, y) => assert.match(row, new RegExp(`^[.${keys}]{24}$`), `${name}[${i}] row ${y}`));
      const used = new Set(grid.join(''));
      for (const ink of ['k', 'w']) assert.ok(used.has(ink), `${name}[${i}] is missing ${ink}`);
    });
  }
});

test('action sprites move: no frame repeats the one before it', () => {
  for (const name of flowActionSpriteNames) {
    const { frames } = flowActionSprites[name];
    for (let i = 1; i < frames.length; i++) assert.notEqual(frames[i].join('\n'), frames[i - 1].join('\n'), `${name}[${i}] repeats the frame before`);
  }
});

test('every action sprite has a hotspot on the grid, a frame rate, and short one-shots', () => {
  for (const name of flowActionSpriteNames) {
    const s = flowActionSprites[name];
    assert.ok(Number.isInteger(s.hotspot.x) && s.hotspot.x >= 0 && s.hotspot.x < FLOW_CURSOR_SIZE, `${name}: hotspot x`);
    assert.ok(Number.isInteger(s.hotspot.y) && s.hotspot.y >= 0 && s.hotspot.y < FLOW_CURSOR_SIZE, `${name}: hotspot y`);
    assert.ok(s.fps > 0, `${name}: fps`);
    if (s.loop) assert.ok(flowActionSpriteMs(name) <= FLOW_ACTION_LOOP_MS, `${name}: a loop's cycle fits the cap`);
    else assert.ok(flowActionSpriteMs(name) <= FLOW_ACTION_ONE_SHOT_MS, `${name}: one-shot takes ${flowActionSpriteMs(name)} ms`);
  }
  // Sprites that keep Flow's arrow keep its tip on the same hotspot, so switching to them never jumps.
  for (const name of ['hover', 'read', 'search', 'web-read', 'hear', 'wait', 'paused', 'done', 'choose', 'right-click']) {
    const { x, y } = flowActionSprites[name].hotspot;
    assert.deepEqual({ x, y }, { ...FLOW_CURSOR_HOTSPOT }, name);
    assert.equal(flowActionSprites[name].frames.at(-1)[y][x], 'k', `${name}: the arrow tip rests on the hotspot`);
  }
});

test('every action kind has a sprite, a still for the way there, and an icon', () => {
  for (const kind of FLOW_ACTION_KINDS) {
    const a = flowActions[kind];
    assert.ok(flowActionSprites[a.sprite], `${kind}: sprite ${a.sprite}`);
    assert.ok(flowActionSprites[a.glide.sprite]?.frames[a.glide.frame], `${kind}: glide ${a.glide.sprite}[${a.glide.frame}]`);
    assert.ok(iconNames.includes(a.icon), `${kind}: icon ${a.icon}`);
  }
  assert.equal(new Set(FLOW_ACTION_KINDS).size, FLOW_ACTION_KINDS.length);
});

// --- ghost and app icons (Ghost mode indicator) ---------------------------------------
import { appIconFor, appIconNames } from '../src/icons/apps.ts';

test('every app icon is a 16 x 16 grid in the allowed tones and is registered', () => {
  assert.ok(appIconNames.length >= 40);
  for (const name of appIconNames) {
    assert.match(name, /^app-[a-z0-9]+(-[a-z0-9]+)*$/, `${name}: not named app-<slug>`);
    assert.ok(iconNames.includes(name), `${name}: no grid`);
    const grid = icons[name];
    assert.equal(grid.length, 16, name);
    grid.forEach((row, y) => assert.match(row, /^[.1a-d]{16}$/, `${name} row ${y}`));
    assert.ok(cells(grid).filter((c) => c.ch !== '.').length >= 20, `${name}: too sparse to read`);
  }
  assert.ok(iconNames.includes('mode-ghost'));
});

// --- the app icons' own colors -----------------------------------------------------
const PAPER = { light: '#F5F0E6', dark: '#171512' }; // --paper in packages/ui/src/tokens.css
const INK = { light: '#1D1A16', dark: '#F2EADB' };
const luminance = (hex) => {
  const lin = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  const [r, g, b] = [1, 3, 5].map((i) => lin(parseInt(hex.slice(i, i + 2), 16) / 255));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

test('every app icon has its own palette: four colors at most, counting the ink', () => {
  assert.deepEqual(Object.keys(iconPalettes).sort(), [...appIconNames].sort(), 'exactly the app icons have a palette');
  const seen = new Map();
  for (const name of appIconNames) {
    const palette = iconPalettes[name];
    assert.ok(palette.length >= 1 && palette.length <= 4, `${name}: ${palette.length} palette colors`);
    for (const hex of palette) assert.match(hex, /^#[0-9A-F]{6}$/, `${name}: ${hex} is not an upper case #RRGGBB color`);
    assert.equal(new Set(palette).size, palette.length, `${name}: a color is listed twice`);
    const used = new Set(cells(icons[name]).map((c) => c.ch));
    used.delete('.');
    const letters = [...used].filter((ch) => ch !== '1').sort().join('');
    assert.equal(letters, 'abcd'.slice(0, palette.length), `${name}: the grid's letters and the palette do not match`);
    assert.ok(used.size <= 4, `${name}: ${used.size} colors, four at most`);
    const key = palette.join(' ');
    seen.set(key, [...(seen.get(key) ?? []), name]);
  }
  // Colors are the point: no large group of icons may share one palette.
  for (const [key, names] of seen) assert.ok(names.length <= 5, `${names.join(', ')} all use ${key}`);
  for (const name of iconNames) if (!appIconNames.includes(name)) assert.equal(iconPalettes[name], undefined, `${name}: only app icons are colored`);
});

test('every app icon reads on the light and on the dark paper', () => {
  // The outline of the drawing is what the eye finds at 16 px. At least three quarters of the pixels on the
  // icon's outer edge must stand out from the ground by 3:1 or more, on both grounds. Inner details are free.
  for (const name of appIconNames) {
    const grid = icons[name];
    const colorOf = (ch, theme) => (ch === '1' ? INK[theme] : iconPalettes[name]['abcd'.indexOf(ch)]);
    const edge = cells(grid).filter(
      (c) => c.ch !== '.' && [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => (grid[c.y + dy]?.[c.x + dx] ?? '.') === '.'),
    );
    for (const theme of ['light', 'dark']) {
      const clear = edge.filter((c) => contrast(colorOf(c.ch, theme), PAPER[theme]) >= 3).length;
      assert.ok(clear / edge.length >= 0.75, `${name} on ${theme} paper: only ${clear} of ${edge.length} edge pixels stand out`);
    }
  }
});

test('the ghost is a solid body with two eyes and a tail, not the old hood', () => {
  const grid = icons['mode-ghost'];
  const on = cells(grid).filter((c) => c.ch === '1').length;
  assert.ok(on >= 90, `ghost has ${on} pixels`);
  assert.equal(grid[6].slice(6, 8), '..', 'left eye');
  assert.equal(grid[6].slice(10, 12), '..', 'right eye');
  assert.notEqual(grid[13].slice(8, 12), '1111', 'the tail trails off to one side, no flat hem');
});

test('appIconFor maps macOS bundle ids, Windows executables and names', () => {
  const table = [
    ['com.apple.Safari', undefined, 'app-safari'],
    ['com.apple.MobileSMS', undefined, 'app-messages'],
    ['com.apple.mail', undefined, 'app-mail'],
    ['com.apple.Music', undefined, 'app-music'],
    ['com.apple.AppStore', undefined, 'app-app-store'],
    ['com.apple.Terminal', undefined, 'app-terminal'],
    ['com.google.Chrome', undefined, 'app-chrome'],
    ['com.anthropic.claudefordesktop', undefined, 'app-claude'],
    ['com.google.Chrome', 'Gmail', 'app-gmail'],
    ['', 'Gmail', 'app-gmail'],
    ['chrome.exe', undefined, 'app-chrome'],
    ['msedge.exe', undefined, 'app-edge'],
    ['explorer.exe', undefined, 'app-file-explorer'],
    ['C:\\Program Files\\Google\\Chrome\\chrome.exe', undefined, 'app-chrome'],
    ['com.apple.finder', undefined, 'app-finder'],
    ['com.apple.Notes', undefined, 'app-notes'],
    ['com.apple.iCal', undefined, 'app-calendar'],
    ['com.apple.reminders', undefined, 'app-reminders'],
    ['com.apple.systempreferences', undefined, 'app-system-settings'],
    ['org.mozilla.firefox', undefined, 'app-firefox'],
    ['company.thebrowser.Browser', undefined, 'app-arc'],
    ['com.apple.Photos', undefined, 'app-photos'],
    ['com.apple.Maps', undefined, 'app-maps'],
    ['com.apple.FaceTime', undefined, 'app-facetime'],
    ['com.apple.Preview', undefined, 'app-preview'],
    ['com.apple.TextEdit', undefined, 'app-textedit'],
    ['com.apple.iWork.Pages', undefined, 'app-pages'],
    ['com.apple.iWork.Numbers', undefined, 'app-numbers'],
    ['com.apple.iWork.Keynote', undefined, 'app-keynote'],
    ['com.microsoft.Word', undefined, 'app-word'],
    ['com.microsoft.Excel', undefined, 'app-excel'],
    ['com.microsoft.Powerpoint', undefined, 'app-powerpoint'],
    ['com.microsoft.Outlook', undefined, 'app-outlook'],
    ['com.microsoft.teams2', undefined, 'app-teams'],
    ['com.tinyspeck.slackmacgap', undefined, 'app-slack'],
    ['com.hnc.Discord', undefined, 'app-discord'],
    ['us.zoom.xos', undefined, 'app-zoom'],
    ['net.whatsapp.WhatsApp', undefined, 'app-whatsapp'],
    ['com.spotify.client', undefined, 'app-spotify'],
    ['com.microsoft.VSCode', undefined, 'app-vs-code'],
    ['com.apple.dt.Xcode', undefined, 'app-xcode'],
    ['notion.id', undefined, 'app-notion'],
    ['com.figma.Desktop', undefined, 'app-figma'],
    ['com.openai.chat', undefined, 'app-chatgpt'],
    ['com.openai.codex', undefined, 'app-codex'],
    ['google', undefined, 'app-google'],
    ['', 'Google', 'app-google'],
    ['', ' google ', 'app-google'],
    ['unknown.id', 'Google', 'app-google'],
    ['unknown.id', 'Visual Studio Code', 'app-vs-code'],
    ['unknown.id', 'Microsoft Word', 'app-word'],
    ['unknown.id', 'Mail', 'app-mail'],
    // A known id always wins over the name; a web app's name counts only under a browser id or no id.
    ['com.microsoft.Outlook', 'Gmail', 'app-outlook'],
    ['com.apple.mail', 'Inbox - Gmail', 'app-mail'],
    ['com.apple.mail', 'Gmail', 'app-mail'],
    ['com.apple.Safari', 'Gmail', 'app-gmail'],
    ['msedge.exe', 'Gmail', 'app-gmail'],
    ['unknown.id', 'Gmail', 'app-generic'],
    // Whole-name matches only.
    ['msedgewebview2.exe', 'Microsoft Edge WebView2', 'app-generic'],
    ['', 'Cutting-Edge Editor', 'app-generic'],
    ['', 'Release Notes', 'app-generic'],
    ['', 'Word Count', 'app-generic'],
    ['', 'The Word Finder', 'app-generic'],
    ['', 'Cursor', 'app-generic'],
    ['Cursor.exe', 'Cursor', 'app-generic'],
    ['', 'Microsoft Edge', 'app-edge'],
    ['', 'Google Chrome', 'app-chrome'],
    ['', 'Microsoft Word', 'app-word'],
    ['', 'MICROSOFT EXCEL', 'app-excel'],
    ['com.microsoft.edgemac.Beta', undefined, 'app-edge'],
    // Only the last path segment, and whole dot-separated parts of a bundle id.
    ['C:\\Users\\Claude\\AppData\\Local\\Programs\\Obsidian\\Obsidian.exe', undefined, 'app-generic'],
    ['C:\\Users\\safari\\bin\\tool.exe', undefined, 'app-generic'],
    ['/home/teams/bin/foo', undefined, 'app-generic'],
    ['com.example.monochrome', undefined, 'app-generic'],
    ['com.example.chromeless', undefined, 'app-generic'],
    // A macOS path is read on purpose through its outermost ".app" folder (this row once locked in the
    // generic result, which was wrong: Safari's path is Safari). Other folder names still mean nothing.
    ['/Applications/Safari.app/Contents/MacOS/Safari', undefined, 'app-safari'],
    ['/Applications/Safari.app', undefined, 'app-safari'],
    ['/Applications/Safari.app/', undefined, 'app-safari'],
    ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', undefined, 'app-chrome'],
    ['/Users/safari/Applications/Unknown Tool.app/Contents/MacOS/tool', undefined, 'app-generic'],
    ['/Users/claude/bin/tool', undefined, 'app-generic'],
    // Helper executables are never the app itself, whatever the name says.
    ['msedgewebview2.exe', 'Microsoft Edge', 'app-generic'],
    ['C:\\Program Files\\Microsoft\\EdgeWebView\\Application\\msedgewebview2.exe', 'Edge', 'app-generic'],
    ['crashpad_handler.exe', 'Chrome', 'app-generic'],
    ['com.microsoft.VSCodeInsiders', undefined, 'app-vs-code'],
    ['Code - Insiders.exe', undefined, 'app-vs-code'],
    ['C:\\Program Files\\Google\\Chrome\\Application\\CHROME.EXE', undefined, 'app-chrome'],
    ['C:/Program Files/Google/Chrome/Application/chrome.exe', undefined, 'app-chrome'],
    ['CHROME.EXE', undefined, 'app-chrome'],
    // Built-in object keys are plain unknown ids.
    ['constructor', undefined, 'app-generic'],
    ['__proto__', undefined, 'app-generic'],
    ['toString', 'hasOwnProperty', 'app-generic'],
    ['C:\\x\\constructor', undefined, 'app-generic'],
    ['/a/__proto__', undefined, 'app-generic'],
    ['com.apple.mail', 'constructor', 'app-mail'],
    // Not strings.
    [42, undefined, 'app-generic'],
    ['com.apple.mail', 42, 'app-mail'],
    [null, null, 'app-generic'],
    [undefined, undefined, 'app-generic'],
    [{}, [], 'app-generic'],
    [Symbol('x'), Symbol('y'), 'app-generic'],
  ];
  for (const [id, name, want] of table) assert.equal(appIconFor(id, name), want, `${String(id)} ${String(name ?? '')}`);
  const covered = new Set(table.map((r) => r[2]));
  const missed = appIconNames.filter((n) => n !== 'app-generic' && !covered.has(n));
  assert.deepEqual(missed, [], 'every app icon has a row in the table');
});

test('an unknown app gets app-generic, and appIconFor always returns a real icon', () => {
  assert.equal(appIconFor('com.example.NoSuchApp'), 'app-generic');
  assert.equal(appIconFor('com.example.NoSuchApp', 'Totally Unknown'), 'app-generic');
  assert.equal(appIconFor(''), 'app-generic');
  assert.equal(appIconFor('weird.exe', ''), 'app-generic');
  for (const [id, name] of [['x'], ['a.b.c', 'q'], ['safari.exe'], ['', ''], ['constructor'], ['__proto__', '__proto__'], [42], ['a', 42]]) {
    assert.ok(appIconNames.includes(appIconFor(id, name)), `${String(id)} ${String(name)}`);
  }
  for (const [id, name] of [[Symbol('s'), undefined], [{ toString() { throw new Error('no'); } }, undefined]]) {
    assert.equal(appIconFor(id, name), 'app-generic');
  }
});

test('the Google icon is a chunky pixel G in one color, with an open mouth and a bar', () => {
  const grid = icons['app-google'];
  assert.equal(grid.length, 16);
  grid.forEach((row, y) => assert.match(row, /^[.a]{16}$/, `row ${y}`));
  // One color only: the letter in four colors would be the logo.
  assert.equal(iconPalettes['app-google'].length, 1);
  // Chunky: every run is 2 px or wider.
  for (const row of grid) for (const run of row.match(/a+/g) ?? []) assert.ok(run.length >= 2, row);
  // The mouth is open on the right between the top arm and the bar, and the bar and right stem are there.
  assert.equal(grid[5], '.aaa............');
  assert.ok(grid[7].endsWith('aaaaaa..') && grid[9].endsWith('aaa..'));
  assert.equal(appIconFor('google'), 'app-google');
  assert.equal(appIconFor('', 'Google'), 'app-google');
  // Google Chrome keeps its own icon.
  assert.equal(appIconFor('', 'Google Chrome'), 'app-chrome');
  assert.equal(appIconFor('com.google.Chrome'), 'app-chrome');
});
