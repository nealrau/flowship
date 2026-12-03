/**
 * The dither fade: a band that dissolves one color, or whatever lies beneath
 * it, into another through an ordered 4 x 4 Bayer dither, in whole art
 * pixels. Laid over the bottom of a scene with `to` set to the page color, it
 * melts the scene into the page with no hard edge: the top row is untouched,
 * each level of the 17 Bayer levels takes a couple of rows, and the bottom
 * row is solid page.
 *
 * The pattern is keyed to art columns, so passing the scene's first visible
 * column (`x0`) lines it up with the scene's own pixels. Pure.
 */
import { C } from './palette.ts';
import type { ColorName, PaletteName } from './palette.ts';
import { palettes } from './palette.ts';
import { dither4, hash } from './raster.ts';

export type FadeDirection = 'down' | 'up';

/** Rows in the band when none are given: about 24 to 48 reads as a soft edge at scene scales. */
export const FADE_ROWS = 32;

/** How much of band row `row` is the `to` color, 0 to 1: rising down the band (or up it). */
export function fadeCoverage(row: number, rows: number, direction: FadeDirection = 'down'): number {
  const r = direction === 'down' ? row : rows - 1 - row;
  return Math.max(0, Math.min(1, (r + 0.5) / rows));
}

/**
 * The fade as a mask, 1 where the `to` color shows: `cols` by `rows`,
 * starting at art column `x0`. With `heights` (one per column, at most
 * `rows`), each column fades over its own height, ending at the band's far
 * edge; above that the column is untouched. The far row is always solid.
 */
export function ditherFade(cols: number, rows: number, x0 = 0, direction: FadeDirection = 'down', heights?: ArrayLike<number>): Uint8Array {
  const mask = new Uint8Array(Math.max(0, cols * rows));
  for (let x = 0; x < cols; x++) {
    const h = Math.max(1, Math.min(rows, Math.round(heights ? (heights[x] as number) : rows)));
    for (let y = 0; y < rows; y++) {
      // r counts rows into this column's fade, 0 at its start, h - 1 at the far edge
      const r = direction === 'down' ? y - (rows - h) : h - 1 - y;
      if (r < 0) continue;
      if (r === h - 1 || dither4(x0 + x, y, fadeCoverage(r, h, 'down'))) mask[y * cols + x] = 1;
    }
  }
  return mask;
}

/** A stretch of columns (in the scene's art columns) where the fade stays at most `max` rows, eased in over the ragged fade's `ramp`. */
export interface FadeZone {
  readonly from: number;
  readonly to: number;
  readonly max: number;
}

/**
 * A ragged fade: every column fades over its own height. The height rises
 * from `base` in the middle of what is visible to `base + edge` at both
 * visible edges, and smooth seeded noise (two octaves of value noise, a few
 * gentle waves across the width) adds or removes up to `noise` rows, so the
 * edge reads as an organic dissolve. Zones keep it low over what must stay
 * clear. Deterministic: the same seed and columns give the same heights.
 */
export interface RaggedFade {
  readonly base: number;
  readonly edge?: number;
  readonly noise?: number;
  /** Art columns per noise wave. Defaults to 40. */
  readonly wavelength?: number;
  readonly seed?: number;
  /** The fewest rows any column fades over. Defaults to 8. */
  readonly min?: number;
  readonly zones?: readonly FadeZone[];
  /** Columns over which a zone eases in. Defaults to 16. */
  readonly ramp?: number;
}

/** The band height a ragged fade needs: its tallest possible column. */
export function raggedRows(r: RaggedFade): number {
  return Math.ceil(r.base + (r.edge ?? 0) + (r.noise ?? 0));
}

const ease = (t: number): number => t * t * (3 - 2 * t);

function valueNoise(x: number, wavelength: number, seed: number): number {
  const p = x / wavelength;
  const i = Math.floor(p);
  const a = hash(i, seed, 911) * 2 - 1;
  const b = hash(i + 1, seed, 911) * 2 - 1;
  return a + (b - a) * ease(p - i);
}

/**
 * Per-column fade heights for `cols` columns starting at scene column `x0`.
 * `visible` is the span of scene columns on screen (the edge bias follows
 * it, so a cropped scene still fades further at its own sides); it defaults
 * to the columns asked for.
 */
export function fadeHeights(cols: number, x0: number, r: RaggedFade, visible?: readonly [number, number]): Uint16Array {
  const [v0, v1] = visible ?? [x0, x0 + cols];
  const mid = (v0 + v1) / 2;
  const half = Math.max(1, (v1 - v0) / 2);
  const wl = Math.max(4, r.wavelength ?? 40);
  const seed = r.seed ?? 1;
  const ramp = Math.max(1, r.ramp ?? 16);
  const top = raggedRows(r);
  const out = new Uint16Array(Math.max(0, cols));
  for (let i = 0; i < cols; i++) {
    const x = x0 + i;
    const d = Math.min(1, Math.abs(x + 0.5 - mid) / half);
    const wobble = (valueNoise(x, wl, seed) * 2 + valueNoise(x, wl / 2, seed + 7)) / 3;
    let h = r.base + (r.edge ?? 0) * d * d + (r.noise ?? 0) * wobble;
    for (const z of r.zones ?? []) {
      const dist = x < z.from ? z.from - x : x > z.to ? x - z.to : 0;
      if (dist < ramp) h = Math.min(h, z.max + (Math.max(h, z.max) - z.max) * ease(dist / ramp));
    }
    out[i] = Math.max(Math.min(r.min ?? 8, top), Math.min(top, Math.round(h)));
  }
  return out;
}

/** A palette color name in a lighting, or #RRGGBB as given, as [r, g, b]. */
export function resolveColor(color: ColorName | string, palette: PaletteName): [number, number, number] {
  const index = (C as Readonly<Record<string, number>>)[color];
  const hex = index !== undefined ? (palettes[palette][index] as string) : color;
  if (!/^#[0-9a-fA-F]{6}$/.test(hex)) throw new Error(`Not a palette color or #RRGGBB: ${color}`);
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** The fade as RGBA: `to` where the mask is set, `from` elsewhere, or transparent where `from` is null. */
export function ditherFadeRgba(
  cols: number,
  rows: number,
  x0: number,
  direction: FadeDirection,
  from: readonly [number, number, number] | null,
  to: readonly [number, number, number],
  heights?: ArrayLike<number>,
): Uint8ClampedArray {
  const mask = ditherFade(cols, rows, x0, direction, heights);
  const rgba = new Uint8ClampedArray(mask.length * 4);
  for (let i = 0; i < mask.length; i++) {
    const c = mask[i] ? to : from;
    if (!c) continue;
    rgba.set([c[0], c[1], c[2], 255], i * 4);
  }
  return rgba;
}
