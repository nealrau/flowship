/**
 * The laptop: an original pixel drawing of a thin, wedge-shaped laptop for
 * the specs section, open a little past upright and seen from the front and
 * a little to the left, looking down. A plain silver body built from a grey
 * ramp, a thin black border around the screen, the keyboard suggested in
 * rows of dark keys, a trackpad, and on the screen the hero's sunset with
 * FlowShip's speech bubble and a tiny waveform in it. No logo, no marks, no
 * text. The waveform pulses in a slow stepped loop (frame 0 is the still).
 *
 * Laid out from a small 3D model through one camera (literal sines and
 * cosines, so every engine draws the same pixels), filled as flat polygons,
 * with the screen's picture mapped onto the tilted lid. The body's greys are
 * its own ramp per lighting; the picture on the screen uses the scene
 * palette. Transparent around the laptop. Pure.
 */
import { C, paletteRgba } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { CLEAR, Raster, dither4 } from './raster.ts';
import { mod } from './scene.ts';

export const LAPTOP_WIDTH = 158;
export const LAPTOP_HEIGHT = 138;
export const LAPTOP_FRAMES = 16;
export const LAPTOP_FPS = 6;
export const LAPTOP_STILL = 0;
export const LAPTOP_ALT = 'A thin silver laptop, open, with a speech bubble and a small sound wave on its screen.';

/** Body roles, drawn as indices past the scene palette and mapped to greys per lighting. */
const R = {
  deckLight: 200,
  deck: 201,
  deckShade: 202,
  side: 203,
  sideDark: 204,
  outline: 205,
  key: 206,
  keyLight: 207,
  pad: 208,
  padEdge: 209,
  bezel: 210,
  bezelEdge: 211,
  lidEdge: 212,
  lidEdgeLight: 213,
  shadow: 214,
} as const;

/** Silver for each lighting: neutral greys, darker and cooler at dusk. Index by role - 200. */
const GREYS: Readonly<Record<PaletteName, readonly string[]>> = {
  day: ['#E8E9EB', '#D7D9DC', '#C4C7CB', '#A9ADB2', '#8E9297', '#4A4E53', '#2C2F33', '#55595E', '#CBCED1', '#AFB2B6', '#141518', '#2B2D31', '#B9BCC0', '#DCDEE1', '#C9C2B4'],
  dusk: ['#A9ACB1', '#95989D', '#81848A', '#686B70', '#55585C', '#1E2023', '#17191C', '#33363A', '#8A8D92', '#74777B', '#0B0C0E', '#1B1D20', '#7B7E83', '#9C9FA4', '#0D0C0A'],
};

// the camera: yaw -25 degrees (the hinge runs up and to the right), pitch 30 degrees down
const COS_Y = 0.9063;
const SIN_Y = -0.4226;
const COS_P = 0.866;
const SIN_P = 0.5;
const DIST = 700;
const CX = 4;
const CY = 107;

type P = readonly [number, number];

function proj(x: number, y: number, z: number): P {
  const x1 = x * COS_Y + z * SIN_Y;
  const z1 = -x * SIN_Y + z * COS_Y;
  const sy = -y * COS_P + z1 * SIN_P;
  const depth = y * SIN_P + z1 * COS_P;
  const s = DIST / (DIST - depth);
  return [CX + x1 * s, CY + sy * s];
}

// the model, in art units: base 120 wide, 80 deep, a wedge 1.5 thick at the front and 6 at the hinge
const W = 120;
const D = 80;
const FRONT = 1.5;
const BACK = 6;
// the lid: 74 tall, leaning back 10 degrees past upright, 1.5 thick
const L = 74;
const LC = 0.9848;
const LS = 0.1736;
const LT = 1.5;

const top = (z: number): number => FRONT + ((BACK - FRONT) * -z) / D;
/** A point on the deck: u across (0..W), v from the front edge back (0..D). */
const deck = (u: number, v: number): P => proj(u, top(-v), -v);
/** A point on the lid's face: u across, h up from the hinge. */
const lid = (u: number, h: number, inset = 0): P => proj(u, BACK + h * LC + inset * LS, -D - h * LS + inset * LC);

/**
 * The picture on the screen at (u, v), both 0..1 from the bottom-left of the
 * display: the hero's sunset over a strip of sea, and the speech bubble.
 */
function screen(u: number, v: number, frame: number, x: number, y: number): number {
  // the bubble: a rounded box in the middle, a tail at its lower left
  const bu = (u - 0.26) / 0.48;
  const bv = (v - 0.3) / 0.42;
  const inBox = bu >= 0 && bu <= 1 && bv >= 0 && bv <= 1;
  const corner = 0.12;
  const cu = Math.min(bu, 1 - bu);
  const cv = Math.min(bv, 1 - bv);
  const rounded = !(cu < corner && cv < corner * 1.4 && (corner - cu) ** 2 / corner ** 2 + (corner * 1.4 - cv) ** 2 / (corner * 1.4) ** 2 > 1);
  const tail = v < 0.3 && v > 0.18 && u > 0.3 && u < 0.36 + (v - 0.18) * 0.5 && u > 0.36 - (0.3 - v) * 0.9;
  if ((inBox && rounded) || tail) {
    // the waveform: seven bars that pulse, tallest in the middle
    if (inBox) {
      const bars = 7;
      const slot = (bu - 0.2) / 0.6;
      if (slot >= 0 && slot < 1) {
        const i = Math.floor(slot * bars);
        const within = slot * bars - i;
        if (within > 0.25 && within < 0.75) {
          const base = [0.25, 0.45, 0.7, 0.9, 0.7, 0.45, 0.25][i] ?? 0.3;
          const pulse = [1, 0.75, 0.55, 0.75, 1, 0.85, 0.6, 0.85][mod(Math.floor(frame / 2) + i, 8)] ?? 1;
          const h = base * pulse * 0.32;
          if (Math.abs(bv - 0.5) < h) return i % 2 ? C.amber : C.mark;
        }
      }
    }
    return C.paperRaised;
  }
  // the sea along the bottom, the sky above, in dithered bands
  if (v < 0.16) return v < 0.07 ? C.sea3 : dither4(x, y, 0.5) ? C.sea2 : C.sea3;
  if (v < 0.19) return C.sea1;
  const t = (v - 0.19) / 0.81;
  if (t < 0.25) return dither4(x, y, t * 4) ? C.sky3 : C.glow;
  if (t < 0.55) return dither4(x, y, (t - 0.25) / 0.3) ? C.sky2 : C.sky3;
  return dither4(x, y, (t - 0.55) / 0.45) ? C.sky1 : C.sky2;
}

/** Read a raster as it stood before a paint pass, so a pass never feeds on its own output. */
function frozen(fb: Raster): (x: number, y: number) => number {
  const snap = fb.data.slice();
  return (x, y) => (x < 0 || y < 0 || x >= fb.width || y >= fb.height ? CLEAR : (snap[y * fb.width + x] as number));
}

/** Draw one frame into a raster of exactly LAPTOP_WIDTH x LAPTOP_HEIGHT; clear around the laptop. */
export function drawLaptop(fb: Raster, frame: number): void {
  if (fb.width !== LAPTOP_WIDTH || fb.height !== LAPTOP_HEIGHT) throw new Error(`drawLaptop needs a ${LAPTOP_WIDTH} x ${LAPTOP_HEIGHT} raster`);
  const f = mod(Math.floor(frame), LAPTOP_FRAMES);
  fb.fill(CLEAR);

  // a soft contact shadow on the table, two dithered steps
  const shade = new Raster(LAPTOP_WIDTH, LAPTOP_HEIGHT, CLEAR);
  shade.polygon([proj(-3, 0, 3), proj(W + 4, 0, 3), proj(W + 4, 0, -D - 2), proj(-3, 0, -D - 2)], R.shadow);
  fb.paint(0, 0, LAPTOP_WIDTH, LAPTOP_HEIGHT, (x, y) => (shade.get(x, y) === R.shadow && dither4(x, y, 0.5) ? R.shadow : -1));

  // the base: left side and front edge in shade, then the deck
  fb.polygon([proj(0, 0, 0), proj(0, FRONT, 0), proj(0, BACK, -D), proj(0, 0, -D)], R.sideDark);
  fb.polygon([proj(0, 0, 0), proj(W, 0, 0), proj(W, FRONT, 0), proj(0, FRONT, 0)], R.side);
  fb.polygon([deck(0, 0), deck(W, 0), deck(W, D), deck(0, D)], R.deck);
  // light falls from the upper left: the front left of the deck is brightest, the back right in shade
  fb.paint(0, 0, LAPTOP_WIDTH, LAPTOP_HEIGHT, (x, y, cur) => {
    if (cur !== R.deck) return -1;
    const [fx, fy] = deck(0, 0);
    const t = (x - fx) / 150 - (y - fy) / 160;
    if (t < 0.08) return R.deckLight;
    if (t < 0.16) return dither4(x, y, 0.5) ? R.deckLight : R.deck;
    if (t > 0.62) return R.deckShade;
    if (t > 0.52) return dither4(x, y, 0.5) ? R.deckShade : R.deck;
    return -1;
  });
  // the keyboard: six rows of dark keys toward the hinge, the space bar in the front row
  const rows = [
    { v: 72, depth: 4, keys: 13 },
    { v: 66, depth: 5, keys: 13 },
    { v: 59.5, depth: 5, keys: 12 },
    { v: 53, depth: 5, keys: 11 },
    { v: 46.5, depth: 5, keys: 10 },
  ];
  const x0 = 9;
  const x1 = W - 9;
  for (const row of rows) {
    const pitch = (x1 - x0) / row.keys;
    for (let k = 0; k < row.keys; k++) {
      const a = x0 + k * pitch + 0.6;
      const b = a + pitch - 1.2;
      fb.polygon([deck(a, row.v - row.depth), deck(b, row.v - row.depth), deck(b, row.v), deck(a, row.v)], R.key);
    }
  }
  // front row: modifiers either side of a long space bar
  const fr = { v: 40, depth: 5 };
  const pieces: ReadonlyArray<readonly [number, number]> = [
    [x0, x0 + 7],
    [x0 + 8, x0 + 15],
    [x0 + 16, x0 + 25],
    [x0 + 26, x1 - 26],
    [x1 - 25, x1 - 16],
    [x1 - 15, x1 - 8],
    [x1 - 7, x1],
  ];
  for (const [a, b] of pieces) fb.polygon([deck(a + 0.6, fr.v - fr.depth), deck(b - 0.6, fr.v - fr.depth), deck(b - 0.6, fr.v), deck(a + 0.6, fr.v)], R.key);
  // a lit top edge on every key
  {
    const was = frozen(fb);
    fb.paint(0, 0, LAPTOP_WIDTH, LAPTOP_HEIGHT, (x, y, cur) => (cur === R.key && was(x, y - 1) !== R.key ? R.keyLight : -1));
  }
  // the trackpad
  fb.polygon([deck(W / 2 - 24, 5), deck(W / 2 + 24, 5), deck(W / 2 + 24, 31), deck(W / 2 - 24, 31)], R.pad);
  {
    const was = frozen(fb);
    fb.paint(0, 0, LAPTOP_WIDTH, LAPTOP_HEIGHT, (x, y, cur) => (cur === R.pad && (was(x, y + 1) !== R.pad || was(x + 1, y) !== R.pad) ? R.padEdge : -1));
  }

  // the lid: its left edge and top edge in silver, then the black border and the screen
  fb.polygon([lid(0, 0), lid(0, L), lid(0, L, -LT), lid(0, 0, -LT)], R.lidEdge);
  fb.polygon([lid(0, 0), lid(W, 0), lid(W, L), lid(0, L)], R.bezel);
  // the screen: map each pixel inside the display back onto the picture
  const s00 = lid(3, 5);
  const s10 = lid(W - 3, 5);
  const s01 = lid(3, L - 3);
  const s11 = lid(W - 3, L - 3);
  const ax = s10[0] - s00[0];
  const ay = s10[1] - s00[1];
  const bx = s01[0] - s00[0];
  const by = s01[1] - s00[1];
  const det = ax * by - ay * bx;
  const display = new Raster(LAPTOP_WIDTH, LAPTOP_HEIGHT, CLEAR);
  display.polygon([s00, s10, s11, s01], 1);
  for (let y = 0; y < LAPTOP_HEIGHT; y++) {
    for (let x = 0; x < LAPTOP_WIDTH; x++) {
      if (display.get(x, y) !== 1) continue;
      const px = x + 0.5 - s00[0];
      const py = y + 0.5 - s00[1];
      const u = (px * by - py * bx) / det;
      const v = (ax * py - ay * px) / det;
      fb.set(x, y, screen(Math.max(0, Math.min(1, u)), Math.max(0, Math.min(1, v)), f, x, y));
    }
  }
  // the bubble's ink outline, drawn on the screen's own pixels
  {
    const was = frozen(fb);
    const inside = (c: number): boolean => c === C.paperRaised || c === C.mark || c === C.amber;
    fb.paint(0, 0, LAPTOP_WIDTH, LAPTOP_HEIGHT, (x, y, cur) => {
      if (!inside(cur)) return -1;
      return !inside(was(x - 1, y)) || !inside(was(x + 1, y)) || !inside(was(x, y - 1)) || !inside(was(x, y + 1)) ? C.ink : -1;
    });
  }

  // a dark outline around the whole laptop, where it meets the page
  {
    const was = frozen(fb);
    const body = (c: number): boolean => c !== CLEAR && c !== R.shadow;
    fb.paint(0, 0, LAPTOP_WIDTH, LAPTOP_HEIGHT, (x, y, cur) => {
      if (body(cur)) return -1;
      return body(was(x - 1, y)) || body(was(x + 1, y)) || body(was(x, y - 1)) || body(was(x, y + 1)) ? R.outline : -1;
    });
  }
}

/** One frame as RGBA in a lighting: the body's greys and the scene palette, transparent around it. */
export function renderLaptop(frame: number, palette: PaletteName): { width: number; height: number; rgba: Uint8ClampedArray } {
  const fb = new Raster(LAPTOP_WIDTH, LAPTOP_HEIGHT, CLEAR);
  drawLaptop(fb, frame);
  return { width: LAPTOP_WIDTH, height: LAPTOP_HEIGHT, rgba: laptopToRgba(fb.data, palette) };
}

/** Map a laptop raster to RGBA (writing into `out` when it fits). */
export function laptopToRgba(indices: Uint8Array, palette: PaletteName, out?: Uint8ClampedArray): Uint8ClampedArray {
  const lut = paletteRgba(palette);
  const greys = GREYS[palette].map((h) => {
    const n = Number.parseInt(h.slice(1), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  });
  const rgba = out && out.length === indices.length * 4 ? out : new Uint8ClampedArray(indices.length * 4);
  for (let i = 0, o = 0; i < indices.length; i++, o += 4) {
    const c = indices[i] as number;
    if (c === CLEAR) {
      rgba[o + 3] = 0;
      continue;
    }
    if (c >= 200) {
      const g = greys[c - 200] ?? [255, 0, 255];
      rgba[o] = g[0] as number;
      rgba[o + 1] = g[1] as number;
      rgba[o + 2] = g[2] as number;
    } else {
      rgba[o] = lut[c * 4] as number;
      rgba[o + 1] = lut[c * 4 + 1] as number;
      rgba[o + 2] = lut[c * 4 + 2] as number;
    }
    rgba[o + 3] = 255;
  }
  return rgba;
}
