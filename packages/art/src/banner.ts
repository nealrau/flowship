/**
 * The banner: the name in tall display capitals for the footer, raised and
 * colored like the hero's sunset. Only the footer uses it; the logo and the
 * badge stay grey.
 *
 * The display alphabet is 13 art pixels tall: slab serifs, 3 pixel stems and
 * 2 pixel bars (steady stroke contrast), and cut corners. Letters it does not
 * draw fall back to the 7 pixel wordmark capitals doubled (14 rows, cropped
 * to 13). Each letter takes a face color from a sunset ramp that runs across
 * the word (gold, orange, coral, a warm rose), with dithered steps between
 * stops; a pale warm highlight along the top and left of every stroke and a
 * shade along the bottom and right; an extrusion `depth` pixels toward the
 * lower right in stepped, deeper hues of the letter's own color, dithered
 * between steps; a 1 pixel dark outline around it all; and a hard cast shadow
 * in sea teal. A dusk variant brightens the faces for the night page. Pure.
 */
import type { PaletteName } from './palette.ts';
import { dither4 } from './raster.ts';
import { WORDMARK_ROWS, wordmark } from './wordmark.ts';

export const BANNER_ROWS = 13;
/** Blank columns between letters: room for each letter's extrusion. */
const TRACK = 3;

/** '#' is ink. Rows are 13; every row of a glyph has the glyph's width. */
const GLYPHS: Readonly<Record<string, readonly string[]>> = {
  F: [
    '.##########',
    '###########',
    '.###....###',
    '.###.....##',
    '.###.......',
    '.###...#...',
    '.########..',
    '.########..',
    '.###...#...',
    '.###.......',
    '.###.......',
    '#######....',
    '.#####.....',
  ],
  L: [
    '.#####.....',
    '#######....',
    '.###.......',
    '.###.......',
    '.###.......',
    '.###.......',
    '.###.......',
    '.###.......',
    '.###.......',
    '.###.....##',
    '.###....###',
    '###########',
    '.##########',
  ],
  O: [
    '...#######...',
    '.###########.',
    '####.....####',
    '###.......###',
    '###.......###',
    '###.......###',
    '###.......###',
    '###.......###',
    '###.......###',
    '###.......###',
    '####.....####',
    '.###########.',
    '...#######...',
  ],
  W: [
    '#####.....#####',
    '.###.......###.',
    '.###.......###.',
    '.###.......###.',
    '.###...#...###.',
    '.###..###..###.',
    '.###..###..###.',
    '.###.#####.###.',
    '.#####.#####.#.',
    '.####...####...',
    '.###.....###...',
    '.##.......##...',
    '.#.........#...',
  ],
  S: [
    '..########.',
    '.##########',
    '####....###',
    '###......##',
    '####.......',
    '.########..',
    '..#########',
    '.......####',
    '........###',
    '##......###',
    '###....####',
    '##########.',
    '.########..',
  ],
  H: [
    '#####...#####',
    '.###.....###.',
    '.###.....###.',
    '.###.....###.',
    '.###.....###.',
    '.###########.',
    '.###########.',
    '.###.....###.',
    '.###.....###.',
    '.###.....###.',
    '.###.....###.',
    '.###.....###.',
    '#####...#####',
  ],
  I: [
    '#######',
    '.#####.',
    '..###..',
    '..###..',
    '..###..',
    '..###..',
    '..###..',
    '..###..',
    '..###..',
    '..###..',
    '..###..',
    '.#####.',
    '#######',
  ],
  P: [
    '#########..',
    '.##########',
    '.###....###',
    '.###.....##',
    '.###.....##',
    '.###....###',
    '.##########',
    '.########..',
    '.###.......',
    '.###.......',
    '.###.......',
    '.#####.....',
    '#######....',
  ],
  ' ': Array.from({ length: 13 }, () => '.....'),
};

/** Glyph rows for one character: the display alphabet, else the wordmark capital doubled. */
function glyph(ch: string): readonly string[] {
  const g = GLYPHS[ch];
  if (g) return g;
  const small = wordmark(ch);
  const rows: string[] = [];
  for (let y = 0; y < BANNER_ROWS; y++) {
    const sy = Math.min(WORDMARK_ROWS - 1, Math.floor(y / 2));
    let row = '';
    for (let x = 0; x < small.width * 2; x++) row += small.ink[sy * small.width + Math.floor(x / 2)] ? '#' : '.';
    rows.push(row || '.....');
  }
  return rows;
}

export interface BannerMark {
  readonly width: number;
  readonly height: number;
  /** Letter index + 1 for every inked pixel, 0 for clear. */
  readonly letter: Uint8Array;
  readonly letters: number;
}

/** Lay out text (capitals) in the display alphabet. */
export function bannerMark(text: string): BannerMark {
  const glyphs = [...text].map(glyph);
  const width = glyphs.reduce((w, g) => w + (g[0] as string).length, 0) + TRACK * Math.max(0, glyphs.length - 1);
  const height = BANNER_ROWS;
  const letter = new Uint8Array(width * height);
  let x0 = 0;
  glyphs.forEach((g, i) => {
    g.forEach((row, y) => {
      for (let x = 0; x < row.length; x++) if (row[x] === '#') letter[y * width + x0 + x] = i + 1;
    });
    x0 += (g[0] as string).length + TRACK;
  });
  return { width, height, letter, letters: glyphs.length };
}

type RGB = readonly [number, number, number];
const hex = (h: string): RGB => {
  const n = Number.parseInt(h.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mix = (a: RGB, b: RGB, t: number): RGB => [
  Math.round(a[0] + (b[0] - a[0]) * t),
  Math.round(a[1] + (b[1] - a[1]) * t),
  Math.round(a[2] + (b[2] - a[2]) * t),
];

export interface BannerColors {
  /** Face colors from the first letter to the last: the hero's sunset. */
  readonly ramp: readonly string[];
  /** Pale warm tint the highlights lean toward. */
  readonly light: string;
  /** The deep tone the extrusion steps toward. */
  readonly deep: string;
  readonly outline: string;
  /** The hard cast shadow, from the sea. */
  readonly shadow: string;
}

/**
 * Day: the hero's gold (mark), orange (amber), coral (glow) and rose
 * (cloudShade) on the light page, held by an ink outline. Dusk: the same
 * hues a step brighter, the extrusion toward a deeper brown, the shadow in
 * the night sea.
 */
export const BANNER_COLORS: Readonly<Record<PaletteName, BannerColors>> = {
  day: { ramp: ['#F2D257', '#E39B49', '#E9AE72', '#D7A88E'], light: '#FFF3CC', deep: '#3A2A1E', outline: '#1D1A16', shadow: '#4C5B63' },
  dusk: { ramp: ['#FFE074', '#F2A95C', '#F6BC8A', '#EDB9A4'], light: '#FFF8E0', deep: '#2A1C14', outline: '#0B0A08', shadow: '#2B3A40' },
};

/** Default extrusion depth in art pixels. */
export const BANNER_DEPTH = 3;

/**
 * Draw the banner for `text` (capitals) at one image pixel per art pixel.
 * The image is the mark plus room for the outline, the extrusion and the
 * cast shadow; transparent around it.
 */
export function drawBanner(text: string, palette: PaletteName, depth = BANNER_DEPTH): { width: number; height: number; rgba: Uint8ClampedArray } {
  const m = bannerMark(text);
  const D = Math.max(1, Math.round(depth));
  const S = 2; // the cast shadow sits this far beyond the extrusion
  const pad = 1; // outline
  const width = m.width + D + S + pad * 2;
  const height = m.height + D + S + pad * 2;
  const col = BANNER_COLORS[palette];
  const ramp = col.ramp.map(hex);
  const light = hex(col.light);
  const deep = hex(col.deep);
  const outline = hex(col.outline);
  const shadow = hex(col.shadow);
  const at = (x: number, y: number): number => {
    const mx = x - pad;
    const my = y - pad;
    return mx >= 0 && my >= 0 && mx < m.width && my < m.height ? (m.letter[my * m.width + mx] as number) : 0;
  };
  // the face color of letter i (1-based): one step of the ramp per letter, solid
  const faces = Array.from({ length: m.letters }, (_, n) => {
    const u = m.letters > 1 ? (n / (m.letters - 1)) * (ramp.length - 1) : 0;
    const j = Math.min(ramp.length - 2, Math.floor(u));
    return mix(ramp[j] as RGB, ramp[j + 1] as RGB, u - j);
  });
  const face = (i: number): RGB => faces[i - 1] as RGB;
  // which letter the extrusion at (x, y) belongs to, and how deep: 0 if none
  const extrusion = (x: number, y: number): { i: number; k: number } => {
    for (let k = 1; k <= D; k++) {
      const i = at(x - k, y - k);
      if (i) return { i, k };
    }
    return { i: 0, k: 0 };
  };
  const solid = (x: number, y: number): boolean => at(x, y) !== 0 || extrusion(x, y).i !== 0;
  const rgba = new Uint8ClampedArray(width * height * 4);
  const put = (x: number, y: number, c: RGB): void => {
    rgba.set([c[0], c[1], c[2], 255], (y * width + x) * 4);
  };
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = at(x, y);
      if (i) {
        const base = face(i);
        const top = !at(x, y - 1) || !at(x - 1, y);
        const bottom = !at(x, y + 1) || !at(x + 1, y);
        if (top && !bottom) put(x, y, mix(base, light, 0.6));
        else if (bottom && !top) put(x, y, mix(base, deep, 0.25));
        else put(x, y, base);
        continue;
      }
      const e = extrusion(x, y);
      if (e.i) {
        // stepped, deeper hues of the letter's own color; a light dither where two steps meet
        const base = face(e.i);
        const k = e.k + (e.k < D && dither4(x, y, 0.25) ? 1 : 0);
        put(x, y, mix(base, deep, 0.25 + (k / D) * 0.45));
        continue;
      }
      // a dark outline hugging the letters and their extrusion
      if (solid(x - 1, y) || solid(x + 1, y) || solid(x, y - 1) || solid(x, y + 1)) {
        put(x, y, outline);
        continue;
      }
      // the hard cast shadow, beyond the extrusion
      let cast = false;
      for (let k = 1; k <= S && !cast; k++) if (solid(x - k, y - k)) cast = true;
      if (cast) put(x, y, shadow);
    }
  }
  return { width, height, rgba };
}

/** Contrast ratio of two #RRGGBB colors (WCAG relative luminance). */
export function contrast(a: string, b: string): number {
  const lum = (h: string): number => {
    const [r, g, bl] = hex(h).map((v) => {
      const c = v / 255;
      return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    }) as [number, number, number];
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p) as [number, number];
  return (x + 0.05) / (y + 0.05);
}
