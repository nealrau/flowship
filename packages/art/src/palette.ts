/**
 * The FlowShip illustration palette: 32 indexed colors, warm and calm.
 *
 * Every scene is drawn with palette indices only. The same indices are lit two
 * ways: "day" (golden hour, used on the light site) and "dusk" (the same world
 * a little after sunset, used on the dark site). Dusk is a re-lighting, not an
 * inversion: surfaces get darker and warmer, while things that emit light
 * (lamps, windows, the lighthouse, the recording light) stay bright.
 *
 * The day palette contains the UI colors from docs/design/color.md exactly.
 * In dusk, `paper` becomes the dark-theme page (#171512) so a scene's sky can
 * melt into the page in both themes, and `live` becomes the dark-theme live.
 */

export const PALETTE_SIZE = 32;

/** Palette index by role name. */
export const C = {
  ink: 0,
  inkMuted: 1,
  paper: 2,
  paperRaised: 3,
  paperSunken: 4,
  sky1: 5,
  sky2: 6,
  sky3: 7,
  glow: 8,
  sun: 9,
  cloudLit: 10,
  cloudMid: 11,
  cloudShade: 12,
  haze: 13,
  sea1: 14,
  sea2: 15,
  sea3: 16,
  sea4: 17,
  slate: 18,
  seaDeep: 19,
  moss: 20,
  mossDark: 21,
  mossLight: 22,
  woodLight: 23,
  sepia: 24,
  umber: 25,
  umberDark: 26,
  brass: 27,
  brassLight: 28,
  mark: 29,
  amber: 30,
  live: 31,
} as const;

export type ColorName = keyof typeof C;
export type PaletteName = 'day' | 'dusk';

export interface PaletteEntry {
  readonly index: number;
  readonly name: ColorName;
  readonly day: string;
  readonly dusk: string;
  readonly role: string;
}

/** The single source of truth. Order matches the indices in `C`. */
export const PALETTE: readonly PaletteEntry[] = [
  { index: 0, name: 'ink', day: '#1D1A16', dusk: '#100E0C', role: 'Outlines and the darkest darks. UI ink by day; the dark-theme sunken paper at dusk.' },
  { index: 1, name: 'inkMuted', day: '#5B5246', dusk: '#2D2721', role: 'Soft outlines, rope, distant birds, deep shadow.' },
  { index: 2, name: 'paper', day: '#F5F0E6', dusk: '#171512', role: 'The page itself: the open sky where copy sits. Matches the site background in both themes.' },
  { index: 3, name: 'paperRaised', day: '#FBF8F1', dusk: '#E3D6BD', role: 'Lit light material: the sail, logbook pages, the lighthouse tower, stars.' },
  { index: 4, name: 'paperSunken', day: '#ECE5D6', dusk: '#B3A389', role: 'Light material in shade: sail folds, page edges, foam.' },
  { index: 5, name: 'sky1', day: '#F4E6CB', dusk: '#211E19', role: 'Sky, first step down from the page.' },
  { index: 6, name: 'sky2', day: '#F2D8AE', dusk: '#2E261E', role: 'Sky, middle.' },
  { index: 7, name: 'sky3', day: '#EFC690', dusk: '#47321F', role: 'Sky near the horizon.' },
  { index: 8, name: 'glow', day: '#E9AE72', dusk: '#7A4628', role: 'Horizon glow. At dusk, the ember left by the sun.' },
  { index: 9, name: 'sun', day: '#FFF3CC', dusk: '#D98A44', role: 'The sun disc and the brightest glints on water.' },
  { index: 10, name: 'cloudLit', day: '#FCEBCD', dusk: '#8E5C3B', role: 'Cloud undersides lit by the low sun.' },
  { index: 11, name: 'cloudMid', day: '#EDC6A0', dusk: '#523C2C', role: 'Cloud body.' },
  { index: 12, name: 'cloudShade', day: '#D7A88E', dusk: '#35291F', role: 'Cloud tops in shade.' },
  { index: 13, name: 'haze', day: '#C9AE92', dusk: '#3B2F26', role: 'Far land seen through haze.' },
  { index: 14, name: 'sea1', day: '#E3CDA6', dusk: '#5A3C27', role: 'Water at the horizon, reflecting the glow.' },
  { index: 15, name: 'sea2', day: '#B8B39B', dusk: '#3A3128', role: 'Water, far.' },
  { index: 16, name: 'sea3', day: '#8E9D93', dusk: '#2B2A26', role: 'Water, middle.' },
  { index: 17, name: 'sea4', day: '#6B7D7A', dusk: '#222527', role: 'Water, near.' },
  { index: 18, name: 'slate', day: '#4C5B63', dusk: '#1B2124', role: 'Code pigment. Deep water, night sky, screen grid.' },
  { index: 19, name: 'seaDeep', day: '#36434A', dusk: '#131719', role: 'Deepest water, night sky, screen background.' },
  { index: 20, name: 'moss', day: '#55703D', dusk: '#2E3B24', role: 'Agent pigment. Grass, foliage.' },
  { index: 21, name: 'mossDark', day: '#3B4F2D', dusk: '#1E2618', role: 'Foliage in shade.' },
  { index: 22, name: 'mossLight', day: '#8DA066', dusk: '#46552F', role: 'Sunlit grass.' },
  { index: 23, name: 'woodLight', day: '#C69A68', dusk: '#6F5236', role: 'Lit planks, rope, crates.' },
  { index: 24, name: 'sepia', day: '#87663F', dusk: '#4F3B26', role: 'Scribe pigment. Wood, dried ink.' },
  { index: 25, name: 'umber', day: '#5A3F2A', dusk: '#33251A', role: 'Dark wood, hulls, cabin walls.' },
  { index: 26, name: 'umberDark', day: '#3A2A1E', dusk: '#221A13', role: 'Wood in deep shadow, night interiors.' },
  { index: 27, name: 'brass', day: '#C1953F', dusk: '#8A6A33', role: 'Brass: the speaking tube, the deckhand, the compass.' },
  { index: 28, name: 'brassLight', day: '#EDD493', dusk: '#CFAE68', role: 'Brass highlight.' },
  { index: 29, name: 'mark', day: '#F2D257', dusk: '#E4C24E', role: 'Lamp light, lit windows, the cursor. UI mark in each theme.' },
  { index: 30, name: 'amber', day: '#E39B49', dusk: '#CC8340', role: 'Lamp halo and flame.' },
  { index: 31, name: 'live', day: '#C4331B', dusk: '#FF5F45', role: 'Recording light only. UI live in each theme.' },
];

/** UI tokens that must appear exactly in the day palette (docs/design/color.md). */
export const UI_COLORS: Readonly<Record<string, string>> = {
  paper: '#F5F0E6',
  'paper-raised': '#FBF8F1',
  'paper-sunken': '#ECE5D6',
  ink: '#1D1A16',
  'ink-muted': '#5B5246',
  sepia: '#87663F',
  moss: '#55703D',
  slate: '#4C5B63',
  live: '#C4331B',
  mark: '#F2D257',
};

function hexToRgb(hex: string): [number, number, number] {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function buildRgba(name: PaletteName): Uint8Array {
  const out = new Uint8Array(PALETTE_SIZE * 4);
  for (const entry of PALETTE) {
    const [r, g, b] = hexToRgb(entry[name]);
    const o = entry.index * 4;
    out[o] = r;
    out[o + 1] = g;
    out[o + 2] = b;
    out[o + 3] = 255;
  }
  return out;
}

/** Hex strings by palette, indexed like `C`. */
export const palettes: Readonly<Record<PaletteName, readonly string[]>> = {
  day: PALETTE.map((e) => e.day),
  dusk: PALETTE.map((e) => e.dusk),
};

const rgbaCache: Record<PaletteName, Uint8Array> = {
  day: buildRgba('day'),
  dusk: buildRgba('dusk'),
};

/** RGBA bytes for a palette: 32 entries of [r, g, b, 255]. Do not mutate. */
export function paletteRgba(name: PaletteName): Uint8Array {
  return rgbaCache[name];
}
