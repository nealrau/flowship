/**
 * A small indexed raster. Every pixel is a palette index; nothing here knows
 * about color. Primitives are integer-only where it matters so the art stays
 * crisp and every frame is reproducible.
 */

/** Sentinel for "no pixel" in sprites and layers. Never a palette index. */
export const CLEAR = 255;

const BAYER4 = new Uint8Array([0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]);
const BAYER2 = new Uint8Array([0, 2, 3, 1]);

/** Bayer 4x4 threshold at (x, y): 0..15. */
export function bayer4(x: number, y: number): number {
  return BAYER4[((y & 3) << 2) | (x & 3)] as number;
}

/** Bayer 2x2 threshold at (x, y): 0..3. */
export function bayer2(x: number, y: number): number {
  return BAYER2[((y & 1) << 1) | (x & 1)] as number;
}

/** True when (x, y) takes the second color at coverage t (0..1), Bayer 4x4 (17 levels). */
export function dither4(x: number, y: number, t: number): boolean {
  return bayer4(x, y) < Math.round(t * 16);
}

/** True when (x, y) takes the second color at coverage t (0..1), Bayer 2x2 (5 levels). */
export function dither2(x: number, y: number, t: number): boolean {
  return bayer2(x, y) < Math.round(t * 4);
}

/** A palette-indexed image with CLEAR for transparent pixels. */
export interface Sprite {
  readonly w: number;
  readonly h: number;
  readonly px: Uint8Array;
}

export type Point = readonly [number, number];

export class Raster {
  readonly width: number;
  readonly height: number;
  readonly data: Uint8Array;
  #x0 = 0;
  #y0 = 0;
  #x1: number;
  #y1: number;
  /** When set, every write also records the current layer index per pixel. */
  #owner: Uint8Array | null = null;
  #layer = 0;

  constructor(width: number, height: number, fill = 0) {
    this.width = width;
    this.height = height;
    this.data = new Uint8Array(width * height).fill(fill);
    this.#x1 = width;
    this.#y1 = height;
  }

  /** Restrict drawing to a rectangle until `unclip()`. */
  clip(x: number, y: number, w: number, h: number): void {
    this.#x0 = Math.max(0, Math.floor(x));
    this.#y0 = Math.max(0, Math.floor(y));
    this.#x1 = Math.min(this.width, Math.floor(x + w));
    this.#y1 = Math.min(this.height, Math.floor(y + h));
  }

  unclip(): void {
    this.#x0 = 0;
    this.#y0 = 0;
    this.#x1 = this.width;
    this.#y1 = this.height;
  }

  /**
   * Record which layer writes each pixel: pass an owner buffer (one byte per
   * pixel) to start, null to stop. Used to split a scene into parallax layers.
   */
  track(owner: Uint8Array | null): void {
    this.#owner = owner;
  }

  /** The layer index that subsequent writes are recorded under. */
  setLayer(index: number): void {
    this.#layer = index;
  }

  /** View this raster as a sprite (CLEAR pixels are transparent). Shares memory. */
  asSprite(): Sprite {
    return { w: this.width, h: this.height, px: this.data };
  }

  fill(c: number): void {
    this.data.fill(c);
    this.#owner?.fill(this.#layer);
  }

  copyFrom(src: Raster): void {
    this.data.set(src.data);
    this.#owner?.fill(this.#layer);
  }

  get(x: number, y: number): number {
    x = Math.floor(x);
    y = Math.floor(y);
    if (x < 0 || y < 0 || x >= this.width || y >= this.height) return -1;
    return this.data[y * this.width + x] as number;
  }

  set(x: number, y: number, c: number): void {
    x = Math.floor(x);
    y = Math.floor(y);
    if (c === CLEAR || c < 0 || x < this.#x0 || y < this.#y0 || x >= this.#x1 || y >= this.#y1) return;
    const i = y * this.width + x;
    this.data[i] = c;
    if (this.#owner) this.#owner[i] = this.#layer;
  }

  rect(x: number, y: number, w: number, h: number, c: number): void {
    if (c === CLEAR || c < 0) return;
    const x0 = Math.max(this.#x0, Math.floor(x));
    const y0 = Math.max(this.#y0, Math.floor(y));
    const x1 = Math.min(this.#x1, Math.floor(x + w));
    const y1 = Math.min(this.#y1, Math.floor(y + h));
    if (x1 <= x0) return;
    for (let yy = y0; yy < y1; yy++) {
      this.data.fill(c, yy * this.width + x0, yy * this.width + x1);
      this.#owner?.fill(this.#layer, yy * this.width + x0, yy * this.width + x1);
    }
  }

  strokeRect(x: number, y: number, w: number, h: number, c: number): void {
    this.hline(x, x + w - 1, y, c);
    this.hline(x, x + w - 1, y + h - 1, c);
    this.vline(x, y, y + h - 1, c);
    this.vline(x + w - 1, y, y + h - 1, c);
  }

  /** Horizontal run, endpoints inclusive, any order. */
  hline(x0: number, x1: number, y: number, c: number): void {
    if (x1 < x0) [x0, x1] = [x1, x0];
    this.rect(x0, y, Math.floor(x1) - Math.floor(x0) + 1, 1, c);
  }

  /** Vertical run, endpoints inclusive, any order. */
  vline(x: number, y0: number, y1: number, c: number): void {
    if (y1 < y0) [y0, y1] = [y1, y0];
    this.rect(x, y0, 1, Math.floor(y1) - Math.floor(y0) + 1, c);
  }

  /** Bresenham line, endpoints inclusive. */
  line(x0: number, y0: number, x1: number, y1: number, c: number): void {
    x0 = Math.round(x0);
    y0 = Math.round(y0);
    x1 = Math.round(x1);
    y1 = Math.round(y1);
    const dx = Math.abs(x1 - x0);
    const dy = -Math.abs(y1 - y0);
    const sx = x0 < x1 ? 1 : -1;
    const sy = y0 < y1 ? 1 : -1;
    let err = dx + dy;
    for (;;) {
      this.set(x0, y0, c);
      if (x0 === x1 && y0 === y1) break;
      const e2 = 2 * err;
      if (e2 >= dy) {
        err += dy;
        x0 += sx;
      }
      if (e2 <= dx) {
        err += dx;
        y0 += sy;
      }
    }
  }

  /** Connected Bresenham segments through the points. */
  polyline(points: readonly Point[], c: number): void {
    for (let i = 0; i + 1 < points.length; i++) {
      const a = points[i] as Point;
      const b = points[i + 1] as Point;
      this.line(a[0], a[1], b[0], b[1], c);
    }
  }

  /** Midpoint circle outline. */
  circle(cx: number, cy: number, r: number, c: number): void {
    if (r <= 0) {
      this.set(cx, cy, c);
      return;
    }
    let x = r;
    let y = 0;
    let err = 1 - r;
    while (x >= y) {
      this.set(cx + x, cy + y, c);
      this.set(cx - x, cy + y, c);
      this.set(cx + x, cy - y, c);
      this.set(cx - x, cy - y, c);
      this.set(cx + y, cy + x, c);
      this.set(cx - y, cy + x, c);
      this.set(cx + y, cy - x, c);
      this.set(cx - y, cy - x, c);
      y++;
      if (err < 0) err += 2 * y + 1;
      else {
        x--;
        err += 2 * (y - x) + 1;
      }
    }
  }

  /** Midpoint circle, filled with horizontal spans so it matches `circle`. */
  fillCircle(cx: number, cy: number, r: number, c: number): void {
    if (r <= 0) {
      this.set(cx, cy, c);
      return;
    }
    let x = r;
    let y = 0;
    let err = 1 - r;
    while (x >= y) {
      this.hline(cx - x, cx + x, cy + y, c);
      this.hline(cx - x, cx + x, cy - y, c);
      this.hline(cx - y, cx + y, cy + x, c);
      this.hline(cx - y, cx + y, cy - x, c);
      y++;
      if (err < 0) err += 2 * y + 1;
      else {
        x--;
        err += 2 * (y - x) + 1;
      }
    }
  }

  /** Midpoint ellipse outline. */
  ellipse(cx: number, cy: number, rx: number, ry: number, c: number): void {
    ellipseSpans(rx, ry, (x, y) => {
      this.set(cx + x, cy + y, c);
      this.set(cx - x, cy + y, c);
      this.set(cx + x, cy - y, c);
      this.set(cx - x, cy - y, c);
    });
  }

  /** Midpoint ellipse, filled. */
  fillEllipse(cx: number, cy: number, rx: number, ry: number, c: number): void {
    ellipseSpans(rx, ry, (x, y) => {
      this.hline(cx - x, cx + x, cy + y, c);
      this.hline(cx - x, cx + x, cy - y, c);
    });
  }

  /** Scanline polygon fill (even-odd), sampled at pixel centers. */
  polygon(points: readonly Point[], c: number): void {
    const n = points.length;
    if (n < 3) return;
    let minY = Infinity;
    let maxY = -Infinity;
    for (const p of points) {
      if (p[1] < minY) minY = p[1];
      if (p[1] > maxY) maxY = p[1];
    }
    const xs: number[] = [];
    for (let y = Math.ceil(minY - 0.5); y <= Math.floor(maxY - 0.5); y++) {
      const sy = y + 0.5;
      xs.length = 0;
      for (let i = 0; i < n; i++) {
        const a = points[i] as Point;
        const b = points[(i + 1) % n] as Point;
        if ((a[1] <= sy && b[1] > sy) || (b[1] <= sy && a[1] > sy)) {
          xs.push(a[0] + ((sy - a[1]) / (b[1] - a[1])) * (b[0] - a[0]));
        }
      }
      xs.sort((p, q) => p - q);
      for (let k = 0; k + 1 < xs.length; k += 2) {
        const xa = Math.ceil((xs[k] as number) - 0.5);
        const xb = Math.floor((xs[k + 1] as number) - 0.5);
        if (xb >= xa) this.hline(xa, xb, y, c);
      }
    }
  }

  /** Fill a rectangle with an ordered dither of b over a at coverage t (0..1). */
  dither(x: number, y: number, w: number, h: number, a: number, b: number, t: number, size: 2 | 4 = 4): void {
    for (let yy = y; yy < y + h; yy++) {
      for (let xx = x; xx < x + w; xx++) {
        const useB = size === 2 ? dither2(xx, yy, t) : dither4(xx, yy, t);
        this.set(xx, yy, useB ? b : a);
      }
    }
  }

  /**
   * A stepped vertical transition from a (top) to b (bottom) across h rows,
   * using `steps` flat dither levels (for example 3 gives 25, 50, 75 percent).
   */
  ramp(x: number, y: number, w: number, h: number, a: number, b: number, steps = 3, size: 2 | 4 = 4): void {
    for (let j = 0; j < h; j++) {
      const level = Math.min(steps, Math.floor((j * steps) / h)) + 1;
      this.dither(x, y + j, w, 1, a, b, level / (steps + 1), size);
    }
  }

  /** Per-pixel paint over a rectangle; return CLEAR or a negative number to skip. */
  paint(x: number, y: number, w: number, h: number, fn: (x: number, y: number, current: number) => number): void {
    const x0 = Math.max(this.#x0, Math.floor(x));
    const y0 = Math.max(this.#y0, Math.floor(y));
    const x1 = Math.min(this.#x1, Math.floor(x + w));
    const y1 = Math.min(this.#y1, Math.floor(y + h));
    for (let yy = y0; yy < y1; yy++) {
      const row = yy * this.width;
      for (let xx = x0; xx < x1; xx++) {
        const c = fn(xx, yy, this.data[row + xx] as number);
        if (c >= 0 && c !== CLEAR) {
          this.data[row + xx] = c;
          if (this.#owner) this.#owner[row + xx] = this.#layer;
        }
      }
    }
  }

  /** Replace colors inside a rectangle through a lookup (index -> index). */
  remap(x: number, y: number, w: number, h: number, table: Readonly<Record<number, number>>): void {
    this.paint(x, y, w, h, (_x, _y, c) => table[c] ?? -1);
  }

  /** Draw a sprite; CLEAR pixels are skipped. `tint` paints every opaque pixel one color. */
  blit(s: Sprite, x: number, y: number, flipX = false, tint = -1): void {
    x = Math.floor(x);
    y = Math.floor(y);
    for (let j = 0; j < s.h; j++) {
      const ty = y + j;
      if (ty < this.#y0 || ty >= this.#y1) continue;
      for (let i = 0; i < s.w; i++) {
        const c = s.px[j * s.w + (flipX ? s.w - 1 - i : i)] as number;
        if (c === CLEAR) continue;
        const tx = x + i;
        if (tx < this.#x0 || tx >= this.#x1) continue;
        this.data[ty * this.width + tx] = tint >= 0 ? tint : c;
        if (this.#owner) this.#owner[ty * this.width + tx] = this.#layer;
      }
    }
  }

  /** Draw a sprite wrapped horizontally across the raster (for drifting bands). */
  blitWrapX(s: Sprite, x: number, y: number): void {
    const span = s.w;
    let start = ((Math.floor(x) % span) + span) % span;
    if (start > 0) start -= span;
    for (let ox = start; ox < this.width; ox += span) this.blit(s, ox, y);
  }
}

/** Midpoint ellipse walk over the first quadrant; calls plot(x, y) for each step. */
function ellipseSpans(rx: number, ry: number, plot: (x: number, y: number) => void): void {
  rx = Math.max(0, Math.round(rx));
  ry = Math.max(0, Math.round(ry));
  if (rx === 0 || ry === 0) {
    for (let y = 0; y <= ry; y++) plot(rx, y);
    for (let x = 0; x <= rx; x++) plot(x, 0);
    return;
  }
  const rx2 = rx * rx;
  const ry2 = ry * ry;
  let x = 0;
  let y = ry;
  let px = 0;
  let py = 2 * rx2 * y;
  let p = ry2 - rx2 * ry + 0.25 * rx2;
  while (px < py) {
    plot(x, y);
    x++;
    px += 2 * ry2;
    if (p < 0) p += ry2 + px;
    else {
      y--;
      py -= 2 * rx2;
      p += ry2 + px - py;
    }
  }
  p = ry2 * (x + 0.5) * (x + 0.5) + rx2 * (y - 1) * (y - 1) - rx2 * ry2;
  while (y >= 0) {
    plot(x, y);
    y--;
    py -= 2 * rx2;
    if (p > 0) p += rx2 - py;
    else {
      x++;
      px += 2 * ry2;
      p += rx2 - py + px;
    }
  }
}

/**
 * Parse a sprite from a string grid. One character per pixel, '.' is
 * transparent, and `legend` maps every other character to a palette index.
 * Leading and trailing whitespace on each row is ignored, blank rows dropped.
 */
export function sprite(art: string, legend: Readonly<Record<string, number>>): Sprite {
  const rows = art
    .split('\n')
    .map((r) => r.trim())
    .filter((r) => r.length > 0);
  const h = rows.length;
  let w = 0;
  for (const r of rows) w = Math.max(w, r.length);
  const px = new Uint8Array(w * h).fill(CLEAR);
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      const ch = row[x] as string;
      if (ch === '.') continue;
      const c = legend[ch];
      if (c === undefined) throw new Error(`sprite: no palette index for "${ch}"`);
      px[y * w + x] = c;
    }
  });
  return { w, h, px };
}

/** Make a transparent layer to draw into, later blitted as a sprite. */
export function layer(width: number, height: number): Raster {
  return new Raster(width, height, CLEAR);
}

/** Deterministic PRNG (mulberry32). Returns floats in [0, 1). */
export function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Stateless integer hash of up to three ints to [0, 1). */
export function hash(a: number, b = 0, c = 0): number {
  let h = Math.imul(a | 0, 0x27d4eb2d) ^ Math.imul((b | 0) + 0x632be5ab, 0x165667b1) ^ Math.imul((c | 0) + 0x5bd1e995, 0x9e3779b1);
  h = Math.imul(h ^ (h >>> 15), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}
