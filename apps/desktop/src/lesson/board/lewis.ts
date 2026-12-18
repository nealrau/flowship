/*
 * Where the atoms of a Lewis structure go on paper, in bond lengths. A
 * molecule round one atom is drawn as a cross or a star; a chain runs to the
 * right with its side groups above and below; a ring is a ring. The chemistry
 * (bonds, lone pairs, charges) comes from models/chem.ts.
 */
import type { Molecule } from '../models/types';
import type { Pt } from './geometry';

export interface LewisLayout {
  w: number;
  h: number;
  /** Each atom's place, from (0, 0). */
  at: Pt[];
  /** Each atom's lone pairs, as directions from it in radians. */
  pairs: number[][];
  /** The order they are drawn in: each after one it is bonded to. */
  order: number[];
}

const TAU = Math.PI * 2;
const wrap = (a: number) => ((a % TAU) + TAU) % TAU;
/** The angle between two directions, 0 to pi. */
const between = (a: number, b: number) => {
  const d = Math.abs(wrap(a) - wrap(b));
  return Math.min(d, TAU - d);
};

export function layoutLewis(m: Pick<Molecule, 'atoms' | 'bonds'>): LewisLayout {
  const n = m.atoms.length;
  const near: number[][] = Array.from({ length: n }, () => []);
  for (const b of m.bonds) {
    if (!near[b.a] || !near[b.b] || b.a === b.b) continue;
    near[b.a]!.push(b.b);
    near[b.b]!.push(b.a);
  }
  const at: (Pt | undefined)[] = Array.from({ length: n });
  const order: number[] = [];
  const heavy = (i: number) => m.atoms[i]!.element !== 'H';

  const place = (i: number, p: Pt) => {
    at[i] = p;
    order.push(i);
  };

  /** Puts everything bonded to `i` round it, the groups it already has kept where they are. */
  const grow = (i: number) => {
    const here = at[i]!;
    const taken = near[i]!.filter((k) => at[k]).map((k) => Math.atan2(at[k]!.y - here.y, at[k]!.x - here.x));
    const next = near[i]!.filter((k) => !at[k]);
    // Chains first: a heavy neighbour goes straight on, hydrogens go to the sides.
    next.sort((a, b) => Number(heavy(b)) - Number(heavy(a)) || near[b]!.length - near[a]!.length);
    const groups = near[i]!.length + m.atoms[i]!.lonePairs;
    const slots = directions(groups, near[i]!.length, taken);
    for (const k of next) {
      const spot = slots.shift() ?? 0;
      place(k, { x: here.x + Math.cos(spot), y: here.y + Math.sin(spot) });
    }
    for (const k of next) if (near[k]!.length > 1) grow(k);
  };

  const ring = findRing(near);
  if (ring) {
    const r = 1 / (2 * Math.sin(Math.PI / ring.length));
    ring.forEach((i, k) => {
      const a = -Math.PI / 2 + (TAU * k) / ring.length;
      place(i, { x: r * Math.cos(a), y: r * Math.sin(a) });
    });
    // Side groups point away from the middle.
    for (const i of ring) {
      const out = Math.atan2(at[i]!.y, at[i]!.x);
      const side = near[i]!.filter((k) => !at[k]);
      side.forEach((k, j) => {
        const a = out + (j - (side.length - 1) / 2) * 0.95;
        place(k, { x: at[i]!.x + Math.cos(a), y: at[i]!.y + Math.sin(a) });
        if (near[k]!.length > 1) grow(k);
      });
    }
  }
  for (let i = 0; i < n; i++) {
    if (at[i]) continue;
    // Start at an end of the longest chain, or at the one central atom.
    const part = reach(near, i);
    const right = Math.max(-1.6, ...at.filter((p): p is Pt => !!p).map((p) => p.x));
    const start = chainEnd(near, part.filter(heavy).length ? part.filter(heavy) : part, heavy);
    place(start, { x: right + 1.6, y: 0 });
    grow(start);
  }
  const spots = spread(at as Pt[], m.bonds);

  // Lone pairs take the directions farthest from the bonds.
  const pairs = spots.map((p, i) => {
    const bonds = near[i]!.map((k) => Math.atan2(spots[k]!.y - p.y, spots[k]!.x - p.x));
    const out: number[] = [];
    for (let k = 0; k < Math.min(4, Math.max(0, m.atoms[i]!.lonePairs)); k++) {
      let best = 0;
      let bestGap = -1;
      for (let s = 0; s < 24; s++) {
        const a = (TAU * s) / 24 - Math.PI / 2;
        const gap = Math.min(Math.PI, ...[...bonds, ...out].map((b) => between(a, b)));
        // Ties go to the directions a person uses: level and upright.
        const score = Math.min(gap, 1.6) + (s % 6 === 0 ? 0.12 : 0);
        if (score > bestGap + 1e-6) {
          bestGap = score;
          best = a;
        }
      }
      out.push(best);
    }
    return out;
  });

  const xs = spots.map((p) => p.x);
  const ys = spots.map((p) => p.y);
  const [x0, y0] = [Math.min(...xs), Math.min(...ys)];
  return { w: Math.max(...xs) - x0, h: Math.max(...ys) - y0, at: spots.map((p) => ({ x: p.x - x0, y: p.y - y0 })), pairs, order };
}

/** Free directions round an atom with this many groups, best first. `taken` are the bonds it already has. */
function directions(groups: number, bonds: number, taken: number[]): number[] {
  const up = -Math.PI / 2;
  if (taken.length === 0) {
    if (bonds === 1) return [0];
    if (groups === 3) return bonds === 3 ? [up, Math.PI / 6, (Math.PI * 5) / 6] : [(Math.PI * 5) / 6, Math.PI / 6];
    if (bonds === 2) return [Math.PI, 0];
    // The first to be placed is a heavy neighbour, so a chain runs to the right.
    if (groups <= 4) return bonds === 3 ? [0, Math.PI, Math.PI / 2] : [0, up, Math.PI / 2, Math.PI];
    return Array.from({ length: bonds }, (_, k) => up + (TAU * k) / bonds);
  }
  const from = taken[0]!;
  if (groups === 3 && taken.length === 1) return bonds === 2 ? [from + (TAU / 3) * (Math.cos(from) > 0.9 || Math.cos(from) < -0.9 ? -1 : 1)] : [from - TAU / 3, from + TAU / 3];
  const all = [Math.PI, Math.PI / 2, -Math.PI / 2].map((d) => from + d);
  const free = all.filter((a) => taken.every((t) => between(a, t) > 0.6));
  while (free.length < bonds - taken.length) {
    // More than four groups: halfway between the widest two.
    const list = [...taken, ...free].map(wrap).sort((a, b) => a - b);
    let [gap, spot] = [0, 0];
    list.forEach((a, k) => {
      const b = k + 1 < list.length ? list[k + 1]! : list[0]! + TAU;
      if (b - a > gap) [gap, spot] = [b - a, (a + b) / 2];
    });
    free.push(spot);
  }
  return free;
}

function reach(near: number[][], from: number): number[] {
  const seen = new Set([from]);
  const todo = [from];
  while (todo.length) for (const k of near[todo.pop()!]!) if (!seen.has(k)) todo.push((seen.add(k), k));
  return [...seen];
}

/** One end of the longest chain among these atoms; a lone centre when the rest only hangs off it. */
function chainEnd(near: number[][], among: number[], heavy: (i: number) => boolean): number {
  const centre = among.filter((i) => near[i]!.length > 1);
  if (centre.length === 0) return among[0]!;
  if (centre.length === 1) return centre[0]!;
  const inside = new Set(centre);
  const walk = (from: number) => {
    const dist = new Map([[from, 0]]);
    const todo = [from];
    for (let i = 0; i < todo.length; i++) for (const k of near[todo[i]!]!) if (inside.has(k) && !dist.has(k)) (dist.set(k, dist.get(todo[i]!)! + 1), todo.push(k));
    return todo.at(-1)!;
  };
  const end = walk(centre[0]!);
  const other = walk(end);
  // Read from the carbon end: CH3 CH2 OH, not HO CH2 CH3.
  const hydrogens = (i: number) => near[i]!.filter((k) => !heavy(k)).length;
  return hydrogens(other) > hydrogens(end) ? other : end;
}

/** The first ring found, in order round it. */
function findRing(near: number[][]): number[] | null {
  const parent = new Map<number, number>();
  for (let s = 0; s < near.length; s++) {
    if (parent.has(s)) continue;
    parent.set(s, -1);
    const todo = [s];
    for (let t = 0; t < todo.length; t++) {
      const i = todo[t]!;
      for (const k of near[i]!) {
        if (k === parent.get(i)) continue;
        if (!parent.has(k)) {
          parent.set(k, i);
          todo.push(k);
          continue;
        }
        // Two ways to the same atom: the ring is both paths up to where they meet.
        const up = (x: number) => {
          const path = [x];
          while (parent.get(path.at(-1)!)! >= 0) path.push(parent.get(path.at(-1)!)!);
          return path;
        };
        const [a, b] = [up(i), up(k)];
        const meet = a.find((x) => b.includes(x))!;
        return [...a.slice(0, a.indexOf(meet) + 1), ...b.slice(0, b.indexOf(meet)).reverse()];
      }
    }
  }
  return null;
}

/** Moves atoms that landed on each other apart, keeping bonds near one length. */
function spread(at: Pt[], bonds: readonly { a: number; b: number }[]): Pt[] {
  const p = at.map((q) => ({ ...q }));
  const close = () => p.some((a, i) => p.some((b, j) => j > i && Math.hypot(a.x - b.x, a.y - b.y) < 0.72));
  for (let pass = 0; pass < 200 && close(); pass++) {
    for (let i = 0; i < p.length; i++) {
      for (let j = i + 1; j < p.length; j++) {
        const dx = p[j]!.x - p[i]!.x || 0.01 * (j - i);
        const dy = p[j]!.y - p[i]!.y || 0.013;
        const d = Math.hypot(dx, dy);
        if (d >= 0.95) continue;
        const push = ((0.95 - d) / d) * 0.25;
        p[i]!.x -= dx * push;
        p[i]!.y -= dy * push;
        p[j]!.x += dx * push;
        p[j]!.y += dy * push;
      }
    }
    for (const { a, b } of bonds) {
      const dx = p[b]!.x - p[a]!.x;
      const dy = p[b]!.y - p[a]!.y;
      const d = Math.hypot(dx, dy) || 1;
      const pull = ((d - 1) / d) * 0.3;
      p[a]!.x += dx * pull;
      p[a]!.y += dy * pull;
      p[b]!.x -= dx * pull;
      p[b]!.y -= dy * pull;
    }
  }
  return p;
}
