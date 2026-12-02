import type { Raster } from './raster.ts';

export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

/**
 * A scene draws one complete frame into an indexed raster. `draw` must paint
 * every pixel and depend only on `frame`, so any frame can be rendered on its
 * own and the loop closes cleanly at `frames`.
 */
export interface Scene {
  readonly id: string;
  readonly width: number;
  readonly height: number;
  /** Frames in one loop. Every motion's period divides this. */
  readonly frames: number;
  /** Stepped playback rate (4 to 8). */
  readonly fps: number;
  /** The frame shown when the viewer prefers reduced motion. */
  readonly still: number;
  /** Accessible description, used as aria-label. */
  readonly alt: string;
  /** Calm area reserved for copy or a button, in native pixels, if any. */
  readonly copySpace?: Rect;
  draw(fb: Raster, frame: number): void;
}

/**
 * A smooth-stepped wave in [-1, 1] with the given period in frames. Built
 * from a smoothstepped triangle (plain arithmetic, no trig), so results are
 * identical in every JavaScript engine.
 */
export function wave(frame: number, period: number, phase = 0): number {
  const t = (((frame / period + phase) % 1) + 1) % 1;
  const tri = t < 0.5 ? t * 2 : 2 - t * 2;
  return tri * tri * (3 - 2 * tri) * 2 - 1;
}

/** Integer offset in [-amp, amp] that drifts with `wave`. */
export function sway(frame: number, period: number, amp: number, phase = 0): number {
  return Math.round(amp * wave(frame, period, phase));
}

/** Positive modulo. */
export function mod(n: number, m: number): number {
  return ((n % m) + m) % m;
}

/** Memoize a pure builder (static layers, cloud sprites). */
export function once<T>(build: () => T): () => T {
  let value: T | undefined;
  let built = false;
  return () => {
    if (!built) {
      value = build();
      built = true;
    }
    return value as T;
  };
}
