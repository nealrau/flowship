/**
 * Shared drawing kit for the nautical scenes: stepped sky bands, shaded
 * clouds, halos, gulls, stars, and the speech-bubble sail.
 */
import { C } from './palette.ts';
import { CLEAR, Raster, dither4, layer, sprite } from './raster.ts';
import type { Sprite } from './raster.ts';

/** A band of color starting at row `y`, entered through `fade` rows of stepped dither. */
export interface Band {
  readonly y: number;
  readonly c: number;
  readonly fade?: number;
}

/**
 * Paint vertical bands across x..x+w. The first band starts at its y with no
 * fade; each later band is entered through `fade` rows (25/50/75 percent).
 */
export function bands(fb: Raster, x: number, w: number, list: readonly Band[], yEnd: number, wide = false): void {
  for (let i = 0; i < list.length; i++) {
    const b = list[i] as Band;
    const next = list[i + 1];
    const y1 = next ? next.y : yEnd;
    const prev = list[i - 1];
    const fade = prev ? (b.fade ?? 0) : 0;
    if (fade > 0 && prev) {
      for (let j = 0; j < fade; j++) {
        const level = Math.min(3, Math.floor((j * 3) / fade) + 1) / 4;
        const yy = b.y + j;
        for (let xx = x; xx < x + w; xx++) {
          const dx = wide ? xx >> 1 : xx;
          fb.set(xx, yy, dither4(dx, yy, level) ? b.c : prev.c);
        }
      }
    }
    fb.rect(x, b.y + fade, w, y1 - b.y - fade, b.c);
  }
}

export interface Ring {
  /** Outer radius of this ring. */
  readonly r: number;
  readonly c: number;
  /** Coverage 0..1 (stepped Bayer). */
  readonly t: number;
}

/**
 * A stepped radial halo: rings are painted outermost first; a pixel takes
 * the innermost ring that covers it, if `canPaint(current, next)` allows.
 * Distances use the midpoint-circle bias.
 */
export function halo(
  fb: Raster,
  cx: number,
  cy: number,
  rings: readonly Ring[],
  canPaint: (current: number, next: number, x: number, y: number) => boolean = () => true,
): void {
  const sorted = [...rings].sort((a, b) => b.r - a.r);
  const R = sorted[0]?.r ?? 0;
  fb.paint(cx - R, cy - R, R * 2 + 1, R * 2 + 1, (x, y, cur) => {
    const dx = x - cx;
    const dy = y - cy;
    const d2 = dx * dx + dy * dy;
    let out = -1;
    for (const ring of sorted) {
      if (d2 <= ring.r * ring.r + ring.r && dither4(x, y, ring.t)) out = ring.c;
    }
    if (out < 0 || !canPaint(cur, out, x, y)) return -1;
    return out;
  });
}

/**
 * Add a 1px outline around every opaque pixel of a layer (4-neighbour),
 * painted only where the layer is clear.
 */
export function outlineLayer(l: Raster, c: number, diagonal = false): void {
  const w = l.width;
  const h = l.height;
  const src = l.data.slice();
  const opaque = (x: number, y: number): boolean => x >= 0 && y >= 0 && x < w && y < h && src[y * w + x] !== CLEAR;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (opaque(x, y)) continue;
      let edge = opaque(x - 1, y) || opaque(x + 1, y) || opaque(x, y - 1) || opaque(x, y + 1);
      if (!edge && diagonal) edge = opaque(x - 1, y - 1) || opaque(x + 1, y - 1) || opaque(x - 1, y + 1) || opaque(x + 1, y + 1);
      if (edge) l.data[y * w + x] = c;
    }
  }
}

export interface Puff {
  readonly x: number;
  readonly y: number;
  readonly r: number;
  /** Draw a shaded contour where this puff overlaps the ones behind it. */
  readonly lobe?: boolean;
}

export interface CloudLook {
  readonly lit: number;
  readonly mid: number;
  readonly shade: number;
  /** Direction toward the light (normalized inside). */
  readonly lx: number;
  readonly ly: number;
  /** Rows below this are cut away (a flat cloud base). */
  readonly base?: number;
  /** Rim widths in pixels. */
  readonly litWidth?: number;
  readonly shadeWidth?: number;
}

/**
 * Build a cumulus sprite from overlapping puffs. Pixels near the silhouette
 * edge facing the light are lit, pixels near the far edge are shaded, and a
 * few front puffs draw a soft contour so the cloud reads as lobes.
 */
export function cloudSprite(w: number, h: number, puffs: readonly Puff[], look: CloudLook): Sprite {
  const mask = new Raster(w, h, 0);
  for (const p of puffs) mask.fillCircle(p.x, p.y, p.r, 1);
  if (look.base !== undefined) mask.rect(0, look.base + 1, w, h, 0);
  const inside = (x: number, y: number): boolean => mask.get(x, y) === 1;
  // sqrt is exactly rounded everywhere; hypot is not, and frames must match across engines
  const len = Math.sqrt(look.lx * look.lx + look.ly * look.ly) || 1;
  const lx = look.lx / len;
  const ly = look.ly / len;
  const litW = look.litWidth ?? 2;
  const shadeW = look.shadeWidth ?? 3;
  const reach = (x: number, y: number, sx: number, sy: number, max: number): number => {
    for (let k = 1; k <= max; k++) if (!inside(x + Math.round(k * sx), y + Math.round(k * sy))) return k;
    return max + 1;
  };
  const out = layer(w, h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (!inside(x, y)) continue;
      const dL = reach(x, y, lx, ly, litW + 1);
      const dS = reach(x, y, -lx, -ly, shadeW + 1);
      let c = look.mid;
      if (dL <= litW || (dL === litW + 1 && dither4(x, y, 0.5))) c = look.lit;
      else if (dS <= shadeW || (dS === shadeW + 1 && dither4(x, y, 0.5))) c = look.shade;
      out.set(x, y, c);
    }
  }
  // lobe contours: the shaded upper-right rim of a front puff, inside the mass
  for (const p of puffs) {
    if (!p.lobe) continue;
    for (let y = p.y - p.r - 1; y <= p.y + p.r + 1; y++) {
      for (let x = p.x - p.r - 1; x <= p.x + p.r + 1; x++) {
        const dx = x - p.x;
        const dy = y - p.y;
        const d2 = dx * dx + dy * dy;
        if (d2 <= p.r * p.r + p.r || d2 > (p.r + 1) * (p.r + 1) + p.r + 1) continue;
        if (!inside(x, y)) continue;
        const n = (dx * lx + dy * ly) / p.r;
        if (n < -0.3 && dither4(x, y, n < -0.7 ? 0.75 : 0.5)) out.set(x, y, look.shade);
      }
    }
  }
  if (look.base !== undefined) {
    for (let x = 0; x < w; x++) if (inside(x, look.base)) out.set(x, look.base, look.lit);
  }
  return out.asSprite();
}

/** A thin drifting cloud streak: a lens shape, shaded on top and lit underneath. */
export function streakSprite(w: number, h: number, top: number, body: number, under: number): Sprite {
  const out = layer(w, h);
  const rx = (w - 1) / 2;
  const ry = (h - 1) / 2;
  for (let y = 0; y < h; y++) {
    const v = ry === 0 ? 0 : (y - ry) / (ry + 0.6);
    const half = Math.round(rx * Math.sqrt(Math.max(0, 1 - v * v)));
    const c = y === 0 ? top : y === h - 1 ? under : body;
    out.hline(Math.round(rx - half), Math.round(rx + half), y, c);
  }
  return out.asSprite();
}

const gullLegend = { K: C.ink };

/** Gull poses: wings up, glide, wings down. 7 x 3. */
export const GULL_SMALL: readonly Sprite[] = [
  sprite(`
    K.....K
    .K...K.
    ..K.K..
  `, gullLegend),
  sprite(`
    .KK.KK.
    K..K..K
    .......
  `, gullLegend),
  sprite(`
    ...K...
    .KK.KK.
    K.....K
  `, gullLegend),
];

/** Gull poses, 9 x 4, for birds closer to the viewer. */
export const GULL_LARGE: readonly Sprite[] = [
  sprite(`
    K.......K
    .K.....K.
    ..KK.KK..
    ....K....
  `, gullLegend),
  sprite(`
    .KKK.KKK.
    K...K...K
    .........
    .........
  `, gullLegend),
  sprite(`
    .........
    ...KKK...
    .KK...KK.
    K.......K
  `, gullLegend),
];

/**
 * Pose for a gull at `frame`: flaps for a few beats, then glides.
 * Cycle of 24 frames: up, glide, down, glide twice, then glide 16.
 */
export function gullPose(frame: number, phase: number): number {
  const t = (((frame + phase) % 24) + 24) % 24;
  if (t < 8) return [0, 1, 2, 1][t % 4] as number;
  return 1;
}

/** Draw a gull in a given color (ink for near birds, inkMuted for far ones). */
export function drawGull(fb: Raster, x: number, y: number, frame: number, phase: number, large: boolean, color: number): void {
  const poses = large ? GULL_LARGE : GULL_SMALL;
  const s = poses[gullPose(frame, phase)] as Sprite;
  fb.blit(s, x - (s.w >> 1), y - 1, false, color);
}

/**
 * Pixel rounded rectangle. Corner insets per row are stepped by radius so the
 * curve stays clean at 1x.
 */
const CORNERS: Readonly<Record<number, readonly number[]>> = {
  1: [1],
  2: [2, 1],
  3: [3, 1, 1],
  4: [4, 2, 1, 1],
  5: [5, 3, 2, 1, 1],
};

export function roundRect(fb: Raster, x: number, y: number, w: number, h: number, r: number, fill: number, stroke: number): void {
  const ins = CORNERS[r] ?? [];
  const inset = (row: number): number => {
    if (row < ins.length) return ins[row] as number;
    const fromBottom = h - 1 - row;
    if (fromBottom < ins.length) return ins[fromBottom] as number;
    return 0;
  };
  for (let row = 0; row < h; row++) {
    const a = inset(row);
    const left = x + a;
    const right = x + w - 1 - a;
    if (row === 0 || row === h - 1) {
      fb.hline(left, right, y + row, stroke);
      continue;
    }
    fb.hline(left + 1, right - 1, y + row, fill);
    // outline: join the stepped corner to the row above or below
    const nb = row < h / 2 ? inset(row - 1) : inset(row + 1);
    const reach = Math.max(a, nb - 1);
    fb.hline(left, x + reach, y + row, stroke);
    fb.hline(x + w - 1 - reach, right, y + row, stroke);
  }
}

/**
 * Midpoint-circle arc: the pixels of a radius-r circle whose direction from
 * the center lies within a cone around (dx, dy). `cosHalf` is the cosine of
 * the cone's half angle. Pixels near the cone's edge take `edge` if given.
 */
export function arc(
  fb: Raster,
  cx: number,
  cy: number,
  r: number,
  dx: number,
  dy: number,
  cosHalf: number,
  c: number,
  edge = c,
): void {
  const len = Math.sqrt(dx * dx + dy * dy) || 1;
  const ux = dx / len;
  const uy = dy / len;
  const plot = (px: number, py: number): void => {
    const d = Math.sqrt(px * px + py * py) || 1;
    const cos = (px * ux + py * uy) / d;
    if (cos < cosHalf) return;
    fb.set(cx + px, cy + py, cos < cosHalf + (1 - cosHalf) * 0.25 ? edge : c);
  };
  let x = r;
  let y = 0;
  let err = 1 - r;
  while (x >= y) {
    plot(x, y);
    plot(-x, y);
    plot(x, -y);
    plot(-x, -y);
    plot(y, x);
    plot(-y, x);
    plot(y, -x);
    plot(-y, -x);
    y++;
    if (err < 0) err += 2 * y + 1;
    else {
      x--;
      err += 2 * (y - x) + 1;
    }
  }
}
