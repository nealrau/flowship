/**
 * Flow's action animations: what Flow's pixel mouse (cursor.ts) turns into
 * while it does each kind of thing on screen, so a person sees at a glance
 * what Flow is doing. Same 24 x 24 grid, same legend, same inks:
 *
 *   '.'  transparent   'k'  outline ink    'w'  body paper
 *   'm'  moss accent   'y'  mark glint
 *
 * Each sprite is put together from small hand-drawn motifs (the bare arrow,
 * Flow's star, ripple rings, a key cap, a hand, a lens, an hourglass, ...),
 * stamped onto the grid in order, so every frame shares the same pieces and
 * the set reads as one family. Most sprites keep Flow's arrow with a badge in
 * the star's place, so the cursor is still Flow's own; typing turns it into a
 * text caret, dragging into a hand, zooming into a lens, drawing into a pencil.
 *
 * Every sprite has its own hotspot: the grid pixel that sits on the point
 * Flow acts on (the arrow tip, the caret's middle, the palm, the lens centre,
 * the pencil tip). Frames play at `fps`; a one-shot plays once and rests on
 * its last frame, a loop repeats while the action lasts (never longer than
 * FLOW_ACTION_LOOP_MS). Only type imports, plus the base sprites, so Node can
 * load this file directly for the tests and the contact sheet.
 */
import { FLOW_CURSOR_HOTSPOT, FLOW_CURSOR_SIZE, flowCursorSprites, type FlowCursorGrid } from './cursor.ts';

export type FlowActionSpriteName =
  | 'click'
  | 'double-click'
  | 'right-click'
  | 'type'
  | 'type-hint'
  | 'keys'
  | 'choose'
  | 'drag-reach'
  | 'drag-hold'
  | 'drag-drop'
  | 'scroll-up'
  | 'scroll-down'
  | 'scroll-left'
  | 'scroll-right'
  | 'hover'
  | 'read'
  | 'think'
  | 'zoom'
  | 'search'
  | 'web-read'
  | 'hear'
  | 'draw'
  | 'pencil'
  | 'highlighter'
  | 'eraser'
  | 'wait'
  | 'paused'
  | 'done'
  | 'failed';

export interface FlowActionSprite {
  readonly frames: readonly FlowCursorGrid[];
  /** The grid pixel that sits on the point Flow acts on. */
  readonly hotspot: { readonly x: number; readonly y: number };
  /** Frames a second. */
  readonly fps: number;
  /** A loop repeats while the action lasts (capped); a one-shot plays once and rests on its last frame. */
  readonly loop: boolean;
}

/** The longest any loop runs before it holds still, so nothing keeps animating on its own. */
export const FLOW_ACTION_LOOP_MS = 2400;
/** The longest a one-shot may take. */
export const FLOW_ACTION_ONE_SHOT_MS = 400;

/* ------------------------------------------------------------------ motifs */

type Motif = readonly string[];

/** Flow's arrowhead without the star: tip at the motif's top left. */
const ARROW: Motif = [
  'k..........',
  'kk.........',
  'kmk........',
  'kwmk.......',
  'kwwmk......',
  'kwwwmk.....',
  'kwwwwmk....',
  'kwwwwwmk...',
  'kwwwwwwmk..',
  'kwwwwwwwmk.',
  'kwwwwwkkkkk',
  'kwwwwk.....',
  'kwwwk......',
  'kwwk.......',
  'kwk........',
  'kk.........',
  'k..........',
];

/** Flow's four-point star, dim and bright. */
const STAR: Motif = ['..k..', '.kmk.', 'kmmmk', '.kmk.', '..k..'];
const STAR_BRIGHT: Motif = ['..k..', '.kyk.', 'kyyyk', '.kyk.', '..k..'];

/** Ripple rings centred on a point: radius 2 (put at -2, -2) and radius 4 (put at -4, -4). */
const RING_IN: Motif = ['.mym.', 'm...m', 'y...y', 'm...m', '.mym.'];
const RING_OUT: Motif = ['..mymym..', '.m.....m.', 'm.......m', 'y.......y', 'm.......m', 'y.......y', 'm.......m', '.m.....m.', '..mymym..'];
/** What is left of the outer ring as it fades: its four glints. */
const RING_FADE: Motif = ['....y....', '.........', '.........', '.........', 'y.......y', '.........', '.........', '.........', '....y....'];
/** The right half of the rings, for a right click. */
const RING_IN_RIGHT: Motif = ['..m..', '....m', '....y', '....m', '..m..'];
const RING_OUT_RIGHT: Motif = ['....ym...', '.......m.', '........m', '........y', '........m', '........y', '........m', '.......m.', '....ym...'];

/** A 9 x 9 badge where the star sits. */
const CHIP: Motif = ['.kkkkkkk.', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', '.kkkkkkk.'];

/** A mouse, its right button lit or not. */
const MOUSE_RIGHT_LIT: Motif = ['.kkkkk.', 'kwwkyyk', 'kwwkyyk', 'kkkkkkk', 'kwwwwwk', 'kwwwwwk', '.kkkkk.'];
const MOUSE_RIGHT_DIM: Motif = ['.kkkkk.', 'kwwkmmk', 'kwwkmmk', 'kkkkkkk', 'kwwwwwk', 'kwwwwwk', '.kkkkk.'];

/** The text caret Flow becomes while it types: hotspot at its middle, (3, 6). */
const CARET: Motif = [
  'kkk.kkk',
  'kwwkwwk',
  '.kkwkk.',
  '..kwk..',
  '..kwk..',
  '..kwk..',
  '..kwk..',
  '..kwk..',
  '..kwk..',
  '..kwk..',
  '.kkwkk.',
  'kwwkwwk',
  'kkk.kkk',
];
const CARET_LIT: Motif = CARET.map((row) => row.replace(/w/g, 'y'));

/** A small key cap, up (with its moss side) and pressed (lit, 1 px lower). */
const KEY_UP: Motif = ['kkkk', 'kwwk', 'kkkk', 'mmmm'];
const KEY_DOWN: Motif = ['....', 'kkkk', 'kyyk', 'kkkk'];

/** A big key cap for a shortcut. */
const CAP_UP: Motif = ['kkkkkkkkk', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', 'kwwwwwwwk', 'kkkkkkkkk', 'kmmmmmmmk', '.kkkkkkk.'];
const CAP_DOWN: Motif = ['.........', 'kkkkkkkkk', 'kyyyyyyyk', 'kyyyyyyyk', 'kyyyyyyyk', 'kyyyyyyyk', 'kkkkkkkkk', '.kkkkkkk.'];

/** An open hand (reaching, letting go) and a closed one (holding): palm centre at (6, 7). */
const HAND_OPEN: Motif = [
  '....kk.kk...',
  '...kwwkwwk..',
  '.kkkwwkwwkk.',
  'kwwkwwkwwkwk',
  'kwwkwwkwwkwk',
  'kwwkwwkwwkwk',
  'kwwwwwwwwwwk',
  'kwwwwwwwwwwk',
  'kwwwwwwwwwwk',
  '.kwwwwwwwwmk',
  '..kwwwwwwmk.',
  '...kwwwwmk..',
  '...kkkkkk...',
];
const HAND_CLOSED: Motif = [
  '............',
  '............',
  '..kk.kk.kk..',
  '.kwwkwwkwwk.',
  '.kwwkwwkwwkk',
  'kkwwwwwwwwwk',
  'kwkwwwwwwwwk',
  'kwwwwwwwwwwk',
  'kwwwwwwwwwmk',
  '.kwwwwwwwmk.',
  '..kwwwwwmk..',
  '...kwwwwk...',
  '...kkkkkk...',
];
/** The puff where a drag lets go, small then wide. */
const PUFF_NEAR: Motif = ['...m..m...', '.y......y.', '..........', 'm........m', '..........', '.y......y.', '...m..m...'];
const PUFF_FAR: Motif = ['.y.....m.....y', '..............', 'm............m', '..............', '..............', 'y............y', '..............', '.m.....y.....m'];

/** A mouse with a wheel, for scrolling. */
const WHEEL_MOUSE: Motif = ['.kkkkk.', 'kwwkwwk', 'kwwkwwk', 'kwwkwwk', 'kkkkkkk', 'kwwwwwk', 'kwwwwwk', 'kwwwwwk', 'kwwwwwk', '.kkkkk.'];

/** A magnifier: lens centre at (4, 4). */
const LENS: Motif = [
  '..kkkkk.....',
  '.kmmmmmk....',
  'kmwwwwwmk...',
  'kmwwwwwmk...',
  'kmwwwwwmk...',
  'kmwwwwwmk...',
  'kmwwwwwmk...',
  '.kmmmmmkkk..',
  '..kkkkkkmmk.',
  '.......kmmmk',
  '........kmmk',
  '.........kk.',
];
/** A small magnifier for the web search badge. */
const LENS_SMALL: Motif = ['.kkkk..', 'kyyyyk.', 'kywwyk.', 'kywwyk.', 'kyyyyk.', '.kkkkkk', '.....kk'];

/** A round globe. */
const GLOBE: Motif = ['..kkkkk..', '.kmwwwmk.', 'kmwwmwwmk', 'kwwwmwwwk', 'kmmmmmmmk', 'kwwwmwwwk', 'kmwwmwwmk', '.kmwwwmk.', '..kkkkk..'];

/** An ear, open to the left, and the sound arcs coming into it. */
const EAR: Motif = ['.kkkk.', 'kwwwwk', 'kwkkwk', 'kkkwwk', '..kwwk', '.kwwk.', '.kwk..', '.kk...'];
const ARC: Motif = ['m.', '.m', '.y', '.m', 'm.'];

/** An hourglass, 7 x 8; its sand is filled in per frame. */
const HOURGLASS: Motif = ['kkkkkkk', 'kwwwwwk', '.kwwwk.', '..kwk..', '..kwk..', '.kwwwk.', 'kwwwwwk', 'kkkkkkk'];

/** A small open hand, "after you". */
const PALM: Motif = ['.k.k.k..', 'kwkwkwk.', 'kwkwkwkk', 'kwwwwwkw', 'kwwwwwwk', 'kwwwwwk.', '.kwwwk..', '..kkk...'];

/** A check, and its burst. */
const CHECK: Motif = ['......kk', '.....kyk', 'kk..kyk.', 'kyk.kyk.', '.kykyk..', '..kyk...', '...k....'];
const BURST: Motif = ['....y....', '.m.....m.', '.........', '.........', 'y.......y', '.........', '.........', '.m.....m.', '....y....'];

/** A pencil pointing down and left: its tip at (0, 9). */
const PENCIL: Motif = [
  '.......kkk',
  '......kmmk',
  '.....kykmk',
  '....kyyyk.',
  '...kyyyk..',
  '..kyyyk...',
  '.kwyyk....',
  'kwwwk.....',
  'kkwk......',
  'kkk.......',
];

/** The lesson board's own tools, larger, so the hand that writes is easy to follow. A pencil: its tip at (0, 14). */
const PENCIL_LARGE: Motif = [
  '..........kkk..',
  '.........kmmmk.',
  '........kmmmmmk',
  '.......kykmmmmk',
  '......kyyykmmk.',
  '.....kyyyyykk..',
  '....kyyyyyyk...',
  '...kyyyyyyk....',
  '..kwyyyyyk.....',
  '..kwwyyyk......',
  '.kwwwwyk.......',
  '.kwwwwk........',
  '.kkwwk.........',
  'kkkkk..........',
  'kkk............',
];
/** A highlighter with a slanted tip: the middle of its edge at (1, 12). */
const HIGHLIGHTER: Motif = [
  '.........kkkk..',
  '........kwwwwk.',
  '.......kwwwwwwk',
  '......kwwwwwwwk',
  '.....kwwwwwwwk.',
  '....kkwwwwwwk..',
  '...kmmkwwwwk...',
  '..kmmmmkwwk....',
  '..kmmmmmkk.....',
  '.kkkmmmk.......',
  '.kyykkk........',
  'kyyyk..........',
  'kyyk...........',
  'kkk............',
];
/** A board eraser, seen from above: its felt edge is centred at (4, 7). */
const ERASER: Motif = [
  '.....kkkkkkkk',
  '....kmmmmmmkk',
  '...kmmmmmmkmk',
  '..kmmmmmmkmmk',
  '.kkkkkkkkmmk.',
  '.kwwwwwwkmk..',
  '.kwwwwwwkk...',
  '.kkkkkkkk....',
];

/** A "!" mark for a failed step. */
const BANG: Motif = ['kkk', 'kyk', 'kyk', 'kyk', 'kkk', 'kyk', 'kkk'];

/* ------------------------------------------------------------- composition */

const N = FLOW_CURSOR_SIZE;

/** Stamps motifs onto a blank grid in order: later ones draw over earlier ones, '.' never erases. */
function frame(...layers: readonly (readonly [Motif, number, number])[]): FlowCursorGrid {
  const rows = Array.from({ length: N }, () => Array.from({ length: N }, () => '.'));
  for (const [motif, x0, y0] of layers) {
    motif.forEach((line, dy) => {
      [...line].forEach((ch, dx) => {
        const x = x0 + dx;
        const y = y0 + dy;
        if (ch !== '.' && x >= 0 && y >= 0 && x < N && y < N) rows[y]![x] = ch;
      });
    });
  }
  return rows.map((r) => r.join(''));
}

/** Replaces one character inside a motif's rows. */
function paint(motif: Motif, cells: readonly (readonly [number, number])[], ink: string): Motif {
  const rows = motif.map((r) => [...r]);
  for (const [x, y] of cells) if (rows[y]?.[x] !== undefined) rows[y]![x] = ink;
  return rows.map((r) => r.join(''));
}

/** A motif turned a quarter turn clockwise (for sideways scrolling). */
function turn(motif: Motif): Motif {
  const h = motif.length;
  const w = Math.max(...motif.map((r) => r.length));
  return Array.from({ length: w }, (_, x) => Array.from({ length: h }, (_, y) => motif[h - 1 - y]?.[x] ?? '.').join(''));
}

const { x: TX, y: TY } = FLOW_CURSOR_HOTSPOT;
/** The arrow at rest, and pressed 1 px down and right. */
const arrow = [ARROW, TX, TY] as const;
const pressed = [ARROW, TX + 1, TY + 1] as const;
const star = [STAR, 15, 14] as const;
const starBright = [STAR_BRIGHT, 15, 14] as const;
const chip = [CHIP, 14, 14] as const;
const ringIn = [RING_IN, TX - 2, TY - 2] as const;
const ringOut = [RING_OUT, TX - 4, TY - 4] as const;
const ringFade = [RING_FADE, TX - 4, TY - 4] as const;

/** Key caps for typing, the `pressed` one lit. */
function keyRow(pressedKey: number | null): (readonly [Motif, number, number])[] {
  return [0, 1, 2].map((i) => [i === pressedKey ? KEY_DOWN : KEY_UP, 10 + i * 5, 18] as const);
}

/** A list in the badge: three lines, the chosen one moss with a mark tick, and a check on the last frame. */
function list(chosen: number, ticked: boolean): Motif {
  const glyph = ['.......', '..kkkkk', '.......', '..kkkkk', '.......', '..kkkkk', '.......'].map((r) => [...r]);
  const y = 1 + chosen * 2;
  glyph[y] = [...(ticked ? 'yyyyyyy' : 'y.mmmmm')];
  return glyph.map((r) => r.join(''));
}

/** Text lines in the badge with a scan bar at `row`. */
function scan(row: number): Motif {
  const glyph = ['.......', '.kkkkk.', '.......', '.kkk...', '.......', '.kkkk..', '.......'].map((r) => [...r]);
  glyph[row] = [...'yyyyyyy'];
  return glyph.map((r) => r.join(''));
}

/** Page lines in the badge, moved up by `shift` rows, with a mark line. */
function page(shift: number): Motif {
  const lines = ['.kkkkk.', '.......', '.kkk...', '.......', '.myyym.', '.......', '.kkkk..', '.......', '.kkkkk.', '.......'];
  return Array.from({ length: 7 }, (_, y) => lines[(y + shift) % lines.length]!);
}

/** The wheel mouse with its wheel lit at `notch` (0 top, 2 bottom) and motion lines along it. */
function scrolling(dir: 'up' | 'down' | 'left' | 'right', step: number): FlowCursorGrid {
  const mouse = paint(WHEEL_MOUSE, [[3, 1 + (dir === 'up' || dir === 'left' ? 2 - step : step)]], 'y');
  const vertical = dir === 'up' || dir === 'down';
  // Two dashes travelling the way the page moves under the wheel.
  const lineAt = (k: number) => (dir === 'down' || dir === 'right' ? k * 2 + step * 2 : 8 - k * 2 - step * 2);
  if (vertical) {
    const dashes = [0, 1].map((k) => [['m', 'y'], 23, 12 + lineAt(k)] as const);
    return frame(arrow, [mouse, 15, 12], ...dashes);
  }
  const sideMouse = turn(mouse);
  const dashes = [0, 1].map((k) => [['my'], 13 + lineAt(k), 23] as const);
  return frame(arrow, [sideMouse, 13, 15], ...dashes);
}

/** The hourglass with its sand at `stage` 0 (all on top) to 3 (all below). */
function hourglass(stage: number): Motif {
  const top: [number, number][] = [
    [1, 1], [2, 1], [3, 1], [4, 1], [5, 1], [2, 2], [3, 2], [4, 2], [3, 3],
  ];
  const bottom: [number, number][] = [
    [1, 6], [2, 6], [3, 6], [4, 6], [5, 6], [2, 5], [3, 5], [4, 5], [3, 4],
  ];
  const keepTop = [9, 5, 1, 0][stage]!;
  const fillBottom = [0, 2, 6, 9][stage]!;
  // The top empties from its widest row; the bottom fills from its widest row.
  const sand = [...top.slice(top.length - keepTop), ...bottom.slice(0, fillBottom)];
  const stream: [number, number][] = stage === 1 || stage === 2 ? [[3, 3], [3, 4]] : [];
  return paint(HOURGLASS, [...sand, ...stream], 'y');
}

/* ----------------------------------------------------------------- sprites */

const sprites: Record<FlowActionSpriteName, FlowActionSprite> = {
  // Press in with a small ripple at the exact point, then rest with the star lit.
  click: {
    frames: [frame(ringIn, pressed, star), frame(ringOut, pressed, star), frame(ringFade, arrow, starBright)],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 12,
    loop: false,
  },
  // Two quick presses, the second with both rings.
  'double-click': {
    frames: [
      frame(ringIn, pressed, starBright),
      frame(ringOut, arrow, star),
      frame(ringIn, ringOut, pressed, starBright),
      frame(ringFade, arrow, starBright),
    ],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 14,
    loop: false,
  },
  // A press whose ripple opens to the right, with a mouse showing its right button.
  'right-click': {
    frames: [
      frame([RING_IN_RIGHT, TX - 2, TY - 2], pressed, [MOUSE_RIGHT_LIT, 15, 14]),
      frame([RING_OUT_RIGHT, TX - 4, TY - 4], pressed, [MOUSE_RIGHT_LIT, 15, 14]),
      frame(arrow, [MOUSE_RIGHT_DIM, 15, 14]),
    ],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 10,
    loop: false,
  },
  // The cursor becomes a text caret; tiny keys tap below it, and the caret flickers as a key lands.
  type: {
    frames: [
      frame([CARET, 3, 3], ...keyRow(0)),
      frame([CARET_LIT, 3, 3], ...keyRow(1)),
      frame([CARET, 3, 3], ...keyRow(2)),
      frame([CARET_LIT, 3, 3], ...keyRow(1)),
    ],
    hotspot: { x: 6, y: 9 },
    fps: 12,
    loop: true,
  },
  // On the way to a field: the arrow with the key caps, still.
  'type-hint': { frames: [frame(arrow, ...keyRow(null))], hotspot: FLOW_CURSOR_HOTSPOT, fps: 1, loop: false },
  // A shortcut: a key cap pressed twice (the overlay shows the combo beside it).
  keys: {
    frames: [frame(pressed, [CAP_DOWN, 14, 14]), frame(arrow, [CAP_UP, 14, 14]), frame(pressed, [CAP_DOWN, 14, 14]), frame(arrow, [CAP_UP, 14, 14])],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 12,
    loop: false,
  },
  // Choosing from a list: the tick runs down the list and lands with a check.
  choose: {
    frames: [frame(arrow, chip, [list(0, false), 15, 15]), frame(arrow, chip, [list(1, false), 15, 15]), frame(arrow, chip, [list(2, false), 15, 15]), frame(arrow, chip, [list(2, true), 15, 15])],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 12,
    loop: false,
  },
  // Dragging: the open hand reaches, the closed hand holds while it moves, and lets go with a puff.
  'drag-reach': { frames: [frame([HAND_OPEN, 6, 5])], hotspot: { x: 12, y: 12 }, fps: 1, loop: false },
  'drag-hold': { frames: [frame([HAND_CLOSED, 6, 5])], hotspot: { x: 12, y: 12 }, fps: 1, loop: false },
  'drag-drop': {
    frames: [frame([PUFF_NEAR, 7, 9], [HAND_OPEN, 6, 5]), frame([PUFF_FAR, 5, 8], [HAND_OPEN, 6, 5])],
    hotspot: { x: 12, y: 12 },
    fps: 8,
    loop: false,
  },
  // Scrolling: a wheel mouse whose wheel turns, with motion lines the way the page goes.
  'scroll-up': { frames: [0, 1, 2].map((s) => scrolling('up', s)), hotspot: FLOW_CURSOR_HOTSPOT, fps: 10, loop: true },
  'scroll-down': { frames: [0, 1, 2].map((s) => scrolling('down', s)), hotspot: FLOW_CURSOR_HOTSPOT, fps: 10, loop: true },
  'scroll-left': { frames: [0, 1, 2].map((s) => scrolling('left', s)), hotspot: FLOW_CURSOR_HOTSPOT, fps: 10, loop: true },
  'scroll-right': { frames: [0, 1, 2].map((s) => scrolling('right', s)), hotspot: FLOW_CURSOR_HOTSPOT, fps: 10, loop: true },
  // Pointing at something: the star lights and the tip glints once.
  hover: {
    frames: [frame(arrow, starBright, [['y'], TX - 2, TY], [['y'], TX, TY - 2]), frame(arrow, starBright)],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 8,
    loop: false,
  },
  // Reading: a scan bar runs down the lines in the badge (the overlay sweeps the area too).
  read: {
    frames: [0, 2, 4, 6].map((row) => frame(arrow, chip, [scan(row), 15, 15])),
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 6,
    loop: true,
  },
  // Thinking: Flow's own twinkling star, unchanged (cursor.ts).
  think: { frames: flowCursorSprites.think, hotspot: FLOW_CURSOR_HOTSPOT, fps: 6, loop: true },
  // Looking closely: the cursor becomes a lens whose glint travels.
  zoom: {
    frames: [
      frame([paint(LENS, [[2, 3], [3, 2]], 'y'), 2, 2]),
      frame([paint(LENS, [[3, 3], [4, 2]], 'y'), 2, 2]),
      frame([paint(LENS, [[3, 4], [4, 3], [5, 3]], 'y'), 2, 2]),
    ],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 6,
    loop: true,
  },
  // Searching the web: a small lens passes over a globe.
  search: {
    frames: [frame(arrow, [GLOBE, 15, 13], [LENS_SMALL, 13, 16]), frame(arrow, [GLOBE, 15, 13], [LENS_SMALL, 15, 15]), frame(arrow, [GLOBE, 15, 13], [LENS_SMALL, 17, 16])],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 6,
    loop: true,
  },
  // Reading a web page: its lines roll up under a mark line.
  'web-read': {
    frames: [0, 2, 4, 6, 8].map((s) => frame(arrow, chip, [page(s), 15, 15])),
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 6,
    loop: true,
  },
  // Hearing the Mac: sound arcs travel into an ear.
  hear: {
    frames: [
      frame(arrow, [EAR, 18, 15], [ARC, 12, 17], [ARC, 15, 17]),
      frame(arrow, [EAR, 18, 15], [ARC, 13, 17], [ARC, 16, 17]),
      frame(arrow, [EAR, 18, 15], [ARC, 14, 17]),
    ],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 8,
    loop: true,
  },
  // Drawing on the screen: a pencil that wiggles over a short stroke.
  draw: {
    frames: [
      frame([PENCIL, 6, 0], [['m'], 5, 10]),
      frame([PENCIL, 7, 0], [['mm'], 4, 10], [['y'], 6, 10]),
      frame([PENCIL, 6, 1], [['mmy'], 3, 10], [['m'], 5, 11]),
    ],
    hotspot: { x: 6, y: 9 },
    fps: 6,
    loop: true,
  },
  // The lesson board: what Flow holds while it writes, highlights and erases. The board moves them, so they are stills.
  pencil: { frames: [frame([PENCIL_LARGE, 2, 4])], hotspot: { x: 2, y: 18 }, fps: 1, loop: false },
  highlighter: { frames: [frame([HIGHLIGHTER, 2, 5])], hotspot: { x: 3, y: 17 }, fps: 1, loop: false },
  eraser: { frames: [frame([ERASER, 4, 8])], hotspot: { x: 8, y: 15 }, fps: 1, loop: false },
  // Waiting: an hourglass runs.
  wait: {
    frames: [0, 1, 2, 3].map((s) => frame(arrow, [hourglass(s), 15, 14])),
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 4,
    loop: true,
  },
  // Paused for the person: a small open hand, "after you", that waves once a second.
  paused: {
    frames: [frame(arrow, [PALM, 15, 14]), frame(arrow, [PALM, 16, 13])],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 2,
    loop: true,
  },
  // Done: a check with a small burst around it.
  done: {
    frames: [frame(arrow, [CHECK, 15, 15]), frame(arrow, [BURST, 15, 14], [CHECK, 15, 15]), frame(arrow, [CHECK, 15, 15])],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 10,
    loop: false,
  },
  // Failed (and about to retry): a short shake with a mark "!".
  failed: {
    frames: [
      frame([ARROW, TX - 1, TY], [BANG, 17, 15]),
      frame([ARROW, TX + 1, TY], [BANG, 19, 15]),
      frame([ARROW, TX - 1, TY], [BANG, 17, 15]),
      frame(arrow, [BANG, 18, 15]),
    ],
    hotspot: FLOW_CURSOR_HOTSPOT,
    fps: 14,
    loop: false,
  },
};

export const flowActionSprites: Readonly<Record<FlowActionSpriteName, FlowActionSprite>> = sprites;
export const flowActionSpriteNames = Object.keys(sprites) as FlowActionSpriteName[];

/** How long a one-shot takes to play, in milliseconds; a loop's single cycle; 0 for a still (one frame). */
export function flowActionSpriteMs(name: FlowActionSpriteName): number {
  const s = sprites[name];
  return s.frames.length < 2 ? 0 : Math.round((s.frames.length / s.fps) * 1000);
}
