/**
 * Pixel grid to SVG path data, shared by PixelIcon and the build scripts.
 *
 * Pixels with the same value are merged into horizontal runs, and a run that
 * repeats with the same span on the next row grows into a taller rectangle.
 * Each rectangle becomes one subpath, so a typical icon renders as a single
 * <path> per tone with a handful of subpaths instead of dozens of <rect>s.
 * All coordinates are integers, which keeps edges crisp at integer scales.
 *
 * Only a type import, so Node can load this file directly.
 */

export interface PixelRect {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

interface MutableRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Rectangles covering every pixel in `grid` whose character equals `value`. */
export function gridRects(grid: readonly string[], value: string): PixelRect[] {
  const rects: MutableRect[] = [];
  let open = new Map<string, MutableRect>();
  grid.forEach((row, y) => {
    const next = new Map<string, MutableRect>();
    let x = 0;
    while (x < row.length) {
      if (row[x] !== value) {
        x++;
        continue;
      }
      let end = x;
      while (end < row.length && row[end] === value) end++;
      const key = `${x}:${end - x}`;
      const above = open.get(key);
      if (above) {
        above.h++;
        next.set(key, above);
      } else {
        const rect = { x, y, w: end - x, h: 1 };
        rects.push(rect);
        next.set(key, rect);
      }
      x = end;
    }
    open = next;
  });
  return rects;
}

/** SVG path data (`d`) for every pixel in `grid` whose character equals `value`. */
export function gridPath(grid: readonly string[], value: string): string {
  return gridRects(grid, value)
    .map(({ x, y, w, h }) => `M${x} ${y}h${w}v${h}h-${w}z`)
    .join('');
}
