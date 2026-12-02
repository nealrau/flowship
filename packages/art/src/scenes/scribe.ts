/**
 * Scribe: the captain's cabin desk at night. Voice arrives through a brass
 * speaking tube as stepped ripples, and the open logbook writes itself word
 * by word. When the page is full it turns, which closes the loop.
 */
import { C } from '../palette.ts';
import { Raster, dither4, hash } from '../raster.ts';
import type { Sprite } from '../raster.ts';
import { arc } from '../kit.ts';
import { drawLayers, mod, splitSteps } from '../scene.ts';
import type { Scene, SceneLayer } from '../scene.ts';

const W = 256;
const H = 160;
/** 30 words at one per 2 frames, a hold, the page turn, a hold: 12 s at 6 fps. */
const FRAMES = 72;
const WRITE_END = 60;
const TURN_START = 64;

const LAMP = { x: 212, y: 33 } as const;
const DESK_TOP = 96;
const DESK_LIP = 122;
const PORT = { x: 50, y: 48, r: 24 } as const;
const HORN = { x: 123, y: 61 } as const;

/* ---------- light ---------- */

/** Lamp light level 0..3 at a pixel, with stepped dithered rings. */
function light(x: number, y: number, flick: number): number {
  const dx = x - LAMP.x;
  const dy = (y - LAMP.y - 6) * 0.85;
  const d = Math.sqrt(dx * dx + dy * dy) - flick;
  let lv = 3;
  const rings = [19, 44, 78];
  for (let i = 0; i < rings.length; i++) {
    const t = (d - (rings[i] as number)) / 6 + 0.5;
    if (t >= 1 || (t > 0 && dither4(x, y, t))) lv = 2 - i;
    else break;
  }
  return lv;
}

const WALL = [C.umberDark, C.umber, C.sepia, C.woodLight];
const WALL_SEAM = [C.ink, C.umberDark, C.umber, C.sepia];
const DESK = [C.umber, C.sepia, C.woodLight, C.woodLight];
const DESK_GRAIN = [C.umberDark, C.umber, C.sepia, C.sepia];
const FRONT = [C.umberDark, C.umberDark, C.umber, C.umber];

function drawWall(fb: Raster, flick: number): void {
  // wall planks
  fb.paint(0, 0, W, DESK_TOP, (x, y) => {
    const lv = light(x, y, flick);
    const px = (x + 5) % 15;
    if (px === 0) return WALL_SEAM[lv] as number;
    if (px === 1 && lv > 0) return WALL_SEAM[Math.max(0, lv - 1)] as number;
    if (hash(x, y >> 2, 3) < 0.06) return WALL_SEAM[lv] as number;
    return WALL[lv] as number;
  });
  // ceiling beam
  fb.paint(0, 0, W, 7, (x, y) => {
    const lv = Math.max(0, light(x, y + 10, flick) - 1);
    if (y === 6) return C.ink;
    if (y === 5) return WALL_SEAM[lv] as number;
    if (y === 0) return C.umberDark;
    return hash(x >> 3, y, 4) < 0.2 ? (WALL_SEAM[lv] as number) : (WALL[lv] as number);
  });
}

function drawDesk(fb: Raster, flick: number): void {
  // desk top, lip and front
  fb.paint(0, DESK_TOP, W, DESK_LIP - DESK_TOP, (x, y) => {
    const lv = light(x, y - 18, flick);
    if (y === DESK_TOP) return C.umberDark;
    const grain = (y - DESK_TOP) % 6 === 3 && hash(x >> 3, y, 5) < 0.7;
    return grain ? (DESK_GRAIN[lv] as number) : (DESK[lv] as number);
  });
  fb.paint(0, DESK_LIP, W, H - DESK_LIP, (x, y) => {
    const lv = light(x, DESK_LIP - 14, flick);
    if (y === DESK_LIP) return lv >= 2 ? C.brassLight : C.woodLight;
    if (y === DESK_LIP + 1) return DESK[Math.max(0, lv - 1)] as number;
    if (y === DESK_LIP + 2) return C.ink;
    // under the overhang the desk front stays in shadow
    return y < DESK_LIP + 6 ? C.umberDark : (FRONT[Math.min(1, lv)] as number);
  });
  // drawer fronts and brass pulls
  for (const dx of [36, 150]) {
    fb.strokeRect(dx, DESK_LIP + 8, 70, 22, C.umberDark);
    fb.hline(dx + 1, dx + 68, DESK_LIP + 9, C.umber);
    fb.rect(dx + 31, DESK_LIP + 17, 8, 3, C.brass);
    fb.hline(dx + 32, dx + 37, DESK_LIP + 17, C.brassLight);
    fb.hline(dx + 31, dx + 38, DESK_LIP + 20, C.umberDark);
  }
}

/* ---------- porthole ---------- */

function drawPorthole(fb: Raster, frame: number): void {
  const { x: cx, y: cy, r } = PORT;
  // brass ring, lit from the lamp on the right
  fb.fillCircle(cx, cy, r + 1, C.ink);
  fb.paint(cx - r, cy - r, r * 2 + 1, r * 2 + 1, (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    const d2 = dx * dx + dy * dy;
    if (d2 > r * r + r || d2 <= 20 * 20 + 20) return -1;
    const n = (dx * 0.6 - dy * 0.8) / r;
    if (n > 0.55) return C.brassLight;
    if (n > 0.25) return dither4(x, y, 0.5) ? C.brassLight : C.brass;
    if (n < -0.55) return C.sepia;
    if (n < -0.3) return dither4(x, y, 0.5) ? C.sepia : C.brass;
    return C.brass;
  });
  fb.circle(cx, cy, 21, C.umberDark);
  // bolts
  const bolts: Array<[number, number]> = [
    [0, -22],
    [16, -16],
    [22, 0],
    [16, 16],
    [0, 22],
    [-16, 16],
    [-22, 0],
    [-16, -16],
  ];
  for (const [bx, by] of bolts) {
    fb.set(cx + bx, cy + by, C.brassLight);
    fb.set(cx + bx - 1, cy + by + 1, C.sepia);
  }
  // the night outside, clipped to the glass
  const hz = cy + 6;
  const tick = Math.floor(frame / 3);
  fb.paint(cx - 20, cy - 20, 41, 41, (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    if (dx * dx + dy * dy > 20 * 20 + 20) return -1;
    if (y < hz) {
      if (y < cy - 8) return C.seaDeep;
      if (y < cy - 2) return dither4(x, y, (y - (cy - 8)) / 6) ? C.slate : C.seaDeep;
      return C.slate;
    }
    if (y === hz) return C.sea4;
    // moon path on the water
    const mx = cx + 8;
    const spread = 1 + (y - hz) * 0.45;
    if (Math.abs(x - mx) <= spread && hash(x, y, tick % 8) < 0.45) return (y - hz) % 2 === 0 ? C.paperSunken : C.sea3;
    if ((y - hz) % 3 === 1 && hash(x >> 1, y, 9) < 0.3) return C.slate;
    return y < hz + 6 ? C.slate : C.seaDeep;
  });
  // the moon
  fb.fillCircle(cx + 8, cy - 10, 3, C.paperRaised);
  fb.set(cx + 6, cy - 9, C.paperSunken);
  fb.set(cx + 7, cy - 8, C.paperSunken);
  // stars that twinkle
  const starList: Array<[number, number]> = [
    [-12, -12],
    [-4, -16],
    [-14, -4],
    [3, -6],
    [14, -14],
    [-7, -8],
  ];
  starList.forEach(([sx, sy], i) => {
    const on = mod(frame + i * 7, 18) > 2;
    if (on) fb.set(cx + sx, cy + sy, i % 3 === 0 ? C.paperRaised : C.paperSunken);
  });
  // a far lighthouse blinking on the horizon
  if (mod(frame, 24) < 4) {
    fb.set(cx - 11, hz - 1, C.mark);
    if (mod(frame, 24) === 1) fb.set(cx - 11, hz - 2, C.amber);
  }
  // glass sheen
  fb.line(cx - 13, cy - 6, cx - 7, cy - 12, C.slate);
  fb.line(cx - 12, cy - 3, cx - 4, cy - 11, C.slate);
}

/* ---------- speaking tube and recording light ---------- */

function drawTube(fb: Raster): void {
  const px = 100;
  // vertical pipe from the beam
  for (let y = 7; y <= 52; y++) pipeRow(fb, px, y);
  // collars
  for (const cy of [12, 36]) {
    fb.hline(px - 3, px + 3, cy, C.ink);
    fb.hline(px - 3, px + 3, cy + 1, C.brassLight);
    fb.hline(px - 3, px + 3, cy + 2, C.brass);
    fb.hline(px - 3, px + 3, cy + 3, C.sepia);
    fb.hline(px - 3, px + 3, cy + 4, C.ink);
  }
  // elbow: a quarter ring turning right
  const ex = px + 8;
  const ey = 52;
  fb.paint(px - 3, ey, 12, 14, (x, y) => {
    if (x > ex) return -1;
    const dx = x - ex;
    const dy = y - ey;
    const d = Math.sqrt(dx * dx + dy * dy);
    if (d < 5.5 || d > 11.5) return -1;
    if (d < 6.5 || d > 10.5) return C.ink;
    const t = (d - 6.5) / 4;
    return t < 0.25 ? C.sepia : t < 0.5 ? C.brass : t < 0.75 ? C.brassLight : C.brass;
  });
  // short run and the flared horn, opening to the right
  for (let x = ex; x <= ex + 3; x++) {
    fb.set(x, 57, C.ink);
    fb.set(x, 58, C.brass);
    fb.set(x, 59, C.brassLight);
    fb.set(x, 60, C.brass);
    fb.set(x, 61, C.brass);
    fb.set(x, 62, C.sepia);
    fb.set(x, 63, C.ink);
  }
  fb.polygon(
    [
      [ex + 4, 57],
      [HORN.x - 1, 52],
      [HORN.x - 1, 70],
      [ex + 4, 64],
    ],
    C.brass,
  );
  fb.line(ex + 4, 57, HORN.x - 1, 52, C.ink);
  fb.line(ex + 4, 63, HORN.x - 1, 70, C.ink);
  fb.line(ex + 5, 58, HORN.x - 2, 54, C.brassLight);
  fb.line(ex + 5, 62, HORN.x - 2, 68, C.sepia);
  // the mouth
  fb.fillEllipse(HORN.x, HORN.y, 1, 8, C.ink);
  fb.vline(HORN.x + 1, 54, 68, C.brassLight);
  fb.set(HORN.x + 1, 53, C.brass);
  fb.set(HORN.x + 1, 69, C.sepia);
  // recording light: lit while the mic is open, which in this scene is always
  const lx = px + 10;
  const ly = 27;
  fb.hline(px + 4, lx - 3, ly + 3, C.ink);
  fb.hline(px + 4, lx - 3, ly + 2, C.brass);
  fb.fillCircle(lx, ly + 2, 3, C.ink);
  fb.fillCircle(lx, ly + 2, 2, C.brass);
  fb.rect(lx - 1, ly + 1, 3, 3, C.live);
  fb.set(lx - 1, ly + 1, C.paperRaised);
  fb.set(lx + 2, ly + 2, C.brassLight);
}

function pipeRow(fb: Raster, px: number, y: number): void {
  fb.set(px - 3, y, C.ink);
  fb.set(px - 2, y, C.sepia);
  fb.set(px - 1, y, C.brass);
  fb.set(px, y, C.brassLight);
  fb.set(px + 1, y, C.brass);
  fb.set(px + 2, y, C.brass);
  fb.set(px + 3, y, C.ink);
}

/** Voice ripples leave the horn toward the book, one every 4 frames while speaking. */
function drawRipples(fb: Raster, frame: number): void {
  for (let spawn = 0; spawn < WRITE_END; spawn += 4) {
    const age = frame - spawn;
    if (age < 0 || age > 8) continue;
    const r = 4 + age * 4;
    const c = age < 3 ? C.brassLight : age < 6 ? C.brass : C.sepia;
    const under = age < 3 ? C.brass : age < 6 ? C.sepia : C.umber;
    arc(fb, HORN.x + 1, HORN.y, r - 1, 0.62, 0.78, 0.74, under, under);
    arc(fb, HORN.x + 1, HORN.y, r, 0.62, 0.78, 0.74, c, under);
  }
}

/* ---------- the logbook ---------- */

const PAGE = {
  leftOuter: 121,
  spineL: 167,
  spineR: 168,
  rightOuter: 214,
  top: 99,
  bottom: 120,
} as const;

const LINE_Y = [103, 106, 109, 112, 115, 118] as const;

/** Word layout for one page: [line, x offset, length]; the same text on both pages. */
const WORDS: ReadonlyArray<readonly [number, number, number]> = (() => {
  const out: Array<readonly [number, number, number]> = [];
  const width = 38;
  LINE_Y.forEach((_, line) => {
    let x = line === 0 ? 4 : 0;
    const limit = line === LINE_Y.length - 1 ? 22 : width;
    let k = 0;
    while (out.length < 30) {
      const len = 2 + Math.floor(hash(line, k, 77) * 7);
      if (x + len > limit) break;
      out.push([line, x, len]);
      x += len + 2;
      k++;
    }
  });
  return out.slice(0, 30);
})();

function pageTop(x: number, spine: number): number {
  const d = Math.abs(x - spine);
  return d <= 1 ? PAGE.top + 2 : d <= 5 ? PAGE.top + 1 : PAGE.top;
}

function drawBook(fb: Raster, frame: number): void {
  const p = PAGE;
  // shadow and leather cover
  fb.hline(p.leftOuter - 1, p.rightOuter + 3, p.bottom + 3, C.umberDark);
  fb.rect(p.leftOuter - 3, p.top + 2, p.rightOuter - p.leftOuter + 7, p.bottom - p.top + 1, C.umber);
  fb.hline(p.leftOuter - 3, p.rightOuter + 3, p.bottom + 2, C.umberDark);
  fb.set(p.leftOuter - 3, p.top + 2, C.umberDark);
  fb.set(p.rightOuter + 3, p.top + 2, C.umberDark);
  // page block edges
  fb.hline(p.leftOuter - 1, p.spineL, p.bottom + 1, C.paperSunken);
  fb.hline(p.spineR, p.rightOuter + 1, p.bottom + 1, C.paperSunken);
  fb.vline(p.leftOuter - 1, p.top + 1, p.bottom, C.paperSunken);
  fb.vline(p.rightOuter + 1, p.top + 1, p.bottom, C.paperSunken);
  // pages
  for (let x = p.leftOuter; x <= p.spineL; x++) page(fb, x, pageTop(x, p.spineL), p.spineL - x);
  for (let x = p.spineR; x <= p.rightOuter; x++) page(fb, x, pageTop(x, p.spineR), x - p.spineR);
  fb.vline(p.spineL, p.top + 2, p.bottom, C.paperSunken);
  fb.vline(p.spineR, p.top + 2, p.bottom, C.inkMuted);

  const f = mod(frame, FRAMES);
  // left page: the finished page
  for (const [line, x, len] of WORDS) fb.hline(p.leftOuter + 3 + x, p.leftOuter + 2 + x + len, LINE_Y[line] as number, C.ink);
  // right page: words arrive one every 2 frames; once the page lifts, a blank page lies beneath
  const shown = f < WRITE_END ? Math.floor(f / 2) + 1 : f < TURN_START ? WORDS.length : 0;
  let headX = p.spineR + 5;
  let headY: number = LINE_Y[0];
  for (let i = 0; i < shown; i++) {
    const w = WORDS[i];
    if (!w) break;
    const [line, x, len] = w;
    const y = LINE_Y[line] as number;
    fb.hline(p.spineR + 5 + x, p.spineR + 4 + x + len, y, i === shown - 1 && f < WRITE_END ? C.sepia : C.ink);
    headX = p.spineR + 4 + x + len + 2;
    headY = y;
  }
  // the caret: solid while words arrive, blinking while it waits
  const blinkOn = mod(f, 6) < 3;
  const turning = f >= TURN_START && f < TURN_START + 6;
  if (!turning && (f < WRITE_END || blinkOn)) fb.vline(headX, headY - 1, headY + 1, C.sepia);
  if (turning) drawTurningPage(fb, f - TURN_START);
}

function page(fb: Raster, x: number, top: number, fromSpine: number): void {
  for (let y = top; y <= PAGE.bottom; y++) {
    let c: number = C.paperRaised;
    if (fromSpine <= 1) c = C.paperSunken;
    else if (fromSpine === 2 && dither4(x, y, 0.5)) c = C.paperSunken;
    if (y === PAGE.bottom) c = C.paperSunken;
    fb.set(x, y, c);
  }
}

/** The right page lifts, stands, and lays down on the left: five steps. */
function drawTurningPage(fb: Raster, step: number): void {
  const s = PAGE.spineR;
  const shapes: ReadonlyArray<ReadonlyArray<readonly [number, number]>> = [
    [
      [s, PAGE.top + 2],
      [s + 40, PAGE.top - 3],
      [s + 42, PAGE.bottom - 4],
      [s, PAGE.bottom],
    ],
    [
      [s, PAGE.top + 2],
      [s + 24, PAGE.top - 12],
      [s + 26, PAGE.bottom - 14],
      [s, PAGE.bottom],
    ],
    [
      [s - 1, PAGE.top + 2],
      [s + 2, PAGE.top - 18],
      [s + 4, PAGE.bottom - 18],
      [s, PAGE.bottom],
    ],
    [
      [s - 1, PAGE.top + 2],
      [s - 25, PAGE.top - 12],
      [s - 27, PAGE.bottom - 14],
      [s - 1, PAGE.bottom],
    ],
    [
      [s - 1, PAGE.top + 2],
      [s - 41, PAGE.top - 3],
      [s - 43, PAGE.bottom - 4],
      [s - 1, PAGE.bottom],
    ],
  ];
  const shape = shapes[step];
  if (!shape) return;
  fb.polygon(shape, step === 2 ? C.paperSunken : C.paperRaised);
  for (let i = 0; i < shape.length; i++) {
    const a = shape[i] as readonly [number, number];
    const b = shape[(i + 1) % shape.length] as readonly [number, number];
    if (i === 3) continue;
    fb.line(a[0], a[1], b[0], b[1], i === 1 ? C.paperSunken : C.inkMuted);
  }
}

/* ---------- lamp, inkwell, quill ---------- */

function drawLamp(fb: Raster, frame: number): void {
  const x = LAMP.x;
  // chain
  for (let y = 7; y <= 18; y++) {
    if (y % 3 === 1) {
      fb.set(x - 1, y, C.inkMuted);
      fb.set(x + 1, y, C.inkMuted);
    } else fb.set(x, y, C.inkMuted);
  }
  // handle ring and cap
  fb.circle(x, 20, 2, C.brass);
  fb.set(x, 18, C.brassLight);
  for (let j = 0; j < 4; j++) {
    const hw = 2 + j;
    fb.hline(x - hw, x + hw, 22 + j, C.brass);
    fb.set(x - hw, 22 + j, C.brassLight);
    fb.set(x + hw, 22 + j, C.sepia);
  }
  fb.hline(x - 6, x + 6, 26, C.ink);
  // glass chimney with a flame
  const g0 = 27;
  const g1 = 40;
  fb.rect(x - 5, g0, 11, g1 - g0 + 1, C.amber);
  fb.paint(x - 4, g0, 9, g1 - g0 + 1, (px, py) => {
    const dx = px - x;
    const dy = (py - 34) * 0.7;
    const d = dx * dx + dy * dy;
    if (d < 5) return C.paperRaised;
    if (d < 11) return C.mark;
    if (d < 18) return dither4(px, py, 0.5) ? C.mark : C.amber;
    return -1;
  });
  const flame = Math.floor(hash(Math.floor(frame / 2), 0, 91) * 3);
  const tips: ReadonlyArray<ReadonlyArray<readonly [number, number]>> = [
    [
      [0, 29],
      [0, 30],
    ],
    [
      [-1, 29],
      [0, 30],
    ],
    [
      [1, 29],
      [0, 30],
      [0, 28],
    ],
  ];
  for (const [dx, y] of tips[flame] ?? []) fb.set(x + dx, y, C.paperRaised);
  // frame bars
  fb.vline(x - 6, g0, g1, C.ink);
  fb.vline(x + 6, g0, g1, C.ink);
  fb.vline(x - 5, g0, g1, C.brass);
  fb.vline(x + 5, g0, g1, C.sepia);
  fb.vline(x, g0, 30, C.brass);
  // base
  fb.hline(x - 6, x + 6, g1 + 1, C.ink);
  fb.hline(x - 6, x + 6, g1 + 2, C.brassLight);
  fb.hline(x - 5, x + 5, g1 + 3, C.brass);
  fb.hline(x - 4, x + 4, g1 + 4, C.sepia);
  fb.hline(x - 3, x + 3, g1 + 5, C.ink);
}

function drawInkwell(fb: Raster): void {
  const x = 236;
  const base = 117;
  // shadow on the desk, away from the lamp
  fb.hline(x - 12, x + 7, base + 1, C.umber);
  fb.hline(x - 10, x - 6, base + 2, C.umber);
  // quill: a long feather leaning back over the desk
  const qx0 = x - 1;
  const qy0 = base - 12;
  const len = 30;
  for (let k = 0; k < len; k++) {
    const t = k / len;
    const cx = qx0 - Math.round(k * 0.55);
    const cy = qy0 - k;
    const half = t < 0.12 ? 0 : t < 0.3 ? 1 : t < 0.85 ? 2 : 1;
    if (half > 0) {
      fb.hline(cx - half, cx + half, cy, C.paperRaised);
      fb.set(cx + half, cy, C.paperSunken);
      if (k % 5 === 3) fb.set(cx - half, cy, C.paperSunken);
    }
    fb.set(cx, cy, t < 0.3 ? C.sepia : C.paperSunken);
  }
  // bottle: squat dark glass with a lamp glint
  fb.fillEllipse(x, base - 5, 8, 5, C.ink);
  fb.rect(x - 8, base - 5, 17, 5, C.ink);
  fb.hline(x - 7, x + 7, base, C.ink);
  fb.hline(x - 6, x - 2, base - 7, C.slate);
  fb.set(x - 7, base - 6, C.slate);
  fb.set(x + 5, base - 7, C.amber);
  fb.set(x + 6, base - 6, C.amber);
  // brass collar and lid hinge
  fb.rect(x - 4, base - 12, 9, 3, C.brass);
  fb.hline(x - 4, x + 4, base - 12, C.brassLight);
  fb.hline(x - 4, x + 4, base - 9, C.sepia);
  fb.hline(x - 3, x + 3, base - 13, C.ink);
  fb.set(x + 4, base - 13, C.brass);
}

/** Two closed logbooks stacked at the far end of the desk, out of the lamp. */
function drawBookStack(fb: Raster): void {
  const books: ReadonlyArray<readonly [number, number, number, number, number]> = [
    // x, top y, width, height, cover color
    [22, 109, 46, 7, C.slate],
    [27, 102, 38, 7, C.umber],
  ];
  fb.hline(20, 70, 117, C.umberDark);
  for (const [x, y, w, h, cover] of books) {
    fb.rect(x, y, w, h, cover);
    fb.strokeRect(x, y, w, h, C.ink);
    // page block on the fore-edge side
    fb.rect(x + w - 6, y + 1, 5, h - 2, C.paperSunken);
    for (let yy = y + 2; yy < y + h - 1; yy += 2) fb.hline(x + w - 6, x + w - 2, yy, C.paperRaised);
    // spine bands
    fb.vline(x + 4, y + 1, y + h - 2, C.brass);
    fb.vline(x + 9, y + 1, y + h - 2, C.brass);
    fb.hline(x + 1, x + w - 8, y + 1, cover === C.slate ? C.sea4 : C.sepia);
  }
}

/* ---------- scene ---------- */

/** The lamp-lit room for one flicker step, as its two depth layers: the wall (with porthole and tube) and the desk. */
const roomCache = new Map<number, readonly Sprite[]>();

function room(flick: number): readonly Sprite[] {
  let r = roomCache.get(flick);
  if (!r) {
    r = splitSteps(W, H, C.ink, [
      (fb) => {
        drawWall(fb, flick);
        drawPorthole(fb, 0);
        drawTube(fb);
      },
      (fb) => {
        drawDesk(fb, flick);
        drawBookStack(fb);
      },
    ]);
    roomCache.set(flick, r);
  }
  return r;
}

function flickAt(frame: number): number {
  return [0, 1, 0, -1, 2, 0, 1, -1][Math.floor(hash(Math.floor(frame / 2), 7, 13) * 8)] ?? 0;
}

/**
 * Back to front. The wall with its porthole and speaking tube lags most; the
 * desk, the book and the inkwell a little less; the voice ripples ride with
 * the tube they come from; the hanging lamp moves with the page.
 */
const LAYERS: readonly SceneLayer[] = [
  {
    id: 'wall',
    depth: 0.04,
    draw(fb, frame) {
      fb.blit(room(flickAt(frame))[0] as Sprite, 0, 0);
      drawPorthole(fb, frame);
    },
  },
  {
    id: 'desk',
    depth: 0.02,
    draw(fb, frame) {
      fb.blit(room(flickAt(frame))[1] as Sprite, 0, 0);
      drawBook(fb, frame);
      drawInkwell(fb);
    },
  },
  {
    id: 'voice',
    depth: 0.04,
    draw(fb, frame) {
      drawRipples(fb, frame);
    },
  },
  {
    id: 'lamp',
    depth: 0,
    draw(fb, frame) {
      drawLamp(fb, frame);
    },
  },
];

export const scribe: Scene = {
  id: 'scribe',
  width: W,
  height: H,
  frames: FRAMES,
  fps: 6,
  still: 40,
  alt: 'A lamplit cabin desk at night beside a porthole. Sound ripples flow from a brass speaking tube with a small red recording light, and an open logbook writes itself line by line, its quill resting in the inkwell.',
  layers: LAYERS,
  draw(fb, frame) {
    drawLayers(LAYERS, fb, mod(frame, FRAMES));
  },
};
