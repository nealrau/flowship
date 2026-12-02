/**
 * Pure rendering: scene id + frame + palette -> RGBA. No DOM, no Node APIs,
 * so the same code paints the canvas in the browser and the PNG previews.
 */
import { PALETTE_SIZE, paletteRgba } from './palette.ts';
import type { PaletteName } from './palette.ts';
import { Raster } from './raster.ts';
import { getScene } from './scenes/index.ts';
import type { SceneId } from './scenes/index.ts';
import { mod } from './scene.ts';

export interface RenderedFrame {
  readonly width: number;
  readonly height: number;
  readonly rgba: Uint8ClampedArray;
}

/** Draw one frame of a scene into a raster (allocated if not given). */
export function renderIndexed(id: SceneId, frame: number, into?: Raster): Raster {
  const scene = getScene(id);
  const fb = into && into.width === scene.width && into.height === scene.height ? into : new Raster(scene.width, scene.height);
  scene.draw(fb, mod(Math.floor(frame), scene.frames));
  return fb;
}

/** Map palette indices to RGBA bytes, writing into `out` when given. */
export function indexedToRgba(indices: Uint8Array, palette: PaletteName, out?: Uint8ClampedArray): Uint8ClampedArray {
  const lut = paletteRgba(palette);
  const rgba = out && out.length === indices.length * 4 ? out : new Uint8ClampedArray(indices.length * 4);
  for (let i = 0, o = 0; i < indices.length; i++, o += 4) {
    const c = indices[i] as number;
    // an out-of-range index would be a bug; show it as ink rather than alias into the palette
    const p = (c < PALETTE_SIZE ? c : 0) * 4;
    rgba[o] = lut[p] as number;
    rgba[o + 1] = lut[p + 1] as number;
    rgba[o + 2] = lut[p + 2] as number;
    rgba[o + 3] = 255;
  }
  return rgba;
}

/** Render a frame of a scene in a palette. Pure: same inputs, same bytes. */
export function renderScene(id: SceneId, frame: number, paletteName: PaletteName): RenderedFrame {
  const fb = renderIndexed(id, frame);
  return { width: fb.width, height: fb.height, rgba: indexedToRgba(fb.data, paletteName) };
}
