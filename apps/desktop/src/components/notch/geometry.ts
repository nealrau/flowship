/*
 * The notch surface's shapes, from the screen's own measurements (NSScreen's
 * safe area and the areas beside the camera, read by src-tauri
 * platform/macos/notch.rs). Nothing here is hard-coded to one Mac: a 14-inch
 * and a 16-inch MacBook Pro get shapes built around their own notch, and a
 * display without one gets the box at the top centre.
 *
 * Two variants:
 * - notch: a black shape that continues the camera housing. Idle it is the
 *   housing itself (so it cannot be seen); with something to show it grows
 *   wings left and right of the camera, a card under it while Flow works (and
 *   for a moment after, with the result), and the panel when the pointer is on it. Lower corners rounded, upper corners
 *   flare into the screen's top edge.
 * - bubble: the same states in a box at the top centre, every corner rounded.
 *   Idle it is a small lip just under the screen's top edge.
 *
 * Every size is in points. The window never changes size: it is made once
 * at `surfaceFrame`, large enough for every shape on its screen, and takes
 * clicks only while the pointer is on the drawn shape (src-tauri notch.rs
 * decides that from the pointer's position). The shape itself is one outline
 * (`outlinePath`), never a box with rounded corners.
 */
import type { NotchScreen } from '@/bridge/areas/ghost';

export type NotchVariant = 'notch' | 'bubble';
export type NotchActivity = 'idle' | 'listening' | 'speaking' | 'working';

/** A wing beside the camera: room for one 16 px icon or a short meter. */
export const WING = 40;
/**
 * A wing while the person talks: the voice's mode icon and its label beside
 * the camera (voice-mode.ts). "Dictating", the longest, is 49.5 pt in the
 * 11 px pixel font; with the 16 pt icon, a 4 pt gap and the edges' room it
 * needs 80 pt, so the label never runs under the camera housing.
 */
export const MODE_WING = 80;
/** The card under the camera while Flow works or shows a result: a title row with its status, Flow's words, the goal's checks and work style, and progress. */
export const CARD_BODY = 80;
/** The open panel. */
export const OPEN_WIDTH = 480;
export const OPEN_BODY = 196;
/** The card's width, so a short title, its status and a line of Flow's words fit. */
export const CARD_WIDTH = 340;
/** The bubble: its gap under the screen's top edge, its row, and the room between its wings. */
export const BUBBLE_TOP = 4;
export const BUBBLE_ROW = 28;
export const BUBBLE_GAP = 8;
/** The bubble's idle lip. */
export const IDLE_LIP = { width: 72, height: 8 } as const;
/** Kept clear of the screen's sides. */
export const EDGE = 8;
/**
 * The outline's corners, in points. Ears: the concave flare where the shape
 * meets the screen's top edge (notch only). Lower: the convex lower corners
 * (every corner in the box). Closed sizes first, then open. Idle on a notch
 * has no ears and rounder corners than the camera housing's own, so the
 * shape at rest lies inside the housing, where no pixel can show it.
 */
export const RADII = {
  notch: { idle: { ear: 0, lower: 12 }, wings: { ear: 6, lower: 12 }, working: { ear: 6, lower: 14 }, open: { ear: 14, lower: 28 } },
  bubble: { idle: { lower: IDLE_LIP.height / 2 }, wings: { lower: BUBBLE_ROW / 2 }, working: { lower: 16 }, open: { lower: 26 } },
} as const;
/** Closed and idle, the shape is this much smaller than the camera housing on each side and below, so no sliver of it shows beside the housing. */
export const IDLE_INSET = 0.5;
/** Room around the largest shape in the window, for the spring's small overshoot. */
export const SLACK = 8;
/**
 * How far a corner's curve runs along each edge, as a multiple of its radius,
 * and how far its handles reach: a smooth corner whose curvature eases in
 * (like a squircle), not a circular arc that starts abruptly.
 */
export const SMOOTH_SPAN = 1.28;
export const SMOOTH_HANDLE = 0.64;

export interface NotchShape {
  /** The body's width, without the ears. */
  width: number;
  height: number;
  /** From the window's top edge (the screen's top). */
  top: number;
  /** Lower corners (notch), or every corner (bubble). */
  radius: number;
  /** The concave flare at each top corner (notch only; 0 in the box). */
  ear: number;
}

export interface NotchLayout {
  variant: NotchVariant;
  activity: NotchActivity;
  open: boolean;
  shape: NotchShape;
  /** The shape's bounds with its ears, in points from its screen's top-left (not the window: see `surfaceFrame`). */
  frame: { x: number; y: number; width: number; height: number };
  /** The row beside the camera: as tall as the notch (or the bubble's row). */
  band: number;
  /** The width kept clear in the middle of the band: the camera, or the bubble's small gap. */
  gap: number;
  /** The screen x the shape is centred on: the notch's middle, or the screen's. */
  centre: number;
}

export interface LayoutOptions {
  activity: NotchActivity;
  open: boolean;
  /** Draw the bubble even where there is a notch (the demo's `bubble`). */
  bubble?: boolean;
}

/** To the nearest half point: whole pixels on a Retina display. */
const half = (v: number) => Math.round(v * 2) / 2;

export function variantOf(screen: NotchScreen, forceBubble = false): NotchVariant {
  return screen.notch && screen.notch.width > 0 && screen.notch.height > 0 && !forceBubble ? 'notch' : 'bubble';
}

/** The shape and window for one state on one screen. */
export function layoutFor(screen: NotchScreen, { activity, open, bubble = false }: LayoutOptions): NotchLayout {
  const variant = variantOf(screen, bubble);
  const notch = variant === 'notch' ? screen.notch : null;
  const centre = centreOf(screen);
  const gap = notch ? half(notch.width) : BUBBLE_GAP;
  const band = notch ? half(notch.height) : BUBBLE_ROW;
  // The box drawn on a Mac that has a notch (the demo's `bubble`) sits under the camera, not behind it.
  const top = notch ? 0 : BUBBLE_TOP + (screen.notch ? half(screen.notch.height) : 0);
  const kind = open ? 'open' : activity === 'idle' ? 'idle' : activity === 'working' ? 'working' : 'wings';
  const radii = notch ? RADII.notch[kind] : { ear: 0, ...RADII.bubble[kind] };
  const ear = radii.ear;
  const room = Math.max(0, screen.width - EDGE * 2 - ear * 2);
  let width: number;
  let height: number;
  if (open) {
    width = Math.max(gap + WING * 2, OPEN_WIDTH);
    height = band + OPEN_BODY;
  } else if (activity === 'idle') {
    width = notch ? gap - IDLE_INSET * 2 : IDLE_LIP.width;
    height = notch ? band - IDLE_INSET : IDLE_LIP.height;
  } else if (activity === 'working') {
    width = Math.max(gap + WING * 2, CARD_WIDTH);
    height = band + CARD_BODY;
  } else {
    width = gap + (activity === 'listening' ? MODE_WING : WING) * 2;
    height = band;
  }
  width = half(Math.min(width, room || width));
  height = half(height);
  const frameWidth = width + ear * 2;
  const x = half(Math.min(Math.max(centre - frameWidth / 2, 0), Math.max(0, screen.width - frameWidth)));
  return { variant, activity, open, shape: { width, height, top, radius: radii.lower, ear }, frame: { x, y: 0, width: frameWidth, height: top + height }, band, gap, centre };
}

/** The screen x every shape is centred on: the notch's middle where there is one (the box drawn there too), else the screen's. */
export function centreOf(screen: NotchScreen): number {
  return screen.notch && screen.notch.width > 0 && screen.notch.height > 0 ? screen.notch.x + screen.notch.width / 2 : screen.width / 2;
}

const ACTIVITIES: NotchActivity[] = ['idle', 'listening', 'speaking', 'working'];

/**
 * The notch window, made once per screen and never moved or resized on a
 * state change: centred on the shapes' centre, as wide and as tall as the
 * largest shape any state draws there (either variant, open or closed), plus
 * SLACK for the spring's overshoot. src-tauri notch.rs `surface_frame` is the
 * same function; their tests check the same numbers.
 */
export function surfaceFrame(screen: NotchScreen): NotchLayout['frame'] {
  let width = 0;
  let height = 0;
  for (const bubble of [false, true])
    for (const activity of ACTIVITIES)
      for (const open of [false, true]) {
        const l = layoutFor(screen, { activity, open, bubble });
        width = Math.max(width, l.frame.width);
        height = Math.max(height, l.frame.height);
      }
  const centre = centreOf(screen);
  // Centred on the shapes, kept on the screen: a narrow screen trims both sides alike.
  const halfWidth = Math.max(0, Math.min(width / 2 + SLACK, centre, screen.width - centre));
  return { x: half(centre - halfWidth), y: 0, width: half(halfWidth * 2), height: half(height + SLACK) };
}

/** True when `outer` holds `inner` with nothing cut off. */
export function holds(outer: NotchLayout['frame'], inner: NotchLayout['frame']): boolean {
  return inner.x >= outer.x - 0.01 && inner.x + inner.width <= outer.x + outer.width + 0.01 && inner.y >= outer.y - 0.01 && inner.y + inner.height <= outer.y + outer.height + 0.01;
}

/* ------------------------------------------------------------ the outline */

/** The shape's measures at one moment of a spring: what the outline is drawn from. */
export interface Outline {
  width: number;
  height: number;
  top: number;
  radius: number;
  ear: number;
}

export const outlineOf = (shape: NotchShape): Outline => ({ width: shape.width, height: shape.height, top: shape.top, radius: shape.radius, ear: shape.ear });

/** A point and three cubic curve segments are all an outline is made of. */
export type Segment = { kind: 'M' | 'L'; x: number; y: number } | { kind: 'C'; x1: number; y1: number; x2: number; y2: number; x: number; y: number } | { kind: 'Z' };

const r2 = (v: number) => Math.round(v * 100) / 100;

/**
 * The shape as one closed outline in a box `boxWidth` wide (the window's
 * width), centred, from `o.top` down. Notch: a flat top along the screen's
 * edge, a concave ear into it at each end, straight sides, and two smooth
 * convex lower corners. Box: a smooth rounded rectangle (a pill when the
 * radius is half its height).
 */
export function outlineSegments(boxWidth: number, o: Outline, variant: NotchVariant): Segment[] {
  const w = Math.max(0, o.width);
  const h = Math.max(0, o.height);
  const left = (boxWidth - w) / 2;
  const right = left + w;
  const top = o.top;
  const bottom = top + h;
  const k = SMOOTH_HANDLE;
  if (variant === 'bubble') {
    // Every corner the same: the span along each edge is capped at half the side, so a pill stays a pill.
    const p = Math.max(0, Math.min(o.radius * SMOOTH_SPAN, w / 2, h / 2));
    return [
      { kind: 'M', x: left + p, y: top },
      { kind: 'L', x: right - p, y: top },
      { kind: 'C', x1: right - p + k * p, y1: top, x2: right, y2: top + p - k * p, x: right, y: top + p },
      { kind: 'L', x: right, y: bottom - p },
      { kind: 'C', x1: right, y1: bottom - p + k * p, x2: right - p + k * p, y2: bottom, x: right - p, y: bottom },
      { kind: 'L', x: left + p, y: bottom },
      { kind: 'C', x1: left + p - k * p, y1: bottom, x2: left, y2: bottom - p + k * p, x: left, y: bottom - p },
      { kind: 'L', x: left, y: top + p },
      { kind: 'C', x1: left, y1: top + p - k * p, x2: left + p - k * p, y2: top, x: left + p, y: top },
      { kind: 'Z' },
    ];
  }
  // The ears take their share of the height first; the lower corners the rest.
  const e = Math.max(0, Math.min(o.ear, h / 2, (boxWidth - w) / 2));
  const p = Math.max(0, Math.min(o.radius * SMOOTH_SPAN, w / 2, h - e));
  return [
    { kind: 'M', x: left - e, y: top },
    { kind: 'L', x: right + e, y: top },
    // Right ear: along the top edge, then down into the side (concave: the curve bends toward the outside).
    { kind: 'C', x1: right + e - k * e, y1: top, x2: right, y2: top + e - k * e, x: right, y: top + e },
    { kind: 'L', x: right, y: bottom - p },
    { kind: 'C', x1: right, y1: bottom - p + k * p, x2: right - p + k * p, y2: bottom, x: right - p, y: bottom },
    { kind: 'L', x: left + p, y: bottom },
    { kind: 'C', x1: left + p - k * p, y1: bottom, x2: left, y2: bottom - p + k * p, x: left, y: bottom - p },
    { kind: 'L', x: left, y: top + e },
    { kind: 'C', x1: left, y1: top + e - k * e, x2: left - e + k * e, y2: top, x: left - e, y: top },
    { kind: 'Z' },
  ];
}

/** The outline as SVG path data, which CSS `clip-path: path()` takes too. */
export function outlinePath(boxWidth: number, o: Outline, variant: NotchVariant): string {
  return outlineSegments(boxWidth, o, variant)
    .map((s) => (s.kind === 'Z' ? 'Z' : s.kind === 'C' ? `C${r2(s.x1)} ${r2(s.y1)} ${r2(s.x2)} ${r2(s.y2)} ${r2(s.x)} ${r2(s.y)}` : `${s.kind}${r2(s.x)} ${r2(s.y)}`))
    .join(' ');
}

/** The outline as a polygon (each curve in `steps` straight pieces), to test points against it. */
export function outlinePolygon(boxWidth: number, o: Outline, variant: NotchVariant, steps = 24): [number, number][] {
  const pts: [number, number][] = [];
  let at: [number, number] = [0, 0];
  for (const s of outlineSegments(boxWidth, o, variant)) {
    if (s.kind === 'Z') continue;
    if (s.kind === 'C') {
      for (let i = 1; i <= steps; i++) {
        const t = i / steps;
        const u = 1 - t;
        pts.push([u * u * u * at[0] + 3 * u * u * t * s.x1 + 3 * u * t * t * s.x2 + t * t * t * s.x, u * u * u * at[1] + 3 * u * u * t * s.y1 + 3 * u * t * t * s.y2 + t * t * t * s.y]);
      }
    } else pts.push([s.x, s.y]);
    at = [s.x, s.y];
  }
  return pts;
}

/** Even-odd point-in-polygon. */
export function inside(poly: [number, number][], x: number, y: number): boolean {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i]!;
    const [xj, yj] = poly[j]!;
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/** The outline between two shapes, `t` of the way (t may pass 1 on a spring's overshoot). Size and corners move together. */
export function mixOutline(a: Outline, b: Outline, t: number): Outline {
  const m = (x: number, y: number) => x + (y - x) * t;
  return { width: m(a.width, b.width), height: m(a.height, b.height), top: m(a.top, b.top), radius: Math.max(0, m(a.radius, b.radius)), ear: Math.max(0, m(a.ear, b.ear)) };
}
