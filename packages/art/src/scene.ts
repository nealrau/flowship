import { CLEAR, Raster } from './raster.ts';
import type { Sprite } from './raster.ts';

export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

/**
 * One depth layer of a scene. Layers draw in order onto the same raster, so a
 * later layer can read what is beneath it; drawn together they make exactly
 * the scene's frame. For parallax each layer is lifted out on its own.
 */
export interface SceneLayer {
  readonly id: string;
  /**
   * Vertical parallax: art pixels this layer lags per art pixel of scroll
   * travel. 0 moves with the page; far layers use 0.1 to 0.15.
   */
  readonly depth: number;
  /** Art pixels the layer parts sideways over the first 1200 px of page scroll (clouds). */
  readonly disperse?: number;
  /** For a dispersing layer: pixels left of this x part to the left, the rest to the right. */
  readonly splitX?: number;
  /** Pointer lean in art pixels, at most 2. */
  readonly lean?: number;
  draw(fb: Raster, frame: number): void;
}

/** Draw every layer in order: the scene's whole frame. */
export function drawLayers(layers: readonly SceneLayer[], fb: Raster, frame: number): void {
  for (const layer of layers) layer.draw(fb, frame);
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
  /** Depth layers, back to front. When present, `draw` is these drawn in order. */
  readonly layers?: readonly SceneLayer[];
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

/**
 * Build a static picture in steps on one raster and lift each step out as a
 * sprite of the pixels it painted, as they stood when the step finished
 * (CLEAR elsewhere). A step can read what earlier steps drew. Blitting the
 * sprites in order rebuilds the picture exactly, so a cached backdrop can be
 * split across parallax layers. The initial fill belongs to the first step.
 */
export function splitSteps(width: number, height: number, fill: number, steps: ReadonlyArray<(fb: Raster) => void>): Sprite[] {
  const fb = new Raster(width, height, fill);
  const owner = new Uint8Array(width * height);
  fb.track(owner);
  const out: Sprite[] = [];
  try {
    steps.forEach((step, i) => {
      fb.setLayer(i);
      step(fb);
      const px = new Uint8Array(width * height).fill(CLEAR);
      for (let p = 0; p < px.length; p++) if (owner[p] === i) px[p] = fb.data[p] as number;
      out.push({ w: width, h: height, px });
    });
  } finally {
    fb.track(null);
  }
  return out;
}
