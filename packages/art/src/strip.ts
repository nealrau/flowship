/**
 * The sea strip: a long, low slice of the hero's world for the bottom of a
 * page: a sunset sky that dissolves in from above through a Bayer dither and
 * steps down to the horizon glow, a half-set sun with its glints on the
 * water, a sea that deepens from the pale horizon line to slate with drifting
 * ripples and foam, the FlowShip ship in its own colors sailing slowly
 * across, gulls drifting the other way, a bottle, a buoy and a paper boat
 * riding the swell, and a lighthouse on a rock at the far end. As wide as it
 * is given, in art pixels; the scene palette relights it for day and dusk.
 * Pure.
 */
import { C } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { LOGO_ROLES, drawLogo } from './logo.ts';
import { ORNAMENTS, drawOrnament, ornamentToRgba } from './ornaments.ts';
import type { OrnamentName } from './ornaments.ts';
import { CLEAR, Raster, dither4, hash } from './raster.ts';
import { mod } from './scene.ts';

/** Rows in the strip. */
export const STRIP_ROWS = 44;
/** The horizon row. */
const HZ = 28;
/** The ship advances one art pixel every this many frames. */
const SHIP_STEP = 2;
export const STRIP_FPS = 4;

/** Frames in one full loop for a strip `cols` wide: the ship's crossing, rounded up to whole ornament loops. */
export function stripFrames(cols: number): number {
  return Math.ceil((SHIP_STEP * (cols + 32)) / 48) * 48;
}

/** The logo's grey roles drawn in the ship's own colors (as the hero's palette would paint it). */
const SHIP_COLORS: Readonly<Record<string, number>> = {
  W: C.paperRaised,
  w: C.paperSunken,
  L: C.woodLight,
  s: C.sepia,
  u: C.umber,
  U: C.umberDark,
  b: C.brassLight,
  B: C.brass,
  m: C.mark,
  a: C.amber,
  '2': C.sea2,
  '3': C.sea3,
  '4': C.sea4,
  S: C.slate,
};

/** Sky bands from the top down: [first row, color], each dithered into the next over its last rows. */
const SKY: ReadonlyArray<readonly [number, number]> = [
  [0, C.sky1],
  [10, C.sky2],
  [18, C.sky3],
  [24, C.glow],
];
/** Rows at the top that dissolve in from nothing. */
const SKY_FADE = 8;

/** Draw one frame of the strip as RGBA, `cols` art pixels wide; transparent above the dissolving sky. */
export function drawStrip(cols: number, frame: number, palette: PaletteName): { width: number; height: number; rgba: Uint8ClampedArray } {
  const W = Math.max(64, Math.floor(cols));
  const H = STRIP_ROWS;
  const f = mod(Math.floor(frame), stripFrames(W));
  const fb = new Raster(W, H, CLEAR);
  const sunX = Math.round(W * 0.58);

  // sky: stepped bands with dithered seams, the top rows dissolving in
  for (let y = 0; y < HZ; y++) {
    let band = 0;
    while (band + 1 < SKY.length && y >= (SKY[band + 1] as readonly [number, number])[0]) band++;
    const [start, c] = SKY[band] as readonly [number, number];
    const next = SKY[band + 1];
    for (let x = 0; x < W; x++) {
      let color = c;
      if (next) {
        const t = (y - start) / Math.max(1, next[0] - start);
        if (t > 0.5 && dither4(x, y, (t - 0.5) * 2 * 0.75)) color = next[1];
      }
      if (y < SKY_FADE && !dither4(x, y, (y + 1) / (SKY_FADE + 1))) continue;
      fb.set(x, y, color);
    }
  }
  // a few early stars in the high sky, twinkling (faint by day, bright at dusk)
  for (let i = 0; i < Math.floor(W / 24); i++) {
    const x = Math.floor(hash(i, 1, 601) * W);
    const y = SKY_FADE + Math.floor(hash(i, 2, 601) * 8);
    if (fb.get(x, y) === C.sky1 && mod(f + i * 5, 24) > 2) fb.set(x, y, C.paperRaised);
  }
  // the half-set sun with a stepped halo
  for (let y = HZ - 9; y < HZ; y++) {
    for (let x = sunX - 12; x <= sunX + 12; x++) {
      const dx = x - sunX;
      const dy = (y - HZ) * 1.3;
      const d = Math.sqrt(dx * dx + dy * dy);
      if (d <= 6) fb.set(x, y, d <= 4.5 ? C.sun : C.mark);
      else if (d <= 9 && dither4(x, y, 0.5)) fb.set(x, y, C.amber);
      else if (d <= 12 && dither4(x, y, 0.25)) fb.set(x, y, C.glow);
    }
  }

  // sea: a pale horizon line deepening to slate, with dithered seams
  const SEA: ReadonlyArray<readonly [number, number]> = [
    [HZ, C.sea1],
    [HZ + 2, C.sea2],
    [HZ + 6, C.sea3],
    [HZ + 10, C.sea4],
    [HZ + 14, C.slate],
  ];
  for (let y = HZ; y < H; y++) {
    let band = 0;
    while (band + 1 < SEA.length && y >= (SEA[band + 1] as readonly [number, number])[0]) band++;
    const [start, c] = SEA[band] as readonly [number, number];
    const next = SEA[band + 1];
    for (let x = 0; x < W; x++) {
      let color = c;
      if (next && y > start && dither4(x, y, ((y - start) / Math.max(1, next[0] - start)) * 0.5)) color = next[1];
      fb.set(x, y, color);
    }
  }
  // ripples drift in pixel steps: lighter crests over darker troughs
  const tick = Math.floor(f / 4);
  for (let y = HZ + 1; y < H; y++) {
    const n = 2 + Math.floor((W / 20) * ((y - HZ) / (H - HZ)));
    for (let k = 0; k < n; k++) {
      const x = Math.floor(hash(k, y, 501) * W) + (mod(tick + k, 6) < 3 ? 0 : 1);
      const len = 2 + Math.floor(hash(k, y, 502) * (2 + (y - HZ) / 3));
      const under = fb.get(x, y);
      const light = hash(k, y, 503) < 0.5;
      const c =
        under === C.sea1 ? (light ? C.sky3 : C.sea2) : under === C.sea2 ? (light ? C.sea1 : C.sea3) : under === C.sea3 ? (light ? C.sea2 : C.sea4) : light ? C.sea3 : C.seaDeep;
      fb.hline(x, x + len - 1, y, c);
    }
  }
  // sun glints on the water: orange and gold dashes that shimmer under the sun
  const glint = mod(Math.floor(f / 2), 12);
  for (let y = HZ + 1; y < H; y += 2) {
    const spread = 3 + (y - HZ) * 0.9;
    for (let k = 0; k < 4; k++) {
      const u = hash(k, y, 511) * 2 - 1;
      if (hash(k, y, glint) > 0.65) continue;
      const x = Math.round(sunX + u * spread);
      const near = 1 - Math.abs(u);
      const len = 1 + Math.floor(near * 3);
      fb.hline(x, x + len - 1, y, near > 0.6 ? C.sun : near > 0.3 ? C.mark : C.amber);
    }
  }
  // foam flecks
  for (let i = 0; i < Math.floor(W / 16); i++) {
    const x = Math.floor(hash(i, tick % 5, 521) * W);
    const y = HZ + 3 + Math.floor(hash(i, 3, 521) * (H - HZ - 4));
    fb.set(x, y, C.paperSunken);
  }

  // ornaments riding the swell, and the lighthouse on its rock at the far end
  const ornament = (name: OrnamentName, x: number, y: number, frameOf: number): void => {
    const o = ORNAMENTS[name];
    const sprite = new Raster(o.width, o.height, CLEAR);
    drawOrnament(sprite, name, frameOf);
    fb.blit(sprite.asSprite(), x, y);
  };
  const rockX = W - 30;
  fb.polygon(
    [
      [rockX, HZ + 1],
      [rockX + 4, HZ - 3],
      [rockX + 12, HZ - 5],
      [rockX + 22, HZ - 4],
      [rockX + 30, HZ - 1],
      [rockX + 30, HZ + 2],
    ],
    C.umber,
  );
  fb.hline(rockX + 5, rockX + 21, HZ - 4, C.sepia);
  fb.hline(rockX + 8, rockX + 16, HZ - 5, C.moss);
  fb.hline(rockX + 10, rockX + 14, HZ - 6, C.mossLight);
  ornament('lighthouse', rockX + 2, HZ - 17, f);
  ornament('bottle', Math.round(W * 0.3), HZ + 4, f);
  ornament('paperBoat', Math.round(W * 0.82) - 20, HZ + 2, f + 3);
  ornament('buoy', Math.round(W * 0.7), HZ - 6, f + 5);

  // the ship sails left to right and comes round again, starting a fifth of the way in
  const span = W + 32;
  const sx = mod(Math.round(W * 0.2) + 16 + Math.floor(f / SHIP_STEP), span) - 16;
  const ship = new Raster(16, 16, CLEAR);
  drawLogo(ship, 16, mod(f, 12), false);
  for (let i = 0; i < 256; i++) {
    const role = ship.data[i] as number;
    if (role === CLEAR || role >= LOGO_ROLES.length) continue;
    fb.set(sx + (i % 16), HZ - 11 + Math.floor(i / 16), SHIP_COLORS[LOGO_ROLES[role] as string] ?? C.ink);
  }
  // its wake
  const wake = mod(Math.floor(f / 3), 4);
  for (let k = 0; k < 3; k++) fb.hline(sx - 2 - k * 5 - wake, sx - k * 5 - wake, HZ + 4 + (k > 0 ? 1 : 0), k ? C.sea2 : C.sea1);

  // gulls drift across the other way, slower
  const gspan = W + 30;
  ornament('gulls', W - mod(Math.round(W * 0.4) + Math.floor(f / 3), gspan), SKY_FADE + 2, f);
  ornament('sparkles', Math.round(W * 0.12), SKY_FADE + 4, f);

  // to RGBA: the palette, with the ornaments' outline role
  return { width: W, height: H, rgba: ornamentToRgba(fb.data, palette) };
}
