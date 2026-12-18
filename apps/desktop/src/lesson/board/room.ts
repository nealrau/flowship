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
/** Inside a 3D model: no place for words, but a line may cross it. */
const VEIL = 1.2;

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

  veil(b: Box): void {
    this.solid(b, VEIL);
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
      if (x < -MARGIN || x > this.width + MARGIN) sum += INK;
    }
    return sum;
  }

  /** The best place for something `w` by `h` near `target`: close, clear, and beside it rather than above. */
  near(target: Box, w: number, h: number, options: { gap?: number; top?: number } = {}): Box {
    return this.best(target, w, h, options).box;
  }

  /** The same, with how good a place it is: near 0 is close and clear. */
  best(target: Box, w: number, h: number, options: { gap?: number; top?: number } = {}): { box: Box; cost: number } {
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
        // The line back to its target should not run over what is drawn.
        const line = reach > 24 ? this.along(between(b, target)) * 2 : 0;
        const cost = this.cost(pad(b, 4)) * 8 + (reach - gap) * 0.4 + bias + line;
        if (cost < bestCost) {
          bestCost = cost;
          best = b;
        }
      }
      if (bestCost < 8) break;
    }
    return { box: best, cost: bestCost };
  }

  /** Beside a 3D model's frame, level with the part it is about; in a corner of the frame when there is no room. */
  besideFrame(frame: Box, part: Box, w: number, h: number): Box {
    const level = centre(part).y - h / 2;
    const spots: Box[] = [];
    for (const dy of [0, 26, -26, 52, -52, 84, -84, 120, -120]) {
      const y = level + dy;
      if (y < frame.y - 6 || y + h > frame.y + frame.h) continue;
      if (frame.x + frame.w + 16 + w <= this.width) spots.push(box(frame.x + frame.w + 16, y, w, h));
      if (frame.x - 16 - w >= 0) spots.push(box(frame.x - 16 - w, y, w, h));
    }
    const free = spots.find((b) => this.cost(pad(b, 5)) < 1);
    if (free) return free;
    const corners = [box(frame.x + 12, frame.y + 10, w, h), box(frame.x + frame.w - 12 - w, frame.y + 10, w, h), box(frame.x + 12, frame.y + frame.h - 34 - h, w, h)];
    const away = (b: Box) => Math.hypot(centre(b).x - centre(part).x, centre(b).y - centre(part).y);
    return corners.sort((a, b) => away(b) - away(a))[0]!;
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

export interface Way {
  line: Line;
  cost: number;
}

/** How far into the margins a line may go, in pixels. */
const MARGIN = 22;

/**
 * Ways for an arrow from one box to another, best first: gentle curves, and
 * lanes down the free column beside the pieces. Each leaves and arrives
 * square to a side and stops just clear of both boxes.
 */
export function ways(from: Box, to: Box, room: Room, gap = 8): Way[] {
  const out: Way[] = [];
  const add = (line: Line, extra = 0) => out.push({ line, cost: lengthOf(line) * 0.14 + turning(line) * 9 + room.along(line, [pad(from, 4), pad(to, 4)]) * 8 + extra });
  for (const s of SIDES) {
    for (const e of SIDES) {
      const a = side(from, s, gap);
      const b = side(to, e, gap);
      const d = Math.hypot(b.at.x - a.at.x, b.at.y - a.at.y);
      if (d < 4) continue;
      for (const reach of [0.28, 0.5, 0.85]) {
        const k = Math.max(18, d * reach);
        add(cubic(a.at, { x: a.at.x + a.out.x * k, y: a.at.y + a.out.y * k }, { x: b.at.x + b.out.x * k, y: b.at.y + b.out.y * k }, b.at));
      }
    }
  }
  // Out to the side, along a free column, and back in.
  for (const s of [1, 3] as const) {
    const [a, b] = [side(from, s, gap).at, side(to, s, gap).at];
    const lanes = s === 1 ? Array.from({ length: 24 }, (_, i) => Math.max(a.x, b.x) + 22 + i * 24).filter((x) => x < room.width).concat(Math.max(room.width + 12, a.x + 8)) : [Math.min(a.x, b.x) - 12];
    for (const x of lanes) if (Math.abs(b.y - a.y) > 40) add(lane(a, b, x));
  }
  return out.sort((p, q) => p.cost - q.cost);
}

/** A line out to `x`, along it, and back, with round corners. */
function lane(a: Pt, b: Pt, x: number): Line {
  const way = Math.sign(b.y - a.y);
  const r = (p: Pt) => Math.min(26, Math.abs(x - p.x), Math.abs(b.y - a.y) / 2);
  const [ra, rb] = [r(a), r(b)];
  const inA = Math.sign(x - a.x);
  const inB = Math.sign(x - b.x);
  const bow = 0.55;
  const corner = (p: Pt, c: Pt, q: Pt) => cubic(p, { x: p.x + (c.x - p.x) * bow, y: p.y + (c.y - p.y) * bow }, { x: q.x + (c.x - q.x) * bow, y: q.y + (c.y - q.y) * bow }, q, 3);
  const parts = [
    cubic(a, a, { x: x - inA * ra, y: a.y }, { x: x - inA * ra, y: a.y }, 6),
    corner({ x: x - inA * ra, y: a.y }, { x, y: a.y }, { x, y: a.y + way * ra }),
    cubic({ x, y: a.y + way * ra }, { x, y: a.y + way * ra }, { x, y: b.y - way * rb }, { x, y: b.y - way * rb }, 6),
    corner({ x, y: b.y - way * rb }, { x, y: b.y }, { x: x - inB * rb, y: b.y }),
    cubic({ x: x - inB * rb, y: b.y }, { x: x - inB * rb, y: b.y }, b, b, 6),
  ];
  return parts.flatMap((p, i) => (i ? p.slice(2) : p));
}

/** The best way from one box to another. */
export function route(from: Box, to: Box, room: Room): Line {
  const best = ways(from, to, room)[0];
  if (best) return best.line;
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
