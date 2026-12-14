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
 *   wings left and right of the camera, a line under it while Flow works, and
 *   the panel when the pointer is on it. Lower corners rounded, upper corners
 *   flare into the screen's top edge.
 * - bubble: the same states in a box at the top centre, every corner rounded.
 *   Idle it is a small lip just under the screen's top edge.
 *
 * Every size is in points. The window is exactly the shape (plus the bubble's
 * gap above it), so it takes clicks only where something is drawn.
 */
import type { NotchScreen } from '@/bridge/areas/ghost';

export type NotchVariant = 'notch' | 'bubble';
export type NotchActivity = 'idle' | 'listening' | 'speaking' | 'working';

/** A wing beside the camera: room for one 16 px icon or a short meter. */
export const WING = 40;
/** The line under the camera while Flow works. */
export const LINE = 22;
/** The open panel. */
export const OPEN_WIDTH = 480;
export const OPEN_BODY = 196;
/** Narrowest the working shape gets, so its line has room. */
export const MIN_WORKING = 240;
/** The bubble: its gap under the screen's top edge, its row, and the room between its wings. */
export const BUBBLE_TOP = 4;
export const BUBBLE_ROW = 28;
export const BUBBLE_GAP = 8;
/** The bubble's idle lip. */
export const IDLE_LIP = { width: 72, height: 8 } as const;
/** Kept clear of the screen's sides. */
export const EDGE = 8;
/** The camera housing's own lower corners, roughly. */
export const NOTCH_RADIUS = 8;
/** The flare where a notch shape meets the screen's top edge. */
export const EAR = 6;

export interface NotchShape {
  width: number;
  height: number;
  /** From the window's top edge (the screen's top). */
  top: number;
  /** Lower corners (notch), or every corner (bubble). */
  radius: number;
}

export interface NotchLayout {
  variant: NotchVariant;
  activity: NotchActivity;
  open: boolean;
  shape: NotchShape;
  /** The window, in points from its screen's top-left. */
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
  const centre = notch ? notch.x + notch.width / 2 : screen.width / 2;
  const gap = notch ? half(notch.width) : BUBBLE_GAP;
  const band = notch ? half(notch.height) : BUBBLE_ROW;
  // The box drawn on a Mac that has a notch (the demo's `bubble`) sits under the camera, not behind it.
  const top = notch ? 0 : BUBBLE_TOP + (screen.notch ? half(screen.notch.height) : 0);
  const room = Math.max(0, screen.width - EDGE * 2);
  let width: number;
  let height: number;
  let radius: number;
  if (open) {
    width = Math.max(gap + WING * 2, OPEN_WIDTH);
    height = band + OPEN_BODY;
    radius = notch ? 22 : 18;
  } else if (activity === 'idle') {
    width = notch ? gap : IDLE_LIP.width;
    height = notch ? band : IDLE_LIP.height;
    radius = notch ? NOTCH_RADIUS : IDLE_LIP.height / 2;
  } else if (activity === 'working') {
    width = Math.max(gap + WING * 2, MIN_WORKING);
    height = band + LINE;
    radius = notch ? 12 : 14;
  } else {
    width = gap + WING * 2;
    height = band;
    radius = notch ? 10 : band / 2;
  }
  width = half(Math.min(width, room || width));
  height = half(height);
  const frameHeight = top + height;
  const x = half(Math.min(Math.max(centre - width / 2, 0), Math.max(0, screen.width - width)));
  return { variant, activity, open, shape: { width, height, top, radius }, frame: { x, y: 0, width, height: frameHeight }, band, gap, centre };
}

/** The window that holds both shapes while one turns into the other: the wider and the taller, on the same centre. */
export function unionFrame(screen: NotchScreen, a: NotchLayout['frame'], b: NotchLayout['frame']): NotchLayout['frame'] {
  const width = Math.max(a.width, b.width);
  const height = Math.max(a.height, b.height);
  const centre = (a.x + a.width / 2 + (b.x + b.width / 2)) / 2;
  const x = half(Math.min(Math.max(centre - width / 2, 0), Math.max(0, screen.width - width)));
  return { x, y: 0, width, height };
}

/** True when `outer` holds `inner` with nothing cut off. */
export function holds(outer: NotchLayout['frame'], inner: NotchLayout['frame']): boolean {
  return inner.x >= outer.x - 0.01 && inner.x + inner.width <= outer.x + outer.width + 0.01 && inner.height <= outer.height + 0.01;
}

/**
 * The clip that shows `shape` inside a box of `box` (the window's shape area):
 * centred, from the top. Rounded lower corners for the notch, every corner for the bubble.
 */
export function clipFor(box: { width: number; height: number }, shape: NotchShape, variant: NotchVariant): string {
  const side = Math.max(0, (box.width - shape.width) / 2);
  const bottom = Math.max(0, box.height - shape.height);
  const r = Math.max(0, Math.min(shape.radius, shape.width / 2, shape.height));
  const corners = variant === 'notch' ? `0 0 ${r}px ${r}px` : `${r}px`;
  return `inset(0px ${side}px ${bottom}px ${side}px round ${corners})`;
}

/**
 * A damped spring sampled into a CSS `linear()` easing, so the browser
 * animates the grow and shrink itself (no script on each frame). `damping`
 * below 1 overshoots a little and settles: 0.7 bounces about 5 percent.
 */
export function springEasing(damping: number, samples = 32): string {
  const zeta = Math.min(Math.max(damping, 0.05), 0.999);
  // Settles to within half a percent at t = 1.
  const omega = 5.3 / zeta;
  const wd = omega * Math.sqrt(1 - zeta * zeta);
  const at = (t: number) => 1 - Math.exp(-zeta * omega * t) * (Math.cos(wd * t) + ((zeta * omega) / wd) * Math.sin(wd * t));
  const points: string[] = [];
  for (let i = 0; i <= samples; i++) {
    const t = i / samples;
    points.push(i === samples ? '1' : String(Math.round(at(t) * 1000) / 1000));
  }
  return `linear(${points.join(', ')})`;
}

/** Grow: a soft spring with a small overshoot. Shrink: quicker and nearly still at the end. */
export const GROW_MS = 460;
export const SHRINK_MS = 320;
export const GROW_EASING = springEasing(0.72);
export const SHRINK_EASING = springEasing(0.92);
