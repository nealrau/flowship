/**
 * Download: dawn at a wooden pier. The ship has arrived; a crate stamped with
 * a down-arrow comes down on the cargo line onto a waiting cart, which rolls
 * it ashore and comes back for the next one. The lighthouse beam steps round
 * and a lantern burns on the end post. The left side stays calm for the
 * download button.
 */
import { C } from '../palette.ts';
import { Raster, dither4, hash, layer } from '../raster.ts';
import type { Sprite } from '../raster.ts';
import { bands, roundRect } from '../kit.ts';
import { drawLayers, mod, once, splitSteps } from '../scene.ts';
import type { Scene, SceneLayer } from '../scene.ts';

const W = 320;
const H = 144;
const FRAMES = 120;
const HZ = 88;
/** Pier deck surface (top row). */
const DECK = 110;
/** Where the ship floats, behind the pier. */
const SHIP_WL = 104;
/** Where the pier's posts meet the water. */
const PIER_WL = 128;
const CALM = 128;

const SHIP = { bow: 164, stern: 280, rail: 86, mast: 238 } as const;
const DROP_X = 195;
const LIGHT = { x: 304, y: 68 } as const;

/* ---------- timeline ---------- */

const CRATE_H = 16;
const CART_TOP = DECK - 5;
const LAND_TOP = CART_TOP - CRATE_H;
const T = { land: 34, release: 38, rollOut: 44, gone: 84, back: 114 } as const;

function crateTop(f: number): number {
  if (f >= T.land) return LAND_TOP;
  return LAND_TOP - (T.land - f) * 3;
}

/** Cart's left x over the loop: waits, rolls ashore with the crate, comes back empty. */
function cartX(f: number): number {
  const home = DROP_X - 12;
  if (f < T.rollOut) return home;
  if (f < T.gone) return home + Math.round(((f - T.rollOut) * (W + 30 - home)) / (T.gone - T.rollOut));
  if (f < T.back) return W + 30 - Math.round(((f - T.gone) * (W + 30 - home)) / (T.back - T.gone));
  return home;
}

/* ---------- backdrop: built once, in the steps that become its depth layers ---------- */

function drawSky(fb: Raster): void {
  bands(
    fb,
    0,
    W,
    [
      { y: 0, c: C.paper },
      { y: 42, c: C.sky1, fade: 8 },
      { y: 58, c: C.sky2, fade: 7 },
      { y: 72, c: C.sky3, fade: 5 },
      { y: 81, c: C.glow, fade: 4 },
    ],
    HZ,
  );
}

function drawShore(fb: Raster): void {
  // a low rock with the lighthouse at the harbour mouth
  fb.polygon(
    [
      [288, HZ],
      [294, 85],
      [301, 83],
      [312, 82],
      [320, 81],
      [320, HZ],
    ],
    C.umber,
  );
  fb.hline(294, 320, 84, C.sepia);
  const lx = LIGHT.x;
  for (let y = 70; y <= 83; y++) {
    const hw = y < 76 ? 2 : 3;
    fb.hline(lx - hw, lx + hw - 1, y, C.paperRaised);
    fb.set(lx + hw - 1, y, C.paperSunken);
  }
  fb.hline(lx - 3, lx + 2, 76, C.slate);
  fb.hline(lx - 3, lx + 2, 69, C.ink);
  fb.rect(lx - 1, 65, 3, 4, C.mark);
  fb.vline(lx - 2, 65, 68, C.ink);
  fb.vline(lx + 2, 65, 68, C.ink);
  fb.hline(lx - 2, lx + 2, 64, C.umber);
  fb.set(lx, 63, C.umber);
}

function drawSea(fb: Raster): void {
  bands(
    fb,
    0,
    W,
    [
      { y: HZ, c: C.sea1 },
      { y: HZ + 3, c: C.sea2, fade: 5 },
      { y: 108, c: C.sea3, fade: 8 },
      { y: 128, c: C.sea4, fade: 8 },
    ],
    H,
    true,
  );
  for (let y = HZ + 2; y < H; y++) {
    const t = (y - HZ) / (H - HZ);
    const n = 3 + Math.floor(t * 8);
    for (let k = 0; k < n; k++) {
      const x = Math.floor(hash(k, y, 141) * W);
      const len = 1 + Math.floor(hash(k, y, 142) * (2 + t * 7));
      const under = fb.get(x, y);
      const light = hash(k, y, 143) < 0.5;
      const c =
        under === C.sea1 ? (light ? C.sky2 : C.sea2) : under === C.sea2 ? (light ? C.sea1 : C.sea3) : under === C.sea3 ? (light ? C.sea2 : C.sea4) : light ? C.sea3 : C.slate;
      fb.hline(x, x + len - 1, y, c);
    }
  }
}

/** The backdrop's steps as sprites: sky, shore, sea, ship, pier. */
const backdrop = once(() => splitSteps(W, H, C.paper, [drawSky, drawShore, drawSea, drawShip, drawPier]));

function drawShip(fb: Raster): void {
  const { bow, stern, rail, mast } = SHIP;
  // backstay, then mast
  fb.line(mast, 3, stern - 4, rail - 2, C.inkMuted);
  fb.rect(mast - 1, 2, 3, rail - 2, C.sepia);
  fb.vline(mast - 1, 2, rail - 1, C.woodLight);
  fb.vline(mast + 1, 2, rail - 1, C.umber);
  fb.set(mast, 1, C.ink);
  // the speech-bubble sail, set small and high now that she is in
  const bx = mast - 16;
  roundRect(fb, bx, 8, 33, 20, 4, C.paperRaised, C.ink);
  fb.polygon(
    [
      [bx + 6, 27],
      [bx + 12, 27],
      [bx + 4, 33],
    ],
    C.paperRaised,
  );
  fb.line(bx + 5, 27, bx + 3, 33, C.ink);
  fb.line(bx + 12, 27, bx + 4, 33, C.ink);
  fb.vline(bx + 31, 10, 25, C.paperSunken);
  const words: ReadonlyArray<ReadonlyArray<number>> = [
    [5, 3, 8, 5],
    [7, 4, 8],
    [4, 6],
  ];
  words.forEach((row, i) => {
    let x = bx + 5;
    for (const len of row) {
      fb.hline(x, x + len - 1, 13 + i * 4, C.sepia);
      x += len + 2;
    }
  });
  // hull floating behind the pier: flat sheer that lifts only toward the bow
  const sheer = (x: number): number => {
    const d = x - bow;
    const t = (24 - d) / 24;
    return d >= 24 ? rail : rail - Math.round(t * t * 4);
  };
  const hullPts: Array<[number, number]> = [[bow - 3, sheer(bow) - 1]];
  for (let x = bow; x <= stern; x += 4) hullPts.push([x, sheer(x)]);
  hullPts.push([stern + 3, rail - 1], [stern, SHIP_WL + 1], [bow + 8, SHIP_WL + 1], [bow + 1, SHIP_WL - 6]);
  fb.polygon(hullPts, C.sepia);
  fb.paint(bow - 4, rail - 8, stern - bow + 10, SHIP_WL - rail + 10, (x, y, c) => {
    if (c !== C.sepia) return -1;
    const flat = x >= bow + 22;
    const d = y - (flat ? rail : sheer(Math.max(bow, x)));
    if (d <= 1) return C.woodLight;
    if (!flat) return y > SHIP_WL - 5 ? C.umber : -1;
    if (d === 2) return C.paperSunken;
    if (d === 7 || d >= 12) return C.umber;
    return -1;
  });
  for (let x = bow - 3; x <= stern + 3; x++) fb.set(x, sheer(Math.max(bow, Math.min(stern, x))) - 1, C.ink);
  fb.line(bow - 3, sheer(bow) - 1, bow + 1, SHIP_WL - 6, C.ink);
  fb.line(bow + 1, SHIP_WL - 6, bow + 8, SHIP_WL + 1, C.ink);
  fb.line(stern + 3, rail - 1, stern, SHIP_WL + 1, C.ink);
  // round portholes along the hull
  for (let x = bow + 30; x < stern - 10; x += 22) {
    fb.fillCircle(x, rail + 9, 1, C.mark);
    fb.circle(x, rail + 9, 2, C.ink);
  }
  // waterline: a light line where she sits, and her shadow in the water
  fb.hline(bow + 8, stern, SHIP_WL + 2, C.sea1);
  fb.hline(bow + 10, stern - 2, SHIP_WL + 3, C.slate);
  fb.hline(bow + 14, stern - 6, SHIP_WL + 5, C.sea4);
  // a small deckhouse with a round window
  fb.rect(250, rail - 14, 22, 14, C.sepia);
  fb.strokeRect(249, rail - 15, 24, 15, C.ink);
  fb.hline(248, 274, rail - 16, C.umber);
  fb.hline(250, 271, rail - 14, C.woodLight);
  fb.fillCircle(259, rail - 8, 2, C.mark);
  fb.circle(259, rail - 8, 3, C.brass);
  fb.rect(265, rail - 11, 4, 11, C.umber);
  // cargo boom from low on the mast up over the pier, out of the top of the frame
  fb.line(mast - 2, rail - 8, DROP_X - 2, -6, C.woodLight);
  fb.line(mast - 1, rail - 8, DROP_X - 1, -6, C.sepia);
  fb.line(mast, rail - 8, DROP_X, -6, C.umber);
  fb.line(mast + 1, rail - 8, DROP_X + 1, -6, C.ink);
}

function drawPier(fb: Raster): void {
  const x0 = 146;
  // posts: dry wood above the water, a broken reflection below
  for (let x = x0 + 6; x < W; x += 24) {
    fb.rect(x, DECK + 8, 5, PIER_WL - DECK - 8, C.umber);
    fb.vline(x, DECK + 8, PIER_WL - 1, C.sepia);
    fb.vline(x + 4, DECK + 8, PIER_WL - 1, C.umberDark);
    fb.hline(x - 2, x + 6, PIER_WL, C.sea1);
    for (let y = PIER_WL + 1; y < H; y++) {
      if ((y - PIER_WL) % 3 === 0) continue;
      const jog = (y >> 1) % 2;
      fb.hline(x + jog, x + 3 + jog, y, y < PIER_WL + 8 ? C.umberDark : C.slate);
    }
  }
  // the pier's shadow on the water between the posts
  for (let y = DECK + 8; y < DECK + 12; y++) {
    for (let x = x0; x < W; x++) {
      const cur = fb.get(x, y);
      if (cur === C.sea2 || cur === C.sea3 || cur === C.sea1) fb.set(x, y, (x + y) % 2 === 0 ? C.sea4 : cur);
    }
  }
  fb.rect(x0, DECK + 13, W - x0, 2, C.umber);
  fb.hline(x0, W - 1, DECK + 15, C.umberDark);
  // deck surface: planks laid across the pier
  for (let y = DECK; y < DECK + 4; y++) {
    for (let x = x0; x < W; x++) {
      const seam = (x - x0) % 7 === 0;
      const board = hash(Math.floor((x - x0) / 7), 0, 151);
      fb.set(x, y, y === DECK ? (seam ? C.sepia : C.paperSunken) : seam ? C.umber : board < 0.3 ? C.sepia : C.woodLight);
    }
  }
  // fascia beam and its shadow
  fb.rect(x0, DECK + 4, W - x0, 3, C.sepia);
  fb.hline(x0, W - 1, DECK + 4, C.woodLight);
  fb.hline(x0, W - 1, DECK + 7, C.ink);
  fb.vline(x0, DECK, DECK + 6, C.ink);
  // bollard and the bow line
  fb.rect(158, DECK - 5, 5, 5, C.umberDark);
  fb.hline(157, 163, DECK - 6, C.umber);
  fb.line(163, DECK - 4, 166, SHIP_WL - 4, C.inkMuted);
  fb.line(166, SHIP_WL - 4, SHIP.bow - 1, SHIP.rail - 2, C.inkMuted);
  // the lantern post at the end of the pier
  fb.rect(149, 64, 4, DECK - 64, C.umber);
  fb.vline(149, 64, DECK - 1, C.sepia);
  fb.hline(148, 153, 63, C.ink);
}

/* ---------- moving parts ---------- */

const crate = once((): Sprite => {
  const l = layer(18, CRATE_H);
  l.rect(0, 0, 18, CRATE_H, C.woodLight);
  for (let y = 5; y < CRATE_H; y += 5) l.hline(1, 16, y, C.sepia);
  l.strokeRect(0, 0, 18, CRATE_H, C.ink);
  l.rect(1, 1, 2, CRATE_H - 2, C.sepia);
  l.rect(15, 1, 2, CRATE_H - 2, C.umber);
  l.hline(1, 16, 1, C.paperSunken);
  // stamped down-arrow onto a tray: the download mark
  const cx = 9;
  l.rect(cx - 1, 3, 2, 6, C.ink);
  l.hline(cx - 4, cx + 3, 8, C.ink);
  l.hline(cx - 3, cx + 2, 9, C.ink);
  l.hline(cx - 2, cx + 1, 10, C.ink);
  l.hline(cx - 1, cx, 11, C.ink);
  l.hline(cx - 5, cx + 4, 13, C.ink);
  return l.asSprite();
});

function drawLoad(fb: Raster, f: number): void {
  const top = crateTop(f);
  const cx = DROP_X - 9;
  if (f < T.release) {
    // line from the boom above, sling to the crate corners
    const ring = top - 6;
    fb.vline(DROP_X, 0, ring, C.inkMuted);
    fb.line(cx + 1, top, DROP_X, ring, C.inkMuted);
    fb.line(cx + 16, top, DROP_X, ring, C.inkMuted);
    fb.rect(DROP_X - 1, ring - 1, 3, 2, C.brass);
  } else {
    // the empty hook rides back up out of the frame
    const hy = LAND_TOP - 6 - (f - T.release) * 4;
    if (hy > -4) {
      fb.vline(DROP_X, 0, hy, C.inkMuted);
      fb.rect(DROP_X - 1, hy, 3, 2, C.brass);
      fb.set(DROP_X + 1, hy + 2, C.brass);
    }
  }
  if (f < T.rollOut) fb.blit(crate(), cx, top);
}

function drawCart(fb: Raster, f: number): void {
  const x = cartX(f);
  if (x > W + 2) return;
  const loaded = f >= T.land && f < T.gone;
  const rolling = (f >= T.rollOut && f < T.back);
  if (loaded) fb.blit(crate(), x + 3, LAND_TOP);
  // bed, handle and wheels
  fb.rect(x, CART_TOP, 24, 2, C.umber);
  fb.hline(x, x + 23, CART_TOP, C.woodLight);
  fb.hline(x, x + 23, CART_TOP + 2, C.ink);
  fb.line(x + 24, CART_TOP, x + 28, CART_TOP - 5, C.umber);
  fb.hline(x + 27, x + 29, CART_TOP - 6, C.umber);
  const spoke = rolling && mod(f, 4) < 2;
  for (const wx of [x + 5, x + 18]) {
    fb.fillCircle(wx, CART_TOP + 4, 2, C.ink);
    if (spoke) {
      fb.set(wx - 1, CART_TOP + 3, C.brass);
      fb.set(wx + 1, CART_TOP + 5, C.brass);
    } else {
      fb.set(wx, CART_TOP + 3, C.brass);
      fb.set(wx, CART_TOP + 5, C.brass);
    }
  }
}

/** The beam turns in eight steps; it reads long when side-on and flashes when it faces us. */
function drawBeam(fb: Raster, f: number): void {
  const step = mod(Math.floor(f / 3), 8);
  const { x, y } = LIGHT;
  const len = [96, 52, 0, 30, 60, 22, 0, 26][step] ?? 0;
  const dir = [-1, -1, 0, 1, 1, 1, 0, -1][step] ?? 0;
  const spread = [5, 9, 0, 9, 5, 3, 0, 3][step] ?? 0;
  if (step === 2) {
    // facing us: a short bright flare
    for (const [dx, dy] of [
      [-3, 0],
      [3, 0],
      [-2, 0],
      [2, 0],
      [0, -2],
      [0, 2],
      [-1, -1],
      [1, 1],
      [1, -1],
      [-1, 1],
    ] as const) {
      fb.set(x + dx, y + dy, Math.abs(dx) + Math.abs(dy) > 2 ? C.mark : C.paperRaised);
    }
    return;
  }
  if (len === 0) return;
  const faint = step >= 5;
  for (let i = 3; i < len; i++) {
    const half = 1 + Math.floor((i * spread) / len);
    const bx = x + dir * i;
    if (dir < 0 && bx < CALM + 24) break;
    for (let j = -half; j <= half; j++) {
      const py = y + j;
      const cur = fb.get(bx, py);
      if (cur !== C.paper && cur !== C.sky1 && cur !== C.sky2 && cur !== C.sky3 && cur !== C.glow) continue;
      const edge = Math.abs(j) >= half - 1;
      const fade = i > len * 0.7;
      const t = faint ? 0.25 : edge || fade ? 0.25 : 0.5;
      if (dither4(bx, py, t)) fb.set(bx, py, i < 8 && !edge ? C.paperRaised : C.mark);
    }
  }
}

function drawLantern(fb: Raster, f: number): void {
  const x = 151;
  const y = 55;
  fb.hline(x - 3, x + 3, y, C.ink);
  fb.hline(x - 2, x + 2, y - 1, C.brass);
  fb.set(x, y - 2, C.brass);
  fb.rect(x - 2, y + 1, 5, 6, C.mark);
  fb.vline(x - 3, y + 1, y + 6, C.ink);
  fb.vline(x + 3, y + 1, y + 6, C.ink);
  const flick = Math.floor(hash(Math.floor(f / 2), 3, 161) * 3);
  fb.set(x, y + 3 + (flick === 2 ? -1 : 0), C.paperRaised);
  if (flick === 1) fb.set(x + 1, y + 3, C.amber);
  fb.hline(x - 3, x + 3, y + 7, C.brass);
  fb.hline(x - 2, x + 2, y + 8, C.ink);
  // its light on the water below the pier
  for (let k = 0; k < 4; k++) {
    const yy = PIER_WL + 2 + k * 4;
    if (hash(k, Math.floor(f / 3) % 6, 162) < 0.7) fb.hline(x - 2 + (k % 2), x + 1 + (k % 2), yy, C.amber);
  }
}

/** Stars over the ship by dusk; invisible by day, never in the copy space. */
function drawDuskStars(fb: Raster, f: number): void {
  for (let i = 0; i < 16; i++) {
    const x = CALM + 30 + Math.floor(hash(i, 5, 171) * (W - CALM - 34));
    const y = 2 + Math.floor(hash(i, 6, 171) * 38);
    if (fb.get(x, y) !== C.paper) continue;
    if (mod(f + Math.floor(hash(i, 7, 171) * 24), 24) > 2) fb.set(x, y, C.paperRaised);
  }
}

function drawPennant(fb: Raster, f: number): void {
  const x = SHIP.mast + 1;
  const pose = mod(Math.floor(f / 4), 3);
  const shapes: ReadonlyArray<ReadonlyArray<readonly [number, number]>> = [
    [
      [1, 2],
      [2, 2],
      [3, 2],
      [1, 3],
      [2, 3],
    ],
    [
      [1, 2],
      [2, 2],
      [1, 3],
      [2, 3],
      [3, 3],
    ],
    [
      [1, 2],
      [2, 2],
      [3, 2],
      [4, 2],
      [1, 3],
    ],
  ];
  for (const [dx, dy] of shapes[pose] ?? []) fb.set(x + dx, dy, C.mark);
}

/**
 * Back to front. The sky lags most; the lighthouse rock with its turning beam
 * rides with the sea it stands in; the ship comes forward a step; the pier
 * and its cargo move with the page.
 */
const LAYERS: readonly SceneLayer[] = [
  {
    id: 'sky',
    depth: 0.15,
    draw(fb, frame) {
      fb.blit(backdrop()[0] as Sprite, 0, 0);
      drawDuskStars(fb, frame);
    },
  },
  {
    id: 'shore',
    depth: 0.06,
    draw(fb, frame) {
      fb.blit(backdrop()[1] as Sprite, 0, 0);
      drawBeam(fb, frame);
    },
  },
  {
    id: 'sea',
    depth: 0.06,
    draw(fb) {
      fb.blit(backdrop()[2] as Sprite, 0, 0);
    },
  },
  {
    id: 'ship',
    depth: 0.03,
    draw(fb, frame) {
      fb.blit(backdrop()[3] as Sprite, 0, 0);
      drawPennant(fb, frame);
    },
  },
  {
    id: 'pier',
    depth: 0,
    draw(fb, frame) {
      fb.blit(backdrop()[4] as Sprite, 0, 0);
      drawCart(fb, frame);
      drawLoad(fb, frame);
      drawLantern(fb, frame);
    },
  },
];

export const download: Scene = {
  id: 'download',
  width: W,
  height: H,
  frames: FRAMES,
  fps: 6,
  still: 24,
  alt: 'A ship with a speech-bubble sail has come in to a wooden pier. A crate stamped with a down-arrow is lowered onto a cart on the dock while a lighthouse beam turns and a lantern burns on the end post.',
  copySpace: { x: 0, y: 0, w: CALM, h: H },
  layers: LAYERS,
  draw(fb, frame) {
    drawLayers(LAYERS, fb, mod(frame, FRAMES));
  },
};
