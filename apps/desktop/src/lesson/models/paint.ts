/*
 * Colors for the models, as [light theme, dark theme]. The pens are the
 * tokens in packages/ui/src/tokens.css (a test keeps them equal); the elements
 * follow the usual chemistry colors, muted to sit on the warm paper like
 * printed ink. Nothing here may come near the recording vermilion.
 */
export type Paint = readonly [light: number, dark: number];

export const PAPER: Paint = [0xf5f0e6, 0x171512];
export const INK: Paint = [0x1d1a16, 0xf2eadb];
export const MUTED: Paint = [0x5b5246, 0xb9ae9b];
export const FAINT: Paint = [0x6a6053, 0x968b79];
export const BLUE: Paint = [0x4c5b63, 0x9daeb7];
export const GREEN: Paint = [0x55703d, 0x97b27d];
export const BROWN: Paint = [0x87663f, 0xc9a06c];
export const ORANGE: Paint = [0xc06a1a, 0xc86d1e];
export const YELLOW: Paint = [0xf2d257, 0xe4c24e];

/** Sticks, axes and stands: the color of bare wood and bone. */
export const BONE: Paint = [0xc3b69f, 0x8a8070];
export const STONE: Paint = [0xdccbab, 0xa8977a];
const BRICK: Paint = [0xae6052, 0xbd7465];
const SKY: Paint = [0x6f8fa6, 0x84a3b8];
const PLUM: Paint = [0x7d6486, 0x9c84a4];
const CHALK: Paint = [0xf6efdf, 0xe6dcc8];
const ASH: Paint = [0x9b958a, 0x9f998d];

const NAMED: Record<string, Paint> = {
  ink: [0x4a443b, 0xd8cfbe], black: [0x3a352e, 0x6b6357], blue: SKY, slate: BLUE, navy: BLUE, green: GREEN, moss: GREEN, brown: BROWN, sepia: BROWN, orange: ORANGE, ember: ORANGE, yellow: YELLOW, gold: [0xd2a945, 0xd9b45a],
  red: BRICK, pink: [0xcf9d8f, 0xc99a8d], purple: PLUM, violet: PLUM, white: CHALK, grey: ASH, gray: ASH, silver: ASH, teal: [0x6b9290, 0x86aaa7], cyan: [0x86aaa7, 0x93b5b2], tan: STONE, beige: STONE, cream: CHALK,
};

const ELEMENTS: Record<string, Paint> = {
  H: CHALK, C: [0x57514a, 0x7b7367], N: SKY, O: BRICK, F: [0xa3b98c, 0xaabf94], Cl: [0x83a066, 0x93ae78], Br: [0x8f5b48, 0xa87360], I: PLUM, S: [0xdcb95a, 0xdebd66], P: [0xc98850, 0xcd925f], B: [0xd6ab92, 0xcfa58d], Si: [0xbda680, 0xb9a380],
  Cr: [0x7e8c94, 0x92a0a8], Mn: [0x8b6f88, 0xa58aa2], Xe: [0x6b9290, 0x86aaa7], Kr: [0x86aaa7, 0x93b5b2], Se: [0xc79a4b, 0xcda55d], Na: PLUM, K: PLUM, Li: PLUM, Mg: [0x8ea07d, 0xa0b190], Ca: [0x8ea07d, 0xa0b190], Fe: [0xb07a4c, 0xbd8a5e], Cu: [0xb8805a, 0xc28e6a],
};

export const elementPaint = (symbol: string): Paint => ELEMENTS[symbol] ?? ASH;

/** The inks for parts that name no color, in the order they are used. */
export const SET: readonly Paint[] = [SKY, BROWN, GREEN, [0xd2a945, 0xd9b45a], BRICK, PLUM, [0x6b9290, 0x86aaa7], STONE];

/** A pen name or a hex color. Bright hex colors are calmed so nothing on the paper is neon. */
export function paintOf(color: string | undefined, fallback: Paint): Paint {
  const c = color?.trim().toLowerCase() ?? '';
  if (Object.hasOwn(NAMED, c)) return NAMED[c]!;
  const hex = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/.exec(c)?.[1];
  if (!hex) return fallback;
  const full = hex.length === 3 ? [...hex].map((x) => x + x).join('') : hex;
  const rgb = [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16) / 255);
  const max = Math.max(...rgb), min = Math.min(...rgb), mid = (max + min) / 2;
  const chroma = max - min;
  const saturation = chroma === 0 ? 0 : chroma / (1 - Math.abs(2 * mid - 1));
  const keep = saturation > 0.5 ? 0.5 / saturation : 1;
  const tone = (low: number, high: number) => {
    const lift = Math.min(high, Math.max(low, mid)) - mid;
    return rgb.reduce((n, v) => (n << 8) | Math.round(255 * Math.min(1, Math.max(0, mid + (v - mid) * keep + lift))), 0);
  };
  return [tone(0.25, 0.86), tone(0.42, 0.82)];
}

export const css = (p: Paint, dark: boolean, alpha = 1): string => {
  const h = p[dark ? 1 : 0];
  return `rgba(${h >> 16}, ${(h >> 8) & 255}, ${h & 255}, ${alpha})`;
};

/** Perceived lightness, 0 to 1. */
export const lightness = (hex: number): number => (0.299 * (hex >> 16) + 0.587 * ((hex >> 8) & 255) + 0.114 * (hex & 255)) / 255;
