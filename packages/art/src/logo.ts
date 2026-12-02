/**
 * The FlowShip logo: a small two-masted ship in three-quarter view, sailing
 * toward the right, lit from the upper left. Each size is its own drawing,
 * hand-tuned on its pixel grid rather than scaled: a 64 px master, a 32 px
 * version for the nav, and a 16 px simplification for the favicon.
 *
 * The art is palette-indexed layers (one character per palette index, '.'
 * clear), composed back to front so the depth reads: the sea and its far
 * swell, the ship, the pennant riding with the ship, and a foreground crest
 * over the foot of the hull. The pennant is a small speech bubble, the only
 * nod to the app; the rest is a ship. `live` red is never used.
 *
 * Animation is a 12-frame loop at 6 fps: the ship bobs one pixel, the pennant
 * flutters, and the crest rolls along. Frame 0 is the static logo.
 */
import { C, PALETTE_SIZE, paletteRgba } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { CLEAR, Raster, sprite } from './raster.ts';
import type { Sprite } from './raster.ts';

export type LogoSize = 16 | 32 | 64;
export const LOGO_SIZES: readonly LogoSize[] = [16, 32, 64];
export const LOGO_FRAMES = 12;
export const LOGO_FPS = 6;
/** The frame shown when the logo is static. */
export const LOGO_STILL = 0;

/** One character per palette index. */
export const LOGO_LEGEND: Readonly<Record<string, number>> = {
  K: C.ink,
  k: C.inkMuted,
  W: C.paperRaised,
  w: C.paperSunken,
  L: C.woodLight,
  s: C.sepia,
  u: C.umber,
  U: C.umberDark,
  B: C.brass,
  b: C.brassLight,
  m: C.mark,
  a: C.amber,
  '1': C.sea1,
  '2': C.sea2,
  '3': C.sea3,
  '4': C.sea4,
  S: C.slate,
  D: C.seaDeep,
};

/** A drawn layer placed at (x, y) on the logo's square canvas. */
interface Layer {
  readonly x: number;
  readonly y: number;
  readonly art: string;
}

interface LogoArt {
  /** The sea and the far swell: never moves. */
  readonly water: Layer;
  /** Hull, masts, sails and rigging: bobs one pixel. */
  readonly ship: Layer;
  /** Pennant poses, riding with the ship. */
  readonly flags: readonly Layer[];
  /** Foreground crest positions over the foot of the hull. */
  readonly fronts: readonly Layer[];
}

const ART_64: LogoArt = {
  water: { x: 2, y: 38, art: `
    ..........1111........1111........1111........1111...........
    ...11111112222111111112222111111112222111111112222111........
    ...22222222222222222222222222222222222222222222222222........
    ...2222222222222S222222222222222222222222222222222222........
    ...22222222222222SSSSSSS22222222222222222222222222222........
    ...222222222222222222222SSSSSSSS222222222222222222222........
    ..222222222222222222222244444444SSSSSSSS2222222222222SSS444..
    .222222222222222222222224444444444444444SSSSSSSSSSSSS4442222.
    2222222222222222222222222222222244444444444444444444422222222
    2222222222222222222222222222222222222222444444444422222222222
    2222222222222222222222222222222222222222222222222222222222222
    3322332233223322332233223322332233223322332233223322332233223
    .33332223333333333333333333333333333333333333333333333333333.
    ..333333333333222233333333333333333333333333333322233333333..
    ...3333333333333333333333322222333333333333333333333333333...
    .....433443344334433443344334433443344334433443344334433.....
    ........444444444444444444444444444433334444444444444........
    ............4444444433344444444444444444444444444............
    .................444444444444444444444444444.................
  ` },
  ship: { x: 11, y: 7, art: `
    ............bB......................................
    .........LLLLLss....................................
    ........uuuuuu..ssss..........bB....................
    .........LWWwuuuuu..ssss....LLLLL...................
    .........LwWwwwwws......sssuuuuu....................
    .........swwwwwwws..........LWWwuuuuu...............
    .........sLwwwwss...........LWwwwwwws...............
    .......LLLLLLLs.............swwwwwwws...............
    ......uuuuuuuu..............sLwwswss................
    .......LWWWwwuuuuuuu......LLLLLLLsW.s...............
    ......LWWWwwwwwwwwws.....uuuuuuussWWWs..............
    ......Lwwwwwwwwwwwws......LWWWWwuusWWWW.............
    ......swwwwwwwwwwwLs.....LWWWWwwwwwsWWWW............
    ......swwwwwwwwwwLLs.....LWwwwwwwwwswWWWWW..........
    .......sLwwwwwwwLss......swwwwwwwwwwswWWWWWW........
    .....LLLLLLLLssss........swwwwwwwwwwwswwWWWWWW......
    ....uuuuuuuuLu............sLwwwwwwwwsswwwWWWWWW.....
    .....LWWWWWwuuuuuuuuu....LLLLLLLLLss..swwwWWWWWW....
    .....LWWWWwwwwwwwwwws...uuuuuuuuu..s...swwwWWWWW....
    ....LWWwWwwwwwwwwwwwws...LWWWWWwwuuuuuuswwwwWWWW....
    ....Lwwwwwwwwwwwwwwwws..LWWWWWwwwwwwwwwwswwwwwWWW...
    ....swwwwwwwwwwwwwwwws..LwWwwwwwwwwwwwwwwswwwwwWWs..
    ...s.swwwwwwwwwwwwLLs...swwwwwwwwwwwwwwwwswwwwww.ssL
    ...s.sLLwwwwwwwwwsss....swwwwwwwwwwwwwwLLsswwww.sLLu
    .us.....sssssssss........sLLwwwwwwwwwwsss..swwssLuu.
    ams.....s...Lu..............ssssssssss....usLsLLu...
    ..uuuuus....Lu................Lu....uuuuuuLLsLsuU...
    .WWsLLLuuuuuLuuuuuuuuuuuuuuuuuLuuuuuLLsLLLLLLsbU....
    sLLWWWWWWLsLLLLLLsLLLLLLsLLLLLLsLLLLLLsLLLLssbB.....
    sLbLLLLLLWWWWWWbbsLLLLLLsLLLLLLsLbbLLLLssssbbBuU....
    ssbbbbbbbLLLLLLLLbbbbbbbbbbbbbbbbssssssbbbbBBuu.....
    sssbbbbbbuUbbbbbuULssssssssssssssbbbbUUBBBBuuu......
    ..ussssssUUbbbbBUUbbbbbUUbbbbbUUbBBBBUUuuuuuuuU.....
    ...uuuuuussssssssBBBBBBUUBBBBBUUBuuuuuuuuuuuuU......
    ......uuuuuUUuuuusssssssssssususuuuuuuuuuuuUU.......
    .............UUUUUUUUuuuuuuuuuuuuuuuuuuUUUUU.U......
    .....................UUUUUUUUuuuuUUUUUUUU.UUU.......
    .............................UUUUUUUUUUUUU..........
  ` },
  flags: [
    { x: 25, y: 4, art: `
      .mmmmm.
      mmmmmma
      mmmmmma
      .aaaaa.
      a......
    ` },
    { x: 25, y: 4, art: `
      .mmmmm.
      mmmmmmm
      mmmmmaa
      .aaaa..
      a......
    ` },
    { x: 25, y: 4, art: `
      ..mmmm.
      mmmmmma
      mmmmmma
      .aaaaa.
      a......
    ` },
  ],
  fronts: [
    { x: 9, y: 41, art: `
      ................................................W....
      ...............................................w.wW..
      ...................................................W.
      Www........WWww........WWww........WWww........WW...w
      111www...ww1111www...ww1111www...ww1111www...ww11....
      ...111www11....111www11....111www11....111www11......
      ...222111......222111......222111......222111........
      ......222.........222.........222.........222........
    ` },
    { x: 9, y: 41, art: `
      ................................................W....
      ...............................................w.wW..
      ...................................................W.
      ..WWww........WWww........WWww........WWww..........w
      ww1111www...ww1111www...ww1111www...ww1111www...w....
      11....111www11....111www11....111www11....111www1....
      ......222111......222111......222111......222111.....
      .........222.........222.........222.........222.....
    ` },
    { x: 9, y: 41, art: `
      ................................................W....
      ...............................................w.wW..
      ...................................................W.
      .....WWww........WWww........WWww........WWww.......w
      ...ww1111www...ww1111www...ww1111www...ww1111www.....
      www11....111www11....111www11....111www11....111w....
      111......222111......222111......222111......2221....
      222.........222.........222.........222.........2....
    ` },
    { x: 9, y: 41, art: `
      ................................................W....
      ...............................................w.wW..
      ...................................................W.
      ........WWww........WWww........WWww........WWww....w
      www...ww1111www...ww1111www...ww1111www...ww1111w....
      111www11....111www11....111www11....111www11....1....
      222111......222111......222111......222111......2....
      ...222.........222.........222.........222...........
    ` },
  ],
};

const ART_32: LogoArt = {
  water: { x: 0, y: 20, art: `
    11..............................
    2222............................
    2222............................
    .2222222222222222222222222222222
    .2222222222222222222222222222222
    .2222222223SSSSSSSSSSSSSSSS32222
    ..33332233333333333333333333333.
    ....3333333333333333222333333...
    .......4444433444444444444......
    ...........44444444444..........
  ` },
  ship: { x: 3, y: 3, art: `
    .......B.....................
    ......Lu.....................
    ......Lu.........B...........
    ...uuuuuuuuu....Lu...........
    ....LWWwwLs..uuuuusuuu.......
    ...LWWWwwLs...LWWwwsW........
    ...LWwwwwwLs.LWWWwwswW.......
    ....LLsssss..LWwwwwwswwW.....
    ...s..Lu......LLssssswwwW....
    ..uuuuuuuuuu....Lu...swwwW...
    ..sLWWWwwLs..uuuuuuuuswwwwW..
    ..LWWWWwwLs...LWWWwwLsswwwwWu
    ..LwwwwwwwLs.LWWWWwwLsssssLu.
    m..LLssssss..LwwwwwwwLs..LLU.
    LssLLLLu......LLsssLLLsLLuuU.
    LWWWWWLsLLLLsLLLLsLLLLLuu.U..
    LsssssWWWbbbbbbbbbbuuuuBBUU..
    LbbbbbsuuuuuuuuuuuuBUBBuUU...
    sUUsssbbUbbBUBBBUBBuuuuu.U...
    ...sssuuuuuuuuuuuuuuuuuU.....
    ...UUUuuuuuuuuuuuuuUUUU......
    ......UUUUUUUUUUUUU..........
  ` },
  flags: [
    { x: 10, y: 2, art: `
      mmma
      .maa
      .a..
    ` },
    { x: 10, y: 2, art: `
      mmmm
      .mma
      .a..
    ` },
    { x: 11, y: 2, art: `
      mma.
      mmmm
      a...
    ` },
  ],
  fronts: [
    { x: 2, y: 21, art: `
      ............................W.
      ...........................w.w
      ww....WWww....WWww....WWww....
      11ww111111ww111111ww111111w...
    ` },
    { x: 2, y: 21, art: `
      ............................W.
      ...........................w.w
      WWww....WWww....WWww....WWw...
      1111ww111111ww111111ww11111...
    ` },
    { x: 2, y: 21, art: `
      ............................W.
      ...........................w.w
      ..WWww....WWww....WWww....W...
      111111ww111111ww111111ww111...
    ` },
    { x: 2, y: 21, art: `
      ............................W.
      ...........................w.w
      ....WWww....WWww....WWww......
      ww111111ww111111ww111111ww1...
    ` },
  ],
};

const ART_16: LogoArt = {
  water: { x: 0, y: 13, art: `
    2.............22
    2222222222222222
    ..333333333333..
  ` },
  ship: { x: 0, y: 1, art: `
    .....B..........
    ....Lu..........
    .uuuuuuu..B.....
    ..LWWwLs.Lu.....
    .LWWwwLsuuuuuu..
    .LWwwwLs.LWWwLs.
    ..Lssss.LWWwwLs.
    ....Lu..LwwwwLsu
    L..sLu...LssssL.
    LWWWbbbbbbbbbLL.
    LssuuuuuuuuuuuU.
    .BBUBBBUBBBUBU..
    ..uuuuuuuuuuU...
  ` },
  flags: [
    { x: 6, y: 0, art: `
      mma
      a..
    ` },
    { x: 6, y: 0, art: `
      mmm
      ma.
    ` },
  ],
  fronts: [
    { x: 1, y: 13, art: `
      W111w11W111w1
    ` },
    { x: 1, y: 13, art: `
      11W111w11W111
    ` },
  ],
};

const ART: Readonly<Record<LogoSize, LogoArt>> = { 16: ART_16, 32: ART_32, 64: ART_64 };

interface Parsed {
  readonly water: Sprite;
  readonly ship: Sprite;
  readonly flags: readonly Sprite[];
  readonly fronts: readonly Sprite[];
  readonly art: LogoArt;
}

const parsed = new Map<LogoSize, Parsed>();

function art(size: LogoSize): Parsed {
  let p = parsed.get(size);
  if (!p) {
    const a = ART[size];
    if (!a) throw new Error(`No logo drawn at ${String(size)} px`);
    p = {
      water: sprite(a.water.art, LOGO_LEGEND),
      ship: sprite(a.ship.art, LOGO_LEGEND),
      flags: a.flags.map((l) => sprite(l.art, LOGO_LEGEND)),
      fronts: a.fronts.map((l) => sprite(l.art, LOGO_LEGEND)),
      art: a,
    };
    parsed.set(size, p);
  }
  return p;
}

function wrap(frame: number): number {
  return ((Math.floor(frame) % LOGO_FRAMES) + LOGO_FRAMES) % LOGO_FRAMES;
}

/** Which pose each moving part takes on a frame. Every period divides LOGO_FRAMES. */
export function logoPose(size: LogoSize, frame: number): { bob: number; flag: number; front: number } {
  const f = wrap(frame);
  const bob = f < LOGO_FRAMES / 2 ? 0 : 1;
  if (size === 16) return { bob, flag: Math.floor(f / 3) % 2, front: Math.floor(f / 6) % 2 };
  return { bob, flag: Math.floor(f / 2) % 3, front: Math.floor(f / 3) % 4 };
}

/** Draw one frame of the logo into a raster of exactly size x size; clear pixels stay CLEAR. */
export function drawLogo(fb: Raster, size: LogoSize, frame = LOGO_STILL): void {
  if (fb.width !== size || fb.height !== size) throw new Error(`drawLogo needs a ${size} x ${size} raster`);
  const p = art(size);
  const pose = logoPose(size, frame);
  const flag = p.art.flags[pose.flag] as Layer;
  const front = p.art.fronts[pose.front] as Layer;
  fb.fill(CLEAR);
  fb.blit(p.water, p.art.water.x, p.art.water.y);
  fb.blit(p.ship, p.art.ship.x, p.art.ship.y + pose.bob);
  fb.blit(p.flags[pose.flag] as Sprite, flag.x, flag.y + pose.bob);
  fb.blit(p.fronts[pose.front] as Sprite, front.x, front.y);
}

export interface LogoImage {
  readonly width: number;
  readonly height: number;
  /** RGBA, with alpha 0 wherever the logo is clear. */
  readonly rgba: Uint8ClampedArray;
}

/** Map a logo raster to RGBA, keeping clear pixels transparent. */
export function logoToRgba(indices: Uint8Array, palette: PaletteName, out?: Uint8ClampedArray): Uint8ClampedArray {
  const lut = paletteRgba(palette);
  const rgba = out && out.length === indices.length * 4 ? out : new Uint8ClampedArray(indices.length * 4);
  for (let i = 0, o = 0; i < indices.length; i++, o += 4) {
    const c = indices[i] as number;
    if (c >= PALETTE_SIZE) {
      rgba[o] = 0;
      rgba[o + 1] = 0;
      rgba[o + 2] = 0;
      rgba[o + 3] = 0;
      continue;
    }
    const q = c * 4;
    rgba[o] = lut[q] as number;
    rgba[o + 1] = lut[q + 1] as number;
    rgba[o + 2] = lut[q + 2] as number;
    rgba[o + 3] = 255;
  }
  return rgba;
}

/** Render the logo at its native size. Pure: same inputs, same bytes. Works in Node and the browser. */
export function renderLogo(size: LogoSize, frame = LOGO_STILL, palette: PaletteName = 'day'): LogoImage {
  const fb = new Raster(size, size, CLEAR);
  drawLogo(fb, size, frame);
  return { width: size, height: size, rgba: logoToRgba(fb.data, palette) };
}
