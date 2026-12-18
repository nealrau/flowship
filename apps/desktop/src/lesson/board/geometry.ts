/*
 * Geometry for the lesson board: points, boxes, smooth curves, and shapes
 * drawn the way a steady hand draws them. Everything is seeded, so a board
 * drawn again (a resize, a reload) looks exactly the same. Lines, arrows and
 * polygons start and end exactly where they were asked to.
 */

export interface Pt {
  x: number;
  y: number;
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A pen path: x, y, x, y, ... close enough together to look smooth. */
export type Line = number[];

export const box = (x: number, y: number, w: number, h: number): Box => ({ x, y, w, h });
export const centre = (b: Box): Pt => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });
export const pad = (b: Box, by: number, byY = by): Box => ({ x: b.x - by, y: b.y - byY, w: b.w + by * 2, h: b.h + byY * 2 });
export const shift = (b: Box, dx: number, dy: number): Box => ({ ...b, x: b.x + dx, y: b.y + dy });
export const overlaps = (a: Box, b: Box): boolean => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

export function union(boxes: readonly Box[]): Box {
  if (boxes.length === 0) return box(0, 0, 0, 0);
  const x = Math.min(...boxes.map((b) => b.x));
  const y = Math.min(...boxes.map((b) => b.y));
  return box(x, y, Math.max(...boxes.map((b) => b.x + b.w)) - x, Math.max(...boxes.map((b) => b.y + b.h)) - y);
}

export function bounds(line: Line): Box {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (let i = 0; i < line.length; i += 2) {
    x0 = Math.min(x0, line[i]!);
    x1 = Math.max(x1, line[i]!);
    y0 = Math.min(y0, line[i + 1]!);
    y1 = Math.max(y1, line[i + 1]!);
  }
  return x0 > x1 ? box(0, 0, 0, 0) : box(x0, y0, x1 - x0, y1 - y0);
}

export function lengthOf(line: Line): number {
  let sum = 0;
  for (let i = 2; i < line.length; i += 2) sum += Math.hypot(line[i]! - line[i - 2]!, line[i + 1]! - line[i - 1]!);
  return sum;
}

export const moved = (line: Line, dx: number, dy: number): Line => line.map((v, i) => (i % 2 ? v + dy : v + dx));

/* ------------------------------------------------------------ a steady hand */

/** Repeatable random numbers from 0 to 1 (mulberry32). */
export function random(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** A seed from words, so the same piece is always drawn the same way. */
export function seedOf(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

/* ------------------------------------------------------------------ curves */

/** A smooth curve through the points (centripetal Catmull-Rom), sampled every `step`. It never overshoots into loops. */
export function smooth(points: readonly Pt[], step = 2, closed = false): Line {
  const p = points.filter((q, i) => i === 0 || Math.hypot(q.x - points[i - 1]!.x, q.y - points[i - 1]!.y) > 1e-6);
  if (p.length === 0) return [];
  if (p.length === 1) return [p[0]!.x, p[0]!.y];
  if (p.length === 2 && !closed) return straight(p[0]!, p[1]!, step);
  const n = p.length;
  const at = (i: number): Pt => {
    if (closed) return p[((i % n) + n) % n]!;
    if (i < 0) return { x: 2 * p[0]!.x - p[1]!.x, y: 2 * p[0]!.y - p[1]!.y };
    if (i >= n) return { x: 2 * p[n - 1]!.x - p[n - 2]!.x, y: 2 * p[n - 1]!.y - p[n - 2]!.y };
    return p[i]!;
  };
  const out: Line = [p[0]!.x, p[0]!.y];
  for (let i = 0; i < (closed ? n : n - 1); i++) {
    const [a, b, c, d] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
    const knot = (u: Pt, v: Pt) => Math.max(1e-3, Math.sqrt(Math.hypot(v.x - u.x, v.y - u.y)));
    const [t1, t2, t3] = [knot(a, b), knot(b, c), knot(c, d)];
    // Bezier handles of the centripetal curve.
    const handle = (u: Pt, v: Pt, w: Pt, ta: number, tb: number): Pt => ({
      x: (ta * ta * w.x - tb * tb * u.x + (2 * ta * ta + 3 * ta * tb + tb * tb) * v.x) / (3 * ta * (ta + tb)),
      y: (ta * ta * w.y - tb * tb * u.y + (2 * ta * ta + 3 * ta * tb + tb * tb) * v.y) / (3 * ta * (ta + tb)),
    });
    const h1 = handle(a, b, c, t1, t2);
    const h2 = handle(d, c, b, t3, t2);
    bezierInto(out, b, h1, h2, c, step);
  }
  return out;
}

function bezierInto(out: Line, a: Pt, b: Pt, c: Pt, d: Pt, step: number) {
  const rough = Math.hypot(b.x - a.x, b.y - a.y) + Math.hypot(c.x - b.x, c.y - b.y) + Math.hypot(d.x - c.x, d.y - c.y);
  const n = Math.max(1, Math.min(400, Math.ceil(rough / step)));
  for (let k = 1; k <= n; k++) {
    const t = k / n;
    const u = 1 - t;
    out.push(u * u * u * a.x + 3 * u * u * t * b.x + 3 * u * t * t * c.x + t * t * t * d.x, u * u * u * a.y + 3 * u * u * t * b.y + 3 * u * t * t * c.y + t * t * t * d.y);
  }
}

/** One bezier curve from `a` to `d`. */
export function cubic(a: Pt, b: Pt, c: Pt, d: Pt, step = 4): Line {
  const out: Line = [a.x, a.y];
  bezierInto(out, a, b, c, d, step);
  return out;
}

function straight(a: Pt, b: Pt, step: number): Line {
  const n = Math.max(1, Math.min(600, Math.ceil(Math.hypot(b.x - a.x, b.y - a.y) / step)));
  const out: Line = [];
  for (let k = 0; k <= n; k++) out.push(a.x + ((b.x - a.x) * k) / n, a.y + ((b.y - a.y) * k) / n);
  return out;
}

/** A quadratic curve from `a` to `b`, bent toward `c`. */
export function bend(a: Pt, c: Pt, b: Pt, step = 3): Line {
  const out: Line = [a.x, a.y];
  bezierInto(out, a, { x: a.x + (2 / 3) * (c.x - a.x), y: a.y + (2 / 3) * (c.y - a.y) }, { x: b.x + (2 / 3) * (c.x - b.x), y: b.y + (2 / 3) * (c.y - b.y) }, b, step);
  return out;
}

/* ------------------------------------------------- shapes a hand would draw */

/** A straight line with a hand's slight bow and tremor. Its ends are exact. */
export function handLine(a: Pt, b: Pt, rand: () => number, loose = 1): Line {
  const d = Math.hypot(b.x - a.x, b.y - a.y);
  if (d < 1) return [a.x, a.y, b.x, b.y];
  const nx = -(b.y - a.y) / d;
  const ny = (b.x - a.x) / d;
  const bow = (rand() - 0.5) * Math.min(5, d * 0.022) * loose;
  const wave = (rand() - 0.5) * Math.min(1.6, d * 0.008) * loose;
  const phase = rand() * Math.PI * 2;
  const turns = 1.2 + rand() * 1.4;
  const n = Math.max(2, Math.min(400, Math.ceil(d / 3)));
  const out: Line = [];
  for (let k = 0; k <= n; k++) {
    const t = k / n;
    const off = (bow * 4 * t * (1 - t) + wave * Math.sin(phase + t * turns * Math.PI * 2)) * (k === 0 || k === n ? 0 : 1);
    const hold = Math.min(1, t * 8, (1 - t) * 8);
    out.push(a.x + (b.x - a.x) * t + nx * off * hold, a.y + (b.y - a.y) * t + ny * off * hold);
  }
  return out;
}

/**
 * An ellipse in one go: the pen starts near the top, goes round, and overlaps
 * its start a little. `square` above 2 fills out its corners, for a ring
 * round a line of words.
 */
export function handEllipse(c: Pt, rx: number, ry: number, rand: () => number, loose = 1, square = 2): Line {
  const round = (v: number) => (square === 2 ? v : Math.sign(v) * Math.abs(v) ** (2 / square));
  const r = Math.max(rx, ry);
  const from = -Math.PI * (0.62 + rand() * 0.18);
  const sweep = Math.PI * 2 + 0.16 + rand() * 0.14;
  const wob = Math.min(2.4, r * 0.022) * loose;
  const p1 = rand() * 6.28;
  const p2 = rand() * 6.28;
  const drift = Math.min(3, r * 0.028) * loose * (rand() > 0.5 ? 1 : -1);
  const n = Math.max(24, Math.min(360, Math.ceil((sweep * r) / 2.5)));
  const out: Line = [];
  for (let k = 0; k <= n; k++) {
    const t = k / n;
    const a = from + sweep * t;
    const w = wob * (0.6 * Math.sin(a * 2 + p1) + 0.4 * Math.sin(a * 3 + p2)) + drift * (t - 0.5);
    out.push(c.x + round(Math.cos(a)) * (rx + w), c.y + round(Math.sin(a)) * (ry + w));
  }
  return out;
}

/** A ring round a box of words or a drawing: an oval, fuller when the box is wide. */
export function ring(b: Box, rand: () => number, tight = false): { line: Line; box: Box } {
  const wide = b.w > b.h * 2;
  const small = Math.max(b.w, b.h) < 60;
  const [rx, ry] = wide ? (tight ? [b.w / 2 + 8, b.h / 2 + 6] : [b.w / 2 + 13, b.h / 2 + 10]) : small ? [b.w * 0.6 + 9, b.h * 0.6 + 7] : [b.w * 0.56 + 10, b.h * 0.56 + 9];
  const c = centre(b);
  return { line: handEllipse(c, rx, ry, rand, 1.3, wide ? 4.6 : small ? 2.2 : 3), box: box(c.x - rx, c.y - ry, rx * 2, ry * 2) };
}

/** Where a line from `from` meets the oval that fills a box. */
export function onOval(b: Box, from: Pt, gap = 0): Pt {
  const c = centre(b);
  const [dx, dy] = [from.x - c.x, from.y - c.y];
  const t = Math.hypot(dx / (b.w / 2 + gap || 1), dy / (b.h / 2 + gap || 1)) || 1;
  return { x: c.x + dx / t, y: c.y + dy / t };
}

/** The corners joined by hand-drawn lines, in one stroke. The pen lands on every corner. */
export function handPoly(points: readonly Pt[], closed: boolean, rand: () => number, loose = 1): Line {
  const p = closed && points.length > 2 ? [...points, points[0]!] : points;
  const out: Line = [];
  for (let i = 1; i < p.length; i++) {
    const seg = handLine(p[i - 1]!, p[i]!, rand, loose);
    out.push(...(i === 1 ? seg : seg.slice(2)));
  }
  return out;
}

export const corners = (b: Box): Pt[] => [
  { x: b.x, y: b.y },
  { x: b.x + b.w, y: b.y },
  { x: b.x + b.w, y: b.y + b.h },
  { x: b.x, y: b.y + b.h },
];

/** A box with softly rounded corners, one stroke. */
export function handBox(b: Box, rand: () => number, radius = 7, loose = 1): Line {
  const r = Math.min(radius, b.w / 2, b.h / 2);
  const [x, y, w, h] = [b.x, b.y, b.w, b.h];
  const side = (p: Pt, q: Pt) => handLine(p, q, rand, loose * 0.8);
  const out: Line = [];
  const add = (l: Line) => out.push(...(out.length ? l.slice(2) : l));
  add(side({ x: x + r, y }, { x: x + w - r, y }));
  add(bend({ x: x + w - r, y }, { x: x + w, y }, { x: x + w, y: y + r }, 2));
  add(side({ x: x + w, y: y + r }, { x: x + w, y: y + h - r }));
  add(bend({ x: x + w, y: y + h - r }, { x: x + w, y: y + h }, { x: x + w - r, y: y + h }, 2));
  add(side({ x: x + w - r, y: y + h }, { x: x + r, y: y + h }));
  add(bend({ x: x + r, y: y + h }, { x, y: y + h }, { x, y: y + h - r }, 2));
  add(side({ x, y: y + h - r }, { x, y: y + r }));
  add(bend({ x, y: y + r }, { x, y }, { x: x + r + 3, y: y - 0.6 }, 2));
  return out;
}

/** The two barbs of an arrowhead in one stroke, its tip exactly on the end of `shaft`. */
export function arrowHead(shaft: Line, size: number, rand: () => number): Line {
  const n = shaft.length;
  const tip = { x: shaft[n - 2]!, y: shaft[n - 1]! };
  // The direction the shaft arrives from, measured a little way back so a wobble does not tilt the head.
  let i = n - 4;
  while (i > 0 && Math.hypot(tip.x - shaft[i]!, tip.y - shaft[i + 1]!) < size) i -= 2;
  i = Math.max(0, i);
  const a = Math.atan2(tip.y - shaft[i + 1]!, tip.x - shaft[i]!);
  const barb = (side: number): Pt => {
    const spread = 0.46 + rand() * 0.08;
    const len = size * (0.94 + rand() * 0.12);
    return { x: tip.x - Math.cos(a + side * spread) * len, y: tip.y - Math.sin(a + side * spread) * len };
  };
  const one = barb(1);
  const two = barb(-1);
  return [...handLine(one, tip, rand, 0.6), ...handLine(tip, two, rand, 0.6).slice(2)];
}

/** A marker run back and forth over a box, for a wash, a highlight or the eraser. `gap` is the distance between runs. */
export function scribble(b: Box, gap: number, rand: () => number, slope = 0.35): Line {
  const points: Pt[] = [];
  const n = Math.max(1, Math.ceil(b.w / gap));
  const lean = b.h * slope;
  for (let k = 0; k <= n; k++) {
    const x = b.x + (b.w * k) / n;
    const jog = (rand() - 0.5) * gap * 0.3;
    const down = { x: x - lean / 2 + jog, y: b.y + b.h };
    const up = { x: x + lean / 2 + jog, y: b.y };
    if (k % 2) points.push(up, down);
    else points.push(down, up);
  }
  return handPoly(points, false, rand, 0.5);
}

/** Straight parallel lines across a shape (hatching), each its own stroke, cut to the polygon. */
export function hatch(polygon: readonly Pt[], gap: number, rand: () => number, angle = -Math.PI / 4): Line[] {
  const [c, s] = [Math.cos(-angle), Math.sin(-angle)];
  const turned = polygon.map((p) => ({ x: p.x * c - p.y * s, y: p.x * s + p.y * c }));
  const ys = turned.map((p) => p.y);
  const back = (x: number, y: number): Pt => ({ x: x * c + y * s, y: -x * s + y * c });
  const out: Line[] = [];
  let flip = false;
  for (let y = Math.min(...ys) + gap * 0.6; y < Math.max(...ys); y += gap) {
    const hits: number[] = [];
    for (let i = 0; i < turned.length; i++) {
      const a = turned[i]!;
      const b = turned[(i + 1) % turned.length]!;
      if (a.y <= y === b.y <= y) continue;
      hits.push(a.x + ((y - a.y) / (b.y - a.y)) * (b.x - a.x));
    }
    hits.sort((p, q) => p - q);
    for (let i = 0; i + 1 < hits.length; i += 2) {
      const inset = Math.min(1.5, (hits[i + 1]! - hits[i]!) * 0.1);
      const [from, to] = [back(hits[i]! + inset, y), back(hits[i + 1]! - inset, y)];
      out.push(flip ? handLine(to, from, rand, 0.4) : handLine(from, to, rand, 0.4));
    }
    flip = !flip;
  }
  return out;
}

export const toPoints = (flat: readonly number[]): Pt[] => {
  const out: Pt[] = [];
  for (let i = 0; i + 1 < flat.length; i += 2) out.push({ x: flat[i]!, y: flat[i + 1]! });
  return out;
};

/** Where the segment from a box's centre toward `to` leaves the box. */
export function edgeToward(b: Box, to: Pt): Pt {
  const c = centre(b);
  const dx = to.x - c.x;
  const dy = to.y - c.y;
  if (Math.abs(dx) < 1e-6 && Math.abs(dy) < 1e-6) return c;
  const k = Math.min(dx === 0 ? Infinity : b.w / 2 / Math.abs(dx), dy === 0 ? Infinity : b.h / 2 / Math.abs(dy));
  return { x: c.x + dx * k, y: c.y + dy * k };
}
