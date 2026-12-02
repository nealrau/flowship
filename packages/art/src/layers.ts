/**
 * Parallax layers: a scene split into its depth layers, each lifted out as a
 * transparent image of its own, and the offsets that move them as the page
 * scrolls, always in whole art pixels.
 *
 * A layer's image is everything that layer painted, as it stood when the
 * layer finished drawing (later layers do not cut holes in it), so a far
 * layer can slide out from under a near one and never show a gap. Stacked
 * back to front with no offsets, the images make exactly the scene's frame.
 * Each image is padded on every side by its own edge pixels, LAYER_PAD art
 * pixels deep, so shifting it by up to that much never shows an empty edge.
 *
 * Layers that part sideways (clouds) come out as two images, the pixels left
 * of the layer's split and the pixels right of it, which move apart.
 *
 * Pure: no DOM. The hook in useScrollParallax.ts feeds the offsets from the
 * page; PixelScene's `parallax` prop puts both together.
 */
import { paletteRgba } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { Raster } from './raster.ts';
import { mod } from './scene.ts';
import { getScene } from './scenes/index.ts';
import type { SceneId } from './scenes/index.ts';

/** Edge pixels copied out around every layer image, in art pixels. Also the most a layer lags. */
export const LAYER_PAD = 24;
/** CSS px of a scene's own scroll travel over which parting layers part fully. */
export const DISPERSE_SPAN = 1200;
/** The most any layer leans toward the pointer, in art pixels. */
export const MAX_LEAN = 2;

export interface ParallaxLayer {
  /** The scene layer's id; the two parts of a parting layer end in "-left" and "-right". */
  readonly id: string;
  /** Art pixels the layer lags per art pixel of scroll travel (0 moves with the page). */
  readonly depth: number;
  /** Art pixels this part moves sideways once the scene has travelled DISPERSE_SPAN. */
  readonly disperse: number;
  /** -1 for the left part of a parting layer (moves left), 1 for the right part, 0 for a whole layer. */
  readonly side: -1 | 0 | 1;
  /** Art pixels the layer leans toward the pointer at the screen's edge (0 to MAX_LEAN). */
  readonly lean: number;
  /** Index of the scene layer this comes from. */
  readonly source: number;
  /** For a part: pixels with x below this belong to the left part. */
  readonly split: number;
}

const plans = new Map<SceneId, readonly ParallaxLayer[]>();

/**
 * A scene's parallax layers, back to front, in the order renderLayers
 * returns their images and parallaxOffsets returns their offsets. A scene
 * with no layers is one layer that moves with the page.
 */
export function parallaxLayers(id: SceneId): readonly ParallaxLayer[] {
  let plan = plans.get(id);
  if (plan) return plan;
  const scene = getScene(id);
  const out: ParallaxLayer[] = [];
  if (!scene.layers || scene.layers.length === 0) {
    out.push({ id: scene.id, depth: 0, disperse: 0, side: 0, lean: 0, source: 0, split: 0 });
  } else {
    scene.layers.forEach((l, source) => {
      const lean = Math.max(0, Math.min(MAX_LEAN, l.lean ?? 0));
      const disperse = Math.max(0, l.disperse ?? 0);
      if (disperse > 0 && l.splitX !== undefined) {
        out.push({ id: `${l.id}-left`, depth: l.depth, disperse, side: -1, lean, source, split: l.splitX });
        out.push({ id: `${l.id}-right`, depth: l.depth, disperse, side: 1, lean, source, split: l.splitX });
      } else {
        out.push({ id: l.id, depth: l.depth, disperse: 0, side: 0, lean, source, split: 0 });
      }
    });
  }
  plan = out;
  plans.set(id, plan);
  return plan;
}

export interface LayerImage extends ParallaxLayer {
  /** RGBA, (scene width + 2 pad) by (scene height + 2 pad), transparent where the layer has nothing. */
  readonly rgba: Uint8ClampedArray;
  /** False when the image is byte for byte the one already in the buffer passed as `into`. */
  readonly changed: boolean;
}

export interface LayerFrame {
  readonly scene: SceneId;
  readonly frame: number;
  readonly palette: PaletteName;
  /** Padded image size in art pixels: the scene's size plus 2 pad each way. */
  readonly width: number;
  readonly height: number;
  /** Art pixels of edge padding on each side; the scene's pixel (0, 0) is the image's (pad, pad). */
  readonly pad: number;
  readonly layers: readonly LayerImage[];
}

const NONE = 255;

interface Work {
  readonly fb: Raster;
  readonly owner: Uint8Array;
}
const work = new Map<SceneId, Work>();

/** Palette as 32-bit pixels in the platform's byte order, for one write per pixel. */
const words = new Map<PaletteName, Uint32Array>();
function paletteWords(palette: PaletteName): Uint32Array {
  let w = words.get(palette);
  if (!w) {
    const bytes = paletteRgba(palette);
    w = new Uint32Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
    words.set(palette, w);
  }
  return w;
}

/**
 * Render one frame of a scene as its parallax layers, back to front, in a
 * palette. Pass the previous result as `into` (same scene) to reuse its
 * buffers; each layer's `changed` then says whether it needs repainting.
 * Pure: same inputs, same bytes.
 */
export function renderLayers(id: SceneId, frame: number, palette: PaletteName, into?: LayerFrame): LayerFrame {
  const scene = getScene(id);
  const plan = parallaxLayers(id);
  const W = scene.width;
  const H = scene.height;
  const P = LAYER_PAD;
  const PW = W + 2 * P;
  const PH = H + 2 * P;
  const f = mod(Math.floor(frame), scene.frames);
  let w = work.get(id);
  if (!w) {
    w = { fb: new Raster(W, H), owner: new Uint8Array(W * H) };
    work.set(id, w);
  }
  const { fb, owner } = w;
  const lut = paletteWords(palette);
  const reuse = into && into.scene === id && into.width === PW && into.height === PH && into.layers.length === plan.length ? into : undefined;
  const buffers = plan.map((_, i) => reuse?.layers[i]?.rgba ?? new Uint8ClampedArray(PW * PH * 4));
  const changed = plan.map(() => !reuse);

  const extract = (part: ParallaxLayer, index: number): void => {
    const buf = buffers[index] as Uint8ClampedArray;
    const px = new Uint32Array(buf.buffer, buf.byteOffset, PW * PH);
    let diff = changed[index] as boolean;
    const put = (o: number, v: number): void => {
      if (px[o] !== v) {
        px[o] = v;
        diff = true;
      }
    };
    const lo = part.side === 1 ? part.split : 0;
    const hi = part.side === -1 ? part.split : W;
    for (let y = 0; y < H; y++) {
      const row = y * W;
      const out = (y + P) * PW + P;
      for (let x = 0; x < W; x++) {
        const own = owner[row + x] === part.source && x >= lo && x < hi;
        put(out + x, own ? (lut[fb.data[row + x] as number] as number) : 0);
      }
      // edge padding left and right
      const first = px[out] as number;
      const last = px[out + W - 1] as number;
      for (let k = 1; k <= P; k++) {
        put(out - k, first);
        put(out + W - 1 + k, last);
      }
    }
    // edge padding above and below: whole padded rows
    const top = P * PW;
    const bottom = (P + H - 1) * PW;
    for (let k = 1; k <= P; k++) {
      for (let x = 0; x < PW; x++) {
        put(top - k * PW + x, px[top + x] as number);
        put(bottom + k * PW + x, px[bottom + x] as number);
      }
    }
    changed[index] = diff;
  };

  owner.fill(NONE);
  fb.track(owner);
  try {
    if (!scene.layers || scene.layers.length === 0) {
      fb.setLayer(0);
      scene.draw(fb, f);
      extract(plan[0] as ParallaxLayer, 0);
    } else {
      scene.layers.forEach((layer, source) => {
        fb.setLayer(source);
        layer.draw(fb, f);
        plan.forEach((part, i) => {
          if (part.source === source) extract(part, i);
        });
      });
    }
  } finally {
    fb.track(null);
  }

  return {
    scene: id,
    frame: f,
    palette,
    width: PW,
    height: PH,
    pad: P,
    layers: plan.map((part, i) => ({ ...part, rgba: buffers[i] as Uint8ClampedArray, changed: changed[i] as boolean })),
  };
}

/**
 * CSS px a scene's box has moved up the screen since it first came into
 * view: for a box that starts in the first screen this is the page scroll,
 * for one further down it is how far its top has risen above the bottom of
 * the screen. Never negative.
 */
export function scrollTravel(rectTop: number, scrollY: number, viewportHeight: number): number {
  const pageTop = rectTop + scrollY;
  return Math.max(0, Math.min(viewportHeight, pageTop) - rectTop);
}

export interface ParallaxInput {
  /** From scrollTravel, in CSS px. */
  readonly travel: number;
  /** CSS px per art pixel. */
  readonly scale: number;
  /** Pointer across the screen, -1 at the left edge to 1 at the right; 0 when there is none. */
  readonly pointer?: number;
}

export interface LayerOffset {
  /** Art pixels right of the layer's resting place (negative is left). */
  readonly x: number;
  /** Art pixels below its resting place: far layers lag, drifting down as the page scrolls up. */
  readonly y: number;
}

/** Where each layer sits relative to the scene, in whole art pixels. */
export function parallaxOffsets(layers: readonly ParallaxLayer[], input: ParallaxInput): LayerOffset[] {
  const art = input.travel / Math.max(1e-6, input.scale);
  const parted = Math.min(1, Math.max(0, input.travel / DISPERSE_SPAN));
  const pointer = Math.max(-1, Math.min(1, input.pointer ?? 0));
  return layers.map((l) => {
    const x = l.side * Math.round(l.disperse * parted) + Math.round(pointer * l.lean);
    const y = Math.max(0, Math.min(LAYER_PAD, Math.round(l.depth * art)));
    return { x: x === 0 ? 0 : x, y: y === 0 ? 0 : y };
  });
}

/**
 * The moving state behind useScrollParallax, kept outside React so it
 * survives effect restarts: the offsets last shown and each layer's walked
 * lean. Pure: feed it what the page says, show what it returns.
 */
export class ParallaxTracker {
  readonly layers: readonly ParallaxLayer[];
  /** Every layer at rest. */
  readonly rest: readonly LayerOffset[];
  readonly #lean: number[];
  #shown: readonly LayerOffset[];

  constructor(layers: readonly ParallaxLayer[]) {
    this.layers = layers;
    this.rest = layers.map(() => ({ x: 0, y: 0 }));
    this.#lean = layers.map(() => 0);
    this.#shown = this.rest;
  }

  /** The offsets last returned by update(). */
  get offsets(): readonly LayerOffset[] {
    return this.#shown;
  }

  /**
   * The offsets for now. When motion is not allowed every layer rests at
   * zero and any lean is dropped; otherwise they follow the scroll travel,
   * plus the walked lean. Returns the same array as last time when no layer
   * moved a whole pixel, so a state setter can bail out.
   */
  update(allowed: boolean, travel: number, scale: number): readonly LayerOffset[] {
    let next: readonly LayerOffset[];
    if (!allowed || !(scale > 0)) {
      this.#lean.fill(0);
      next = this.rest;
    } else {
      next = parallaxOffsets(this.layers, { travel, scale }).map((o, i) => {
        const x = o.x + (this.#lean[i] as number);
        return { x: x === 0 ? 0 : x, y: o.y };
      });
    }
    const prev = this.#shown;
    if (prev.length === next.length && prev.every((o, i) => o.x === next[i]?.x && o.y === next[i]?.y)) return prev;
    this.#shown = next.every((o) => o.x === 0 && o.y === 0) ? this.rest : next;
    return this.#shown;
  }

  /**
   * Walk every leaning layer one art pixel toward `pointer` (-1 at the left
   * edge to 1 at the right; 0 for no fine pointer, or when motion is off).
   * True while any layer still has further to go.
   */
  walk(pointer: number): boolean {
    const p = Math.max(-1, Math.min(1, pointer));
    let moving = false;
    this.layers.forEach((l, i) => {
      const target = Math.round(p * l.lean);
      const now = this.#lean[i] as number;
      if (now !== target) {
        this.#lean[i] = now + Math.sign(target - now);
        if (this.#lean[i] !== target) moving = true;
      }
    });
    return moving;
  }
}
