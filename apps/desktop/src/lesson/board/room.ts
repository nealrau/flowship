/*
 * What is on the board already, as a grid of small cells, so notes go where
 * there is room and arrows find a way between words. Ink fills the cells it
 * touches; a piece that may still be drawn in (a sketch, a 3D model) also
 * costs a little everywhere inside its frame.
 */
import { box, centre, cubic, edgeToward, lengthOf, pad, type Box, type Line, type Pt } from './geometry';

/** The grid's step on the board. A sketch uses a finer one for its own labels. */
const CELL = 10;
const INK = 4;
const SOFT = 0.1;

export class Room {
  private cells = new Map<number, number>();

  constructor(
    readonly width: number,
    private readonly cell = CELL,
  ) {}

  private key(x: number, y: number): number {
    return Math.floor(y / this.cell) * 4096 + Math.floor(x / this.cell) + 2048;
  }

  private fill(x: number, y: number, cost: number): void {
    const k = this.key(x, y);
    this.cells.set(k, Math.max(cost, this.cells.get(k) ?? 0));
  }

  ink(line: Line, dx = 0, dy = 0): void {
    for (let i = 0; i < line.length; i += 2) this.fill(line[i]! + dx, line[i + 1]! + dy, INK);
  }

  solid(b: Box, cost: number = INK): void {
    for (let y = b.y + 1; y < b.y + b.h + this.cell; y += this.cell) for (let x = b.x + 1; x < b.x + b.w + this.cell; x += this.cell) this.fill(Math.min(x, b.x + b.w), Math.min(y, b.y + b.h), cost);
  }

  soft(b: Box): void {
    this.solid(b, SOFT);
  }

  /** How much is in the way inside a box: 0 is empty. */
  cost(b: Box): number {
    let sum = 0;
    for (let y = b.y; y < b.y + b.h + this.cell; y += this.cell) for (let x = b.x; x < b.x + b.w + this.cell; x += this.cell) sum += this.cells.get(this.key(Math.min(x, b.x + b.w), Math.min(y, b.y + b.h))) ?? 0;
    return sum;
  }

  along(line: Line, skip: readonly Box[] = []): number {
    let sum = 0;
    let last = NaN;
    for (let i = 0; i < line.length; i += 2) {
      const [x, y] = [line[i]!, line[i + 1]!];
      const k = this.key(x, y);
      if (k === last || skip.some((b) => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)) continue;
      last = k;
      sum += this.cells.get(k) ?? 0;
      if (x < 0 || x > this.width) sum += INK;
    }
    return sum;
  }

  /** The best place for something `w` by `h` near `target`: close, clear, and beside it rather than above. */
  near(target: Box, w: number, h: number, options: { gap?: number; top?: number; prefer?: Pt } = {}): Box {
    const gap = options.gap ?? 20;
    const top = options.top ?? 0;
    const c = centre(target);
    let best = box(Math.max(0, Math.min(this.width - w, target.x + target.w + gap)), Math.max(top, c.y - h / 2), w, h);
    let bestCost = Infinity;
    for (const reach of [gap, gap + 22, gap + 50, gap + 90, gap + 140, gap + 200]) {
      const spots: [x: number, y: number, bias: number][] = [
        [target.x + target.w + reach, c.y - h / 2, 0],
        [target.x + target.w + reach, target.y - h, 3],
        [target.x + target.w + reach, target.y + target.h, 3],
        [c.x - w / 2, target.y + target.h + reach, 6],
        [target.x - reach - w, c.y - h / 2, 6],
        [c.x - w / 2, target.y - reach - h, 7],
        [target.x - reach - w, target.y - h, 9],
        [target.x - reach - w, target.y + target.h, 9],
      ];
      for (const [x, y, bias] of spots) {
        if (x < 0 || x + w > this.width || y < top) continue;
        const b = box(x, y, w, h);
        const away = options.prefer ? Math.hypot(centre(b).x - options.prefer.x, centre(b).y - options.prefer.y) * 0.05 : 0;
        // The line back to its target should not run over what is drawn.
        const line = reach > 24 ? this.along(between(b, target)) * 2 : 0;
        const cost = this.cost(pad(b, 4)) * 8 + (reach - gap) * 0.4 + bias + away + line;
        if (cost < bestCost) {
          bestCost = cost;
          best = b;
        }
      }
      if (bestCost < 8) break;
    }
    return best;
  }
}

/** A straight line from one box's edge to another's, for costing. */
function between(a: Box, b: Box): Line {
  const [p, q] = [edgeToward(a, centre(b)), edgeToward(b, centre(a))];
  const n = Math.max(2, Math.ceil(Math.hypot(q.x - p.x, q.y - p.y) / CELL));
  return Array.from({ length: (n + 1) * 2 }, (_, i) => (i % 2 ? p.y + ((q.y - p.y) * (i >> 1)) / n : p.x + ((q.x - p.x) * (i >> 1)) / n));
}

/** A point on a box's side, and the way out from it. */
const side = (b: Box, s: 0 | 1 | 2 | 3, gap: number): { at: Pt; out: Pt } => {
  const c = centre(b);
  if (s === 0) return { at: { x: c.x, y: b.y - gap }, out: { x: 0, y: -1 } };
  if (s === 1) return { at: { x: b.x + b.w + gap, y: c.y }, out: { x: 1, y: 0 } };
  if (s === 2) return { at: { x: c.x, y: b.y + b.h + gap }, out: { x: 0, y: 1 } };
  return { at: { x: b.x - gap, y: c.y }, out: { x: -1, y: 0 } };
};

const SIDES = [0, 1, 2, 3] as const;

/** An arrow's path from one box to another: the shortest that keeps off what is written. It leaves and arrives square to their sides, just clear of both. */
export function route(from: Box, to: Box, room: Room, gap = 7): Line {
  let best: Line = [];
  let bestCost = Infinity;
  for (const s of SIDES) {
    for (const e of SIDES) {
      const a = side(from, s, gap);
      const b = side(to, e, gap);
      const d = Math.hypot(b.at.x - a.at.x, b.at.y - a.at.y);
      if (d < 4) continue;
      for (const reach of [0.28, 0.5, 0.85, 1.3]) {
        const k = Math.max(18, d * reach);
        const line = cubic(a.at, { x: a.at.x + a.out.x * k, y: a.at.y + a.out.y * k }, { x: b.at.x + b.out.x * k, y: b.at.y + b.out.y * k }, b.at);
        const cost = lengthOf(line) * 0.14 + turning(line) * 9 + room.along(line, [pad(from, 4), pad(to, 4)]) * 8;
        if (cost < bestCost) {
          bestCost = cost;
          best = line;
        }
      }
    }
  }
  if (best.length) return best;
  const [a, b] = [centre(from), centre(to)];
  return [a.x, a.y, b.x, b.y];
}

/** How much a path bends in all, in radians. */
function turning(line: Line): number {
  let sum = 0;
  for (let i = 4; i < line.length; i += 2) {
    const [px, py] = [line[i - 2]! - line[i - 4]!, line[i - 1]! - line[i - 3]!];
    const [dx, dy] = [line[i]! - line[i - 2]!, line[i + 1]! - line[i - 1]!];
    sum += Math.abs(Math.atan2(px * dy - py * dx, px * dx + py * dy));
  }
  return sum;
}
