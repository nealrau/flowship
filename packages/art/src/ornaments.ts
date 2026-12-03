/**
 * Ornaments: small pixel sprites from FlowShip's world to set around the
 * page, beside headings, in margins and along the footer. Each is 8 to 24
 * art pixels, drawn in the scene palette (relit for day and dusk), with a
 * slow idle loop: a bob, a blink or a drift.
 *
 * On the bare page an outline must read in both lightings, so ornaments use
 * one extra role: 'K' is the outline, ink by day and paperSunken at dusk (a
 * light edge on the night page). 'X' is ink in both, for marks inside light
 * shapes. Every other character is a palette color and relights as usual.
 * `live` red is never used.
 *
 * Pure: the component draws them in the browser, tests and scripts in Node.
 */
import { C, PALETTE_SIZE, paletteRgba } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { CLEAR, Raster, sprite } from './raster.ts';
import type { Sprite } from './raster.ts';
import { mod } from './scene.ts';

export type OrnamentName =
  | 'paperBoat'
  | 'bottle'
  | 'gull'
  | 'gulls'
  | 'buoy'
  | 'compass'
  | 'rope'
  | 'anchor'
  | 'lighthouse'
  | 'sparkles'
  | 'bubble';

export interface OrnamentDef {
  readonly name: OrnamentName;
  /** Art pixels, with room for the idle motion. */
  readonly width: number;
  readonly height: number;
  /** Frames in the idle loop, played at `fps`; every motion's period divides it. */
  readonly frames: number;
  readonly fps: number;
  /** The frame shown when motion is off. */
  readonly still: number;
  /** A short description, for when an ornament is not decorative. */
  readonly alt: string;
  /** Draw one frame onto a clear raster of exactly width x height. */
  draw(fb: Raster, frame: number): void;
}

/** Outline role: ink by day, a light edge at dusk. Never a scene color. */
const OUTLINE = 254;

const LEGEND: Readonly<Record<string, number>> = {
  K: OUTLINE,
  X: C.ink,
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
};

const sprites = new Map<string, Sprite>();
const art = (s: string): Sprite => {
  let sp = sprites.get(s);
  if (!sp) {
    sp = sprite(s, LEGEND);
    sprites.set(s, sp);
  }
  return sp;
};

/* ---------- drawings ---------- */

const BOAT = `
  .......K........
  ......KWK.......
  .....KWWwK......
  ....KWWWwLK.....
  ...KWWWWwwLK....
  KKKKKKKKKKKKKKKK
  .KWWWWWWwwwwLsK.
  ..KwWWWWwwwLsK..
  ...KKKKKKKKKK...
`;

const RIPPLE = ['.33..33333..33...', '..33..33333..33..', '...33..33333..33.', '..33..33333..33..'];

const BOTTLE = `
  ..KKKKKKKKKK......
  .K1WWWWWWWw2K.....
  K21WwwwwwwW23KKKK.
  K2SWWWWWWWw33KbLsK
  K3S3wwwwww3S3KLsuK
  .K3SSSSSSSS4KKKKK.
  ..KKKKKKKKKK......
`;

const BUOY = `
  ....KKK....
  ...KbmaK...
  ...KWWwK...
  ..KbmmaaK..
  ..KWWWwwK..
  .KbmmmaaBK.
  .KSSSSS4SK.
`;

const BUOY_LAMP_ON = `
  ..m..
  .mWm.
  ..m..
`;

const ANCHOR = `
  ....KKK....
  ...K...K...
  ...K...K...
  ....KKK....
  .KKKKKKKKK.
  .....K.....
  .....K.....
  .....K.....
  .....K.....
  K....K....K
  KK...K...KK
  .KK..K..KK.
  ..KKKKKKK..
  ....KKK....
`;

const COMPASS = `
  .......K.......
  ......KmK......
  ......KmK......
  .....KbmaK.....
  ..K..KbmaK..K..
  ...KKBbmaBKK...
  ...KBBKKKBBK...
  KKKbbbKWKaaaKKK
  ...KssKKKssK...
  ...KKssBssKK...
  ..K..KsBsK..K..
  .....KsBsK.....
  ......KsK......
  ......KsK......
  .......K.......
`;

const ROPE = `
  ...KKKKKKKK...
  .KKLLLLLLLLKK.
  KLLsKKKKKKsLLK
  KLsKLLLLLLKsLK
  KLsKLK..KLKsLK
  KLsKLLLLLLKsLK
  KLLsKKKKKKsLLK
  .KKLLLLLLLLKKs
  ...KKKKKKKK.Ks
`;

const LIGHTHOUSE = `
  ...X...
  ..KmK..
  .KKKKK.
  ..KWK..
  ..KWK..
  ..KSK..
  ..KSK..
  .KWWwK.
  .KWWwK.
  .KSSSK.
  .KWWwK.
  KKKKKKK
`;

const SPARK_BIG = [
  `
  ....m....
  ....m....
  ...mWm...
  mmmWWWmmm
  ...mWm...
  ....m....
  ....m....
  `,
  `
  .........
  ....m....
  ....m....
  ..mmWmm..
  ....m....
  ....m....
  .........
  `,
  `
  .........
  .........
  ....m....
  ...mWm...
  ....m....
  .........
  .........
  `,
];

const SPARK_SMALL = [
  `
  ..m..
  .mWm.
  ..m..
  `,
  `
  .....
  ..m..
  .....
  `,
];

const BUBBLE = `
  ..KKKKKKKKKKK...
  .KWWWWWWWWWWWK..
  KWWWWWWWWWWWWwK.
  KWWWWWWWWWWWWwK.
  KWWWWWWWWWWWWwK.
  .KWWWWWWWWWWwK..
  ..KKKKWWKKKKK...
  .....KWK........
  .....KK.........
`;

const GULL = [
  `
  .KK.......KK.
  K..K.....K..K
  ....KK.KK....
  ......K......
  `,
  `
  .............
  KKKK.....KKKK
  ....KK.KK....
  ......K......
  `,
  `
  .............
  .............
  KKKKKK.KKKKKK
  K.....K.....K
  `,
];

/* ---------- motion helpers ---------- */

/** One pixel down for the second half of each `period` frames. */
const bob = (frame: number, period: number, phase = 0): number => (mod(frame + phase, period) < period / 2 ? 0 : 1);

/** A flap cycle: up, level, down, level. */
const flap = (frame: number, phase = 0): number => [0, 1, 2, 1][mod(Math.floor(frame / 2) + phase, 4)] ?? 1;

function bubbleDots(fb: Raster, frame: number, dy: number): void {
  // three dots that light in turn, like someone typing
  const lit = mod(Math.floor(frame / 3), 4);
  [4, 7, 10].forEach((x, i) => {
    fb.set(x, 3 + dy, i < lit ? C.ink : C.paperSunken);
  });
}

/* ---------- the set ---------- */

export const ORNAMENTS: Readonly<Record<OrnamentName, OrnamentDef>> = {
  paperBoat: {
    name: 'paperBoat',
    width: 17,
    height: 11,
    frames: 16,
    fps: 4,
    still: 0,
    alt: 'A folded paper boat on a ripple.',
    draw(fb, frame) {
      fb.blit(art(BOAT), 0, bob(frame, 16));
      const ripple = RIPPLE[mod(Math.floor(frame / 4), 4)] as string;
      for (let x = 0; x < ripple.length; x++) if (ripple[x] === '3') fb.set(x, 10, C.sea3);
    },
  },
  bottle: {
    name: 'bottle',
    width: 18,
    height: 9,
    frames: 16,
    fps: 4,
    still: 0,
    alt: 'A message in a bottle, floating.',
    draw(fb, frame) {
      const dy = bob(frame, 16, 4);
      fb.blit(art(BOTTLE), 0, dy);
      const ripple = RIPPLE[mod(Math.floor(frame / 4) + 2, 4)] as string;
      for (let x = 0; x < 17; x++) if (ripple[x] === '3') fb.set(x, 8, C.sea3);
    },
  },
  gull: {
    name: 'gull',
    width: 13,
    height: 5,
    frames: 16,
    fps: 4,
    still: 1,
    alt: 'A gull in flight.',
    draw(fb, frame) {
      // flaps for a few beats, then glides level
      const pose = mod(frame, 16) < 8 ? flap(frame) : 1;
      fb.blit(art(GULL[pose] as string), 0, bob(frame, 16, 2));
    },
  },
  gulls: {
    name: 'gulls',
    width: 24,
    height: 11,
    frames: 16,
    fps: 4,
    still: 1,
    alt: 'Two gulls in flight.',
    draw(fb, frame) {
      fb.blit(art(GULL[mod(frame, 16) < 8 ? flap(frame) : 1] as string), 0, 6 + bob(frame, 16, 2));
      fb.blit(art(GULL[mod(frame + 8, 16) < 8 ? flap(frame, 1) : 1] as string), 11, bob(frame, 16, 10));
    },
  },
  buoy: {
    name: 'buoy',
    width: 11,
    height: 14,
    frames: 16,
    fps: 4,
    still: 0,
    alt: 'A striped buoy with a blinking light.',
    draw(fb, frame) {
      const dy = bob(frame, 16);
      fb.blit(art(BUOY), 0, 3 + dy);
      fb.vline(5, 1 + dy, 2 + dy, OUTLINE);
      // the light: on for two frames in eight
      if (mod(frame, 8) < 2) fb.blit(art(BUOY_LAMP_ON), 3, dy);
      else fb.set(5, 1 + dy, C.amber);
      const ripple = RIPPLE[mod(Math.floor(frame / 4), 4)] as string;
      for (let x = 0; x < 11; x++) if (ripple[x + 3] === '3') fb.set(x, 13, C.sea3);
      fb.hline(2, 8, 12, C.slate);
    },
  },
  compass: {
    name: 'compass',
    width: 15,
    height: 15,
    frames: 16,
    fps: 4,
    still: 0,
    alt: 'A compass rose.',
    draw(fb, frame) {
      fb.blit(art(COMPASS), 0, 0);
      // a glint runs up the north point now and then
      const g = mod(frame, 16);
      if (g < 3) fb.set(7, 3 - g, C.paperRaised);
    },
  },
  rope: {
    name: 'rope',
    width: 14,
    height: 9,
    frames: 1,
    fps: 4,
    still: 0,
    alt: 'A coil of rope.',
    draw(fb) {
      fb.blit(art(ROPE), 0, 0);
    },
  },
  anchor: {
    name: 'anchor',
    width: 11,
    height: 15,
    frames: 16,
    fps: 4,
    still: 0,
    alt: 'An anchor.',
    draw(fb, frame) {
      fb.blit(art(ANCHOR), 0, bob(frame, 16));
    },
  },
  lighthouse: {
    name: 'lighthouse',
    width: 23,
    height: 12,
    frames: 16,
    fps: 4,
    still: 2,
    alt: 'A small lighthouse sweeping its beam.',
    draw(fb, frame) {
      fb.blit(art(LIGHTHOUSE), 8, 0);
      // the beam steps round: left, a flare toward us, right, dark
      const step = mod(Math.floor(frame / 2), 8);
      const lamp = 11;
      if (step === 0 || step === 1) {
        for (let i = 2; i < 10 - step * 3; i++) fb.set(lamp - i, 1, i < 4 ? C.paperRaised : C.mark);
        fb.set(lamp - 4, 0, C.mark);
        fb.set(lamp - 4, 2, C.mark);
      } else if (step === 2) {
        fb.set(lamp - 2, 1, C.mark);
        fb.set(lamp + 2, 1, C.mark);
        fb.set(lamp, 0, C.paperRaised);
      } else if (step === 3 || step === 4) {
        for (let i = 2; i < 10 - (step - 3) * 3; i++) fb.set(lamp + i, 1, i < 4 ? C.paperRaised : C.mark);
        fb.set(lamp + 4, 0, C.mark);
        fb.set(lamp + 4, 2, C.mark);
      }
    },
  },
  sparkles: {
    name: 'sparkles',
    width: 15,
    height: 12,
    frames: 12,
    fps: 4,
    still: 0,
    alt: 'Two twinkling sparkles.',
    draw(fb, frame) {
      const big = [0, 0, 1, 2, 2, 1][mod(Math.floor(frame / 2), 6)] ?? 0;
      fb.blit(art(SPARK_BIG[big] as string), 0, 0);
      const small = mod(frame + 5, 6) < 3 ? 0 : 1;
      fb.blit(art(SPARK_SMALL[small] as string), 10, 7);
    },
  },
  bubble: {
    name: 'bubble',
    width: 16,
    height: 10,
    frames: 24,
    fps: 4,
    still: 0,
    alt: 'A floating speech bubble with typing dots.',
    draw(fb, frame) {
      const dy = bob(frame, 24, 6);
      fb.blit(art(BUBBLE), 0, dy);
      bubbleDots(fb, frame, dy);
    },
  },
};

export const ORNAMENT_NAMES: readonly OrnamentName[] = Object.keys(ORNAMENTS) as OrnamentName[];

export function getOrnament(name: OrnamentName): OrnamentDef {
  const o = ORNAMENTS[name];
  if (!o) throw new Error(`Unknown ornament: ${String(name)}`);
  return o;
}

/** Draw one frame of an ornament into a raster of its exact size; clear pixels stay CLEAR. */
export function drawOrnament(fb: Raster, name: OrnamentName, frame: number): void {
  const o = getOrnament(name);
  if (fb.width !== o.width || fb.height !== o.height) throw new Error(`drawOrnament needs a ${o.width} x ${o.height} raster`);
  fb.fill(CLEAR);
  o.draw(fb, mod(Math.floor(frame), o.frames));
}

/** Map an ornament raster to RGBA: the palette, the outline role per lighting, clear stays transparent. */
export function ornamentToRgba(indices: Uint8Array, palette: PaletteName, out?: Uint8ClampedArray): Uint8ClampedArray {
  const lut = paletteRgba(palette);
  const outline = (palette === 'day' ? C.ink : C.paperSunken) * 4;
  const rgba = out && out.length === indices.length * 4 ? out : new Uint8ClampedArray(indices.length * 4);
  for (let i = 0, o = 0; i < indices.length; i++, o += 4) {
    const c = indices[i] as number;
    const q = c === OUTLINE ? outline : c < PALETTE_SIZE ? c * 4 : -1;
    if (q < 0) {
      rgba[o] = 0;
      rgba[o + 1] = 0;
      rgba[o + 2] = 0;
      rgba[o + 3] = 0;
      continue;
    }
    rgba[o] = lut[q] as number;
    rgba[o + 1] = lut[q + 1] as number;
    rgba[o + 2] = lut[q + 2] as number;
    rgba[o + 3] = 255;
  }
  return rgba;
}

/** Render one frame of an ornament at one image pixel per art pixel. Pure. */
export function renderOrnament(name: OrnamentName, frame: number, palette: PaletteName): { width: number; height: number; rgba: Uint8ClampedArray } {
  const o = getOrnament(name);
  const fb = new Raster(o.width, o.height, CLEAR);
  drawOrnament(fb, name, frame);
  return { width: o.width, height: o.height, rgba: ornamentToRgba(fb.data, palette) };
}
