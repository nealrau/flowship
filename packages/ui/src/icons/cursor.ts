/**
 * Flow's pixel mouse: the cursor Flow (FlowShip's assistant) shows on screen
 * while Agent mode works. In Watch mode it moves inside the yellow screen
 * ring; in Ghost mode it moves on its own while the user keeps working. It
 * must never be mistaken for the user's own macOS pointer, so:
 *
 * - The body is light paper with an ink outline in both themes. A dark arrow
 *   with a light outline is exactly the macOS pointer, so the outline and
 *   body do not follow the dark theme by default.
 * - The arrowhead has no stem. Its tail carries Flow's four-point star (the
 *   Agent mark) in moss, and a moss bevel runs inside its right edge.
 * - Edges are visible pixel steps, never smooth.
 *
 * Every frame is drawn by hand on a 24 x 24 grid, one character per pixel:
 *
 *   '.'  transparent
 *   'k'  outline  ink, pinned to #1D1A16 in both themes
 *   'w'  body     paper-raised, pinned to #FBF8F1 in both themes
 *   'm'  accent   moss: #55703D light, #97B27D dark (follows --moss)
 *   'y'  glint    mark: #F2D257 light, #E4C24E dark (follows --mark)
 *
 * Live vermilion is never used: vermilion means the microphone is open.
 *
 * Hotspot: the arrow tip, at x 6, y 6 of the grid. Click frames draw the
 * arrow pressed 1 px down and right, and center the ripple on the hotspot,
 * where the click lands. No imports, so Node can load this file directly.
 */

export type FlowCursorPixel = '.' | 'k' | 'w' | 'm' | 'y';

export type FlowCursorState = 'move' | 'point' | 'click' | 'think';

export type FlowCursorGrid = readonly string[];

/** Grid size in pixels. Render at whole multiples only (24, 48, ...). */
export const FLOW_CURSOR_SIZE = 24;

/** The arrow tip, in grid pixels from the top left. Multiply by the render scale. */
export const FLOW_CURSOR_HOTSPOT = { x: 6, y: 6 } as const;

/** Frames per state. A state with one frame is a still. */
export const FLOW_CURSOR_FRAME_COUNTS = { move: 1, point: 1, click: 2, think: 3 } as const satisfies Record<FlowCursorState, number>;

export interface FlowCursorInk {
  /** What the color does in the sprite. */
  readonly role: string;
  /** CSS custom property that overrides this color. */
  readonly cssVar: string;
  /** The FlowShip token it comes from. */
  readonly token: string;
  /** Whether the color follows the theme token or stays pinned to its light value. */
  readonly followsTheme: boolean;
  readonly light: string;
  readonly dark: string;
}

/** The legend: what each grid character paints, and how to recolor it. */
export const flowCursorLegend: Readonly<Record<Exclude<FlowCursorPixel, '.'>, FlowCursorInk>> = {
  k: { role: 'outline', cssVar: '--flow-cursor-outline', token: '--ink', followsTheme: false, light: '#1D1A16', dark: '#1D1A16' },
  w: { role: 'body', cssVar: '--flow-cursor-body', token: '--paper-raised', followsTheme: false, light: '#FBF8F1', dark: '#FBF8F1' },
  m: { role: 'accent: star, bevel, ripple', cssVar: '--flow-cursor-accent', token: '--moss', followsTheme: true, light: '#55703D', dark: '#97B27D' },
  y: { role: 'glint: bright star core, pointer tip, ripple', cssVar: '--flow-cursor-glint', token: '--mark', followsTheme: true, light: '#F2D257', dark: '#E4C24E' },
};

/**
 * Every frame of every state.
 *
 * move   the default pointer: arrowhead with the moss star on its tail.
 * point  pointing at a target: the star brightens (a mark core) and the tip glints.
 * click  pressed: the arrow is nudged 1 px; frame 0 shows two inner ripple
 *        rings (moss, then moss and mark alternating), frame 1 the outer ring.
 * think  the star twinkles: small, medium, then large and bright.
 */
const sprites = {
  move: [
    [ // frame 0
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '......k.................',
      '......kk................',
      '......kmk...............',
      '......kwmk..............',
      '......kwwmk.............',
      '......kwwwmk............',
      '......kwwwwmk...k.......',
      '......kwwwwwmk.kmk......',
      '......kwwwwwwmkkmk......',
      '......kwwwwwwwkmmmk.....',
      '......kwwwwwkkmmmmmkk...',
      '......kwwwwkmmmmmmmmmk..',
      '......kwwwwkkkmmmmmkk...',
      '......kwwkk...kmmmk.....',
      '......kkk......kmk......',
      '......k........kmk......',
      '................k.......',
      '........................',
    ],
  ],
  point: [
    [ // frame 0
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '......k.................',
      '......kk................',
      '......kyk...............',
      '......kwmk..............',
      '......kwwmk.............',
      '......kwwwmk............',
      '......kwwwwmk...k.......',
      '......kwwwwwmk.kmk......',
      '......kwwwwwwmkkmk......',
      '......kwwwwwwwkmymk.....',
      '......kwwwwwkkmmymmkk...',
      '......kwwwwkmmmyyymmmk..',
      '......kwwwwkkkmmymmkk...',
      '......kwwkk...kmymk.....',
      '......kkk......kmk......',
      '......k........kmk......',
      '................k.......',
      '........................',
    ],
  ],
  click: [
    [ // frame 0
      '........................',
      '........................',
      '.....mym................',
      '...ym...my..............',
      '...m.mmm.m..............',
      '..m.m...m.m.............',
      '..y.m...m.y.............',
      '..m.m..km.m.............',
      '...m.mmkkm..............',
      '...ym..kmk..............',
      '.....mykwmk.............',
      '.......kwwmk............',
      '.......kwwwmk...........',
      '.......kwwwwmk...k......',
      '.......kwwwwwmk.kmk.....',
      '.......kwwwwwwmkkmk.....',
      '.......kwwwwwwwkmmmk....',
      '.......kwwwwwkkmmmmmkk..',
      '.......kwwwwkmmmmmmmmmk.',
      '.......kwwwwkkkmmmmmkk..',
      '.......kwwkk...kmmmk....',
      '.......kkk......kmk.....',
      '.......k........kmk.....',
      '.................k......',
    ],
    [ // frame 1
      '....ymymy...............',
      '..my.....ym.............',
      '.m.........m............',
      '.y.........y............',
      'y...........y...........',
      'm...........m...........',
      'y...........y...........',
      'm......k....m...........',
      'y......kk...y...........',
      '.y.....kmk.y............',
      '.m.....kwmkm............',
      '..my...kwwmk............',
      '....ymykwwwmk...........',
      '.......kwwwwmk...k......',
      '.......kwwwwwmk.kmk.....',
      '.......kwwwwwwmkkmk.....',
      '.......kwwwwwwwkmmmk....',
      '.......kwwwwwkkmmmmmkk..',
      '.......kwwwwkmmmmmmmmmk.',
      '.......kwwwwkkkmmmmmkk..',
      '.......kwwkk...kmmmk....',
      '.......kkk......kmk.....',
      '.......k........kmk.....',
      '.................k......',
    ],
  ],
  think: [
    [ // frame 0
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '......k.................',
      '......kk................',
      '......kmk...............',
      '......kwmk..............',
      '......kwwmk.............',
      '......kwwwmk............',
      '......kwwwwmk...........',
      '......kwwwwwmk..........',
      '......kwwwwwwmk.k.......',
      '......kwwwwwwwmkmk......',
      '......kwwwwwwwkkmkk.....',
      '......kwwwwwwkmmmmmk....',
      '......kwwwwkk.kkmkk.....',
      '......kwwkk....kmk......',
      '......kkk.......k.......',
      '......k.................',
      '........................',
      '........................',
    ],
    [ // frame 1
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '......k.................',
      '......kk................',
      '......kmk...............',
      '......kwmk..............',
      '......kwwmk.............',
      '......kwwwmk............',
      '......kwwwwmk...........',
      '......kwwwwwmk..k.......',
      '......kwwwwwwmkkmk......',
      '......kwwwwwwwmkmk......',
      '......kwwwwwwkkmmmkk....',
      '......kwwwwwkmmmmmmmk...',
      '......kwwwwkkkkmmmkk....',
      '......kwwkk....kmk......',
      '......kkk......kmk......',
      '......k.........k.......',
      '........................',
      '........................',
    ],
    [ // frame 2
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '........................',
      '......k.................',
      '......kk................',
      '......kmk...............',
      '......kwmk..............',
      '......kwwmk.............',
      '......kwwwmk............',
      '......kwwwwmk...k.......',
      '......kwwwwwmk.kmk......',
      '......kwwwwwwmkkmk......',
      '......kwwwwwwwkmymk.....',
      '......kwwwwwkkmmymmkk...',
      '......kwwwwkmmmyyymmmk..',
      '......kwwwwkkkmmymmkk...',
      '......kwwkk...kmymk.....',
      '......kkk......kmk......',
      '......k........kmk......',
      '................k.......',
      '........................',
    ],
  ],
} as const satisfies Record<FlowCursorState, readonly FlowCursorGrid[]>;

export const flowCursorSprites: Readonly<Record<FlowCursorState, readonly FlowCursorGrid[]>> = sprites;

export const flowCursorStates = Object.keys(sprites) as FlowCursorState[];
