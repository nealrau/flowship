/**
 * FlowShip app icon and favicon artwork, drawn by hand as indexed pixel grids.
 *
 * Concept: a small sailing ship whose sail is a speech bubble (three dots
 * inside), afloat on a calm slate sea, framed by a warm paper tile with an
 * ink pixel border and stepped rounded corners.
 *
 * Palette: the seven brand colors from docs/design/color.md plus three
 * harmonious shades taken from the same token table (raised paper, and the
 * dark theme sepia and slate, which read as light sepia and light slate on
 * paper). Live vermilion is listed so the palette is complete, but the art
 * never uses it: vermilion means the microphone is open.
 *
 * Grids use one character per pixel, keyed into appIconPalette. '.' is
 * transparent. packages/ui/scripts/build-icons.mjs renders these to the
 * Tauri PNGs, the 1024 source, and the site favicons. No imports, so Node
 * can load this file directly.
 */

export type PaletteKey = '.' | 'k' | 'p' | 'w' | 's' | 'e' | 'l' | 'h' | 'm' | 'y' | 'r';

export const appIconPalette: Readonly<Record<PaletteKey, string | null>> = {
  '.': null, // transparent
  k: '#1D1A16', // ink: border, outlines, mast, the three dots
  p: '#F5F0E6', // paper: the tile and the sky
  w: '#FBF8F1', // raised paper (extra shade): the speech bubble sail
  s: '#87663F', // sepia: the hull
  e: '#C9A06C', // light sepia (extra shade): the plank under the gunwale
  l: '#4C5B63', // slate: the sea
  h: '#9DAEB7', // light slate (extra shade): waterline and wave glints
  m: '#55703D', // moss: the pennant
  y: '#F2D257', // mark: reserved, not used in the art
  r: '#C4331B', // live: reserved for recording lights, not used in the art
};

/** 32 x 32 app icon artwork. The tile fills the grid; build-icons.mjs adds the macOS inset. */
export const appIcon: readonly string[] = [
  '.....kkkkkkkkkkkkkkkkkkkkkk.....',
  '...kkppppppppppppppppppppppkk...',
  '..kppppppppkmmmppppppppppppppk..',
  '.kpppppppppkmmppppppppppppppppk.',
  '.kpppppppppkppppppppppppppppppk.',
  'kppppppppppkkkkkkkkkkppppppppppk',
  'kppppppppppkwwwwwwwwwkkppppppppk',
  'kppppppppppkwwwwwwwwwwwkpppppppk',
  'kppppppppppkwwwwwwwwwwwkpppppppk',
  'kppppppppppkwwwwwwwwwwwwkppppppk',
  'kppppppppppkwwkkwkkwkkwwkppppppk',
  'kppppppppppkwwkkwkkwkkwwkppppppk',
  'kppppppppppkwwwwwwwwwwwwkppppppk',
  'kppppppppppkwwwwwwwwwwwkpppppppk',
  'kppppppppppkwwwwwwwwwwwkpppppppk',
  'kppppppppppkwwwwwwwwwkkppppppppk',
  'kppppppppppkwwkkkkkkkpppppppkppk',
  'kppppppppppkwkppppppppppppkkkppk',
  'kpppkppppppkkppppppppppkkkeekppk',
  'kpppkkkkkkkkkkkkkkkkkkkeeeskpppk',
  'kppppkeeeeeeeeeeeeeeeeessskppppk',
  'kpppppksssssssssssssssssskpppppk',
  'khhhhhhksssssssssssssssskhhhhhhk',
  'klllllllkkkkkkkkkkkkkkkklllllllk',
  'kllllllllllllllllllllllllllllllk',
  'kllhhhllllllllllllllllllllhhhllk',
  'kllllllllllllllllllllllllllllllk',
  '.kllllllllllhhhhllllllllllllllk.',
  '.klllllllllllllllllllhhhllllllk.',
  '..klllhhhllllllllllllllllllllk..',
  '...kkllllllllllllllllllllllkk...',
  '.....kkkkkkkkkkkkkkkkkkkkkk.....',
];

/**
 * 16 x 16 favicon: the same ship on a borderless paper tile, redrawn for
 * 16 px so it stays crisp in a browser tab. A tile instead of a bare glyph
 * keeps the ink readable on dark tab bars.
 */
export const favicon: readonly string[] = [
  '..pppppppppppp..',
  '.ppppkppppppppp.',
  'pppppkkkkkkkkppp',
  'pppppkwwwwwwwkpp',
  'pppppkwwwwwwwwkp',
  'pppppkwkwkwkwwkp',
  'pppppkwwwwwwwwkp',
  'pppppkwwwwwwwkpp',
  'pppppkwkkkkkkppp',
  'pppppkkppppppppp',
  'pppppkpppppppppp',
  'pkkkkkkkkkkkkkkp',
  'hhksssssssssskhh',
  'lllkkkkkkkkkklll',
  '.llllllllllllll.',
  '..llllllllllll..',
];
