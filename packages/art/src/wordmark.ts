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

/** Every character the alphabet draws. */
export const WORDMARK_CHARS: readonly string[] = Object.keys(GLYPHS);
