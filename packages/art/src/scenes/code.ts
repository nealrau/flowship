/**
 * Code: the chart room at night. A console screen with a faint grid shows
 * lines of tiny glyphs typed by a stepped block cursor; when a line is done
 * the text scrolls up one step. Stars turn over in the round window, and a
 * brass compass keeps its heading on the desk.
 */
import { C } from '../palette.ts';
import { CLEAR, Raster, dither4, hash } from '../raster.ts';
import type { Sprite } from '../raster.ts';
import { roundRect } from '../kit.ts';
import { drawLayers, mod, once, splitSteps } from '../scene.ts';
import type { Scene, SceneLayer } from '../scene.ts';

const W = 256;
const H = 160;
/** 12 lines, 12 frames each: 24 s at 6 fps. */
const LINES = 12;
const LINE_FRAMES = 12;
const FRAMES = LINES * LINE_FRAMES;

const DESK = 106;
const WIN = { x: 204, y: 48, r: 30 } as const;
const SCREEN = { x: 44, y: 24, w: 104, h: 66 } as const;
const ROW_H = 6;
const VISIBLE = 9;

/* ---------- the program on screen ---------- */

interface Glyph {
  readonly x: number;
  readonly c: number;
  readonly shape: number;
}

/** A deterministic little program: indentation, keywords, strings, blanks. */
const PROGRAM: ReadonlyArray<ReadonlyArray<Glyph>> = (() => {
  const indents = [0, 1, 2, 2, 1, 0, 0, 1, 2, 3, 2, 0];
  const lengths = [14, 22, 17, 26, 9, 0, 19, 24, 15, 18, 8, 11];
  const lines: Glyph[][] = [];
  for (let i = 0; i < LINES; i++) {
    const glyphs: Glyph[] = [];
    let x = (indents[i] as number) * 6;
    const n = lengths[i] as number;
    let inString = false;
    for (let k = 0; k < n; k++) {
      const r = hash(i, k, 101);
      if (k > 0 && r < 0.16) {
        x += 3; // a space between tokens
        continue;
      }
      if (r > 0.9) inString = !inString;
      const c = k === 0 && i % 3 !== 2 ? C.mark : inString ? C.amber : C.paperSunken;
      glyphs.push({ x, c, shape: Math.floor(hash(i, k, 102) * 8) });
      x += 3;
    }
    lines.push(glyphs);
  }
  return lines;
})();

/** Eight 2 x 3 glyph shapes as bitmasks (row-major, 6 bits). */
const SHAPES = [0b111101, 0b101111, 0b110110, 0b011011, 0b111011, 0b101101, 0b110111, 0b011110];

function drawGlyph(fb: Raster, x: number, y: number, g: Glyph): void {
  const bits = SHAPES[g.shape] as number;
  for (let i = 0; i < 6; i++) if (bits & (1 << (5 - i))) fb.set(x + (i % 2), y + Math.floor(i / 2), g.c);
}

function drawScreen(fb: Raster, f: number): void {
  const s = SCREEN;
  const line = Math.floor(f / LINE_FRAMES);
  const t = f % LINE_FRAMES;
  const left = s.x + 12;
  const bottomRow = s.y + 6 + (VISIBLE - 1) * ROW_H;
  // finished lines above the one being typed, scrolled up one row per line
  for (let k = 1; k < VISIBLE; k++) {
    const src = mod(line - k, LINES);
    const y = bottomRow - k * ROW_H;
    drawLineNumber(fb, s.x + 4, y, src);
    for (const g of PROGRAM[src] ?? []) drawGlyph(fb, left + g.x, y, g);
  }
  // the current line, typed one glyph per frame
  const cur = PROGRAM[line] ?? [];
  drawLineNumber(fb, s.x + 4, bottomRow, line);
  const typed = Math.min(cur.length, t);
  for (let i = 0; i < typed; i++) {
    const g = cur[i] as Glyph;
    drawGlyph(fb, left + g.x, bottomRow, g);
  }
  // the stepped block cursor: solid while typing, blinking when the line is done
  const last = typed > 0 ? (cur[typed - 1] as Glyph) : undefined;
  const cx = last ? left + last.x + 3 : left + (cur[0]?.x ?? 0);
  const done = t >= cur.length;
  if (!done || mod(t, 4) < 2) fb.rect(cx, bottomRow - 1, 3, 5, C.mark);
}

function drawLineNumber(fb: Raster, x: number, y: number, n: number): void {
  // a dim two-dot gutter mark that changes with the line
  fb.set(x, y + 1, C.slate);
  fb.set(x + 2, y + 1 + (n % 2), C.slate);
  if (n % 3 === 0) fb.set(x + 4, y + 2, C.slate);
}

/* ---------- the room ---------- */

/** Inside the round window's glass: the night shows through here, and the wall leaves it unpainted. */
function inGlass(x: number, y: number): boolean {
  const dx = x - WIN.x;
  const dy = y - WIN.y;
  const ri = WIN.r - 5;
  return dx * dx + dy * dy <= ri * ri + ri;
}

/** The night beyond the window, painted wider than the glass so it can slide behind the frame. */
function drawNight(fb: Raster): void {
  const { x: cx, y: cy } = WIN;
  const ro = WIN.r - 5 + 24;
  // the night sky, with the Milky Way as a stepped diagonal band
  fb.paint(cx - ro, cy - ro, ro * 2 + 1, ro * 2 + 1, (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    if (dx * dx + dy * dy > ro * ro + ro) return -1;
    const band = Math.abs(dx * 0.55 + dy * 0.85 + 4);
    if (band < 3) return dither4(x, y, 0.5) ? C.sea4 : C.slate;
    if (band < 7) return dither4(x, y, 0.5) ? C.slate : C.seaDeep;
    if (band < 11) return dither4(x, y, 0.25) ? C.slate : C.seaDeep;
    return C.seaDeep;
  });
}

function drawWall(fb: Raster): void {
  // dark panelled walls, around the window's glass
  fb.paint(0, 0, W, DESK, (x, y) => {
    if (inGlass(x, y)) return -1;
    const px = mod(x - 6, 40);
    const py = mod(y - 10, 48);
    if (px === 0 || py === 0) return C.ink;
    if (px === 1 || py === 1) return C.umber;
    if (px < 4 || py < 4 || px > 36 || py > 44) return C.umberDark;
    return hash(x >> 3, y >> 1, 111) < 0.05 ? C.ink : C.umberDark;
  });
  drawWindow(fb);
  drawStarChart(fb);
}

function drawCabin(fb: Raster): void {
  drawConsole(fb);
  drawDesk(fb);
}

/** The room in the steps that become its depth layers: the night beyond the window, the wall, the console and desk. */
const room = once(() => splitSteps(W, H, C.umberDark, [drawNight, drawWall, drawCabin]));

function drawWindow(fb: Raster): void {
  const { x: cx, y: cy, r } = WIN;
  // the frame's dark backing, everywhere but the glass
  const disc = new Raster(W, H, CLEAR);
  disc.fillCircle(cx, cy, r + 1, C.ink);
  fb.paint(cx - r - 1, cy - r - 1, r * 2 + 3, r * 2 + 3, (x, y) => (disc.get(x, y) === C.ink && !inGlass(x, y) ? C.ink : -1));
  fb.paint(cx - r, cy - r, r * 2 + 1, r * 2 + 1, (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    const d2 = dx * dx + dy * dy;
    if (d2 > r * r + r || d2 <= (r - 4) * (r - 4) + r - 4) return -1;
    const n = (-dx * 0.7 - dy * 0.7) / r;
    if (n > 0.6) return C.brassLight;
    if (n > 0.3) return dither4(x, y, 0.5) ? C.brassLight : C.brass;
    if (n < -0.5) return C.sepia;
    return C.brass;
  });
  fb.circle(cx, cy, r - 4, C.ink);
  const ri = r - 5;
  // cross bars of the window frame
  fb.hline(cx - ri, cx + ri, cy, C.umberDark);
  fb.vline(cx, cy - ri, cy + ri, C.umberDark);
  fb.hline(cx - ri, cx + ri, cy + 1, C.ink);
  fb.vline(cx + 1, cy - ri, cy + ri, C.ink);
  for (const [bx, by] of [
    [0, -r + 2],
    [r - 2, 0],
    [0, r - 2],
    [-r + 2, 0],
  ] as const) {
    fb.set(cx + bx, cy + by, C.brassLight);
  }
}

function drawStarChart(fb: Raster): void {
  const x = 8;
  const y = 22;
  fb.rect(x - 1, y - 1, 26, 40, C.ink);
  fb.rect(x, y, 24, 38, C.paperSunken);
  fb.rect(x + 1, y + 1, 22, 36, C.paperRaised);
  // a constellation: dots joined by faint lines
  const pts: ReadonlyArray<readonly [number, number]> = [
    [5, 6],
    [11, 9],
    [16, 7],
    [19, 14],
    [13, 19],
    [8, 25],
    [15, 30],
  ];
  for (let i = 0; i + 1 < pts.length; i++) {
    const a = pts[i] as readonly [number, number];
    const b = pts[i + 1] as readonly [number, number];
    fb.line(x + a[0], y + a[1], x + b[0], y + b[1], C.paperSunken);
  }
  for (const [px, py] of pts) {
    fb.set(x + px, y + py, C.slate);
  }
  fb.hline(x + 3, x + 12, y + 34, C.sepia);
  // pins
  fb.set(x + 2, y + 1, C.brass);
  fb.set(x + 21, y + 1, C.brass);
}

function drawConsole(fb: Raster): void {
  const s = SCREEN;
  // cabinet
  fb.rect(s.x - 10, s.y - 10, s.w + 20, DESK - s.y + 10, C.umber);
  fb.strokeRect(s.x - 10, s.y - 10, s.w + 20, DESK - s.y + 10, C.ink);
  fb.hline(s.x - 9, s.x + s.w + 8, s.y - 9, C.sepia);
  fb.vline(s.x - 9, s.y - 9, DESK - 1, C.sepia);
  // brass bezel around the screen
  roundRect(fb, s.x - 4, s.y - 4, s.w + 8, s.h + 8, 4, C.brass, C.ink);
  fb.hline(s.x - 1, s.x + s.w, s.y - 3, C.brassLight);
  fb.vline(s.x - 3, s.y, s.y + s.h - 1, C.brassLight);
  fb.hline(s.x - 1, s.x + s.w, s.y + s.h + 2, C.sepia);
  // screen with a faint grid
  roundRect(fb, s.x - 1, s.y - 1, s.w + 2, s.h + 2, 3, C.seaDeep, C.ink);
  for (let x = s.x + 8; x < s.x + s.w; x += 8) {
    for (let y = s.y + 1; y < s.y + s.h - 1; y += 2) fb.set(x, y, C.slate);
  }
  for (let y = s.y + 5; y < s.y + s.h; y += 12) {
    for (let x = s.x + 1; x < s.x + s.w - 1; x += 2) fb.set(x, y, C.slate);
  }
  // rivets and two small dials on the cabinet
  for (const [rx, ry] of [
    [s.x - 7, s.y - 7],
    [s.x + s.w + 6, s.y - 7],
  ] as const) {
    fb.set(rx, ry, C.brassLight);
  }
  for (const dx of [s.x + 8, s.x + s.w - 10]) {
    fb.fillCircle(dx, s.y + s.h + 8, 3, C.ink);
    fb.fillCircle(dx, s.y + s.h + 8, 2, C.brass);
    fb.set(dx - 1, s.y + s.h + 7, C.brassLight);
  }
  // nameplate
  fb.rect(s.x + s.w / 2 - 10, s.y + s.h + 6, 20, 5, C.brass);
  fb.hline(s.x + s.w / 2 - 10, s.x + s.w / 2 + 9, s.y + s.h + 6, C.brassLight);
  fb.hline(s.x + s.w / 2 - 7, s.x + s.w / 2 + 6, s.y + s.h + 8, C.sepia);
}

function drawDesk(fb: Raster): void {
  // desk top, lit by the screen
  fb.paint(0, DESK, W, 26, (x, y) => {
    if (y === DESK) return C.ink;
    const near = Math.abs(x - (SCREEN.x + SCREEN.w / 2)) < 64 - (y - DESK);
    const grain = (y - DESK) % 5 === 2 && hash(x >> 3, y, 121) < 0.6;
    if (near) return grain ? C.umber : dither4(x, y, 0.25) ? C.slate : C.sepia;
    return grain ? C.umberDark : C.umber;
  });
  fb.hline(0, W - 1, DESK + 26, C.woodLight);
  fb.hline(0, W - 1, DESK + 27, C.umber);
  fb.rect(0, DESK + 28, W, H - DESK - 28, C.umberDark);
  fb.hline(0, W - 1, DESK + 28, C.ink);
  // keyboard: rows of brass keys
  const kx = SCREEN.x + 2;
  const ky = DESK + 6;
  fb.rect(kx - 3, ky - 2, 104, 17, C.ink);
  fb.rect(kx - 2, ky - 1, 102, 15, C.umberDark);
  for (let row = 0; row < 3; row++) {
    const offset = row * 3;
    for (let k = 0; k < 15 - row; k++) {
      const x = kx + offset + k * 7;
      const y = ky + row * 5;
      fb.rect(x, y, 5, 3, C.brass);
      fb.hline(x, x + 4, y, C.brassLight);
      fb.hline(x, x + 4, y + 3, C.ink);
    }
  }
  // compass in a wooden box, seen from above
  const cx = 214;
  const cy = DESK + 13;
  fb.rect(cx - 19, cy - 9, 39, 18, C.sepia);
  fb.strokeRect(cx - 19, cy - 9, 39, 18, C.ink);
  fb.hline(cx - 18, cx + 19, cy - 8, C.woodLight);
  fb.fillEllipse(cx, cy, 15, 7, C.ink);
  fb.fillEllipse(cx, cy, 14, 6, C.brass);
  fb.fillEllipse(cx, cy, 12, 5, C.paperSunken);
  fb.fillEllipse(cx, cy - 1, 11, 4, C.paperRaised);
  for (const [tx, ty] of [
    [0, -5],
    [12, 0],
    [0, 5],
    [-12, 0],
    [8, -3],
    [-8, -3],
    [8, 3],
    [-8, 3],
  ] as const) {
    fb.set(cx + tx, cy + ty, C.inkMuted);
  }
  fb.hline(cx - 15, cx - 10, cy - 5, C.brassLight);
  // a rolled chart at the far end of the desk
  fb.rect(8, DESK + 12, 30, 6, C.paperSunken);
  fb.hline(8, 37, DESK + 12, C.paperRaised);
  fb.hline(8, 37, DESK + 17, C.inkMuted);
  fb.fillEllipse(38, DESK + 14, 1, 2, C.paperRaised);
  fb.set(38, DESK + 14, C.inkMuted);
  fb.vline(7, DESK + 12, DESK + 17, C.ink);
  fb.hline(14, 16, DESK + 13, C.sepia);
  fb.hline(14, 16, DESK + 16, C.sepia);
  fb.hline(9, 38, DESK + 19, C.umberDark);
  // a brass key: the one you bring yourself
  const keyX = 154;
  const keyY = DESK + 15;
  fb.circle(keyX, keyY, 2, C.brass);
  fb.set(keyX - 1, keyY - 2, C.brassLight);
  fb.hline(keyX + 3, keyX + 9, keyY, C.brass);
  fb.hline(keyX + 3, keyX + 9, keyY + 1, C.sepia);
  fb.vline(keyX + 7, keyY + 1, keyY + 2, C.brass);
  fb.vline(keyX + 9, keyY + 1, keyY + 3, C.brass);
  // a mug of tea on the desk
  const mx = 168;
  const my = DESK + 10;
  fb.rect(mx, my, 9, 9, C.paperSunken);
  fb.vline(mx, my, my + 8, C.paperRaised);
  fb.strokeRect(mx - 1, my - 1, 11, 11, C.ink);
  fb.hline(mx + 1, mx + 7, my, C.umber);
  fb.rect(mx + 10, my + 2, 2, 5, C.ink);
  fb.set(mx + 10, my + 3, C.paperSunken);
  fb.set(mx + 10, my + 4, C.paperSunken);
  fb.set(mx + 10, my + 5, C.paperSunken);
  fb.hline(mx + 1, mx + 8, my + 10, C.umberDark);
}

/* ---------- motion ---------- */

function drawStars(fb: Raster, f: number): void {
  const { x: cx, y: cy } = WIN;
  const ri = WIN.r - 6;
  for (let i = 0; i < 34; i++) {
    const sx = cx - ri + Math.floor(hash(i, 1, 131) * ri * 2);
    const sy = cy - ri + Math.floor(hash(i, 2, 131) * ri * 2);
    const dx = sx - cx;
    const dy = sy - cy;
    if (dx * dx + dy * dy > (ri - 1) * (ri - 1)) continue;
    // no star sits on the window's cross bars (they are drawn in front, on the wall layer)
    if (dx === 0 || dx === 1 || dy === 0 || dy === 1) continue;
    const tier = hash(i, 3, 131);
    const period = [12, 16, 24, 36, 48][Math.floor(hash(i, 4, 131) * 5)] ?? 24;
    const ph = mod(f + Math.floor(hash(i, 5, 131) * period), period);
    if (tier > 0.82) {
      fb.set(sx, sy, ph < 2 ? C.mark : C.paperRaised);
      if (ph < period / 2) {
        fb.set(sx - 1, sy, C.slate);
        fb.set(sx + 1, sy, C.slate);
        fb.set(sx, sy - 1, C.slate);
        fb.set(sx, sy + 1, C.slate);
      }
    } else if (tier > 0.45) {
      if (ph >= 2) fb.set(sx, sy, C.paperSunken);
    } else if (ph < period - 3) fb.set(sx, sy, C.sea3);
  }
}

function drawCompassNeedle(fb: Raster, f: number): void {
  const cx = 214;
  const cy = DESK + 12;
  // settles a pixel either side of north now and then
  const wob = [0, 0, 1, 0, 0, -1][Math.floor(mod(f, 72) / 12)] ?? 0;
  fb.line(cx + wob, cy - 4, cx, cy, C.amber);
  fb.line(cx, cy, cx - wob, cy + 4, C.inkMuted);
  fb.set(cx + wob, cy - 4, C.amber);
  fb.set(cx, cy, C.ink);
}

function drawSteam(fb: Raster, f: number): void {
  const mx = 172;
  const my = DESK + 7;
  const t = mod(Math.floor(f / 3), 4);
  const wisps: ReadonlyArray<ReadonlyArray<readonly [number, number]>> = [
    [
      [0, 0],
      [1, -2],
      [0, -4],
    ],
    [
      [1, 0],
      [0, -2],
      [1, -4],
    ],
    [
      [0, -1],
      [1, -3],
      [0, -5],
    ],
    [
      [1, -1],
      [0, -3],
      [1, -5],
    ],
  ];
  for (const [dx, dy] of wisps[t] ?? []) fb.set(mx + dx, my + dy, dy < -3 ? C.inkMuted : C.paperSunken);
}

/**
 * Back to front: the night and its stars beyond the window lag most and
 * slide behind the frame, the panelled wall less, the console and the desk
 * move with the page.
 */
const LAYERS: readonly SceneLayer[] = [
  {
    id: 'night',
    depth: 0.12,
    draw(fb, frame) {
      fb.blit(room()[0] as Sprite, 0, 0);
      drawStars(fb, frame);
    },
  },
  {
    id: 'wall',
    depth: 0.04,
    draw(fb) {
      fb.blit(room()[1] as Sprite, 0, 0);
    },
  },
  {
    id: 'console',
    depth: 0,
    draw(fb, frame) {
      fb.blit(room()[2] as Sprite, 0, 0);
      drawScreen(fb, frame);
      drawCompassNeedle(fb, frame);
      drawSteam(fb, frame);
    },
  },
];

export const code: Scene = {
  id: 'code',
  width: W,
  height: H,
  frames: FRAMES,
  fps: 6,
  still: 30,
  alt: 'A ship chart room at night. A brass console screen with a faint grid fills with lines of tiny glyphs behind a blinking block cursor, beside a round window full of stars, a pinned star chart, a compass, a brass key, and a mug of tea.',
  layers: LAYERS,
  draw(fb, frame) {
    drawLayers(LAYERS, fb, mod(frame, FRAMES));
  },
};
