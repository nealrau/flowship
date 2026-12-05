/*
 * The math behind PixelAvatar, as pure functions (no DOM), so it is tested on
 * its own (packages/ui/scripts/pixel-avatar.test.mjs).
 *
 * A photo becomes a 16 by 16 grid: each cell is the area average of the
 * pixels it covers (colors weighted by their alpha), then every channel snaps
 * to one of a few even levels (4 levels: 0, 85, 170, 255, so 64 colors at
 * most). Alpha snaps to fully on or fully off, so the edges stay crisp.
 * Without a photo the tile shows the first letter or digit of the username in
 * a 5 by 7 pixel font, doubled to 10 by 14 and centered on the same grid.
 *
 * No imports: Node loads this file directly in the tests.
 */

/** The avatar's grid: 16 by 16 cells. */
export const AVATAR_GRID = 16;

/** The tile's two greys, the same in light and dark themes. */
export const AVATAR_TILE = { fill: [58, 54, 49], letter: [242, 239, 233] } as const;

/**
 * Area average of an RGBA image (`w` by `h`) into a `grid` by `grid` RGBA
 * image. Each cell covers the source pixels whose index falls in its share of
 * the width and height; colors are weighted by alpha, so a transparent pixel
 * does not darken its cell. A cell with no covered pixel stays transparent.
 */
export function downsample(rgba: Uint8ClampedArray, w: number, h: number, grid: number = AVATAR_GRID): Uint8ClampedArray {
  if (!(w > 0) || !(h > 0) || rgba.length < w * h * 4) throw new Error('The image size does not match its pixels.');
  const out = new Uint8ClampedArray(grid * grid * 4);
  for (let gy = 0; gy < grid; gy++) {
    const y0 = Math.floor((gy * h) / grid);
    const y1 = Math.max(y0 + 1, Math.floor(((gy + 1) * h) / grid));
    for (let gx = 0; gx < grid; gx++) {
      const x0 = Math.floor((gx * w) / grid);
      const x1 = Math.max(x0 + 1, Math.floor(((gx + 1) * w) / grid));
      let r = 0;
      let g = 0;
      let b = 0;
      let a = 0;
      let n = 0;
      for (let y = y0; y < Math.min(y1, h); y++) {
        for (let x = x0; x < Math.min(x1, w); x++) {
          const i = (y * w + x) * 4;
          const alpha = rgba[i + 3]!;
          r += rgba[i]! * alpha;
          g += rgba[i + 1]! * alpha;
          b += rgba[i + 2]! * alpha;
          a += alpha;
          n++;
        }
      }
      const o = (gy * grid + gx) * 4;
      if (n === 0 || a === 0) continue;
      out[o] = Math.round(r / a);
      out[o + 1] = Math.round(g / a);
      out[o + 2] = Math.round(b / a);
      out[o + 3] = Math.round(a / n);
    }
  }
  return out;
}

/**
 * Snaps every color channel to the nearest of `levels` even steps from 0 to
 * 255 (4 levels: 0, 85, 170, 255), and alpha to 0 or 255. Returns a new array.
 */
export function quantize(rgba: Uint8ClampedArray, levels: number = 4): Uint8ClampedArray {
  if (!Number.isInteger(levels) || levels < 2) throw new Error('Use at least 2 levels.');
  const step = 255 / (levels - 1);
  const out = new Uint8ClampedArray(rgba.length);
  for (let i = 0; i < rgba.length; i += 4) {
    const on = rgba[i + 3]! >= 128;
    for (let c = 0; c < 3; c++) out[i + c] = on ? Math.round(Math.round(rgba[i + c]! / step) * step) : 0;
    out[i + 3] = on ? 255 : 0;
  }
  return out;
}

/** A 5 by 7 pixel font for A to Z and 0 to 9 ('#' is on). Drawn for this tile. */
export const AVATAR_FONT: Record<string, readonly string[]> = {
  a: ['.###.', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
  b: ['####.', '#...#', '#...#', '####.', '#...#', '#...#', '####.'],
  c: ['.###.', '#...#', '#....', '#....', '#....', '#...#', '.###.'],
  d: ['####.', '#...#', '#...#', '#...#', '#...#', '#...#', '####.'],
  e: ['#####', '#....', '#....', '####.', '#....', '#....', '#####'],
  f: ['#####', '#....', '#....', '####.', '#....', '#....', '#....'],
  g: ['.###.', '#...#', '#....', '#.###', '#...#', '#...#', '.####'],
  h: ['#...#', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
  i: ['.###.', '..#..', '..#..', '..#..', '..#..', '..#..', '.###.'],
  j: ['..###', '...#.', '...#.', '...#.', '...#.', '#..#.', '.##..'],
  k: ['#...#', '#..#.', '#.#..', '##...', '#.#..', '#..#.', '#...#'],
  l: ['#....', '#....', '#....', '#....', '#....', '#....', '#####'],
  m: ['#...#', '##.##', '#.#.#', '#.#.#', '#...#', '#...#', '#...#'],
  n: ['#...#', '##..#', '#.#.#', '#..##', '#...#', '#...#', '#...#'],
  o: ['.###.', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
  p: ['####.', '#...#', '#...#', '####.', '#....', '#....', '#....'],
  q: ['.###.', '#...#', '#...#', '#...#', '#.#.#', '#..#.', '.##.#'],
  r: ['####.', '#...#', '#...#', '####.', '#.#..', '#..#.', '#...#'],
  s: ['.####', '#....', '#....', '.###.', '....#', '....#', '####.'],
  t: ['#####', '..#..', '..#..', '..#..', '..#..', '..#..', '..#..'],
  u: ['#...#', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
  v: ['#...#', '#...#', '#...#', '#...#', '#...#', '.#.#.', '..#..'],
  w: ['#...#', '#...#', '#...#', '#.#.#', '#.#.#', '##.##', '#...#'],
  x: ['#...#', '#...#', '.#.#.', '..#..', '.#.#.', '#...#', '#...#'],
  y: ['#...#', '#...#', '.#.#.', '..#..', '..#..', '..#..', '..#..'],
  z: ['#####', '....#', '...#.', '..#..', '.#...', '#....', '#####'],
  '0': ['.###.', '#...#', '#..##', '#.#.#', '##..#', '#...#', '.###.'],
  '1': ['..#..', '.##..', '..#..', '..#..', '..#..', '..#..', '.###.'],
  '2': ['.###.', '#...#', '....#', '...#.', '..#..', '.#...', '#####'],
  '3': ['####.', '....#', '....#', '.###.', '....#', '....#', '####.'],
  '4': ['...#.', '..##.', '.#.#.', '#..#.', '#####', '...#.', '...#.'],
  '5': ['#####', '#....', '####.', '....#', '....#', '#...#', '.###.'],
  '6': ['.###.', '#....', '#....', '####.', '#...#', '#...#', '.###.'],
  '7': ['#####', '....#', '...#.', '..#..', '.#...', '.#...', '.#...'],
  '8': ['.###.', '#...#', '#...#', '.###.', '#...#', '#...#', '.###.'],
  '9': ['.###.', '#...#', '#...#', '.####', '....#', '....#', '.###.'],
};

/** The first letter or digit of a username, lower case; '' when it has none. */
export function avatarInitial(username: string | null | undefined): string {
  const match = /[a-z0-9]/i.exec(username ?? '');
  return match ? match[0].toLowerCase() : '';
}

/**
 * The letter tile as a 16 by 16 grid of on cells: the glyph of `char` (its
 * first letter or digit) doubled to 10 by 14 and centered (3 cells from the
 * left, 1 from the top). A character with no glyph gives an empty grid.
 */
export function letterGrid(char: string): boolean[][] {
  const grid = Array.from({ length: AVATAR_GRID }, () => Array<boolean>(AVATAR_GRID).fill(false));
  const glyph = AVATAR_FONT[avatarInitial(char)];
  if (!glyph) return grid;
  glyph.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      if (row[x] !== '#') continue;
      for (let dy = 0; dy < 2; dy++) for (let dx = 0; dx < 2; dx++) grid[1 + y * 2 + dy]![3 + x * 2 + dx] = true;
    }
  });
  return grid;
}

/** The letter tile as 16 by 16 RGBA pixels, in the tile's two greys. */
export function letterTile(char: string): Uint8ClampedArray {
  const grid = letterGrid(char);
  const out = new Uint8ClampedArray(AVATAR_GRID * AVATAR_GRID * 4);
  grid.forEach((row, y) =>
    row.forEach((on, x) => {
      const color = on ? AVATAR_TILE.letter : AVATAR_TILE.fill;
      const o = (y * AVATAR_GRID + x) * 4;
      out[o] = color[0];
      out[o + 1] = color[1];
      out[o + 2] = color[2];
      out[o + 3] = 255;
    }),
  );
  return out;
}

/** A display size snapped to a whole multiple of the grid (16, 32, 48...), at least 16. */
export function avatarSize(size: number | undefined): number {
  const n = Math.round((size ?? 48) / AVATAR_GRID) * AVATAR_GRID;
  return Math.max(AVATAR_GRID, Number.isFinite(n) ? n : 48);
}

/** Where to crop a `w` by `h` image to the centered square that fills the avatar. */
export function centerSquare(w: number, h: number): { sx: number; sy: number; side: number } {
  const side = Math.min(w, h);
  return { sx: Math.floor((w - side) / 2), sy: Math.floor((h - side) / 2), side };
}
