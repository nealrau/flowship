/**
 * The Premium logo: FLOWSHIP PREMIUM, for members of the Premium plan.
 *
 * It is the FlowShip badge (ship and name on the raised pixel plate, in greys)
 * extended with the word PREMIUM set in the same pixel letters. Three
 * variants, all whole pixels, all built from the badge's own pieces:
 *
 *   A  PREMIUM to the right of the badge, in its own bordered pixel plate with
 *      stepped rainbow letters (one hue per letter). Wide places.
 *   B  PREMIUM below FLOWSHIP, inside the same plate, in a dark bordered strip
 *      with the rainbow letters. Narrow places such as the sidebar.
 *   C  All grey: PREMIUM below FLOWSHIP in a lighter grey step, spaced to the
 *      name's width. No color anywhere.
 *
 * The rainbow is the PlanBadge's (packages/ui/src/PlanBadge.tsx): the same
 * seven hues on the same dark fill, so the Premium mark next to a name and
 * this logo are one family. Stepped colors, never a gradient. Nothing moves.
 *
 * The logo replaces the normal badge only for Premium members. Pure: the
 * component draws it in the browser and the asset scripts in Node.
 */
import { BADGE, PLATE, PLATE_COLORS, badgeLayout, drawBadge, drawPlate } from './badge.ts';
import type { BadgeSize, PlateSurface } from './badge.ts';
import { renderLogo } from './logo.ts';
import type { LogoSize } from './logo.ts';
import type { PaletteName } from './palette.ts';
import { WORDMARK_INK, WORDMARK_ROWS, wordmark } from './wordmark.ts';

export type PremiumVariant = 'A' | 'B' | 'C';

/** The two words of the logo, in capitals. */
export const PREMIUM_NAME = 'FLOWSHIP';
export const PREMIUM_WORD = 'PREMIUM';
export const PREMIUM_TEXT = `${PREMIUM_NAME} ${PREMIUM_WORD}`;

/** One hue per letter of PREMIUM, red to pink: the PlanBadge's colors. */
export const PREMIUM_COLORS = ['#FF6B6B', '#FFA94D', '#FFE066', '#69DB7C', '#4DABF7', '#9D85FF', '#F783AC'] as const;

/** The dark fill behind the rainbow letters in both themes (the PlanBadge's). */
export const PREMIUM_FILL = '#16130F';

/**
 * The border of the dark plate and strip, the same mid grey in both themes. It has to be seen against the
 * dark fill (4.0:1) and against every surface the plate or strip sits on: the page, the sidebar and the
 * badge's own face, by day and at dusk (3.3:1 or more). A near-black or near-white border is lost on one side.
 */
export const PREMIUM_BORDER = '#767676';

/** The plate that holds the rainbow (variant A): a dark face, a mid grey border, the theme's slab. */
export const PREMIUM_PLATE: Readonly<Record<PaletteName, PlateSurface>> = {
  day: { border: PREMIUM_BORDER, face: PREMIUM_FILL, highlight: '#2B2721', shade: '#0E0C0A', side: PLATE_COLORS.day.side, under: PLATE_COLORS.day.under, shadow: PLATE_COLORS.day.shadow },
  dusk: { border: PREMIUM_BORDER, face: PREMIUM_FILL, highlight: '#2B2721', shade: '#0E0C0A', side: PLATE_COLORS.dusk.side, under: PLATE_COLORS.dusk.under, shadow: PLATE_COLORS.dusk.shadow },
};

/** Variant C: PREMIUM one grey step lighter than the name, on the plate's own face. */
export const PREMIUM_GREY: Readonly<Record<PaletteName, string>> = { day: '#6B6B6B', dusk: '#A3A3A3' };

export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface PremiumLayout {
  readonly variant: PremiumVariant;
  /** The whole logo in CSS px, the extrusion and the shadow included. */
  readonly width: number;
  readonly height: number;
  /** CSS px per plate pixel and per letter pixel. */
  readonly unit: number;
  readonly ship: { readonly x: number; readonly y: number; readonly size: LogoSize };
  /** FLOWSHIP, in CSS px. */
  readonly name: Rect;
  /** PREMIUM, in CSS px. */
  readonly word: Rect;
  /** The bordered rectangle behind PREMIUM (A: its own plate face, B: the strip). Absent in C. */
  readonly tag: Rect | null;
  /** The main plate's front face, in plate pixels. For A it is the FLOWSHIP badge's. */
  readonly face: { readonly w: number; readonly h: number };
  /** Letter spacing of PREMIUM in letter pixels. */
  readonly track: number;
}

interface Bitmap {
  readonly width: number;
  readonly height: number;
  readonly ink: Uint8Array;
  /** Which letter owns each column, -1 for gaps. */
  readonly letter: Int16Array;
}

/** `text` laid out in the wordmark's letters with `track` blank columns between them, and the letter index per column. */
export function spacedWordmark(text: string, track: number): Bitmap {
  const glyphs = [...text].map((ch) => wordmark(ch));
  const width = glyphs.reduce((w, g) => w + g.width, 0) + track * Math.max(0, glyphs.length - 1);
  const ink = new Uint8Array(width * WORDMARK_ROWS);
  const letter = new Int16Array(width).fill(-1);
  let x0 = 0;
  glyphs.forEach((g, i) => {
    for (let y = 0; y < g.height; y++) for (let x = 0; x < g.width; x++) if (g.ink[y * g.width + x]) ink[y * width + x0 + x] = 1;
    for (let x = 0; x < g.width; x++) letter[x0 + x] = i;
    x0 += g.width + track;
  });
  return { width, height: WORDMARK_ROWS, ink, letter };
}

const NAME_W = wordmark(PREMIUM_NAME).width;
const WORD_W = wordmark(PREMIUM_WORD).width;
/** Blank columns between PREMIUM's letters in C, so it is as wide as the name. */
const C_TRACK = 1 + (NAME_W - WORD_W) / (PREMIUM_WORD.length - 1);
/** Plate pixels between FLOWSHIP and the PREMIUM line below it. */
const STACK_GAP = 1;

const ceilDiv = (a: number, b: number): number => Math.ceil(a / b);

/** Lay the logo out in whole plate pixels. */
export function premiumLayout(variant: PremiumVariant, size: BadgeSize): PremiumLayout {
  if (variant !== 'A' && variant !== 'B' && variant !== 'C') throw new Error(`Unknown Premium logo variant: ${String(variant)}`);
  const s = BADGE[size];
  const u = s.unit;
  const rows = WORDMARK_ROWS;
  const pad = PLATE.border + s.padX;
  const padY = PLATE.border + s.padY;
  if (variant === 'A') {
    const base = badgeLayout(size, PREMIUM_NAME);
    const tagFace = { w: 2 * pad + WORD_W, h: 2 * padY + rows };
    const gap = s.gap * u;
    const tagX = base.width + gap;
    const tagY = Math.round((base.face.h - tagFace.h) / 2) * u;
    const tagW = (tagFace.w + PLATE.depth + PLATE.shadow) * u;
    return {
      variant,
      width: tagX + tagW,
      height: base.height,
      unit: u,
      ship: base.ship,
      name: base.text,
      word: { x: tagX + pad * u, y: tagY + padY * u, width: WORD_W * u, height: rows * u },
      tag: { x: tagX, y: tagY, width: tagFace.w * u, height: tagFace.h * u },
      face: base.face,
      track: 1,
    };
  }
  const lead = ceilDiv(s.ship + s.gap * u, u);
  const stripH = 2 * (PLATE.border + 1) + rows;
  const lineH = variant === 'B' ? stripH : rows;
  const blockH = rows + STACK_GAP + lineH;
  const innerW = lead + NAME_W;
  const innerH = Math.max(ceilDiv(s.ship, u), blockH);
  const face = { w: 2 * pad + innerW, h: 2 * padY + innerH };
  const left = pad * u;
  const top = padY * u;
  const nameX = left + lead * u;
  const blockY = top + Math.floor((innerH - blockH) / 2) * u;
  const lineY = blockY + (rows + STACK_GAP) * u;
  const tag: Rect | null = variant === 'B' ? { x: nameX, y: lineY, width: NAME_W * u, height: stripH * u } : null;
  const wordX = variant === 'B' ? nameX + ((NAME_W - WORD_W) / 2) * u : nameX;
  const wordY = variant === 'B' ? lineY + (PLATE.border + 1) * u : lineY;
  return {
    variant,
    width: (face.w + PLATE.depth + PLATE.shadow) * u,
    height: (face.h + PLATE.depth + PLATE.shadow) * u,
    unit: u,
    ship: { x: left, y: top + Math.floor((innerH * u - s.ship) / 2), size: s.ship },
    name: { x: nameX, y: blockY, width: NAME_W * u, height: rows * u },
    word: { x: wordX, y: wordY, width: (variant === 'B' ? WORD_W : NAME_W) * u, height: rows * u },
    tag,
    face,
    track: variant === 'B' ? 1 : C_TRACK,
  };
}

export interface PremiumImage {
  readonly width: number;
  readonly height: number;
  /** RGBA in CSS px, transparent around the slab and its shadow. */
  readonly rgba: Uint8ClampedArray;
  readonly layout: PremiumLayout;
}

const rgbOf = (hex: string): [number, number, number] => {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

/** The colors an image of this variant may use, for tests and for the contrast script. */
export function premiumColors(variant: PremiumVariant, palette: PaletteName): string[] {
  const col = (c: PlateSurface): string[] => [c.border, c.face, c.highlight, c.shade, c.side, c.under, c.shadow];
  const out = [...col(PLATE_COLORS[palette]), WORDMARK_INK[palette]];
  if (variant === 'C') out.push(PREMIUM_GREY[palette]);
  else out.push(...col(PREMIUM_PLATE[palette]), ...PREMIUM_COLORS);
  return [...new Set(out.map((c) => c.toUpperCase()))];
}

/**
 * Draw the logo at one image pixel per CSS px: plates, letters and the ship
 * (frame `shipFrame`), or no ship when `shipFrame` is null, for a live ship
 * laid over it.
 */
export function drawPremiumLogo(variant: PremiumVariant, size: BadgeSize, palette: PaletteName, shipFrame: number | null = 0): PremiumImage {
  const layout = premiumLayout(variant, size);
  const { width: W, height: H, unit: u } = layout;
  const rgba = new Uint8ClampedArray(W * H * 4);
  const put = (x: number, y: number, c: readonly number[]): void => {
    if (x < 0 || y < 0 || x >= W || y >= H) return;
    rgba.set([c[0] as number, c[1] as number, c[2] as number, 255], (y * W + x) * 4);
  };
  // A plate drawn one image pixel per plate pixel, scaled by the unit.
  const plateAt = (img: { width: number; height: number; rgba: Uint8ClampedArray }, x0: number, y0: number): void => {
    for (let y = 0; y < img.height * u; y++) {
      for (let x = 0; x < img.width * u; x++) {
        const s = (Math.floor(y / u) * img.width + Math.floor(x / u)) * 4;
        if (img.rgba[s + 3]) put(x0 + x, y0 + y, [img.rgba[s] as number, img.rgba[s + 1] as number, img.rgba[s + 2] as number]);
      }
    }
  };
  const rect = (r: Rect, hex: string): void => {
    for (let y = r.y; y < r.y + r.height; y++) for (let x = r.x; x < r.x + r.width; x++) put(x, y, rgbOf(hex));
  };
  const text = (bm: Bitmap, x0: number, y0: number, color: (letter: number) => string): void => {
    for (let y = 0; y < bm.height * u; y++) {
      for (let x = 0; x < bm.width * u; x++) {
        const bx = Math.floor(x / u);
        const by = Math.floor(y / u);
        if (bm.ink[by * bm.width + bx]) put(x0 + x, y0 + y, rgbOf(color(bm.letter[bx] as number)));
      }
    }
  };
  const name = spacedWordmark(PREMIUM_NAME, 1);
  const word = spacedWordmark(PREMIUM_WORD, layout.track);
  const rainbow = (i: number): string => PREMIUM_COLORS[i % PREMIUM_COLORS.length] as string;

  if (variant === 'A') {
    const base = drawBadge(size, palette, PREMIUM_NAME, null);
    for (let y = 0; y < base.height; y++) rgba.set(base.rgba.subarray(y * base.width * 4, (y + 1) * base.width * 4), y * W * 4);
    const tag = layout.tag as Rect;
    plateAt(drawPlate(tag.width / u, tag.height / u, palette, PREMIUM_PLATE[palette]), tag.x, tag.y);
    text(word, layout.word.x, layout.word.y, rainbow);
  } else {
    plateAt(drawPlate(layout.face.w, layout.face.h, palette), 0, 0);
    text(name, layout.name.x, layout.name.y, () => WORDMARK_INK[palette]);
    if (variant === 'B') {
      const tag = layout.tag as Rect;
      // the strip: a stepped border in the dark plate's grey around the dark fill
      rect(tag, PREMIUM_BORDER);
      rect({ x: tag.x + u, y: tag.y + u, width: tag.width - 2 * u, height: tag.height - 2 * u }, PREMIUM_FILL);
      for (const [cx, cy] of [[0, 0], [tag.width - u, 0], [0, tag.height - u], [tag.width - u, tag.height - u]] as const) {
        rect({ x: tag.x + cx, y: tag.y + cy, width: u, height: u }, PLATE_COLORS[palette].face);
      }
      text(word, layout.word.x, layout.word.y, rainbow);
    } else {
      text(word, layout.word.x, layout.word.y, () => PREMIUM_GREY[palette]);
    }
  }
  if (shipFrame !== null) {
    const ship = renderLogo(layout.ship.size, shipFrame, palette);
    for (let y = 0; y < ship.height; y++) {
      for (let x = 0; x < ship.width; x++) {
        const s = (y * ship.width + x) * 4;
        if (ship.rgba[s + 3]) rgba.set(ship.rgba.subarray(s, s + 4), ((layout.ship.y + y) * W + layout.ship.x + x) * 4);
      }
    }
  }
  return { width: W, height: H, rgba, layout };
}
