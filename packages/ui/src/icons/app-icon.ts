/**
 * The FlowShip app icon: the ship mark from @flowship/art (src/logo.ts,
 * `renderLogo`) on a raised grey plate, drawn in the same style as the logo
 * badge (src/badge.ts). Greys only: white, black, and a neutral ramp.
 *
 * This file describes the plate and which drawing each size shows. The ship
 * itself is never copied here: packages/ui/scripts/app-icon-raster.mjs takes
 * it from `renderLogo`, so the icon always matches the logo. Every pixel sits
 * on a whole-number grid at every size:
 *
 *   16 px         the logo's 16 px drawing alone (no room for a plate)
 *   24, 32, 48    the 16 px drawing on the small plate, at 1x (24, 32) or 2x (48)
 *   64 to 1024    the 32 px drawing on the large plate, at 1x, 2x, 4x, 8x, 16x
 *
 * The plate is seen a little from above and to the left, lit from the upper
 * left, exactly like the badge: a front face with a 1 plate pixel border and
 * stepped corners, a highlight inside the top and left edges, a shade inside
 * the bottom and right, an extrusion on the bottom and right (a grey side and
 * a darker underside, outlined), and a hard drop shadow. The large plate's
 * corners step in 5, 3, 2, 1, 1 plate pixels, which reads as the macOS
 * rounded square. No imports, so Node can load this file directly.
 */

export interface AppIconPlate {
  /** Which logo drawing sits on the face: the 16 px or the 32 px one. */
  readonly drawing: 16 | 32;
  /** Logo pixels per plate pixel: the plate is drawn in chunkier pixels than the ship, like the badge. */
  readonly unit: number;
  /** Face width and height in plate pixels, border included. */
  readonly face: number;
  /** Corner steps: row i from each corner is inset notch[i] plate pixels. */
  readonly notch: readonly number[];
  /** Extrusion to the bottom and right, in plate pixels. */
  readonly depth: number;
  /** Hard drop shadow beyond the extrusion, in plate pixels. */
  readonly shadow: number;
  /** Border width in plate pixels. */
  readonly border: number;
}

export const APP_ICON_PLATES = {
  /** 32 px drawing, plate pixel = 2 logo pixels: face 48 logo px, ship centered with 8 px around it. */
  large: { drawing: 32, unit: 2, face: 24, notch: [5, 3, 2, 1, 1], depth: 2, shadow: 1, border: 1 },
  /** 16 px drawing, plate pixel = 1 logo pixel: face 22 px, ship centered with 3 px around it. */
  small: { drawing: 16, unit: 1, face: 22, notch: [2, 1], depth: 2, shadow: 0, border: 1 },
} as const satisfies Record<string, AppIconPlate>;

export type AppIconArt = keyof typeof APP_ICON_PLATES | 'bare';

export interface AppIconSize {
  /** Canvas size in pixels. */
  readonly size: number;
  /** Which art fills it: a plate, or the bare 16 px logo. */
  readonly art: AppIconArt;
  /** Device pixels per logo pixel. */
  readonly scale: number;
}

/**
 * Every size the app ships, smallest first. The large plate's footprint is 54
 * logo pixels (face, extrusion and shadow), so at 1024 it is 864 px with an 80
 * px transparent margin: the face and extrusion are 832 px, the macOS icon
 * grid's 824 px body, and the shadow falls in the margin.
 */
export const APP_ICON_SIZES: readonly AppIconSize[] = [
  { size: 16, art: 'bare', scale: 1 },
  { size: 24, art: 'small', scale: 1 },
  { size: 32, art: 'small', scale: 1 },
  { size: 48, art: 'small', scale: 2 },
  { size: 64, art: 'large', scale: 1 },
  { size: 128, art: 'large', scale: 2 },
  { size: 256, art: 'large', scale: 4 },
  { size: 512, art: 'large', scale: 8 },
  { size: 1024, art: 'large', scale: 16 },
];

/**
 * Plate roles, one character each: k border, f face, h highlight, d shade,
 * s side, u underside, x shadow, '.' clear. Colors come from the badge's day
 * greys (PLATE_COLORS.day in @flowship/art src/badge.ts).
 */
export type PlateRole = '.' | 'k' | 'f' | 'h' | 'd' | 's' | 'u' | 'x';

/** Footprint of a plate (face, extrusion and shadow) in logo pixels. */
export function appIconFootprint(plate: AppIconPlate): number {
  return (plate.face + plate.depth + plate.shadow) * plate.unit;
}

/** Stair-stepped square: notch[i] insets row i and column i from every corner. */
function stepped(x: number, y: number, size: number, notch: readonly number[]): boolean {
  if (x < 0 || y < 0 || x >= size || y >= size) return false;
  const row = Math.min(y, size - 1 - y);
  const col = Math.min(x, size - 1 - x);
  const insetRow = notch[row] ?? 0;
  const insetCol = notch[col] ?? 0;
  return x >= insetRow && x < size - insetRow && y >= insetCol && y < size - insetCol;
}

/**
 * Draw a plate as rows of role characters, one per plate pixel: the face at
 * the top left, the extrusion and the shadow toward the bottom right. The
 * same model as the badge's drawPlate, with macOS-style stepped corners.
 */
export function appIconPlate(plate: AppIconPlate): string[] {
  const { face, notch, depth, shadow, border } = plate;
  const total = face + depth + shadow;
  const front = (x: number, y: number): boolean => stepped(x, y, face, notch);
  const inner = (x: number, y: number): boolean => stepped(x - border, y - border, face - 2 * border, notch.slice(border));
  const extruded = (x: number, y: number): boolean => {
    for (let k = 1; k <= depth; k++) if (front(x - k, y - k)) return true;
    return false;
  };
  const slab = (x: number, y: number): boolean => front(x, y) || extruded(x, y);
  const nearOutside = (x: number, y: number): boolean => {
    for (let dy = -border; dy <= border; dy++) {
      for (let dx = -border; dx <= border; dx++) {
        if (Math.abs(dx) + Math.abs(dy) <= border && !slab(x + dx, y + dy)) return true;
      }
    }
    return false;
  };
  const rows: string[] = [];
  for (let y = 0; y < total; y++) {
    let row = '';
    for (let x = 0; x < total; x++) {
      let role: PlateRole = '.';
      if (front(x, y)) {
        if (!inner(x, y)) role = 'k';
        else if (!inner(x, y - 1) || !inner(x - 1, y)) role = 'h';
        else if (!inner(x, y + 1) || !inner(x + 1, y)) role = 'd';
        else role = 'f';
      } else if (extruded(x, y)) {
        role = nearOutside(x, y) ? 'k' : x - (face - 1) > y - (face - 1) ? 's' : 'u';
      } else if (shadow > 0 && slab(x - shadow, y - shadow)) {
        role = 'x';
      }
      row += role;
    }
    rows.push(row);
  }
  return rows;
}
