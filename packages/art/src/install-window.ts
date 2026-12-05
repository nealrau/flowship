/**
 * The install window: the background a person sees when they open the
 * downloaded disk image on a Mac. FlowShip on the left, the Applications
 * folder on the right, a chunky arrow between them, the name in the
 * wordmark's own letters, and one line that says what to do.
 *
 * Everything is drawn on one grid of art pixels, 1 art pixel = 4 points, so
 * the window is 165 by 100 art pixels. The 1x image is the grid at 4 device
 * pixels per art pixel, the 2x image the same grid at 8. Finder draws the two
 * icons and their names on top; this art leaves their spots clear.
 *
 * Pure data and pure functions, no browser, monochrome (docs/design/install-window.md).
 */
import { badgeLayout, drawBadge } from './badge.ts';
import type { BadgeSize } from './badge.ts';
import { wordmark } from './wordmark.ts';

/** The title is the product's badge at its large size: 4 point plate pixels, exactly one art pixel. */
export const INSTALL_BADGE_SIZE: BadgeSize = 'lg';

/** Points per art pixel. */
export const INSTALL_UNIT = 4;

/** The window and the two spots, all in points. Builder-updates copies these into tauri.conf.json. */
export const INSTALL_WINDOW = {
  width: 660,
  height: 400,
  /** Each icon Finder draws, a square this many points on a side. */
  iconSize: 128,
  /** Icon centers. */
  app: { x: 180, y: 220 },
  folder: { x: 480, y: 220 },
  /** Room kept for the name Finder writes under each icon: below the icon, centered on it. */
  name: { width: 160, height: 40, gap: 8 },
} as const;

export interface Area {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** The square Finder draws an icon in, in points. */
export function iconArea(which: 'app' | 'folder'): Area {
  const c = INSTALL_WINDOW[which];
  const s = INSTALL_WINDOW.iconSize;
  return { x: c.x - s / 2, y: c.y - s / 2, width: s, height: s };
}

/** The grey area behind the name Finder writes under an icon, in points. */
export function nameArea(which: 'app' | 'folder'): Area {
  const c = INSTALL_WINDOW[which];
  const n = INSTALL_WINDOW.name;
  return { x: c.x - n.width / 2, y: c.y + INSTALL_WINDOW.iconSize / 2 + n.gap, width: n.width, height: n.height };
}

/** The only colors in the window: five greys. */
export const INSTALL_COLORS = {
  page: '#EDEDED',
  waveLight: '#D6D6D6',
  waveMid: '#A3A3A3',
  /** Behind the two names. Reads with Finder's black text and with its white text (scripts/contrast.mjs). */
  plate: '#767676',
  ink: '#1F1F1F',
} as const;

export type InstallColor = keyof typeof INSTALL_COLORS;
const ORDER: readonly InstallColor[] = ['page', 'waveLight', 'waveMid', 'plate', 'ink'];

/** What the window says. */
export const INSTALL_LINE = 'DRAG FLOWSHIP TO APPLICATIONS';
export const INSTALL_NAME = 'FLOWSHIP';

/** Blank art pixels between words of the line. */
export const WORD_GAP = 3;
const lineWidthOf = (words: readonly string[]): number => words.reduce((w, word) => w + wordmark(word).width, 0) + WORD_GAP * (words.length - 1);
/** Width in art pixels of the instruction line. */
export const INSTALL_LINE_WIDTH = lineWidthOf(INSTALL_LINE.split(' '));

export const INSTALL_COLS = INSTALL_WINDOW.width / INSTALL_UNIT;
export const INSTALL_ROWS = INSTALL_WINDOW.height / INSTALL_UNIT;

export interface InstallArt {
  readonly cols: number;
  readonly rows: number;
  /** One color name per art pixel, row by row. */
  readonly cells: readonly InstallColor[];
}

/** Draw the window on the art grid. */
export function drawInstallArt(): InstallArt {
  const cols = INSTALL_COLS;
  const rows = INSTALL_ROWS;
  const cells: InstallColor[] = new Array<InstallColor>(cols * rows).fill('page');
  const put = (x: number, y: number, c: InstallColor) => {
    if (x >= 0 && y >= 0 && x < cols && y < rows) cells[y * cols + x] = c;
  };
  const rect = (x: number, y: number, w: number, h: number, c: InstallColor) => {
    for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) put(i, j, c);
  };
  const u = INSTALL_UNIT;
  const stamp = (text: string, x: number, y: number, k: number, c: InstallColor) => {
    const m = wordmark(text);
    for (let j = 0; j < m.height; j++) for (let i = 0; i < m.width; i++) if (m.ink[j * m.width + i]) rect(x + i * k, y + j * k, k, k, c);
    return { width: m.width * k, height: m.height * k };
  };

  // The title is the real badge (drawBadge), laid over this art in renderInstallWindow; its spot is INSTALL_BADGE.

  // The one line, one art pixel per letter pixel, centered, between the badge and the icons.
  // Words are set with a 3 pixel gap (the font's own space is 5 with its tracking), so the line fits with room at the sides.
  const words = INSTALL_LINE.split(' ');
  const lineWidth = lineWidthOf(words);
  let lx = Math.floor((cols - lineWidth) / 2);
  for (const word of words) lx += stamp(word, lx, 29, 1, 'ink').width + WORD_GAP;

  // The arrow, from the left spot to the right spot. A 4 tall shaft and a stepped head, centered on
  // the icons' middle line (y 220 = row 55) and on the gap between them (x 330 = column 82.5).
  const midRow = INSTALL_WINDOW.app.y / u; // 55
  const arrow = (dx: number, dy: number, c: InstallColor) => {
    rect(68 + dx, midRow - 2 + dy, 23, 4, c); // shaft, columns 68 to 90
    for (let i = 0; i < 6; i++) {
      const half = 6 - i; // head columns 91 to 96, 12 rows tall at its base, 2 rows at its tip
      rect(91 + i + dx, midRow - half + dy, 1, half * 2, c);
    }
  };
  arrow(1, 1, 'waveMid');
  arrow(0, 0, 'ink');

  // The grey plates behind the two names, ink border one pixel outside the area, hard shadow below.
  for (const which of ['app', 'folder'] as const) {
    const a = nameArea(which);
    const x = a.x / u;
    const y = a.y / u;
    const w = a.width / u;
    const h = a.height / u;
    rect(x, y, w + 2, h + 2, 'waveMid');
    rect(x - 1, y - 1, w + 2, h + 2, 'ink');
    rect(x, y, w, h, 'plate');
  }

  // The sea along the bottom: a stepped crest, then calm water with a light dither.
  for (let x = 0; x < cols; x++) {
    if (x % 8 >= 2 && x % 8 < 6) put(x, 88, 'waveMid');
    put(x, 89, 'waveMid');
    for (let y = 90; y < rows; y++) {
      const dither = y < 94 && (x + y) % 2 === 0;
      const sparkle = y >= 94 && (x * 7 + y * 13) % 17 === 0;
      put(x, y, y === 90 ? 'waveMid' : dither || sparkle ? 'waveMid' : 'waveLight');
    }
  }
  return { cols, rows, cells };
}

export interface InstallImage {
  readonly width: number;
  readonly height: number;
  readonly rgba: Uint8ClampedArray;
}

/**
 * Where the title badge sits, in points. Its face (the bordered plate without the extrusion and shadow)
 * is centered across the window, on whole art pixels.
 */
export function installBadge(): Area {
  const layout = badgeLayout(INSTALL_BADGE_SIZE, INSTALL_NAME);
  const u = INSTALL_UNIT;
  const faceW = layout.face.w * layout.unit;
  return { x: Math.floor((INSTALL_WINDOW.width - faceW) / 2 / u) * u, y: 2 * u, width: layout.width, height: layout.height };
}

const rgbOf = (hex: string): readonly [number, number, number] => {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

/** The window as pixels. `scale` is device pixels per point: 1 for background.png, 2 for background@2x.png. */
export function renderInstallWindow(scale: 1 | 2): InstallImage {
  const art = drawInstallArt();
  const k = INSTALL_UNIT;
  const w1 = art.cols * k;
  const h1 = art.rows * k;
  // The window at one pixel per point: the art grid, then the real badge over it.
  const one = new Uint8ClampedArray(w1 * h1 * 4);
  const rgb = new Map<InstallColor, readonly number[]>(ORDER.map((name) => [name, [...rgbOf(INSTALL_COLORS[name]), 255]]));
  for (let y = 0; y < h1; y++) {
    for (let x = 0; x < w1; x++) one.set(rgb.get(art.cells[Math.floor(y / k) * art.cols + Math.floor(x / k)] as InstallColor) as readonly number[], (y * w1 + x) * 4);
  }
  const badge = drawBadge(INSTALL_BADGE_SIZE, 'day', INSTALL_NAME);
  const at = installBadge();
  for (let y = 0; y < badge.height; y++) {
    for (let x = 0; x < badge.width; x++) {
      const s = (y * badge.width + x) * 4;
      if (badge.rgba[s + 3]) one.set(badge.rgba.subarray(s, s + 4), ((at.y + y) * w1 + at.x + x) * 4);
    }
  }
  if (scale === 1) return { width: w1, height: h1, rgba: one };
  const width = w1 * scale;
  const height = h1 * scale;
  const rgba = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) rgba.set(one.subarray((Math.floor(y / scale) * w1 + Math.floor(x / scale)) * 4, (Math.floor(y / scale) * w1 + Math.floor(x / scale)) * 4 + 4), (y * width + x) * 4);
  }
  return { width, height, rgba };
}
