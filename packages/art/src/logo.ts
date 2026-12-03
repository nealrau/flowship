/**
 * The FlowShip logo: a two-masted ship under square sail, coming toward us
 * and turned a little to our left, lit from the upper left. We see the bow
 * nearly head on and a little of the starboard side receding to the right,
 * with the main mast's sails peeking out behind the fore mast's.
 *
 * The logo is monochrome: white, black and greys only, with its own grey ramp
 * for each theme (`LOGO_GREYS`), so it reads with depth on the light page and
 * on the dark one. It never takes the scene palette's hues.
 *
 * Big pixels: there are two drawings, each tuned on its own grid, and every
 * size shows one of them at a whole-number scale (`LOGO_SCALE`):
 *   16 px  the 16 px drawing at 1x (the smallest favicon)
 *   32 px  the 16 px drawing at 2x (the nav badge, the favicon)
 *   64 px  the 32 px drawing at 2x (the footer badge)
 *   96 px  the 32 px drawing at 3x (the docs and the share card)
 *
 * The art is role-indexed layers (one character per grey role, '.' clear),
 * composed back to front: the sea and its stepped reflection, the ship, the
 * pennant riding with the ship, and the foam along the waterline. The pennant
 * is a small speech bubble, the only nod to the app.
 *
 * Animation is a 12-frame loop at 6 fps: the ship bobs one pixel, the pennant
 * flutters, and the foam shimmers. Frame 0 is the static logo.
 */
import type { PaletteName } from './palette.ts';
import { CLEAR, Raster, sprite } from './raster.ts';
import type { Sprite } from './raster.ts';

/** Display sizes in CSS pixels. */
export type LogoSize = 16 | 32 | 64 | 96;
export const LOGO_SIZES: readonly LogoSize[] = [16, 32, 64, 96];
/** The two drawings, by their grid size. */
export type LogoDrawing = 16 | 32;
export const LOGO_DRAWINGS: readonly LogoDrawing[] = [16, 32];
/** Which drawing each size shows, and how many CSS pixels each of its pixels takes. */
export const LOGO_SCALE: Readonly<Record<LogoSize, { readonly drawing: LogoDrawing; readonly px: number }>> = {
  16: { drawing: 16, px: 1 },
  32: { drawing: 16, px: 2 },
  64: { drawing: 32, px: 2 },
  96: { drawing: 32, px: 3 },
};
export const LOGO_FRAMES = 12;
export const LOGO_FPS = 6;
/** The frame shown when the logo is static. */
export const LOGO_STILL = 0;

/**
 * Grey roles, one character each, in index order: W lit sail, w sail in
 * shade, L light wood and the sail's shaded edge, s mid wood and outlines,
 * u dark wood and the hull side, U the darkest (hull bottom, gunports),
 * b the gunwale highlight, B the wale, m and a the pennant and its shade,
 * 2 3 4 the sea from far to near, S the hull's reflection.
 */
export const LOGO_ROLES = 'WwLsuUbBma234S';

/** One character per role index. */
export const LOGO_LEGEND: Readonly<Record<string, number>> = Object.fromEntries([...LOGO_ROLES].map((ch, i) => [ch, i]));

/**
 * The grey ramp for each theme, in role order. Neutral greys (equal red,
 * green and blue). Day is ink-dark wood and white sails on a light sea; dusk
 * lifts the darks so the hull still reads on the night page, and drops the
 * sea toward the page.
 */
export const LOGO_GREYS: Readonly<Record<PaletteName, readonly string[]>> = {
  day: ['#FFFFFF', '#D9D9D9', '#ADADAD', '#7A7A7A', '#454545', '#1F1F1F', '#E8E8E8', '#A6A6A6', '#1F1F1F', '#5C5C5C', '#CCCCCC', '#BDBDBD', '#ABABAB', '#8A8A8A'],
  dusk: ['#F0F0F0', '#C2C2C2', '#999999', '#7A7A7A', '#5C5C5C', '#474747', '#D6D6D6', '#A8A8A8', '#F0F0F0', '#A8A8A8', '#303030', '#292929', '#222222', '#1A1A1A'],
};

/** A drawn layer placed at (x, y) on the drawing's square grid. */
interface Layer {
  readonly x: number;
  readonly y: number;
  readonly art: string;
}

interface LogoArt {
  /** The sea and the ship's stepped reflection: never moves. */
  readonly water: Layer;
  /** Hull, masts, yards, sails and rigging: bobs one pixel. */
  readonly ship: Layer;
  /** Pennant poses, riding with the ship. */
  readonly flags: readonly Layer[];
  /** Foam frames along the waterline. */
  readonly foam: readonly Layer[];
}

const ART_16: LogoArt = {
  water: { x: 0, y: 12, art: `
    2222...........2
    22222..........2
    222222........22
    .33333SSSSSSSS3.
  ` },
  ship: { x: 0, y: 0, art: `
    ......u.........
    ......u....uuu..
    .....uuuu..LWs..
    .....LWws.uuuuu.
    ....uuuuuuLwwLs.
    ....LWWwwsLwwLs.
    ....LWWwwsuuuuuu
    ..uuuuuuuuuuwwLs
    ..LWWWWwwwLswwLs
    LuLWWWWwwwLsssss
    ..Lussssssbbbbb.
    ....WWbbbbBUBBB.
    ....LUBUBBuuuuu.
    .....Uuuuuuuuuu.
    ......UUUUUUUU..
  ` },
  flags: [
    { x: 7, y: 0, art: `
      mm
      a.
    ` },
    { x: 7, y: 0, art: `
      mm
      m.
    ` },
  ],
  foam: [
    { x: 3, y: 14, art: `
      wW.
      ..W
    ` },
    { x: 3, y: 14, art: `
      Ww.
      ..W
    ` },
  ],
};

const ART_32: LogoArt = {
  water: { x: 3, y: 23, art: `
    22222222222222222222222222
    22222222222222222222222222
    22222222222222222222222222
    2222222222222222222SSSSS22
    3333333333333SSSSSS3333333
    .3333333SSSSS333333333333.
    ...44444444444444444444...
    ......44444444444444......
  ` },
  ship: { x: 2, y: 2, art: `
    ............B....B.........
    ...........Lu....u.........
    ...........Lu.uuuuuuuu.....
    ...........Lu..LWWwws......
    .......uuuuuuuuuuuwws......
    ........LWWWwwwLsLsss......
    ........LWWWwwwLsu.........
    ........LWWWwwwLsuuuuuuuu..
    ........LLLLsssssWwwwwLs...
    .....uuuWsuuuuuuuuuuwwLs...
    ......LWwsWWwwwwwLswwwLs...
    ......WwsWWWwwwwwLsssss....
    .....WwwsWWWwwwwwLs........
    ....WwwsLLLLssssssuuuuuuuuu
    ...WwwwsuuuuuuuuuuuuuuwwLs.
    ..WwwwsWWWWWwwwwwwLLswwwLs.
    .WwwwwsWWWWWwwwwwwLLsssss..
    .ssssssWWWWWwwwwwwLLsssss..
    Lu...LLLLLLLssssssssbbbbb..
    ..Lu....UsssssbbbbbbBUBBB..
    ....LuWWUWWWbbBBUBBBuuuuu..
    ......LLUbbUbbuuuuuuuuuuu..
    .......LUssuuuuuuuuuUUUUU..
    .......sUuuuuuUUUUUU.......
    ........UUUUUU.............
  ` },
  flags: [
    { x: 15, y: 0, art: `
      mmma
      maa.
      a...
    ` },
    { x: 15, y: 0, art: `
      mmmm
      mma.
      a...
    ` },
    { x: 15, y: 0, art: `
      .mma
      mmmm
      a...
    ` },
  ],
  foam: [
    { x: 6, y: 25, art: `
      ................WWwWW
      ..........wWWWwW.....
      WWwWWWwWWW...........
    ` },
    { x: 6, y: 25, art: `
      ................WwWWW
      ..........WWWwWW.....
      wWWwWwWWWw...........
    ` },
    { x: 6, y: 25, art: `
      ................wWWWw
      ..........WWwWWW.....
      WwWWwWWWwW...........
    ` },
    { x: 6, y: 25, art: `
      ................WWWwW
      ..........WwWWWw.....
      WWwWWWWwWW...........
    ` },
  ],
};

const ART: Readonly<Record<LogoDrawing, LogoArt>> = { 16: ART_16, 32: ART_32 };

interface Parsed {
  readonly water: Sprite;
  readonly ship: Sprite;
  readonly flags: readonly Sprite[];
  readonly foam: readonly Sprite[];
  readonly art: LogoArt;
}

const parsed = new Map<LogoDrawing, Parsed>();

function art(drawing: LogoDrawing): Parsed {
  let p = parsed.get(drawing);
  if (!p) {
    const a = ART[drawing];
    if (!a) throw new Error(`No logo drawn on a ${String(drawing)} px grid`);
    p = {
      water: sprite(a.water.art, LOGO_LEGEND),
      ship: sprite(a.ship.art, LOGO_LEGEND),
      flags: a.flags.map((l) => sprite(l.art, LOGO_LEGEND)),
      foam: a.foam.map((l) => sprite(l.art, LOGO_LEGEND)),
      art: a,
    };
    parsed.set(drawing, p);
  }
  return p;
}

function wrap(frame: number): number {
  return ((Math.floor(frame) % LOGO_FRAMES) + LOGO_FRAMES) % LOGO_FRAMES;
}

/** Which pose each moving part takes on a frame. Every period divides LOGO_FRAMES. */
export function logoPose(drawing: LogoDrawing, frame: number): { bob: number; flag: number; foam: number } {
  const f = wrap(frame);
  const bob = f < LOGO_FRAMES / 2 ? 0 : 1;
  if (drawing === 16) return { bob, flag: Math.floor(f / 3) % 2, foam: Math.floor(f / 6) % 2 };
  return { bob, flag: Math.floor(f / 2) % 3, foam: Math.floor(f / 3) % 4 };
}

/**
 * Draw one frame of a drawing into a raster of exactly drawing x drawing
 * pixels, as role indices (see LOGO_ROLES); clear pixels stay CLEAR. Pass
 * `water` false for the ship alone (with its foam), to set it on other water.
 */
export function drawLogo(fb: Raster, drawing: LogoDrawing, frame = LOGO_STILL, water = true): void {
  if (fb.width !== drawing || fb.height !== drawing) throw new Error(`drawLogo needs a ${drawing} x ${drawing} raster`);
  const p = art(drawing);
  const pose = logoPose(drawing, frame);
  const flag = p.art.flags[pose.flag] as Layer;
  const foam = p.art.foam[pose.foam] as Layer;
  fb.fill(CLEAR);
  if (water) fb.blit(p.water, p.art.water.x, p.art.water.y);
  fb.blit(p.ship, p.art.ship.x, p.art.ship.y + pose.bob);
  fb.blit(p.flags[pose.flag] as Sprite, flag.x, flag.y + pose.bob);
  fb.blit(p.foam[pose.foam] as Sprite, foam.x, foam.y);
}

export interface LogoImage {
  readonly width: number;
  readonly height: number;
  /** RGBA, with alpha 0 wherever the logo is clear. */
  readonly rgba: Uint8ClampedArray;
}

const ramps = new Map<PaletteName, Uint8Array>();

/** The grey ramp as RGB triples, role by role. */
function ramp(palette: PaletteName): Uint8Array {
  let r = ramps.get(palette);
  if (!r) {
    const greys = LOGO_GREYS[palette];
    r = new Uint8Array(greys.length * 3);
    greys.forEach((hex, i) => {
      const n = Number.parseInt(hex.slice(1), 16);
      r?.set([(n >> 16) & 255, (n >> 8) & 255, n & 255], i * 3);
    });
    ramps.set(palette, r);
  }
  return r;
}

/** Map a logo raster (role indices) to RGBA in the theme's greys, keeping clear pixels transparent. */
export function logoToRgba(indices: Uint8Array, palette: PaletteName, out?: Uint8ClampedArray): Uint8ClampedArray {
  const lut = ramp(palette);
  const roles = LOGO_ROLES.length;
  const rgba = out && out.length === indices.length * 4 ? out : new Uint8ClampedArray(indices.length * 4);
  for (let i = 0, o = 0; i < indices.length; i++, o += 4) {
    const c = indices[i] as number;
    if (c >= roles) {
      rgba[o] = 0;
      rgba[o + 1] = 0;
      rgba[o + 2] = 0;
      rgba[o + 3] = 0;
      continue;
    }
    const q = c * 3;
    rgba[o] = lut[q] as number;
    rgba[o + 1] = lut[q + 1] as number;
    rgba[o + 2] = lut[q + 2] as number;
    rgba[o + 3] = 255;
  }
  return rgba;
}

/**
 * Render the logo at a display size: its drawing scaled up by whole pixels,
 * so a 64 px logo is the 32 px drawing with every pixel 2 x 2. Pure: same
 * inputs, same bytes. Works in Node and the browser.
 */
export function renderLogo(size: LogoSize, frame = LOGO_STILL, palette: PaletteName = 'day'): LogoImage {
  const scale = LOGO_SCALE[size];
  if (!scale) throw new Error(`No logo size ${String(size)}`);
  const { drawing, px } = scale;
  const fb = new Raster(drawing, drawing, CLEAR);
  drawLogo(fb, drawing, frame);
  const small = logoToRgba(fb.data, palette);
  if (px === 1) return { width: drawing, height: drawing, rgba: small };
  const width = drawing * px;
  const rgba = new Uint8ClampedArray(width * width * 4);
  for (let y = 0; y < width; y++) {
    const sy = Math.floor(y / px);
    for (let x = 0; x < width; x++) {
      const s = (sy * drawing + Math.floor(x / px)) * 4;
      rgba.set(small.subarray(s, s + 4), (y * width + x) * 4);
    }
  }
  return { width, height: width, rgba };
}
