/**
 * The wordmark: the brand name in capitals, drawn from a small pixel alphabet
 * rather than set in a font, so every letter pixel lands on a whole number of
 * screen pixels (3 in the nav, 4 in the footer).
 *
 * The capitals are 7 pixels tall with 1 pixel strokes. Letters with a single
 * stem on the left (B, D, E, F, L, P, R) and the I carry slab serifs, a nod to
 * the Inkstep Display serif; letters with two stems keep them on the edges.
 * Pure data and pure functions: the components draw it in the browser and the
 * asset scripts draw it in Node. Like the ship, it is monochrome: near-black
 * ink by day, near-white at dusk.
 */
import type { PaletteName } from './palette.ts';

/** Rows in every capital. */
export const WORDMARK_ROWS = 7;
/** Blank columns between letters. */
export const WORDMARK_TRACK = 1;
/** Letter color per theme: neutral greys at the two ends of the logo ramp. */
export const WORDMARK_INK: Readonly<Record<PaletteName, string>> = { day: '#1F1F1F', dusk: '#EDEDED' };

/** '#' is ink. Every row of a glyph has the same width. */
const GLYPHS: Readonly<Record<string, readonly string[]>> = {
  A: ['.###.', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
  B: ['####.', '.#..#', '.#..#', '.###.', '.#..#', '.#..#', '####.'],
  C: ['.###.', '#...#', '#....', '#....', '#....', '#...#', '.###.'],
  D: ['####.', '.#..#', '.#..#', '.#..#', '.#..#', '.#..#', '####.'],
  E: ['#####', '.#..#', '.#...', '.###.', '.#...', '.#..#', '#####'],
  F: ['#####', '.#..#', '.#...', '.###.', '.#...', '.#...', '###..'],
  G: ['.###.', '#...#', '#....', '#..##', '#...#', '#...#', '.###.'],
  H: ['#...#', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
  I: ['###', '.#.', '.#.', '.#.', '.#.', '.#.', '###'],
  J: ['..###', '...#.', '...#.', '...#.', '...#.', '#..#.', '.##..'],
  K: ['#...#', '#..#.', '#.#..', '##...', '#.#..', '#..#.', '#...#'],
  L: ['###..', '.#...', '.#...', '.#...', '.#...', '.#..#', '#####'],
  M: ['#...#', '##.##', '#.#.#', '#.#.#', '#...#', '#...#', '#...#'],
  N: ['#...#', '##..#', '#.#.#', '#.#.#', '#..##', '#...#', '#...#'],
  O: ['.###.', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
  P: ['####.', '.#..#', '.#..#', '.###.', '.#...', '.#...', '###..'],
  Q: ['.###.', '#...#', '#...#', '#...#', '#.#.#', '#..#.', '.##.#'],
  R: ['####.', '.#..#', '.#..#', '.###.', '.#.#.', '.#..#', '##..#'],
  S: ['.####', '#...#', '#....', '.###.', '....#', '#...#', '####.'],
  T: ['#####', '#.#.#', '..#..', '..#..', '..#..', '..#..', '.###.'],
  U: ['#...#', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
  V: ['#...#', '#...#', '#...#', '#...#', '#...#', '.#.#.', '..#..'],
  W: ['#...#', '#...#', '#...#', '#.#.#', '#.#.#', '#.#.#', '.#.#.'],
  X: ['#...#', '#...#', '.#.#.', '..#..', '.#.#.', '#...#', '#...#'],
  Y: ['#...#', '#...#', '.#.#.', '..#..', '..#..', '..#..', '.###.'],
  Z: ['#####', '#...#', '...#.', '..#..', '.#...', '#...#', '#####'],
  '0': ['.###.', '#...#', '#..##', '#.#.#', '##..#', '#...#', '.###.'],
  '1': ['.#.', '##.', '.#.', '.#.', '.#.', '.#.', '###'],
  '2': ['.###.', '#...#', '....#', '...#.', '..#..', '.#...', '#####'],
  '3': ['####.', '....#', '....#', '.###.', '....#', '....#', '####.'],
  '4': ['...#.', '..##.', '.#.#.', '#..#.', '#####', '...#.', '...#.'],
  '5': ['#####', '#....', '####.', '....#', '....#', '#...#', '.###.'],
  '6': ['.###.', '#....', '#....', '####.', '#...#', '#...#', '.###.'],
  '7': ['#####', '....#', '...#.', '..#..', '..#..', '..#..', '..#..'],
  '8': ['.###.', '#...#', '#...#', '.###.', '#...#', '#...#', '.###.'],
  '9': ['.###.', '#...#', '#...#', '.####', '....#', '....#', '.###.'],
  ' ': ['...', '...', '...', '...', '...', '...', '...'],
};

/** The text the wordmark shows for a brand name: the name in capitals. */
export function wordmarkText(name: string): string {
  return name.toUpperCase();
}

export interface Wordmark {
  readonly width: number;
  readonly height: number;
  /** 1 where there is ink, row by row. */
  readonly ink: Uint8Array;
}

/** Lay out `text` (capitals, digits and spaces) as a 1-bit bitmap. Letters it does not know are drawn as spaces. */
export function wordmark(text: string): Wordmark {
  const glyphs = [...text].map((ch) => GLYPHS[ch] ?? (GLYPHS[' '] as readonly string[]));
  const height = WORDMARK_ROWS;
  const width = glyphs.reduce((w, g) => w + (g[0] as string).length, 0) + WORDMARK_TRACK * Math.max(0, glyphs.length - 1);
  const ink = new Uint8Array(width * height);
  let x0 = 0;
  for (const g of glyphs) {
    g.forEach((row, y) => {
      for (let i = 0; i < row.length; i++) if (row[i] === '#') ink[y * width + x0 + i] = 1;
    });
    x0 += (g[0] as string).length + WORDMARK_TRACK;
  }
  return { width, height, ink };
}

/**
 * The wordmark as RGBA, every letter pixel `unit` x `unit`, in the theme's
 * ink on a transparent ground.
 */
export function wordmarkRgba(mark: Wordmark, unit: number, palette: PaletteName): { width: number; height: number; rgba: Uint8ClampedArray } {
  const k = Math.max(1, Math.round(unit));
  const width = mark.width * k;
  const height = mark.height * k;
  const n = Number.parseInt(WORDMARK_INK[palette].slice(1), 16);
  const rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255, 255];
  const rgba = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (mark.ink[Math.floor(y / k) * mark.width + Math.floor(x / k)]) rgba.set(rgb, (y * width + x) * 4);
    }
  }
  return { width, height, rgba };
}

/** Greys for the large wordmark's raised letters: the face, then the two steps of its depth. */
export const WORDMARK_DEPTH_GREYS: Readonly<Record<PaletteName, { readonly face: string; readonly side: string; readonly under: string }>> = {
  day: { face: '#1F1F1F', side: '#A3A3A3', under: '#6B6B6B' },
  dusk: { face: '#EDEDED', side: '#5C5C5C', under: '#3D3D3D' },
};

/**
 * The wordmark as raised letters, one image pixel per letter pixel: the face
 * in the theme's ink and a stepped extrusion `depth` letter pixels down and to
 * the right (a lighter step, then a darker last step), like the badge's
 * plate. Greys only. The image is the mark plus `depth` each way.
 */
export function raisedWordmark(mark: Wordmark, depth: number, palette: PaletteName): { width: number; height: number; rgba: Uint8ClampedArray } {
  const d = Math.max(0, Math.round(depth));
  const width = mark.width + d;
  const height = mark.height + d;
  const greys = WORDMARK_DEPTH_GREYS[palette];
  const rgb = (hex: string): number[] => {
    const n = Number.parseInt(hex.slice(1), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 255];
  };
  const face = rgb(greys.face);
  const side = rgb(greys.side);
  const under = rgb(greys.under);
  const ink = (x: number, y: number): boolean => x >= 0 && y >= 0 && x < mark.width && y < mark.height && mark.ink[y * mark.width + x] === 1;
  const rgba = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let c: number[] | null = null;
      if (ink(x, y)) c = face;
      else {
        for (let k = 1; k <= d; k++) {
          if (ink(x - k, y - k)) {
            c = k === d ? under : side;
            break;
          }
        }
      }
      if (c) rgba.set(c, (y * width + x) * 4);
    }
  }
  return { width, height, rgba };
}

/** Every character the alphabet draws. */
export const WORDMARK_CHARS: readonly string[] = Object.keys(GLYPHS);
