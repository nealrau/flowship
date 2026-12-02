/**
 * Hero: open water at golden hour. A small sailboat whose sail is a speech
 * bubble drifts past a lighthouse headland. The upper left stays open sky for
 * the headline and the download button.
 */
import { C } from '../palette.ts';
import { CLEAR, Raster, dither4, hash, layer } from '../raster.ts';
import { bands, cloudSprite, drawGull, halo, outlineLayer, roundRect, streakSprite } from '../kit.ts';
import { drawLayers, mod, once, sway } from '../scene.ts';
import type { Scene, SceneLayer } from '../scene.ts';

const W = 384;
const H = 216;
/** First row of water. */
const HZ = 139;
const SUN = { x: 196, y: 133, r: 10 } as const;
/** 384 px of horizon drift at one step per 6 frames: 2304 frames, 6.4 minutes. */
const FRAMES = 2304;

const sky = once(() => {
  const fb = new Raster(W, H, C.paper);
  bands(
    fb,
    0,
    W,
    [
      { y: 0, c: C.paper },
      { y: 84, c: C.sky1, fade: 10 },
      { y: 102, c: C.sky2, fade: 8 },
      { y: 116, c: C.sky3, fade: 7 },
      { y: 128, c: C.glow, fade: 6 },
    ],
    HZ,
  );
  // The sun's corona is `glow` over the lower sky: a deeper orange by day,
  // a brighter ember at dusk. Both read as light around the sun.
  const lowSky = (cur: number): boolean => cur === C.sky3 || cur === C.sky2;
  halo(
    fb,
    SUN.x,
    SUN.y,
    [
      { r: 30, c: C.glow, t: 0.25 },
      { r: 24, c: C.glow, t: 0.5 },
      { r: 19, c: C.glow, t: 1 },
    ],
    lowSky,
  );
  halo(
    fb,
    SUN.x,
    SUN.y,
    [
      { r: SUN.r + 4, c: C.sun, t: 0.25 },
      { r: SUN.r + 2, c: C.sun, t: 0.5 },
    ],
    (cur) => cur === C.glow || cur === C.sky3,
  );
  fb.fillCircle(SUN.x, SUN.y, SUN.r, C.sun);
  return fb;
});

/** Light comes from the low sun: below and to the left of the clouds. */
const LIGHT = { lx: -0.55, ly: 0.83 };

const cloudA = once(() =>
  cloudSprite(
    140,
    48,
    [
      { x: 22, y: 37, r: 8 },
      { x: 38, y: 30, r: 12 },
      { x: 58, y: 22, r: 15 },
      { x: 82, y: 17, r: 14 },
      { x: 103, y: 24, r: 13 },
      { x: 124, y: 31, r: 12 },
      { x: 50, y: 37, r: 9, lobe: true },
      { x: 72, y: 34, r: 11, lobe: true },
      { x: 96, y: 37, r: 10, lobe: true },
      { x: 118, y: 39, r: 8 },
    ],
    { lit: C.cloudLit, mid: C.cloudMid, shade: C.cloudShade, ...LIGHT, base: 44, litWidth: 2, shadeWidth: 3 },
  ),
);

const cloudB = once(() =>
  cloudSprite(
    80,
    28,
    [
      { x: 12, y: 19, r: 6 },
      { x: 26, y: 14, r: 9 },
      { x: 44, y: 11, r: 10 },
      { x: 60, y: 16, r: 8 },
      { x: 70, y: 20, r: 5 },
      { x: 36, y: 19, r: 7, lobe: true },
      { x: 53, y: 20, r: 6 },
    ],
    { lit: C.cloudLit, mid: C.cloudMid, shade: C.cloudShade, ...LIGHT, base: 24, litWidth: 2, shadeWidth: 2 },
  ),
);

const streaks = once(() => [
  { s: streakSprite(58, 4, C.cloudShade, C.cloudMid, C.cloudLit), x: 194, y: 89, amp: 5, phase: 0.1 },
  { s: streakSprite(80, 4, C.cloudShade, C.cloudMid, C.cloudLit), x: 258, y: 96, amp: 7, phase: 0.6 },
  { s: streakSprite(40, 3, C.cloudShade, C.cloudMid, C.cloudLit), x: 330, y: 85, amp: 4, phase: 0.35 },
]);

/**
 * Stars painted with paperRaised over the paper sky: by day the two are a
 * hair apart and the stars vanish; at dusk they come out and blink off now
 * and then. Kept out of the copy space.
 */
function drawDuskStars(fb: Raster, frame: number): void {
  for (let i = 0; i < 26; i++) {
    const x = 186 + Math.floor(hash(i, 3, 1) * (W - 190));
    const y = 3 + Math.floor(hash(i, 3, 2) * 74);
    if (fb.get(x, y) !== C.paper) continue;
    const period = 24 + 12 * Math.floor(hash(i, 3, 3) * 3);
    if (mod(frame + Math.floor(hash(i, 3, 4) * period), period) > 2) fb.set(x, y, C.paperRaised);
  }
}

/** Thin far strips along the horizon, wrapping across the full width. */
const horizonStrips = once(() => {
  const l = layer(W, 14);
  const specs: Array<[number, number, number]> = [
    [10, 2, 70],
    [120, 6, 44],
    [176, 9, 58],
    [262, 4, 36],
    [300, 11, 80],
    [60, 12, 40],
    [214, 1, 30],
  ];
  for (const [x, y, w] of specs) {
    for (let i = 0; i < w; i++) {
      const xx = (x + i) % W;
      const edge = i < 2 || i >= w - 2;
      if (edge && (i + y) % 2 === 0) continue;
      l.set(xx, y, C.cloudShade);
      if (!edge && i > 4 && i < w - 5 && hash(i, x, 7) < 0.55) l.set(xx, y - 1, C.cloudMid);
    }
  }
  return l.asSprite();
});

/** Far headland, right headland, lighthouse, cottage and the base sea. */
/** The sea's stepped bands, below the horizon. */
const seaBase = once(() => {
  const l = layer(W, H);
  drawSea(l);
  return l.asSprite();
});

/** Far hills, the headland, the lighthouse and the keeper's cottage. */
const headland = once(() => {
  const l = layer(W, H);
  // far hazy hills on the left horizon: the farther ridge paler
  l.polygon(
    [
      [0, 128],
      [14, 126],
      [30, 124],
      [46, 125],
      [62, 128],
      [82, 131],
      [104, 134],
      [132, 137],
      [162, HZ],
      [0, HZ],
    ],
    C.cloudShade,
  );
  l.polygon(
    [
      [0, 134],
      [22, 132],
      [44, 131],
      [70, 133],
      [96, 136],
      [118, HZ],
      [0, HZ],
    ],
    C.haze,
  );
  drawHeadland(l);
  drawLighthouse(l, 352, 105);
  drawCottage(l, 364, 105);
  return l.asSprite();
});

function drawSea(l: Raster): void {
  bands(
    l,
    0,
    W,
    [
      { y: HZ, c: C.sea1 },
      { y: HZ + 4, c: C.sea2, fade: 8 },
      { y: 160, c: C.sea3, fade: 10 },
      { y: 192, c: C.sea4, fade: 10 },
      { y: 210, c: C.slate, fade: 4 },
    ],
    H,
    true,
  );
}

function drawHeadland(l: Raster): void {
  const top: Array<[number, number]> = [
    [290, HZ],
    [297, 135],
    [304, 131],
    [311, 127],
    [317, 122],
    [322, 116],
    [326, 111],
    [331, 108],
    [338, 106],
    [350, 105],
    [366, 105],
    [384, 104],
  ];
  const edge = (x: number): number => {
    for (let i = 0; i + 1 < top.length; i++) {
      const a = top[i] as [number, number];
      const b = top[i + 1] as [number, number];
      if (x >= a[0] && x <= b[0]) return Math.round(a[1] + ((b[1] - a[1]) * (x - a[0])) / Math.max(1, b[0] - a[0]));
    }
    return HZ;
  };
  l.polygon([...top, [384, HZ]], C.umber);
  l.paint(286, 100, 98, HZ - 100, (x, y, c) => {
    if (c !== C.umber) return -1;
    const d = y - edge(x);
    // turf: deep on the sunlit slope, a ragged cap along the clifftop
    const slope = x < 334;
    const turf = slope ? 7 + Math.floor(hash(x >> 1, 1, 51) * 3) : 3 + Math.floor(hash(x >> 1, 2, 51) * 3);
    if (d < turf) {
      if (d === 0) return slope ? C.mossLight : C.moss;
      if (d === 1 && slope) return C.mossLight;
      if (d === turf - 1) return C.mossDark;
      return slope && hash(x, y, 52) < 0.25 ? C.mossLight : C.moss;
    }
    // rock face: broken horizontal strata, lit where it turns toward the sun
    const band = (y + (x >> 4)) % 5;
    const lit = x < 336 + ((y * 3) % 7);
    if (band === 0 && hash(x >> 2, y, 53) < 0.75) return C.umberDark;
    if (band === 1 && lit) return C.woodLight;
    if (lit) return C.sepia;
    return hash(x >> 3, y >> 1, 54) < 0.3 ? C.sepia : C.umber;
  });
  // rocks at the waterline, lit on top
  const rocks: Array<[number, number, number]> = [
    [294, 137, 3],
    [303, 137, 2],
    [313, 137, 4],
    [328, 137, 3],
    [346, 138, 2],
    [372, 137, 3],
  ];
  for (const [x, y, r] of rocks) {
    l.fillEllipse(x, y, r + 1, Math.max(1, r - 1), C.umberDark);
    l.hline(x - r + 1, x, y - Math.max(1, r - 1), C.sepia);
  }
}

function drawLighthouse(l: Raster, cx: number, base: number): void {
  const top = base - 24;
  for (let j = 0; j <= 24; j++) {
    const hw = 3 + Math.round((j * 2) / 24);
    const y = top + j;
    const x0 = cx - hw;
    const x1 = cx + hw - 1;
    l.hline(x0, x1, y, C.paperRaised);
    l.hline(x1 - 1, x1, y, C.paperSunken);
    l.set(x0 - 1, y, C.inkMuted);
    l.set(x1 + 1, y, C.inkMuted);
    if ((j >= 7 && j <= 9) || (j >= 16 && j <= 18)) {
      l.hline(x0, x1, y, C.slate);
      l.set(x0, y, C.sea4);
    }
  }
  // door
  l.rect(cx - 1, base - 3, 2, 3, C.umber);
  // gallery and lantern room
  l.hline(cx - 5, cx + 4, top - 1, C.ink);
  l.set(cx - 5, top - 2, C.inkMuted);
  l.set(cx + 4, top - 2, C.inkMuted);
  l.rect(cx - 2, top - 6, 4, 5, C.mark);
  l.vline(cx - 3, top - 6, top - 2, C.ink);
  l.vline(cx + 2, top - 6, top - 2, C.ink);
  l.vline(cx, top - 6, top - 2, C.amber);
  // roof
  l.hline(cx - 4, cx + 3, top - 7, C.umber);
  l.hline(cx - 3, cx + 2, top - 8, C.umber);
  l.hline(cx - 1, cx, top - 9, C.umber);
  l.set(cx - 1, top - 10, C.inkMuted);
}

function drawCottage(l: Raster, x: number, base: number): void {
  // keeper's cottage beside the light
  l.rect(x, base - 6, 12, 6, C.paperSunken);
  l.rect(x, base - 6, 7, 6, C.paperRaised);
  l.polygon(
    [
      [x - 1, base - 6],
      [x + 6, base - 11],
      [x + 13, base - 6],
    ],
    C.umber,
  );
  l.hline(x - 1, x + 12, base - 6, C.umberDark);
  l.rect(x + 2, base - 4, 2, 2, C.mark);
  l.rect(x + 8, base - 4, 2, 3, C.umber);
}

/* ---------- the boat ---------- */

/** Boat sprite: hull, speech-bubble sail, mast and pennant. Water line at row `BOAT_WL`. */
const BOAT_W = 50;
const BOAT_H = 52;
const BOAT_WL = 47;
const BUBBLE = { x: 7, y: 12, w: 36, h: 22 } as const;
const MAST_X = 26;

/** Deck (sheer) line of the hull: low amidships, rising to the bow on the right. */
function deck(i: number): number {
  const sq = (v: number): number => v * v;
  if (i < 16) return 41 - Math.round(sq((16 - i) / 16) * 1.4);
  return 41 - Math.round(sq((i - 16) / 28) * 4);
}

const boatBase = once(() => {
  const l = layer(BOAT_W, BOAT_H);
  const pts: Array<[number, number]> = [];
  for (let i = 2; i <= 46; i += 2) pts.push([i, deck(i)]);
  pts.push([47, deck(46) - 1], [46, 43], [44, 46], [41, 49], [6, 49], [3, 45]);
  l.polygon(pts, C.sepia);
  // planks: light strake under the rail, dark below the waist
  l.paint(0, 0, BOAT_W, BOAT_H, (x, y, c) => {
    if (c !== C.sepia) return -1;
    const d = y - deck(x);
    if (d <= 1) return C.woodLight;
    if (d === 3) return C.umber;
    if (d >= 6) return C.umber;
    return -1;
  });
  outlineLayer(l, C.ink);
  // rub rail highlight
  for (let x = 4; x <= 44; x++) {
    const y = deck(x) + 2;
    if (l.get(x, y) === C.sepia || l.get(x, y) === C.woodLight) l.set(x, y, C.paperSunken);
  }
  // standing rigging, behind the sail: forestay to the bow, backstay to the stern
  l.line(MAST_X, 2, 46, deck(46) - 2, C.inkMuted);
  l.line(MAST_X, 2, 4, deck(4) - 1, C.inkMuted);
  // mast: above the sail, and a short stub from the sail to the deck
  l.vline(MAST_X, 1, deck(MAST_X) - 1, C.umber);
  l.set(MAST_X, 0, C.ink);
  // the sail: a speech bubble
  const b = BUBBLE;
  roundRect(l, b.x, b.y, b.w, b.h, 4, C.paperRaised, C.ink);
  // the bubble's tail sweeps down and back to the deck, like a sheet
  const tailTop = b.y + b.h - 1;
  const tipX = b.x + 4;
  const tipY = deck(tipX) - 1;
  l.polygon(
    [
      [b.x + 8, tailTop],
      [b.x + 15, tailTop],
      [tipX, tipY + 1],
    ],
    C.paperRaised,
  );
  l.line(b.x + 7, tailTop, tipX, tipY, C.ink);
  l.line(b.x + 15, tailTop, tipX + 1, tipY, C.ink);
  // billow: shade the leech (trailing edge) and the foot
  l.paint(b.x + 1, b.y + 1, b.w - 2, b.h - 2, (x, y, c) => {
    if (c !== C.paperRaised) return -1;
    if (l.get(x + 1, y) === C.ink || l.get(x + 2, y) === C.ink) return C.paperSunken;
    if (l.get(x, y + 1) === C.ink && dither4(x, y, 0.5)) return C.paperSunken;
    return -1;
  });
  // words in the bubble: dried-ink dashes
  WORDS.forEach((words, row) => {
    let x = b.x + 5;
    const y = b.y + 6 + row * 4;
    for (const len of words) {
      l.hline(x, x + len - 1, y, C.sepia);
      x += len + 2;
    }
  });
  return l;
});

const WORDS: readonly (readonly number[])[] = [
  [6, 3, 8, 5],
  [4, 9, 6],
  [7, 4],
];
const CARET = { x: BUBBLE.x + 5 + 7 + 2 + 4 + 2, y: BUBBLE.y + 14 };

/** Pennant poses at the masthead. */
function drawPennant(fb: Raster, x: number, y: number, frame: number): void {
  const pose = Math.floor(mod(frame, 12) / 4);
  const shapes = [
    [[1, 0], [2, 0], [3, 0], [1, 1], [2, 1]],
    [[1, 0], [2, 0], [1, 1], [2, 1], [3, 1]],
    [[1, 0], [2, 0], [3, 0], [4, 0], [1, 1], [2, 1]],
  ];
  for (const [dx, dy] of shapes[pose] ?? []) fb.set(x + (dx as number), y + (dy as number), C.mark);
}

function drawBoat(fb: Raster, x: number, wl: number, frame: number): void {
  const bob = mod(frame, 16) < 8 ? 0 : 1;
  const top = wl - BOAT_WL + bob;
  const s = boatBase();
  // reflection first, under the boat
  drawReflection(fb, s, x, wl, top, frame);
  fb.clip(0, 0, W, wl + 1);
  fb.blit(s.asSprite(), x, top);
  drawPennant(fb, x + MAST_X, top + 1, frame);
  // caret blinking after the last word
  if (mod(frame, 12) < 6) fb.vline(x + CARET.x, top + CARET.y - 1, top + CARET.y + 1, C.sepia);
  fb.unclip();
  // foam where the hull meets the water, brightest at the bow
  const ft = Math.floor(frame / 4) % 6;
  for (let i = 3; i <= 46; i++) {
    if (hash(i, ft, 11) < 0.6) fb.set(x + i, wl + 1, i > 40 ? C.paperSunken : C.sea1);
  }
  fb.set(x + 47, wl, C.paperSunken);
  fb.set(x + 48, wl + 1, C.sea1);
  // a short wake trailing to the left
  const wt = Math.floor(frame / 3) % 4;
  for (let k = 0; k < 4; k++) {
    const len = 4 - k;
    const wx = x - 3 - k * 7 - wt;
    fb.hline(wx - len, wx, wl + 1 + (k > 1 ? 1 : 0), k < 2 ? C.sea1 : C.sea2);
  }
}

const REFLECT: Readonly<Record<number, number>> = {
  [C.paperRaised]: C.sea2,
  [C.paperSunken]: C.sea2,
  [C.ink]: C.slate,
  [C.sepia]: C.slate,
  [C.umber]: C.seaDeep,
  [C.woodLight]: C.sea3,
};

function drawReflection(fb: Raster, s: Raster, x: number, wl: number, top: number, frame: number): void {
  const tick = Math.floor(frame / 3) % 8;
  for (let r = 2; r < 26; r++) {
    if (r % 2 === 1 && r > 6) continue;
    const srcY = wl - top - r + 1;
    if (srcY < 0 || srcY >= s.height) continue;
    const jitter = Math.round((hash(r, tick, 5) - 0.5) * 2.4);
    for (let i = 0; i < s.width; i++) {
      const c = s.get(i, srcY);
      if (c === CLEAR || c < 0) continue;
      const m = REFLECT[c];
      if (m === undefined) continue;
      if (r > 12 && hash(i >> 1, r, tick) < 0.35) continue;
      fb.set(x + i + jitter, wl + r, m);
    }
  }
}

/* ---------- water life ---------- */

function drawWaterTexture(fb: Raster, frame: number): void {
  for (let y = HZ + 2; y < H; y++) {
    const t = (y - HZ) / (H - HZ);
    const n = 4 + Math.floor(t * 12);
    const shift = sway(frame, 96, 1, y * 0.137);
    for (let k = 0; k < n; k++) {
      const x0 = Math.floor(hash(k, y, 21) * W) + shift;
      const len = 1 + Math.floor(hash(k, y, 22) * (2 + t * 9));
      const under = fb.get(x0, y);
      const light = hash(k, y, 23) < 0.55;
      const c = waveColor(under, light);
      if (c < 0) continue;
      fb.hline(x0, x0 + len - 1, y, c);
    }
  }
}

function waveColor(under: number, light: boolean): number {
  switch (under) {
    case C.sea1:
      return light ? C.sky2 : C.sea2;
    case C.sea2:
      return light ? C.sea1 : C.sea3;
    case C.sea3:
      return light ? C.sea2 : C.sea4;
    case C.sea4:
      return light ? C.sea3 : C.slate;
    case C.slate:
      return light ? C.sea4 : C.seaDeep;
    default:
      return -1;
  }
}

/** The sun's path on the water: dashes that shimmer in pixel steps. */
function drawGlitter(fb: Raster, frame: number): void {
  const tick = mod(Math.floor(frame / 2), 48);
  for (let y = HZ + 1; y < H; y += 2) {
    const t = (y - HZ) / (H - HZ);
    const hw = 5 + t * 30;
    const n = 3 + Math.floor(t * 7);
    for (let k = 0; k < n; k++) {
      const u = hash(k, y, 31) * 2 - 1;
      const x = Math.round(SUN.x + u * hw);
      const near = 1 - Math.abs(u);
      if (hash(k, y, tick) > 0.25 + near * 0.6) continue;
      const len = 1 + Math.floor(hash(k, y, 33) * (1 + t * 5) * (0.5 + near));
      const c = near > 0.55 ? C.sun : near > 0.2 ? C.sky2 : C.sea1;
      fb.hline(x - (len >> 1), x + (len >> 1), y, c);
    }
  }
}

function drawLighthouseLight(fb: Raster, frame: number): void {
  const cx = 352;
  const y = 105 - 24 - 4;
  // a slow flash every 4 seconds
  const f = mod(frame, 24);
  if (f < 3) {
    fb.set(cx - 4, y, C.sun);
    fb.set(cx + 3, y, C.sun);
    if (f === 1) {
      fb.set(cx - 5, y, C.mark);
      fb.set(cx + 4, y, C.mark);
    }
  }
}

function drawRockFoam(fb: Raster, frame: number): void {
  const tick = Math.floor(frame / 4) % 6;
  for (let x = 290; x < W; x++) {
    const r = hash(x, tick, 41);
    if (r < 0.45) fb.set(x, HZ, r < 0.05 ? C.paperSunken : C.sea1);
    if (hash(x, tick, 42) < 0.15) fb.set(x, HZ + 1, C.sea1);
  }
}

/**
 * Back to front. Far layers lag the scroll more; the clouds also part
 * sideways as the page scrolls and lean a little toward the pointer.
 */
const LAYERS: readonly SceneLayer[] = [
  {
    id: 'sky',
    depth: 0.15,
    draw(fb, frame) {
      fb.copyFrom(sky());
      drawDuskStars(fb, frame);
    },
  },
  {
    id: 'farClouds',
    depth: 0.12,
    disperse: 10,
    splitX: SUN.x,
    lean: 1,
    draw(fb, frame) {
      // far strips drift right one pixel every 6 frames and wrap
      fb.blitWrapX(horizonStrips(), Math.floor(frame / 6), 124);
    },
  },
  {
    id: 'clouds',
    depth: 0.09,
    disperse: 24,
    splitX: 173,
    lean: 2,
    draw(fb, frame) {
      // big clouds breathe slowly in pixel steps
      fb.blit(cloudA(), 252 + sway(frame, FRAMES, 5, 0.2), 12 + sway(frame, FRAMES / 2, 1, 0.5));
      for (const st of streaks()) fb.blit(st.s, st.x + sway(frame, FRAMES / 3, st.amp, st.phase), st.y);
      fb.blit(cloudB(), 214 + sway(frame, FRAMES, 8, 0.7), 50);
    },
  },
  {
    id: 'seaBase',
    depth: 0.04,
    draw(fb) {
      fb.blit(seaBase(), 0, 0);
    },
  },
  {
    id: 'headland',
    depth: 0.05,
    draw(fb, frame) {
      fb.blit(headland(), 0, 0);
      drawRockFoam(fb, frame);
      drawLighthouseLight(fb, frame);
    },
  },
  {
    id: 'sea',
    depth: 0.04,
    draw(fb, frame) {
      drawWaterTexture(fb, frame);
      drawGlitter(fb, frame);
    },
  },
  {
    id: 'boat',
    depth: 0,
    draw(fb, frame) {
      drawBoat(fb, 236, 182, frame);
    },
  },
  {
    id: 'gulls',
    depth: 0.07,
    lean: 1,
    draw(fb, frame) {
      // gulls cross in front of the clouds so they read in both palettes
      drawGull(fb, 266 + sway(frame, 288, 3, 0), 61 + sway(frame, 144, 1, 0.3), frame, 0, true, C.ink);
      drawGull(fb, 318 + sway(frame, 384, 4, 0.4), 47 + sway(frame, 192, 1, 0.1), frame, 9, false, C.ink);
      drawGull(fb, 292 + sway(frame, 576, 5, 0.8), 30 + sway(frame, 96, 1, 0.6), frame, 17, false, C.inkMuted);
    },
  },
];

export const hero: Scene = {
  id: 'hero',
  width: W,
  height: H,
  frames: FRAMES,
  fps: 6,
  still: 0,
  alt: 'A small sailboat whose sail is a speech bubble drifts on a calm sea as the sun goes down, past a lighthouse on a green headland, with gulls overhead.',
  copySpace: { x: 0, y: 0, w: 173, h: 108 },
  layers: LAYERS,
  draw(fb, frame) {
    drawLayers(LAYERS, fb, mod(frame, FRAMES));
  },
};
