#!/usr/bin/env node
// Contact sheet for the FlowShip pixel icons, app icon, and menu bar icons.
//
//   node packages/ui/scripts/preview-icons.mjs
//
// Writes PNGs to packages/ui/preview/ (gitignored, review only):
//   icons-light.png   every icon at 4x, 2x and 1x, ink on paper
//   icons-dark.png    the same, ivory on night
//   brand.png         app icon at every size, and the menu bar icons
//   modes.png         scribe, agent, code as the site tabs, ModeMark, and buttons color them
//   connections.png   client-claude, client-openai, client-other with ember and muted ink
//   apps.png          the ghost and every app icon in its own colors, light and dark, at 4x, 2x and 1x
//   runs.png          runs-local and runs-cloud beside a title and their look-alikes
//   cursor.png        every frame of Flow's pixel mouse on six backgrounds
//   contact-sheet.png all of the above stacked in one image
//
// Tone 2 is shown in the live vermilion of each theme, so it is easy to see
// which pixels a stylesheet can recolor. The inner 14 x 14 live area of each
// 4x tile is shaded, so a pixel that breaks the 1 px padding stands out.
// Node built-ins only.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodePng } from '../../../scripts/lib/png.mjs';
import { icons, iconNames, iconPalettes } from '../src/icons/icons.ts';
import { renderAppIcon } from './app-icon-raster.mjs';
import { tray, trayStates } from '../src/icons/tray.ts';
import { flowCursorLegend, flowCursorSprites, flowCursorStates, FLOW_CURSOR_HOTSPOT } from '../src/icons/cursor.ts';

const here = dirname(fileURLToPath(import.meta.url));
const outDir = join(here, '..', 'preview');

const rgb = (hex) => {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16), 255];
};

const THEMES = {
  light: { name: 'ink on paper', bg: rgb('#F5F0E6'), well: rgb('#ECE5D6'), tone1: rgb('#1D1A16'), tone2: rgb('#C4331B'), label: rgb('#5B5246') },
  dark: { name: 'ivory on night', bg: rgb('#171512'), well: rgb('#211E19'), tone1: rgb('#F2EADB'), tone2: rgb('#FF5F45'), label: rgb('#B9AE9B') },
};

// --- tiny canvas -----------------------------------------------------------
class Canvas {
  constructor(width, height, fill) {
    this.width = width;
    this.height = height;
    this.rgba = new Uint8Array(width * height * 4);
    this.rect(0, 0, width, height, fill);
  }
  put(x, y, c) {
    if (x < 0 || y < 0 || x >= this.width || y >= this.height) return;
    const i = (y * this.width + x) * 4;
    const a = c[3] / 255;
    for (let k = 0; k < 3; k++) this.rgba[i + k] = Math.round(c[k] * a + this.rgba[i + k] * (1 - a));
    this.rgba[i + 3] = 255;
  }
  rect(x, y, w, h, c) {
    for (let yy = y; yy < y + h; yy++) for (let xx = x; xx < x + w; xx++) this.put(xx, yy, c);
  }
  blit(src, x, y) {
    for (let yy = 0; yy < src.height; yy++) {
      for (let xx = 0; xx < src.width; xx++) {
        const i = (yy * src.width + xx) * 4;
        const a = src.rgba[i + 3];
        if (a) this.put(x + xx, y + yy, [src.rgba[i], src.rgba[i + 1], src.rgba[i + 2], a]);
      }
    }
  }
  png() {
    return encodePng(this.width, this.height, this.rgba);
  }
}

// --- 3 x 5 label font (uppercase only, review use) ------------------------
const FONT = {
  A: '010101111101101', B: '110101110101110', C: '011100100100011', D: '110101101101110',
  E: '111100110100111', F: '111100110100100', G: '011100101101011', H: '101101111101101',
  I: '111010010010111', J: '001001001101010', K: '101101110101101', L: '100100100100111',
  M: '101111111101101', N: '110101101101101', O: '010101101101010', P: '110101110100100',
  Q: '010101101110011', R: '110101110101101', S: '011100010001110', T: '111010010010010',
  U: '101101101101111', V: '101101101101010', W: '101101111111101', X: '101101010101101',
  Y: '101101010010010', Z: '111001010100111', 0: '111101101101111', 1: '010110010010111',
  2: '110001010100111', 3: '110001010001110', 4: '101101111001001', 5: '111100110001110',
  6: '011100111101111', 7: '111001010010010', 8: '111101111101111', 9: '111101111001110',
  '-': '000000111000000', '.': '000000000000010', '@': '010101111100011', '(': '001010010010001',
  ')': '100010010010100', '/': '001001010100100', ':': '000010000010000', ' ': '000000000000000',
  ',': '000000000010100', '+': '000010111010000',
};

function text(canvas, str, x, y, color, scale = 2) {
  let cx = x;
  for (const ch of str.toUpperCase()) {
    const g = FONT[ch] ?? FONT[' '];
    for (let i = 0; i < 15; i++) {
      if (g[i] === '1') canvas.rect(cx + (i % 3) * scale, y + Math.floor(i / 3) * scale, scale, scale, color);
    }
    cx += 4 * scale;
  }
  return cx;
}

// --- icon drawing -----------------------------------------------------------
function drawGrid(canvas, grid, x, y, scale, colors) {
  grid.forEach((row, gy) => {
    [...row].forEach((ch, gx) => {
      const c = colors[ch];
      if (c) canvas.rect(x + gx * scale, y + gy * scale, scale, scale, c);
    });
  });
}

/** Tone colors of the theme plus the icon's own palette (app icons). */
function colorsFor(name, t) {
  const colors = { 1: t.tone1, 2: t.tone2 };
  (iconPalettes[name] ?? []).forEach((hex, i) => {
    colors['abcd'[i]] = rgb(hex);
  });
  return colors;
}

const COLS = 10;
const CELL_W = 140;
const CELL_H = 96;
const MARGIN = 24;
const HEADER = 34;

function iconPanel(themeKey) {
  const t = THEMES[themeKey];
  const rows = Math.ceil(iconNames.length / COLS);
  const width = MARGIN * 2 + COLS * CELL_W;
  const height = MARGIN + HEADER + rows * CELL_H + MARGIN;
  const c = new Canvas(width, height, t.bg);
  text(c, `FlowShip pixel icons: ${iconNames.length} icons, ${t.name}. 4x, 2x, 1x`, MARGIN, MARGIN, t.tone1, 2);
  iconNames.forEach((name, i) => {
    const colors = colorsFor(name, t);
    const x = MARGIN + (i % COLS) * CELL_W;
    const y = MARGIN + HEADER + Math.floor(i / COLS) * CELL_H;
    // 4x tile: shaded live area, padding ring left as background.
    c.rect(x + 4, y + 4, 56, 56, t.well);
    drawGrid(c, icons[name], x, y, 4, colors);
    drawGrid(c, icons[name], x + 72, y + 8, 2, colors);
    drawGrid(c, icons[name], x + 112, y + 16, 1, colors);
    text(c, name, x, y + 70, t.label, 2);
  });
  return c;
}

// --- brand panel: app icon and tray --------------------------------------------
// The app icon at every shipped size at 1x (512 and 1024 are the 256 px image
// at 2x and 4x, so 256 stands for them), a few sizes enlarged to check single
// pixels, and the menu bar template icons, on a light and a dark desktop.
function drawRgba(c, px, n, x, y, zoom = 1) {
  for (let yy = 0; yy < n; yy++) {
    for (let xx = 0; xx < n; xx++) {
      const s = (yy * n + xx) * 4;
      if (px[s + 3]) c.rect(x + xx * zoom, y + yy * zoom, zoom, zoom, [px[s], px[s + 1], px[s + 2], 255]);
    }
  }
}

function brandPanel() {
  const width = MARGIN * 2 + COLS * CELL_W;
  const height = 960;
  const c = new Canvas(width, height, rgb('#E9E9E9'));
  const half = Math.floor(width / 2);
  c.rect(half, 0, width - half, height, rgb('#1E1E1E'));
  const ink = [[0, 0, 0, 255], [255, 255, 255, 255]];

  for (const [i, side] of [0, half].entries()) {
    let x = side + MARGIN;
    text(c, 'App icon at 1x: 16 24 32 48 64 128 256', x, MARGIN, ink[i], 2);
    let ax = x;
    for (const size of [16, 24, 32, 48, 64, 128, 256]) {
      drawRgba(c, renderAppIcon(size), size, ax, MARGIN + 24 + 256 - size);
      ax += size + 18;
    }

    const zy = MARGIN + 300;
    text(c, 'Enlarged: 16 at 8x, 32 at 4x, 64 at 4x', x, zy, ink[i], 2);
    drawRgba(c, renderAppIcon(16), 16, x, zy + 24, 8);
    drawRgba(c, renderAppIcon(32), 32, x + 148, zy + 24, 4);
    drawRgba(c, renderAppIcon(64), 64, x + 296, zy + 24, 4);

    const ty = MARGIN + 640;
    text(c, 'Menu bar template icons 18 x 18 at 8x, 2x, 1x', x, ty, ink[i], 2);
    const bar = side === 0 ? rgb('#E6E2DA') : rgb('#2C2924');
    const glyph = side === 0 ? [0, 0, 0, 255] : [255, 255, 255, 255];
    trayStates.forEach((state, i) => {
      const bx = x + i * 330;
      c.rect(bx, ty + 24, 318, 200, bar);
      drawGrid(c, tray[state], bx + 8, ty + 32, 8, { 1: glyph });
      drawGrid(c, tray[state], bx + 168, ty + 32, 2, { 1: glyph });
      drawGrid(c, tray[state], bx + 216, ty + 32, 1, { 1: glyph });
      text(c, state, bx + 168, ty + 90, side === 0 ? [0, 0, 0, 255] : [255, 255, 255, 255], 2);
    });
  }
  return c;
}

// --- cursor panel: every state and frame of Flow's pixel mouse ---------------
// Each frame at 4x, then 2x and 1x composited on paper, white, night, grey, a
// busy checker, and a saturated blue, in the light and dark legend colors. A
// small cross marks the hotspot on the 4x view.
function cursorPanel() {
  const frames = flowCursorStates.flatMap((state) => flowCursorSprites[state].map((grid, i) => ({ state, i, grid })));
  const backgrounds = [
    () => rgb('#F5F0E6'), () => [255, 255, 255, 255], () => rgb('#171512'), () => [128, 128, 128, 255],
    (x, y) => ((((x >> 2) + (y >> 2)) % 2) ? [40, 40, 40, 255] : [235, 235, 235, 255]), () => [47, 111, 216, 255],
  ];
  const colorsFor = (theme) => Object.fromEntries(Object.entries(flowCursorLegend).map(([k, v]) => [k, rgb(v[theme])]));
  const light = colorsFor('light');
  const dark = colorsFor('dark');
  const rowH = 24 * 4 + 40;
  const width = MARGIN * 2 + COLS * CELL_W;
  const height = MARGIN + HEADER + frames.length * rowH + MARGIN;
  const c = new Canvas(width, height, THEMES.light.bg);
  text(c, `Flow cursor 24 x 24: 4x, then 2x and 1x on six backgrounds, light and dark. Hotspot ${FLOW_CURSOR_HOTSPOT.x},${FLOW_CURSOR_HOTSPOT.y}`, MARGIN, MARGIN, THEMES.light.tone1, 2);
  frames.forEach(({ state, i, grid }, n) => {
    const y = MARGIN + HEADER + n * rowH;
    text(c, `${state} ${i}`, MARGIN, y, THEMES.light.label, 2);
    const x0 = MARGIN + 120;
    c.rect(x0, y, 96, 96, THEMES.light.well);
    drawGrid(c, grid, x0, y, 4, light);
    c.rect(x0 + FLOW_CURSOR_HOTSPOT.x * 4 + 1, y + FLOW_CURSOR_HOTSPOT.y * 4 - 3, 2, 10, [196, 51, 27, 160]);
    c.rect(x0 + FLOW_CURSOR_HOTSPOT.x * 4 - 3, y + FLOW_CURSOR_HOTSPOT.y * 4 + 1, 10, 2, [196, 51, 27, 160]);
    backgrounds.forEach((bg, b) => {
      [[light, 0], [dark, 1]].forEach(([colors, t]) => {
        const bx = x0 + 130 + (b * 2 + t) * 92;
        for (let yy = 0; yy < 48; yy++) for (let xx = 0; xx < 48; xx++) c.put(bx + xx, y + yy, bg(xx, yy));
        drawGrid(c, grid, bx, y, 2, colors);
        for (let yy = 0; yy < 24; yy++) for (let xx = 0; xx < 24; xx++) c.put(bx + xx, y + 56 + yy, bg(xx, yy));
        drawGrid(c, grid, bx, y + 56, 1, colors);
      });
    });
  });
  return c;
}

// --- mode marks panel: scribe, agent, code the way pages color them ------------
// Each row is one real use, at 16 and at 32 px (enlarged 2x next to it for
// review), in light and dark: the site's mode tabs (ink with the mode accent
// as tone 2), plain currentColor, the desktop ModeMark (all in the pigment),
// and a primary button (paper on ink).
const MODE_ACCENT = {
  light: { scribe: '#87663F', agent: '#55703D', code: '#4C5B63' },
  dark: { scribe: '#C9A06C', agent: '#97B27D', code: '#9DAEB7' },
};
const PAGE = {
  light: { paper: '#F5F0E6', raised: '#FBF8F1', ink: '#1D1A16' },
  dark: { paper: '#171512', raised: '#211E19', ink: '#F2EADB' },
};

function modesPanel() {
  const uses = [
    ['site tab, ink + accent', 'raised', (p) => p.ink, (p, a) => a],
    ['currentColor', 'paper', (p) => p.ink, (p) => p.ink],
    ['desktop ModeMark, pigment', 'raised', (p, a) => a, (p, a) => a],
    ['primary button, paper on ink', 'ink', (p) => p.paper, (p) => p.paper],
  ];
  const width = MARGIN * 2 + COLS * CELL_W;
  const half = Math.floor(width / 2);
  const rowH = 92;
  const height = MARGIN + HEADER + uses.length * rowH + MARGIN;
  const c = new Canvas(width, height, rgb(PAGE.light.paper));
  c.rect(half, 0, width - half, height, rgb(PAGE.dark.paper));
  ['light', 'dark'].forEach((theme, i) => {
    const p = PAGE[theme];
    const x0 = i * half + MARGIN;
    text(c, `Mode marks, ${theme}: 16 px, 32 px, and 32 px at 2x`, x0, MARGIN, rgb(p.ink), 2);
    uses.forEach(([label, bg, t1, t2], u) => {
      const y = MARGIN + HEADER + u * rowH;
      text(c, label, x0, y, rgb(p.ink), 1);
      c.rect(x0, y + 10, half - 2 * MARGIN, 72, rgb(p[bg]));
      ['scribe', 'agent', 'code'].forEach((mode, m) => {
        const a = MODE_ACCENT[theme][mode];
        const colors = { 1: rgb(t1(p, a)), 2: rgb(t2(p, a)) };
        const mx = x0 + 8 + m * 224;
        drawGrid(c, icons[mode], mx, y + 38, 1, colors);
        drawGrid(c, icons[mode], mx + 28, y + 30, 2, colors);
        drawGrid(c, icons[mode], mx + 72, y + 14, 4, colors);
      });
    });
  });
  return c;
}

// --- connections panel: the app family marks in Connect an app --------------------
// client-claude and client-openai take --ember as tone 2; client-other keeps a
// muted ink. Shown as drawn (ink outline, tone 2 fill) and with tone 2 as
// currentColor, on paper and on a raised card.
const EMBER = { light: '#C06A1A', dark: '#C86D1E' };
const MUTED = { light: '#5B5246', dark: '#B9AE9B' };

function connectionsPanel() {
  const marks = ['client-claude', 'client-openai', 'client-other'];
  const tone2For = (theme, mark) => (mark === 'client-other' ? MUTED[theme] : EMBER[theme]);
  const uses = [
    ['as drawn: ink + ember (other: ink + muted), on a raised card', 'raised', (p) => p.ink, (p, a) => a],
    ['as drawn, on paper', 'paper', (p) => p.ink, (p, a) => a],
    ['tone 2 as currentColor', 'paper', (p) => p.ink, (p) => p.ink],
  ];
  const width = MARGIN * 2 + COLS * CELL_W;
  const half = Math.floor(width / 2);
  const rowH = 92;
  const height = MARGIN + HEADER + uses.length * rowH + MARGIN;
  const c = new Canvas(width, height, rgb(PAGE.light.paper));
  c.rect(half, 0, width - half, height, rgb(PAGE.dark.paper));
  ['light', 'dark'].forEach((theme, i) => {
    const p = PAGE[theme];
    const x0 = i * half + MARGIN;
    text(c, `Connection marks, ${theme}: 16 px, 32 px, and 32 px at 2x`, x0, MARGIN, rgb(p.ink), 2);
    uses.forEach(([label, bg, t1, t2], u) => {
      const y = MARGIN + HEADER + u * rowH;
      text(c, label, x0, y, rgb(p.ink), 1);
      c.rect(x0, y + 10, half - 2 * MARGIN, 72, rgb(p[bg]));
      marks.forEach((mark, m) => {
        const colors = { 1: rgb(t1(p, tone2For(theme, mark))), 2: rgb(t2(p, tone2For(theme, mark))) };
        const mx = x0 + 8 + m * 224;
        drawGrid(c, icons[mark], mx, y + 38, 1, colors);
        drawGrid(c, icons[mark], mx + 28, y + 30, 2, colors);
        drawGrid(c, icons[mark], mx + 72, y + 14, 4, colors);
      });
    });
  });
  return c;
}

// --- where-it-runs panel: runs-local and runs-cloud beside a title ----------------
// The markers appear without text, so the panel shows them beside a mock title
// (16 px), at 32 px and enlarged, with the suggested pigments (moss, slate) and
// with tone 2 as currentColor, then lines them up against the icons they must
// not be mistaken for.
const PIGMENT = {
  light: { 'runs-local': '#55703D', 'runs-cloud': '#4C5B63' },
  dark: { 'runs-local': '#97B27D', 'runs-cloud': '#9DAEB7' },
};

function runsPanel() {
  const marks = ['runs-local', 'runs-cloud'];
  const lookalikes = ['runs-local', 'runs-cloud', 'laptop', 'offline', 'wifi', 'globe', 'upload', 'download'];
  const width = MARGIN * 2 + COLS * CELL_W;
  const half = Math.floor(width / 2);
  const rowH = 92;
  const height = MARGIN + HEADER + 3 * rowH + MARGIN;
  const c = new Canvas(width, height, rgb(PAGE.light.paper));
  c.rect(half, 0, width - half, height, rgb(PAGE.dark.paper));
  ['light', 'dark'].forEach((theme, i) => {
    const p = PAGE[theme];
    const x0 = i * half + MARGIN;
    text(c, `Where it runs, ${theme}: beside a title, 32 px, 32 px at 2x`, x0, MARGIN, rgb(p.ink), 2);
    [['tone 2 as moss and slate, on a raised card', 'raised', true], ['tone 2 as currentColor, on paper', 'paper', false]].forEach(([label, bg, tinted], u) => {
      const y = MARGIN + HEADER + u * rowH;
      text(c, label, x0, y, rgb(p.ink), 1);
      c.rect(x0, y + 10, half - 2 * MARGIN, 72, rgb(p[bg]));
      marks.forEach((mark, m) => {
        const colors = { 1: rgb(p.ink), 2: rgb(tinted ? PIGMENT[theme][mark] : p.ink) };
        const mx = x0 + 8 + m * 330;
        c.rect(mx, y + 42, 120, 6, rgb(p.ink));
        drawGrid(c, icons[mark], mx + 126, y + 37, 1, colors);
        drawGrid(c, icons[mark], mx + 156, y + 30, 2, colors);
        drawGrid(c, icons[mark], mx + 200, y + 14, 4, colors);
      });
    });
    const y = MARGIN + HEADER + 2 * rowH;
    text(c, 'At 16 px and 2x beside the look-alikes', x0, y, rgb(p.ink), 1);
    lookalikes.forEach((name, k) => {
      const tinted = PIGMENT[theme][name];
      const colors = { 1: rgb(p.ink), 2: rgb(tinted ?? p.ink) };
      drawGrid(c, icons[name], x0 + 8 + k * 80, y + 18, 1, colors);
      drawGrid(c, icons[name], x0 + 30 + k * 80, y + 18, 2, colors);
      text(c, name.replace('runs-', ''), x0 + 8 + k * 80, y + 56, rgb(p.ink), 1);
    });
  });
  return c;
}


// --- apps panel: the ghost and every app icon Flow can show ---------------------
// Light on the left half, dark on the right half. Each icon at 4x, then at 2x
// and 1x, the sizes the Ghost indicator really uses.
function appsPanel() {
  const names = ['mode-ghost', ...iconNames.filter((n) => n.startsWith('app-') && n !== 'app-window')];
  const cols = 6;
  const cellW = 120;
  const cellH = 84;
  const half = MARGIN * 2 + cols * cellW;
  const rows = Math.ceil(names.length / cols);
  const c = new Canvas(half * 2, MARGIN * 2 + 34 + rows * cellH, THEMES.light.bg);
  ['light', 'dark'].forEach((key, side) => {
    const t = THEMES[key];
    c.rect(side * half, 0, half, c.height, t.bg);
    text(c, `Ghost and app icons: ${names.length}, ${t.name}`, side * half + MARGIN, MARGIN, t.tone1, 2);
    names.forEach((name, i) => {
      const colors = colorsFor(name, t);
      const x = side * half + MARGIN + (i % cols) * cellW;
      const y = MARGIN + 34 + Math.floor(i / cols) * cellH;
      c.rect(x + 2, y + 2, 60, 60, t.well);
      drawGrid(c, icons[name], x, y, 4, colors);
      drawGrid(c, icons[name], x + 68, y + 4, 2, colors);
      drawGrid(c, icons[name], x + 104, y + 12, 1, colors);
      text(c, name.replace('app-', ''), x, y + 68, t.label, 1);
    });
  });
  return c;
}

function stack(canvases, bg) {
  const width = Math.max(...canvases.map((c) => c.width));
  const height = canvases.reduce((s, c) => s + c.height, 0);
  const out = new Canvas(width, height, bg);
  let y = 0;
  for (const c of canvases) {
    out.blit(c, 0, y);
    y += c.height;
  }
  return out;
}

mkdirSync(outDir, { recursive: true });
const light = iconPanel('light');
const dark = iconPanel('dark');
const brand = brandPanel();
const cursor = cursorPanel();
const modes = modesPanel();
const connections = connectionsPanel();
const runs = runsPanel();
const apps = appsPanel();
const outputs = {
  'icons-light.png': light,
  'icons-dark.png': dark,
  'modes.png': modes,
  'connections.png': connections,
  'runs.png': runs,
  'apps.png': apps,
  'brand.png': brand,
  'cursor.png': cursor,
  'contact-sheet.png': stack([light, dark, modes, connections, runs, apps, brand, cursor], THEMES.light.bg),
};
for (const [file, canvas] of Object.entries(outputs)) {
  writeFileSync(join(outDir, file), canvas.png());
  console.log(`wrote ${join('packages/ui/preview', file)} (${canvas.width} x ${canvas.height})`);
}
