/**
 * The FlowShip app icon: a white ship on a black plate, nothing else. The
 * ship is its own minimal mark (two masts, blocky sails, a pennant, a hull),
 * drawn for the icon in one color so it reads from the Dock down to a Finder
 * list; the detailed logo from @flowship/art stays on the site and in the docs.
 *
 * Every size is a whole-number scale of one of three grids, so each pixel
 * lands on the pixel grid:
 *
 *   16, 32, 48    the 16 unit grid at 1x, 2x, 3x: a 14 unit plate, the small mark
 *   24            the 24 unit grid at 1x: a 20 unit plate, the small mark
 *   64 to 1024    the 32 unit grid at 2x to 32x: a 26 unit plate, the large mark
 *
 * The plate's corners step in like a pixel-drawn macOS rounded square. No
 * imports, so Node can load this file directly.
 */

/** One color per pixel: '.' clear, 'X' the mark. Rows have equal length. */
export type MarkRows = readonly string[];

export const APP_ICON_MARKS = {
  /** 16 x 13 units: main mast with a pennant, fore mast, two sails each, bowsprit, hull. */
  large: [
    '......X.........',
    '......XXX.......',
    '......X....X....',
    '....XXXXX.XXX...',
    '....XXXXX.XXX...',
    '......X....X....',
    '...XXXXXXX.XXXX.',
    '...XXXXXXX.XXXX.',
    '...XXXXXXX.XXXX.',
    'XX....X....X....',
    '.XXXXXXXXXXXXXXX',
    '..XXXXXXXXXXXXX.',
    '...XXXXXXXXXXX..',
  ],
  /** 12 x 9 units: the same ship with one row per sail, for 16 to 48 px. */
  small: [
    '....X.......',
    '....XX......',
    '...XXX..X...',
    '....X..XXX..',
    '..XXXXX.X...',
    '..XXXXX.XXX.',
    'XX..X...X...',
    '.XXXXXXXXXXX',
    '..XXXXXXXXX.',
  ],
} as const satisfies Record<string, MarkRows>;

export type AppIconMark = keyof typeof APP_ICON_MARKS;

export interface AppIconArt {
  /** Canvas width and height in units. */
  readonly grid: number;
  /** Plate width and height in units, centered on the canvas. */
  readonly face: number;
  /** Corner steps: row i from each corner is inset notch[i] units. */
  readonly notch: readonly number[];
  readonly mark: AppIconMark;
  /** Top left of the mark on the canvas, in units. */
  readonly markAt: readonly [number, number];
}

export const APP_ICON_ARTS = {
  /** 26 units of 32 at 1024 is 832 px: the macOS icon grid's 824 px body, with room for the system shadow. */
  large: { grid: 32, face: 26, notch: [5, 3, 2, 1, 1], mark: 'large', markAt: [8, 9] },
  small: { grid: 16, face: 14, notch: [2, 1], mark: 'small', markAt: [2, 3] },
  /** 24 px only (a Windows size). */
  tiny: { grid: 24, face: 20, notch: [2, 1], mark: 'small', markAt: [6, 7] },
} as const satisfies Record<string, AppIconArt>;

export type AppIconArtName = keyof typeof APP_ICON_ARTS;

export interface AppIconSize {
  /** Canvas size in pixels. */
  readonly size: number;
  readonly art: AppIconArtName;
  /** Pixels per unit. */
  readonly scale: number;
}

/** Every size the app ships, smallest first. */
export const APP_ICON_SIZES: readonly AppIconSize[] = [
  { size: 16, art: 'small', scale: 1 },
  { size: 24, art: 'tiny', scale: 1 },
  { size: 32, art: 'small', scale: 2 },
  { size: 48, art: 'small', scale: 3 },
  { size: 64, art: 'large', scale: 2 },
  { size: 128, art: 'large', scale: 4 },
  { size: 256, art: 'large', scale: 8 },
  { size: 512, art: 'large', scale: 16 },
  { size: 1024, art: 'large', scale: 32 },
];

/** The plate and the mark: black and white, nothing in between. */
export const APP_ICON_COLORS = { plate: '#000000', mark: '#FFFFFF' } as const;

/** True when unit (x, y) of a `size` square with stepped corners is inside it. */
export function steppedSquare(x: number, y: number, size: number, notch: readonly number[]): boolean {
  if (x < 0 || y < 0 || x >= size || y >= size) return false;
  const insetRow = notch[Math.min(y, size - 1 - y)] ?? 0;
  const insetCol = notch[Math.min(x, size - 1 - x)] ?? 0;
  return x >= insetRow && x < size - insetRow && y >= insetCol && y < size - insetCol;
}

/** The icon on its unit grid, one character per unit: '.' clear, 'k' plate, 'X' mark. */
export function appIconGrid(art: AppIconArt): string[] {
  const margin = (art.grid - art.face) / 2;
  const mark = APP_ICON_MARKS[art.mark];
  const [mx, my] = art.markAt;
  const rows: string[] = [];
  for (let y = 0; y < art.grid; y++) {
    let row = '';
    for (let x = 0; x < art.grid; x++) {
      const onMark = mark[y - my]?.[x - mx] === 'X';
      row += onMark ? 'X' : steppedSquare(x - margin, y - margin, art.face, art.notch) ? 'k' : '.';
    }
    rows.push(row);
  }
  return rows;
}
