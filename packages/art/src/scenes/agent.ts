/**
 * Agent: a small brass deckhand on a sunny deck doing light chores. It opens
 * the hatch, hauls a crate up on the pulley to look it over, ticks the list,
 * lowers the crate back, and closes the hatch. The list turns to a fresh
 * sheet, and the loop starts again from the same quiet deck.
 */
import { C } from '../palette.ts';
import { Raster, hash, layer, sprite } from '../raster.ts';
import type { Sprite } from '../raster.ts';
import { bands, cloudSprite } from '../kit.ts';
import { drawLayers, mod, once, splitSteps, sway } from '../scene.ts';
import type { Scene, SceneLayer } from '../scene.ts';

const W = 256;
const H = 160;
const FRAMES = 96;
const HORIZON = 72;
const RAIL_TOP = 79;
const DECK = 96;

const HATCH = { x0: 40, x1: 88, back: 114, front: 130 } as const;
const SHEAVE = { x: 64, y: 25, r: 4 } as const;
const MAST_X = 128;
const BOT = { x: 106, feet: 128 } as const;
const CLEAT = { x: MAST_X - 4, y: 100 } as const;

/* ---------- timeline ---------- */

const T = {
  openEnd: 6,
  tick1: 7,
  hoistStart: 9,
  hoistEnd: 37,
  tick2: 40,
  checkStart: 42,
  tick3: 46,
  checkEnd: 50,
  lowerStart: 52,
  lowerEnd: 80,
  closeStart: 81,
  closeEnd: 87,
  flipStart: 89,
} as const;

const CRATE_LOW = 134;
const CRATE_HIGH = 78;

function crateTop(f: number): number {
  if (f < T.hoistStart) return CRATE_LOW;
  if (f < T.hoistEnd) return CRATE_LOW - (f - T.hoistStart) * 2;
  if (f < T.lowerStart) return CRATE_HIGH;
  if (f < T.lowerEnd) return CRATE_HIGH + (f - T.lowerStart) * 2;
  return CRATE_LOW;
}

/** Hatch lid: 0 closed, 1 half open, 2 open. */
function lidState(f: number): number {
  if (f < 2) return 0;
  if (f < 4) return 1;
  if (f < T.closeStart + 2) return 2;
  if (f < T.closeStart + 4) return 1;
  return 0;
}

type Pose = 'rest' | 'point' | 'reach' | 'pull' | 'check';

function pose(f: number): Pose {
  if (f < T.openEnd) return 'point';
  if (f >= T.hoistStart && f < T.hoistEnd) return mod(f, 4) < 2 ? 'reach' : 'pull';
  if (f >= T.checkStart && f < T.checkEnd) return 'check';
  if (f >= T.lowerStart && f < T.lowerEnd) return mod(f, 4) < 2 ? 'pull' : 'reach';
  if (f >= T.closeStart && f < T.closeEnd) return 'point';
  return 'rest';
}

/* ---------- static backdrop, in the steps that become its depth layers ---------- */

function drawSky(fb: Raster): void {
  bands(
    fb,
    0,
    W,
    [
      { y: 0, c: C.paper },
      { y: 44, c: C.sky1, fade: 8 },
      { y: 58, c: C.sky2, fade: 6 },
      { y: 67, c: C.sky3, fade: 4 },
    ],
    HORIZON,
  );
  // two clouds, clear of the headland and the sea
  const cloud = cloudSprite(
    52,
    18,
    [
      { x: 10, y: 12, r: 5 },
      { x: 21, y: 8, r: 7 },
      { x: 34, y: 9, r: 6 },
      { x: 43, y: 12, r: 4 },
    ],
    { lit: C.cloudLit, mid: C.cloudMid, shade: C.cloudShade, lx: -0.4, ly: 0.9, base: 15 },
  );
  fb.blit(cloud, 160, 22);
  fb.blit(cloudSprite(30, 12, [{ x: 8, y: 8, r: 4 }, { x: 16, y: 6, r: 5 }, { x: 23, y: 8, r: 3 }], { lit: C.cloudLit, mid: C.cloudMid, shade: C.cloudShade, lx: -0.4, ly: 0.9, base: 10 }), 18, 34);
}

function drawSea(fb: Raster): void {
  // a far headland with the lighthouse from the hero, small on the horizon: it rides with the sea
  fb.polygon(
    [
      [198, HORIZON],
      [208, 68],
      [222, 66],
      [240, 65],
      [256, 64],
      [256, HORIZON],
    ],
    C.haze,
  );
  fb.rect(229, 58, 3, 7, C.paperRaised);
  fb.set(231, 58, C.paperSunken);
  fb.hline(228, 232, 57, C.inkMuted);
  fb.rect(229, 55, 3, 2, C.mark);
  fb.set(230, 54, C.inkMuted);
  bands(
    fb,
    0,
    W,
    [
      { y: HORIZON, c: C.sea1 },
      { y: HORIZON + 2, c: C.sea2, fade: 3 },
      { y: 84, c: C.sea3, fade: 6 },
    ],
    DECK,
    true,
  );
  for (let y = HORIZON + 2; y < DECK; y++) {
    for (let k = 0; k < 6; k++) {
      const x = Math.floor(hash(k, y, 61) * W);
      const len = 1 + Math.floor(hash(k, y, 62) * 4);
      fb.hline(x, x + len, y, hash(k, y, 63) < 0.5 ? C.sea1 : C.sea4);
    }
  }
}

function drawShip(fb: Raster): void {
  drawRail(fb);
  drawDeck(fb);
  drawMapTable(fb);
  drawMast(fb);
  drawCoil(fb, 116, 136);
}

/** The backdrop's steps as sprites: sky (with its clouds), sea (with the far headland), ship. */
const backdrop = once(() => splitSteps(W, H, C.paper, [drawSky, drawSea, drawShip]));

function drawRail(fb: Raster): void {
  fb.hline(0, W - 1, RAIL_TOP, C.ink);
  fb.hline(0, W - 1, RAIL_TOP + 1, C.woodLight);
  fb.hline(0, W - 1, RAIL_TOP + 2, C.sepia);
  fb.hline(0, W - 1, RAIL_TOP + 3, C.umber);
  for (let x = 4; x < W; x += 11) {
    fb.rect(x, RAIL_TOP + 4, 3, DECK - RAIL_TOP - 6, C.sepia);
    fb.vline(x, RAIL_TOP + 4, DECK - 3, C.woodLight);
    fb.vline(x + 3, RAIL_TOP + 4, DECK - 3, C.umber);
  }
  fb.hline(0, W - 1, DECK - 2, C.sepia);
  fb.hline(0, W - 1, DECK - 1, C.umberDark);
}

function drawDeck(fb: Raster): void {
  // weathered planks: mostly sepia so the brass deckhand and the crate stand out
  fb.paint(0, DECK, W, H - DECK, (x, y) => {
    const row = Math.floor((y - DECK) / 5);
    const inRow = (y - DECK) % 5;
    const stagger = (row * 37) % 60;
    if (inRow === 4) return C.umber;
    if ((x + stagger) % 60 === 0) return C.umber;
    const board = hash(Math.floor((x + stagger) / 60), row, 71);
    if (inRow === 0 && board > 0.55) return C.woodLight;
    if (hash(x >> 2, y, 72) < 0.035) return C.umber;
    return board < 0.22 ? C.umber : C.sepia;
  });
}

function drawMast(fb: Raster): void {
  // topping lift from the masthead to the boom end
  fb.line(MAST_X - 1, 0, 70, 17, C.inkMuted);
  fb.rect(MAST_X - 2, 0, 6, 123, C.sepia);
  fb.vline(MAST_X - 3, 0, 122, C.ink);
  fb.vline(MAST_X + 4, 0, 122, C.ink);
  fb.vline(MAST_X - 1, 0, 122, C.woodLight);
  fb.vline(MAST_X + 3, 0, 122, C.umber);
  // mast bands and the boom gooseneck
  for (const y of [14, 58]) {
    fb.rect(MAST_X - 3, y, 8, 3, C.brass);
    fb.hline(MAST_X - 3, MAST_X + 4, y, C.brassLight);
    fb.hline(MAST_X - 3, MAST_X + 4, y + 3, C.ink);
  }
  // cleat for the hauling line
  fb.hline(CLEAT.x - 2, CLEAT.x + 2, CLEAT.y, C.brass);
  fb.set(CLEAT.x - 2, CLEAT.y - 1, C.brassLight);
  fb.hline(CLEAT.x - 2, CLEAT.x + 2, CLEAT.y + 1, C.ink);
  // collar at the deck with a shadow to the right
  fb.rect(MAST_X - 4, 119, 10, 4, C.umber);
  fb.hline(MAST_X - 4, MAST_X + 5, 119, C.woodLight);
  fb.hline(MAST_X + 6, MAST_X + 16, 122, C.sepia);
  // the boom, from the mast down low to the block up high
  for (let k = -1; k <= 1; k++) fb.line(MAST_X - 3, 60 + k, 68, 17 + k, k === -1 ? C.woodLight : k === 0 ? C.sepia : C.umber);
  fb.line(MAST_X - 3, 62, 68, 19, C.ink);
  fb.rect(66, 15, 4, 4, C.brass);
  fb.set(66, 15, C.brassLight);
  // lantern on a hook
  const lx = MAST_X + 8;
  fb.hline(MAST_X + 5, lx, 42, C.inkMuted);
  fb.vline(lx, 42, 44, C.inkMuted);
  fb.rect(lx - 2, 45, 5, 1, C.brass);
  fb.rect(lx - 2, 46, 5, 5, C.mark);
  fb.vline(lx - 3, 46, 50, C.ink);
  fb.vline(lx + 3, 46, 50, C.ink);
  fb.set(lx, 48, C.paperRaised);
  fb.hline(lx - 3, lx + 3, 51, C.brass);
  fb.hline(lx - 2, lx + 2, 52, C.ink);
}

function drawMapTable(fb: Raster): void {
  const x0 = 168;
  const x1 = 242;
  const top = 100;
  const front = 113;
  // shadow on the deck to the right
  fb.rect(x0 + 6, 131, x1 - x0, 3, C.sepia);
  // legs
  for (const lx of [x0 + 3, x1 - 5]) {
    fb.rect(lx, front + 3, 3, 16, C.umber);
    fb.vline(lx, front + 3, front + 18, C.sepia);
  }
  fb.rect(x0 + 6, front + 10, x1 - x0 - 10, 2, C.umber);
  // table top (seen from above) and its front edge
  fb.polygon(
    [
      [x0 + 4, top],
      [x1 - 4, top],
      [x1, front],
      [x0, front],
    ],
    C.sepia,
  );
  fb.hline(x0, x1, front, C.woodLight);
  fb.rect(x0, front + 1, x1 - x0 + 1, 2, C.umber);
  fb.hline(x0, x1, front + 3, C.ink);
  // the chart
  const chart: Array<[number, number]> = [
    [x0 + 9, top + 2],
    [x1 - 11, top + 2],
    [x1 - 7, front - 2],
    [x0 + 6, front - 2],
  ];
  fb.polygon(chart, C.paperRaised);
  fb.line(x1 - 11, top + 2, x1 - 7, front - 2, C.paperSunken);
  fb.hline(x0 + 6, x1 - 7, front - 2, C.paperSunken);
  // coastline, a dotted course, and a compass rose
  fb.polygon(
    [
      [x0 + 11, top + 3],
      [x0 + 27, top + 3],
      [x0 + 25, top + 6],
      [x0 + 18, top + 8],
      [x0 + 13, top + 10],
      [x0 + 9, top + 10],
    ],
    C.mossLight,
  );
  fb.line(x0 + 13, top + 10, x0 + 18, top + 8, C.moss);
  fb.line(x0 + 18, top + 8, x0 + 25, top + 6, C.moss);
  for (let k = 0; k < 8; k++) fb.set(x0 + 30 + k * 4, top + 9 - (k % 3 === 1 ? 1 : 0) - Math.floor(k / 3), C.sepia);
  fb.set(x0 + 61, top + 6, C.sepia);
  fb.set(x0 + 62, top + 5, C.sepia);
  const rx = x1 - 20;
  const ry = top + 8;
  fb.hline(rx - 3, rx + 3, ry, C.slate);
  fb.vline(rx, ry - 3, ry + 3, C.slate);
  fb.set(rx, ry - 3, C.ink);
  // brass dividers and a weight holding the corner
  fb.line(x0 + 44, top + 4, x0 + 48, top + 10, C.brass);
  fb.line(x0 + 44, top + 4, x0 + 41, top + 10, C.brass);
  fb.set(x0 + 44, top + 3, C.brassLight);
  fb.rect(x1 - 12, front - 5, 4, 3, C.brass);
  fb.hline(x1 - 12, x1 - 9, front - 5, C.brassLight);
}

function drawCoil(fb: Raster, cx: number, cy: number): void {
  fb.fillEllipse(cx + 2, cy + 2, 9, 3, C.sepia);
  for (let r = 8; r >= 2; r -= 2) {
    fb.ellipse(cx, cy, r, Math.max(1, Math.round(r / 3)), r % 4 === 0 ? C.woodLight : C.paperSunken);
  }
  fb.set(cx, cy, C.umber);
}

/* ---------- hatch, crate, pulley ---------- */

function drawHatch(fb: Raster, state: number): void {
  const { x0, x1, back, front } = HATCH;
  // the opening (the hold), with a ladder inside
  fb.rect(x0 + 2, back + 2, x1 - x0 - 3, front - back - 3, C.umberDark);
  fb.rect(x0 + 2, back + 2, x1 - x0 - 3, 2, C.ink);
  for (let y = back + 5; y < front - 1; y += 3) fb.hline(x1 - 12, x1 - 6, y, C.umber);
  // coaming around it
  fb.rect(x0, back, x1 - x0 + 1, 2, C.woodLight);
  fb.hline(x0, x1, back - 1, C.ink);
  fb.vline(x0, back, front, C.woodLight);
  fb.vline(x0 + 1, back + 2, front, C.sepia);
  fb.vline(x1, back, front, C.umber);
  if (state === 0) {
    // closed lid: planks flush with the coaming
    fb.paint(x0 + 2, back + 2, x1 - x0 - 3, front - back - 3, (x, y) => {
      if ((x - x0) % 9 === 0) return C.umber;
      if (y === back + 2) return C.paperSunken;
      return hash(x >> 1, y, 81) < 0.05 ? C.sepia : C.woodLight;
    });
    fb.rect(x0 + 18, back + 7, 12, 2, C.brass);
    fb.hline(x0 + 18, x0 + 29, back + 7, C.brassLight);
  } else if (state === 1) {
    // lid tilting up on its back hinge
    fb.polygon(
      [
        [x0 + 2, back + 1],
        [x1 - 1, back + 1],
        [x1 - 1, back - 8],
        [x0 + 2, back - 8],
      ],
      C.sepia,
    );
    fb.hline(x0 + 2, x1 - 1, back - 8, C.paperSunken);
    fb.hline(x0 + 2, x1 - 1, back - 9, C.ink);
    for (let x = x0 + 2; x < x1; x += 9) fb.vline(x, back - 8, back, C.umber);
    fb.rect(x0 + 2, back + 2, x1 - x0 - 3, 5, C.woodLight);
    fb.hline(x0 + 2, x1 - 2, back + 6, C.umber);
  } else {
    // lid standing open: its underside, with battens
    fb.rect(x0 + 2, back - 14, x1 - x0 - 3, 15, C.umber);
    fb.hline(x0 + 2, x1 - 2, back - 15, C.ink);
    fb.vline(x0 + 1, back - 14, back, C.ink);
    fb.vline(x1, back - 14, back, C.ink);
    fb.hline(x0 + 3, x1 - 3, back - 14, C.sepia);
    fb.rect(x0 + 4, back - 11, x1 - x0 - 7, 2, C.sepia);
    fb.rect(x0 + 4, back - 5, x1 - x0 - 7, 2, C.sepia);
  }
  // front coaming over everything in the hold
  fb.rect(x0, front - 1, x1 - x0 + 1, 2, C.woodLight);
  fb.hline(x0, x1, front + 1, C.umber);
  fb.hline(x0 + 2, x1 + 6, front + 2, C.sepia);
}

const crateSprite = once((): Sprite => {
  const l = layer(18, 16);
  l.rect(0, 0, 18, 16, C.woodLight);
  for (let y = 4; y < 16; y += 4) l.hline(1, 16, y, C.sepia);
  l.strokeRect(0, 0, 18, 16, C.ink);
  l.rect(1, 1, 2, 14, C.sepia);
  l.rect(15, 1, 2, 14, C.umber);
  l.hline(1, 16, 1, C.paperSunken);
  // a stenciled four-point star, the Agent mark
  const cx = 9;
  const cy = 8;
  l.vline(cx, cy - 3, cy + 3, C.moss);
  l.hline(cx - 3, cx + 3, cy, C.moss);
  l.rect(cx - 1, cy - 1, 3, 3, C.moss);
  return l.asSprite();
});

function drawCrate(fb: Raster, top: number, swing: number): void {
  const x = SHEAVE.x - 9 + swing;
  // sling and load line
  fb.line(x + 1, top, SHEAVE.x + swing, top - 7, C.inkMuted);
  fb.line(x + 16, top, SHEAVE.x + swing, top - 7, C.inkMuted);
  fb.line(SHEAVE.x + swing, top - 7, SHEAVE.x, SHEAVE.y + SHEAVE.r, C.inkMuted);
  fb.rect(SHEAVE.x - 1 + swing, top - 9, 3, 2, C.brass);
  fb.blit(crateSprite(), x, top);
}

function drawSheave(fb: Raster, step: number): void {
  const { x, y, r } = SHEAVE;
  // strop from the boom end
  fb.vline(x + 3, 18, y - r - 1, C.inkMuted);
  fb.vline(x + 2, 19, y - r - 1, C.inkMuted);
  fb.fillCircle(x, y, r + 1, C.ink);
  fb.fillCircle(x, y, r, C.brass);
  fb.circle(x, y, r, C.sepia);
  fb.set(x - 2, y - 3, C.brassLight);
  fb.set(x - 3, y - 2, C.brassLight);
  // spokes step round by eighths
  const dirs: ReadonlyArray<readonly [number, number]> = [
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
  ];
  const d = dirs[mod(step, 4)] as readonly [number, number];
  fb.line(x - d[0] * 3, y - d[1] * 3, x + d[0] * 3, y + d[1] * 3, C.umber);
  fb.line(x + d[1] * 3, y - d[0] * 3, x - d[1] * 3, y + d[0] * 3, C.umber);
  fb.set(x, y, C.brassLight);
}

/* ---------- the deckhand ---------- */

const botLegend = { K: C.ink, b: C.brass, B: C.brassLight, s: C.sepia, d: C.seaDeep, y: C.mark, m: C.moss };

/**
 * Body facing left, 22 x 32: a diving-helmet head with dark glass and two
 * lamp-lit eyes, a moss status light on the antenna, a moss star on the chest.
 * Arms are drawn per pose. The near shoulder is at SHOULDER.
 */
const BOT_BODY = sprite(
  `
  ..........m...........
  .........KmK..........
  ..........K...........
  .......KKKKKKKK.......
  .....KKBBBbbbbbKK.....
  ....KBBBbbbbbbbbsK....
  ...KBBKKKKKbbbbbbsK...
  ...KBKdddddKbbbbbsK...
  ..KBKdddddddKbbbbbsK..
  ..KbKdydddydKbbbbbsK..
  ..KbKdydddydKbbbbbsK..
  ..KbKdddddddKbbbbbsK..
  ..KbbKdddddKbbbbbbsK..
  ...KbbKKKKKbbbbbbsK...
  ...KbbbbbbbbbbbbbsK...
  ....KsbbbbbbbbbssK....
  .....KKKKKKKKKKKK.....
  ......KbBbBbBbBK......
  .....KKKKKKKKKKKK.....
  ....KBBbbbbbbbbbsK....
  ...KBBbbbbmbbbbbbsK...
  ...KBbbbbmmmbbbbbsK...
  ...KBbbbbbmbbbbbbsK...
  ...KbbbbbbbbbbbbbsK...
  ....KbbbbbbbbbbbsK....
  .....KKKKKKKKKKKK.....
  ......KsK....KsK......
  ......KbK....KbK......
  .....KKbK....KbKK.....
  ...KKbbbK...KKbbbK....
  ...KBbbsK...KBbbsK....
  ...KKKKKK...KKKKKK....
`,
  botLegend,
);

const SHOULDER = { x: 5, y: 20 } as const;

function botOrigin(): { x: number; y: number } {
  return { x: BOT.x - 10, y: BOT.feet - BOT_BODY.h + 1 };
}

/** Shoulder (the arm nearest the viewer) in scene pixels. */
function shoulder(p: Pose): { x: number; y: number } {
  const o = botOrigin();
  const flip = p === 'check';
  return { x: o.x + (flip ? BOT_BODY.w - 1 - SHOULDER.x : SHOULDER.x), y: o.y + SHOULDER.y + (p === 'pull' ? 1 : 0) };
}

/** Where the hands are for a pose, in scene pixels. */
function hands(p: Pose): { x: number; y: number } {
  const s = shoulder(p);
  switch (p) {
    case 'reach':
      return { x: s.x - 6, y: s.y - 10 };
    case 'pull':
      return { x: s.x - 5, y: s.y - 2 };
    case 'point':
      return { x: s.x - 11, y: s.y + 2 };
    case 'check':
      return { x: s.x + 9, y: s.y - 9 };
    default:
      return { x: s.x - 2, y: s.y + 7 };
  }
}

function drawArm(fb: Raster, x0: number, y0: number, x1: number, y1: number): void {
  fb.line(x0, y0 + 1, x1, y1 + 1, C.ink);
  fb.line(x0 + 1, y0, x1 + 1, y1, C.ink);
  fb.line(x0, y0, x1, y1, C.brass);
  fb.rect(x1 - 1, y1 - 1, 3, 3, C.ink);
  fb.set(x1, y1, C.brassLight);
  fb.set(x1 + 1, y1, C.brass);
}

function drawBot(fb: Raster, f: number): void {
  const p = pose(f);
  const o = botOrigin();
  const flip = p === 'check';
  const bob = p === 'pull' ? 1 : 0;
  // shadow on the deck, cast to the right
  fb.hline(o.x + 4, o.x + 24, BOT.feet + 1, C.sepia);
  fb.hline(o.x + 7, o.x + 21, BOT.feet + 2, C.sepia);
  const s = shoulder(p);
  const h = hands(p);
  const hauling = p === 'reach' || p === 'pull';
  // the far arm sits behind the body; while hauling both hands share the line
  const farX = flip ? s.x - 9 : s.x + 9;
  if (hauling) drawArm(fb, farX, s.y, h.x + 2, h.y + 3);
  else drawArm(fb, farX, s.y, farX + (flip ? -1 : 1), s.y + 8);
  fb.blit(BOT_BODY, o.x, o.y + bob, flip);
  drawArm(fb, s.x, s.y, h.x, h.y);
}

/** The hauling part of the line: from the sheave to the hands (or the cleat), then slack to the coil. */
function drawHaulLine(fb: Raster, f: number): void {
  const p = pose(f);
  const h = hands(p);
  const holding = p === 'reach' || p === 'pull';
  if (holding) {
    fb.line(SHEAVE.x + SHEAVE.r, SHEAVE.y, h.x, h.y, C.inkMuted);
    fb.line(h.x, h.y, h.x + 3, h.y + 9, C.inkMuted);
    fb.line(h.x + 3, h.y + 9, 110, 133, C.inkMuted);
  } else {
    fb.line(SHEAVE.x + SHEAVE.r, SHEAVE.y, CLEAT.x, CLEAT.y, C.inkMuted);
    fb.line(CLEAT.x, CLEAT.y + 1, 112, 133, C.inkMuted);
  }
}

/* ---------- checklist ---------- */

function drawChecklist(fb: Raster, f: number): void {
  const x = MAST_X + 6;
  const y = 66;
  // nail and board
  fb.set(MAST_X + 5, y + 1, C.inkMuted);
  fb.rect(x, y, 20, 26, C.umber);
  fb.strokeRect(x, y, 20, 26, C.ink);
  fb.rect(x + 7, y - 1, 6, 3, C.brass);
  fb.hline(x + 7, x + 12, y - 1, C.brassLight);
  const flipping = f >= T.flipStart && f < T.flipStart + 4;
  // the sheet
  fb.rect(x + 2, y + 3, 16, 21, C.paperRaised);
  fb.vline(x + 17, y + 3, y + 23, C.paperSunken);
  fb.hline(x + 2, x + 17, y + 23, C.paperSunken);
  const ticks = f >= T.flipStart + 2 ? 0 : (f >= T.tick1 ? 1 : 0) + (f >= T.tick2 ? 1 : 0) + (f >= T.tick3 ? 1 : 0);
  for (let i = 0; i < 3; i++) {
    const ry = y + 6 + i * 6;
    fb.strokeRect(x + 4, ry, 4, 4, C.inkMuted);
    fb.hline(x + 10, x + 15 - (i % 2) * 2, ry + 1, C.inkMuted);
    fb.hline(x + 10, x + 13, ry + 3, C.paperSunken);
    if (i < ticks) {
      // a moss tick, slightly over the box
      fb.set(x + 4, ry + 1, C.moss);
      fb.set(x + 5, ry + 2, C.moss);
      fb.set(x + 6, ry + 1, C.moss);
      fb.set(x + 7, ry, C.moss);
      fb.set(x + 8, ry - 1, C.moss);
    }
  }
  if (flipping) {
    // the used sheet lifts from the clip and folds over the top
    const k = f - T.flipStart;
    const lift = [6, 12, 18, 21][k] ?? 0;
    fb.rect(x + 2, y + 3 + (21 - lift), 16, lift, C.umber);
    fb.rect(x + 2, y + 2 - Math.min(lift, 8), 16, Math.min(lift, 8) + 1, C.paperSunken);
    fb.hline(x + 2, x + 17, y + 2 - Math.min(lift, 8), C.inkMuted);
  }
}

/* ---------- scene ---------- */

/** Back to front: the sky and its clouds lag most, the sea and the far headland less, the ship and its work move with the page. */
const LAYERS: readonly SceneLayer[] = [
  {
    id: 'sky',
    depth: 0.12,
    draw(fb) {
      fb.blit(backdrop()[0] as Sprite, 0, 0);
    },
  },
  {
    id: 'sea',
    depth: 0.06,
    draw(fb, frame) {
      fb.blit(backdrop()[1] as Sprite, 0, 0);
      drawSwell(fb, frame);
    },
  },
  {
    id: 'deck',
    depth: 0,
    draw(fb, frame) {
      fb.blit(backdrop()[2] as Sprite, 0, 0);
      drawWork(fb, frame);
    },
  },
];

export const agent: Scene = {
  id: 'agent',
  width: W,
  height: H,
  frames: FRAMES,
  fps: 6,
  still: 46,
  alt: 'A small brass deckhand with a round porthole face works on deck: it opens a hatch, hauls a crate up on a pulley, and ticks a checklist pinned to the mast, beside a tidy map table.',
  layers: LAYERS,
  draw(fb, frame) {
    drawLayers(LAYERS, fb, mod(frame, FRAMES));
  },
};

/** Gentle swell on the far water. */
function drawSwell(fb: Raster, f: number): void {
  const tw = Math.floor(f / 6);
  for (let k = 0; k < 10; k++) {
    const x = Math.floor(hash(k, tw % 8, 64) * W);
    const y = HORIZON + 3 + Math.floor(hash(k, 3, 65) * 5);
    if (fb.get(x, y) === C.sea2 || fb.get(x, y) === C.sea3) fb.hline(x, x + 2, y, C.sea1);
  }
}

/** Everything on deck: the hatch, the crate on its line, the sheave, the checklist, the deckhand, the lantern. */
function drawWork(fb: Raster, f: number): void {
  drawHatch(fb, lidState(f));
  const top = crateTop(f);
  const hanging = f >= T.hoistEnd && f < T.lowerStart;
  const swing = hanging ? sway(f - T.hoistEnd, 12, 1) : 0;
  // the crate only shows above the front coaming
  fb.clip(0, 0, W, HATCH.front - 1);
  drawCrate(fb, top, swing);
  fb.unclip();
  if (top > HATCH.front - 18) {
    // the front coaming covers the bottom of the crate while it is in the hatch
    fb.rect(HATCH.x0, HATCH.front - 1, HATCH.x1 - HATCH.x0 + 1, 2, C.woodLight);
    fb.hline(HATCH.x0, HATCH.x1, HATCH.front + 1, C.umber);
  }
  const moving = (f >= T.hoistStart && f < T.hoistEnd) || (f >= T.lowerStart && f < T.lowerEnd);
  const spin = f < T.hoistEnd ? Math.max(0, f - T.hoistStart) : f >= T.lowerStart ? -(f - T.lowerStart) : 28;
  drawSheave(fb, moving ? spin : 0);
  drawHaulLine(fb, f);
  drawChecklist(fb, f);
  drawBot(fb, f);
  // the lantern's flame breathes a little
  if (mod(f, 12) < 6) fb.set(MAST_X + 8, 47, C.paperRaised);
}

