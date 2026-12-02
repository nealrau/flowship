/**
 * Local: a small cottage on a hill at night, where everything happens
 * inside. One window shows a voice ripple, one a page filling with lines,
 * one a little gear turning. No wires, no aerial, no smoke: nothing leaves
 * the house.
 */
import { C } from '../palette.ts';
import { Raster, dither4, hash } from '../raster.ts';
import type { Sprite } from '../raster.ts';
import { arc } from '../kit.ts';
import { drawLayers, mod, once, splitSteps } from '../scene.ts';
import type { Scene, SceneLayer } from '../scene.ts';

const W = 256;
const H = 128;
const FRAMES = 48;

const HOUSE = { x: 92, w: 76, wall: 70, base: 104 } as const;
const ROOF_PEAK = 38;
const WINDOWS = [
  { x: 100, y: 78, kind: 'voice' },
  { x: 146, y: 78, kind: 'page' },
  { x: 123, y: 50, kind: 'gear' },
] as const;
const WIN_W = 15;
const WIN_H = 13;

/** Ground height at x: two soft hills with the cottage on the higher one. */
function ground(x: number): number {
  const a = (x - 128) / 150;
  const b = (x - 236) / 60;
  return Math.round(Math.min(98 + a * a * 40, 112 + b * b * 10));
}

function drawSky(fb: Raster): void {
  // night sky: flat, with one stepped band low down
  fb.paint(0, 0, W, H, (x, y) => {
    if (y < 70) return C.seaDeep;
    if (y < 82) return dither4(x, y, (y - 70) / 16) ? C.slate : C.seaDeep;
    return C.slate;
  });
  // a crescent moon, high and clear of the hills
  fb.fillCircle(212, 22, 6, C.paperRaised);
  fb.fillCircle(215, 20, 5, C.seaDeep);
  fb.set(207, 24, C.paperSunken);
}

function drawHills(fb: Raster): void {
  // far hills
  fb.paint(0, 80, W, H - 80, (x, y) => {
    const u = (x - 40) / 90;
    const far = 92 + Math.round(u * u * 3) - (x > 180 ? Math.round((x - 180) / 10) : 0);
    return y >= Math.min(far, 104) ? C.sea4 : -1;
  });
}

function drawLand(fb: Raster): void {
  // the near hill
  fb.paint(0, 70, W, H - 70, (x, y) => {
    const g = ground(x);
    if (y < g) return -1;
    if (y === g) return C.moss;
    if (y === g + 1) return hash(x, 1, 201) < 0.5 ? C.moss : C.mossDark;
    return hash(x >> 1, y >> 1, 202) < 0.08 ? C.moss : C.mossDark;
  });
  drawHouse(fb);
  drawGarden(fb);
}

/** The still picture in the steps that become its depth layers: sky, far hills, land. */
const backdrop = once(() => splitSteps(W, H, C.seaDeep, [drawSky, drawHills, drawLand]));

function drawHouse(fb: Raster): void {
  const { x, w, wall, base } = HOUSE;
  // light pooling on the grass under the windows
  for (const win of WINDOWS) {
    if (win.y > 70) {
      fb.paint(win.x - 6, base, WIN_W + 12, 12, (px, py, cur) => {
        if (cur !== C.mossDark && cur !== C.moss) return -1;
        const row = py - base;
        const inside = Math.abs(px - (win.x + WIN_W / 2)) < WIN_W / 2 - 3 + row * 0.8;
        if (!inside || row > 4) return -1;
        return dither4(px, py, row < 2 ? 0.25 : 0.12) ? C.amber : -1;
      });
    }
  }
  // walls: timber boards
  fb.paint(x, wall, w, base - wall, (px, py) => {
    if ((px - x) % 6 === 0) return C.umber;
    return hash(px, py >> 2, 211) < 0.06 ? C.umber : C.sepia;
  });
  fb.vline(x, wall, base - 1, C.ink);
  fb.vline(x + w - 1, wall, base - 1, C.ink);
  fb.hline(x, x + w - 1, base, C.ink);
  // gable wall above the eaves, holding the attic window
  fb.polygon(
    [
      [x + 10, wall],
      [x + w / 2, ROOF_PEAK + 6],
      [x + w - 10, wall],
    ],
    C.sepia,
  );
  // roof: two slopes of shingles, moonlit along the ridge
  const peakX = x + w / 2;
  for (const side of [-1, 1]) {
    const pts: Array<[number, number]> = [
      [peakX, ROOF_PEAK - 2],
      [peakX + side * (w / 2 + 6), wall + 2],
      [peakX + side * (w / 2 - 2), wall + 2],
      [peakX, ROOF_PEAK + 7],
    ];
    fb.polygon(pts, C.umberDark);
  }
  fb.paint(x - 6, ROOF_PEAK - 2, w + 12, wall - ROOF_PEAK + 5, (px, py, cur) => {
    if (cur !== C.umberDark) return -1;
    if ((py - ROOF_PEAK) % 4 === 0) return C.ink;
    if ((px + (Math.floor((py - ROOF_PEAK) / 4) % 2) * 3) % 6 === 0) return C.ink;
    return -1;
  });
  fb.line(peakX, ROOF_PEAK - 2, peakX - w / 2 - 6, wall + 2, C.slate);
  fb.line(peakX, ROOF_PEAK - 3, peakX - w / 2 - 6, wall + 1, C.ink);
  fb.line(peakX, ROOF_PEAK - 3, peakX + w / 2 + 6, wall + 1, C.ink);
  fb.hline(x - 6, x + w + 5, wall + 2, C.ink);
  fb.hline(x - 5, x + w + 4, wall + 3, C.umber);
  // chimney: brick, cold, nothing rising from it
  fb.rect(x + w - 22, ROOF_PEAK + 2, 8, 14, C.umber);
  fb.strokeRect(x + w - 23, ROOF_PEAK + 1, 10, 15, C.ink);
  fb.hline(x + w - 24, x + w - 12, ROOF_PEAK, C.ink);
  fb.hline(x + w - 22, x + w - 15, ROOF_PEAK + 6, C.umberDark);
  fb.hline(x + w - 22, x + w - 15, ROOF_PEAK + 10, C.umberDark);
  // door with a lit fanlight
  const dx = x + w / 2 - 5;
  fb.rect(dx, base - 18, 10, 18, C.umber);
  fb.strokeRect(dx - 1, base - 19, 12, 19, C.ink);
  fb.vline(dx + 5, base - 15, base - 1, C.umberDark);
  fb.rect(dx + 2, base - 17, 6, 2, C.mark);
  fb.set(dx + 8, base - 9, C.brassLight);
  // step
  fb.rect(dx - 2, base + 1, 14, 2, C.paperSunken);
  fb.hline(dx - 2, dx + 11, base + 3, C.inkMuted);
  // window frames, lit from within
  for (const win of WINDOWS) {
    fb.strokeRect(win.x - 1, win.y - 1, WIN_W + 2, WIN_H + 2, C.ink);
    // a sill catching the light
    fb.hline(win.x - 2, win.x + WIN_W + 1, win.y + WIN_H + 1, C.woodLight);
    fb.hline(win.x - 2, win.x + WIN_W + 1, win.y + WIN_H + 2, C.umber);
  }
}

function drawGarden(fb: Raster): void {
  // a round bush beside the door and a small tree on the left
  const bush = (bx: number, by: number, r: number): void => {
    fb.fillCircle(bx, by, r + 1, C.ink);
    fb.fillCircle(bx, by, r, C.mossDark);
    fb.fillCircle(bx - 1, by - 1, r - 2, C.moss);
    fb.set(bx - 2, by - 3, C.mossLight);
  };
  bush(84, HOUSE.base - 3, 6);
  bush(176, HOUSE.base - 2, 5);
  // tree
  fb.rect(52, 74, 3, ground(53) - 74, C.umber);
  fb.vline(52, 74, ground(53) - 1, C.sepia);
  fb.fillCircle(53, 64, 13, C.ink);
  fb.fillCircle(53, 64, 12, C.mossDark);
  fb.fillCircle(50, 60, 8, C.moss);
  fb.fillCircle(46, 57, 3, C.mossLight);
  fb.fillCircle(60, 70, 5, C.moss);
  // stepping stones that stop at the gate of the garden
  const stones: ReadonlyArray<readonly [number, number]> = [
    [126, 108],
    [130, 112],
    [125, 116],
  ];
  for (const [sx, sy] of stones) {
    fb.fillEllipse(sx, sy, 3, 1, C.paperSunken);
    fb.hline(sx - 2, sx + 2, sy + 1, C.inkMuted);
  }
}

/* ---------- the life inside ---------- */

function drawWindowInterior(fb: Raster, win: (typeof WINDOWS)[number], f: number): void {
  const { x, y } = win;
  // warm light: amber at the edges, mark in the middle
  fb.paint(x, y, WIN_W, WIN_H, (px, py) => {
    const dx = (px - (x + WIN_W / 2 - 0.5)) / (WIN_W / 2);
    const dy = (py - (y + WIN_H / 2 - 0.5)) / (WIN_H / 2);
    const d = dx * dx + dy * dy;
    if (d < 0.45) return C.mark;
    if (d < 0.8) return dither4(px, py, 0.5) ? C.mark : C.amber;
    return C.amber;
  });
  const cx = x + 7;
  const cy = y + 6;
  if (win.kind === 'voice') {
    // a small speaker's dot and ripples stepping outward
    fb.rect(x + 2, cy - 1, 2, 3, C.umber);
    const phase = mod(f, 8);
    for (let k = 0; k < 3; k++) {
      const r = 2 + k * 3 + (phase >> 2);
      if (r <= 10) arc(fb, x + 3, cy, r, 1, 0, 0.55, C.umber);
    }
  } else if (win.kind === 'page') {
    // a page that fills line by line, then starts again
    fb.rect(x + 3, y + 2, 9, 10, C.paperRaised);
    fb.vline(x + 12, y + 3, y + 11, C.paperSunken);
    fb.hline(x + 4, x + 12, y + 12, C.paperSunken);
    const lines = Math.min(4, Math.floor(mod(f, 24) / 4));
    for (let k = 0; k < lines; k++) fb.hline(x + 4, x + (k === 3 ? 8 : 10), y + 4 + k * 2, C.sepia);
  } else {
    // a little gear turning in 22.5 degree steps
    const step = mod(Math.floor(f / 3), 2);
    fb.fillCircle(cx, cy, 4, C.umber);
    for (let k = step; k < 16; k += 2) {
      const [tx, ty] = RIM[k] as readonly [number, number];
      fb.rect(cx + tx - (tx > 0 ? 1 : 0), cy + ty - (ty > 0 ? 1 : 0), 2, 2, C.umber);
    }
    fb.fillCircle(cx, cy, 1, C.mark);
  }
}

/** Sixteen points on a radius-5 circle, starting east and turning clockwise. */
const RIM: ReadonlyArray<readonly [number, number]> = [
  [5, 0],
  [5, 2],
  [4, 4],
  [2, 5],
  [0, 5],
  [-2, 5],
  [-4, 4],
  [-5, 2],
  [-5, 0],
  [-5, -2],
  [-4, -4],
  [-2, -5],
  [0, -5],
  [2, -5],
  [4, -4],
  [5, -2],
];

function drawStars(fb: Raster, f: number): void {
  for (let i = 0; i < 40; i++) {
    const x = Math.floor(hash(i, 1, 221) * W);
    const y = Math.floor(hash(i, 2, 221) * 70);
    if (fb.get(x, y) !== C.seaDeep) continue;
    const period = [16, 24, 48][Math.floor(hash(i, 3, 221) * 3)] ?? 24;
    const ph = mod(f + Math.floor(hash(i, 4, 221) * period), period);
    const tier = hash(i, 5, 221);
    if (tier > 0.85) fb.set(x, y, ph < 2 ? C.mark : C.paperRaised);
    else if (ph > 1) fb.set(x, y, tier > 0.45 ? C.paperSunken : C.sea3);
  }
}

/** Back to front: the sky and its stars lag most, the far hills less, the cottage and its hill move with the page. */
const LAYERS: readonly SceneLayer[] = [
  {
    id: 'sky',
    depth: 0.15,
    draw(fb, frame) {
      fb.blit(backdrop()[0] as Sprite, 0, 0);
      drawStars(fb, frame);
    },
  },
  {
    id: 'hills',
    depth: 0.08,
    draw(fb) {
      fb.blit(backdrop()[1] as Sprite, 0, 0);
    },
  },
  {
    id: 'land',
    depth: 0,
    draw(fb, frame) {
      fb.blit(backdrop()[2] as Sprite, 0, 0);
      for (const win of WINDOWS) drawWindowInterior(fb, win, frame);
    },
  },
];

export const local: Scene = {
  id: 'local',
  width: W,
  height: H,
  frames: FRAMES,
  fps: 6,
  still: 14,
  alt: 'A small cottage on a hill at night with warm lit windows. Inside one window a voice ripple pulses, in another a page fills with lines, and in the attic a little gear turns. No wires or aerials leave the house.',
  layers: LAYERS,
  draw(fb, frame) {
    drawLayers(LAYERS, fb, mod(frame, FRAMES));
  },
};
