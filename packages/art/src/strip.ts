/**
 * The sea strip: a long band of calm sea along the bottom of a page or a
 * footer, with the FlowShip ship (the logo's 16 px drawing, in its greys)
 * sailing slowly across, gulls drifting over, a buoy and a bottle bobbing,
 * and a small lighthouse at the far end. As wide as it is given, in art
 * pixels; drawn in the scene palette for day and dusk. Pure.
 */
import { C, paletteRgba } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { LOGO_GREYS, drawLogo } from './logo.ts';
import { ORNAMENTS, drawOrnament, ornamentToRgba } from './ornaments.ts';
import type { OrnamentName } from './ornaments.ts';
import { CLEAR, Raster, hash } from './raster.ts';
import { mod } from './scene.ts';

/** Rows in the strip. */
export const STRIP_ROWS = 28;
/** Rows of sea at the bottom. */
const SEA = 7;
/** The ship advances one art pixel every this many frames. */
const SHIP_STEP = 2;
export const STRIP_FPS = 4;

/** Frames in one full loop for a strip `cols` wide: the ship's crossing, rounded up to whole ornament loops. */
export function stripFrames(cols: number): number {
  return Math.ceil((SHIP_STEP * (cols + 32)) / 48) * 48;
}

type RGBA = readonly [number, number, number, number];

/** Draw one frame of the strip as RGBA (transparent above the sea), `cols` art pixels wide. */
export function drawStrip(cols: number, frame: number, palette: PaletteName): { width: number; height: number; rgba: Uint8ClampedArray } {
  const W = Math.max(48, Math.floor(cols));
  const H = STRIP_ROWS;
  const f = mod(Math.floor(frame), stripFrames(W));
  const rgba = new Uint8ClampedArray(W * H * 4);
  const lut = paletteRgba(palette);
  const pal = (c: number): RGBA => [lut[c * 4] as number, lut[c * 4 + 1] as number, lut[c * 4 + 2] as number, 255];
  const put = (x: number, y: number, c: RGBA): void => {
    if (x < 0 || y < 0 || x >= W || y >= H) return;
    rgba.set(c, (y * W + x) * 4);
  };
  const blit = (img: { width: number; height: number; rgba: Uint8ClampedArray }, x0: number, y0: number): void => {
    for (let y = 0; y < img.height; y++) {
      for (let x = 0; x < img.width; x++) {
        const s = (y * img.width + x) * 4;
        if (img.rgba[s + 3]) put(x0 + x, y0 + y, [img.rgba[s] as number, img.rgba[s + 1] as number, img.rgba[s + 2] as number, 255]);
      }
    }
  };

  // the sea: a pale horizon line, two bands, and ripples that drift in pixel steps
  const top = H - SEA;
  const tick = Math.floor(f / 4);
  for (let y = top; y < H; y++) {
    const base = y === top ? C.sea1 : y < top + 3 ? C.sea2 : C.sea3;
    for (let x = 0; x < W; x++) put(x, y, pal(base));
    const n = 1 + Math.floor((W / 24) * ((y - top) / SEA));
    for (let k = 0; k < n; k++) {
      const x = Math.floor(hash(k, y, 501) * W) + (mod(tick + k, 6) < 3 ? 0 : 1);
      const len = 2 + Math.floor(hash(k, y, 502) * 4);
      const c = y === top ? C.sea2 : y < top + 3 ? (hash(k, y, 503) < 0.5 ? C.sea1 : C.sea3) : C.sea4;
      for (let i = 0; i < len; i++) put(x + i, y, pal(c));
    }
  }

  const ornament = (name: OrnamentName, x: number, y: number, frameOf: number): void => {
    const o = ORNAMENTS[name];
    const fb = new Raster(o.width, o.height, CLEAR);
    drawOrnament(fb, name, frameOf);
    blit({ width: o.width, height: o.height, rgba: ornamentToRgba(fb.data, palette) }, x, y);
  };

  // a lighthouse on the far right, a bottle and a buoy riding the swell
  ornament('lighthouse', W - 26, top - 11, f);
  ornament('bottle', Math.round(W * 0.34), top - 3, f);
  ornament('buoy', Math.round(W * 0.68), top - 9, f + 5);

  // the ship sails left to right and comes round again, starting a fifth of the way in
  const span = W + 32;
  const sx = mod(Math.round(W * 0.2) + 16 + Math.floor(f / SHIP_STEP), span) - 16;
  const ship = new Raster(16, 16, CLEAR);
  drawLogo(ship, 16, mod(f, 12), false);
  const greys = LOGO_GREYS[palette];
  const shipRgba = new Uint8ClampedArray(16 * 16 * 4);
  for (let i = 0; i < 256; i++) {
    const c = ship.data[i] as number;
    if (c === CLEAR || c >= greys.length) continue;
    const n = Number.parseInt((greys[c] as string).slice(1), 16);
    shipRgba.set([(n >> 16) & 255, (n >> 8) & 255, n & 255, 255], i * 4);
  }
  blit({ width: 16, height: 16, rgba: shipRgba }, sx, top - 13);

  // gulls drift across the other way, slower
  const gspan = W + 30;
  const gx = W - mod(Math.round(W * 0.4) + Math.floor(f / 3), gspan);
  ornament('gulls', gx, 1, f);

  return { width: W, height: H, rgba };
}
