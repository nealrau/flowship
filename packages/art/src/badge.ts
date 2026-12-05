/**
 * The badge: the ship and the name in capitals on a raised pixel plate.
 *
 * Everything on the badge is drawn in whole pixels. The plate and the letters
 * share one unit (3 CSS px at `md`, 4 at `lg`, 6 at `xl`); the ship is its
 * own drawing at a whole-number scale (the 16 px drawing at 2x on `md`, the
 * 32 px drawing at 2x on `lg` and at 3x on `xl`). Monochrome like the logo:
 * greys only.
 *
 * The plate is seen slightly from above and to the left, lit from the upper
 * left: a front face with a 1 plate pixel border and cut corners, a highlight
 * inside the top and left edges and a shade inside the bottom and right, a
 * 2 plate pixel extrusion on the bottom and right (a grey side and a darker
 * underside, outlined), and a 1 plate pixel hard drop shadow.
 *
 * Pure: the component draws it in the browser and the asset scripts in Node.
 */
import { renderLogo } from './logo.ts';
import type { LogoSize } from './logo.ts';
import type { PaletteName } from './palette.ts';
import { WORDMARK_INK, wordmark, wordmarkRgba } from './wordmark.ts';

export type BadgeSize = 'md' | 'lg' | 'xl';

export interface BadgeSpec {
  /** The ship's size in CSS px (its drawing at a whole-number scale). */
  readonly ship: LogoSize;
  /** CSS px per plate pixel, and per letter pixel. */
  readonly unit: number;
  /** Space inside the border, in plate pixels. */
  readonly padX: number;
  readonly padY: number;
  /** Space between the ship and the name, in plate pixels. */
  readonly gap: number;
}

export const BADGE: Readonly<Record<BadgeSize, BadgeSpec>> = {
  md: { ship: 32, unit: 3, padX: 2, padY: 1, gap: 2 },
  lg: { ship: 64, unit: 4, padX: 2, padY: 1, gap: 2 },
  xl: { ship: 96, unit: 6, padX: 2, padY: 1, gap: 2 },
};

/** Plate geometry in plate pixels. `notch` cuts the corners: row i from the top and bottom is inset notch[i]. */
export const PLATE = { border: 1, depth: 2, shadow: 1, notch: [1] } as const;

export interface PlateColors {
  readonly border: string;
  readonly face: string;
  readonly highlight: string;
  readonly shade: string;
  /** Right side of the slab. */
  readonly side: string;
  /** Underside of the slab, a step darker. */
  readonly under: string;
  readonly shadow: string;
  /** The name on the face. */
  readonly text: string;
}

/** What a plate is drawn with: the colors without the name's ink. */
export type PlateSurface = Omit<PlateColors, 'text'>;

/**
 * Plate greys per theme (neutral, equal red, green and blue): a light face
 * with a near-black border by day, a dark face with a near-white border at
 * dusk, the slab's thickness in two steps of grey either way.
 */
export const PLATE_COLORS: Readonly<Record<PaletteName, PlateColors>> = {
  day: {
    border: '#1F1F1F',
    face: '#F2F2F2',
    highlight: '#FFFFFF',
    shade: '#E0E0E0',
    side: '#BDBDBD',
    under: '#9E9E9E',
    shadow: '#4D4D4D',
    text: WORDMARK_INK.day,
  },
  dusk: {
    border: '#E6E6E6',
    face: '#262626',
    highlight: '#383838',
    shade: '#1E1E1E',
    side: '#5C5C5C',
    under: '#474747',
    shadow: '#0A0A0A',
    text: WORDMARK_INK.dusk,
  },
};

/** Stair-stepped rectangle: notch[i] is how far row i (from top and bottom) is inset. */
function stepped(x: number, y: number, w: number, h: number, notch: readonly number[]): boolean {
  if (x < 0 || y < 0 || x >= w || y >= h) return false;
  const row = Math.min(y, h - 1 - y);
  const inset = notch[row] ?? 0;
  return x >= inset && x < w - inset;
}

export interface PlateImage {
  readonly width: number;
  readonly height: number;
  /** RGBA, transparent around the slab and its shadow. */
  readonly rgba: Uint8ClampedArray;
}

const rgb = (hex: string): [number, number, number] => {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

/**
 * Draw the plate for a front face of `w` by `h` plate pixels (border
 * included), one image pixel per plate pixel. The image is larger by the
 * depth and the shadow on the right and bottom.
 */
export function drawPlate(w: number, h: number, palette: PaletteName, colors: PlateSurface = PLATE_COLORS[palette]): PlateImage {
  const { border: B, depth: D, shadow: S, notch } = PLATE;
  const W = w + D + S;
  const H = h + D + S;
  const col = colors;
  const front = (x: number, y: number): boolean => stepped(x, y, w, h, notch);
  const inner = (x: number, y: number): boolean => stepped(x - B, y - B, w - 2 * B, h - 2 * B, notch.slice(1));
  const extruded = (x: number, y: number): boolean => {
    for (let k = 1; k <= D; k++) if (front(x - k, y - k)) return true;
    return false;
  };
  const slab = (x: number, y: number): boolean => front(x, y) || extruded(x, y);
  // the outline around the whole slab: pixels within B four-neighbour steps of the outside
  const nearOutside = (x: number, y: number): boolean => {
    for (let dy = -B; dy <= B; dy++) {
      for (let dx = -B; dx <= B; dx++) {
        if (Math.abs(dx) + Math.abs(dy) > B) continue;
        if (!slab(x + dx, y + dy)) return true;
      }
    }
    return false;
  };
  const rgba = new Uint8ClampedArray(W * H * 4);
  const put = (x: number, y: number, hex: string): void => {
    const [r, g, b] = rgb(hex);
    const o = (y * W + x) * 4;
    rgba[o] = r;
    rgba[o + 1] = g;
    rgba[o + 2] = b;
    rgba[o + 3] = 255;
  };
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      if (front(x, y)) {
        if (!inner(x, y)) put(x, y, col.border);
        else if (!inner(x, y - 1) || !inner(x - 1, y)) put(x, y, col.highlight);
        else if (!inner(x, y + 1) || !inner(x + 1, y)) put(x, y, col.shade);
        else put(x, y, col.face);
      } else if (extruded(x, y)) {
        if (nearOutside(x, y)) put(x, y, col.border);
        else put(x, y, x - (w - 1) > y - (h - 1) ? col.side : col.under);
      } else if (slab(x - S, y - S)) {
        put(x, y, col.shadow);
      }
    }
  }
  return { width: W, height: H, rgba };
}

export interface BadgeLayout {
  /** The whole badge in CSS px, the extrusion and the shadow included. */
  readonly width: number;
  readonly height: number;
  /** CSS px per plate pixel and per letter pixel. */
  readonly unit: number;
  /** The front face in plate pixels, border included. */
  readonly face: { readonly w: number; readonly h: number };
  /** Where the ship sits, in CSS px from the top left. */
  readonly ship: { readonly x: number; readonly y: number; readonly size: LogoSize };
  /** Where the name sits, in CSS px, already scaled by the unit. */
  readonly text: { readonly x: number; readonly y: number; readonly width: number; readonly height: number };
}

/**
 * Lay the badge out for a name (already in capitals). The face is sized in
 * whole plate pixels to hold the ship and the name side by side, centered
 * vertically; the name sits on the plate's pixel grid.
 */
export function badgeLayout(size: BadgeSize, text: string): BadgeLayout {
  const s = BADGE[size];
  const u = s.unit;
  const mark = wordmark(text);
  const textW = mark.width * u;
  const textH = mark.height * u;
  const lead = Math.ceil((s.ship + s.gap * u) / u); // plate pixels before the name
  const innerW = lead + mark.width;
  const innerH = Math.ceil(Math.max(s.ship, textH) / u);
  const face = { w: 2 * (PLATE.border + s.padX) + innerW, h: 2 * (PLATE.border + s.padY) + innerH };
  const left = (PLATE.border + s.padX) * u;
  const top = (PLATE.border + s.padY) * u;
  return {
    width: (face.w + PLATE.depth + PLATE.shadow) * u,
    height: (face.h + PLATE.depth + PLATE.shadow) * u,
    unit: u,
    face,
    ship: { x: left, y: top + Math.floor((innerH * u - s.ship) / 2), size: s.ship },
    text: { x: left + lead * u, y: top + Math.round((innerH - mark.height) / 2) * u, width: textW, height: textH },
  };
}

export interface BadgeImage {
  readonly width: number;
  readonly height: number;
  /** RGBA in CSS px, transparent around the slab and its shadow. */
  readonly rgba: Uint8ClampedArray;
  readonly layout: BadgeLayout;
}

/**
 * Draw the badge at one image pixel per CSS px: the plate and the name, and
 * the ship (frame `shipFrame`) unless `shipFrame` is null, for when a live
 * ship is laid over it.
 */
export function drawBadge(size: BadgeSize, palette: PaletteName, text: string, shipFrame: number | null = 0): BadgeImage {
  const layout = badgeLayout(size, text);
  const u = layout.unit;
  const plate = drawPlate(layout.face.w, layout.face.h, palette);
  const W = layout.width;
  const H = layout.height;
  const rgba = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const s = (Math.floor(y / u) * plate.width + Math.floor(x / u)) * 4;
      rgba.set(plate.rgba.subarray(s, s + 4), (y * W + x) * 4);
    }
  }
  const over = (img: { width: number; height: number; rgba: Uint8ClampedArray }, x0: number, y0: number): void => {
    for (let y = 0; y < img.height; y++) {
      for (let x = 0; x < img.width; x++) {
        const s = (y * img.width + x) * 4;
        if (img.rgba[s + 3]) rgba.set(img.rgba.subarray(s, s + 4), ((y0 + y) * W + x0 + x) * 4);
      }
    }
  };
  over(wordmarkRgba(wordmark(text), u, palette), layout.text.x, layout.text.y);
  if (shipFrame !== null) over(renderLogo(layout.ship.size, shipFrame, palette), layout.ship.x, layout.ship.y);
  return { width: W, height: H, rgba, layout };
}
