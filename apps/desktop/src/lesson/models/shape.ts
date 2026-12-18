/*
 * Where atoms go. Around each atom its bonds and lone pairs push each other as
 * far apart as they can, a lone pair and a double bond a little harder than a
 * single bond. A molecule with one centre is exact at that point; a chain or a
 * ring is then settled so every bond length and angle fits as well as it can.
 */

export type Vec = [number, number, number];

export const add = (a: Vec, b: Vec): Vec => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
export const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const mul = (a: Vec, k: number): Vec => [a[0] * k, a[1] * k, a[2] * k];
export const dot = (a: Vec, b: Vec): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: Vec, b: Vec): Vec => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const len = (a: Vec): number => Math.hypot(a[0], a[1], a[2]);
export const unit = (a: Vec): Vec => (len(a) > 1e-9 ? mul(a, 1 / len(a)) : [0, 1, 0]);
export const degrees = (a: Vec, b: Vec): number => (Math.acos(Math.max(-1, Math.min(1, dot(unit(a), unit(b))))) * 180) / Math.PI;
/** Any direction square to `a`. */
export const square = (a: Vec): Vec => unit(cross(a, Math.abs(unit(a)[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0]));

/** Turns `v` about the unit `axis` by `t` radians. */
export function spin(v: Vec, axis: Vec, t: number): Vec {
  const c = Math.cos(t), s = Math.sin(t);
  return add(add(mul(v, c), mul(cross(axis, v), s)), mul(axis, dot(axis, v) * (1 - c)));
}

/** The shortest turn that takes unit `from` to unit `to`, applied to `v`. */
function align(v: Vec, from: Vec, to: Vec): Vec {
  const c = dot(from, to);
  if (c > 0.999999) return v;
  if (c < -0.999999) return spin(v, square(from), Math.PI);
  return spin(v, unit(cross(from, to)), Math.acos(c));
}

/* -------------------------------------------------- groups around one atom */

/*
 * How hard each group pushes, next to 1 for a single bond, with a push that
 * falls as the sixth power of the distance. Solving the balance for ammonia
 * (107 degrees) gives 1.42 for a lone pair, and the same value puts water at
 * 104.8; NO2 (134) gives 0.4 for one electron alone; ethylene gives the extra
 * of a double bond.
 */
const LONE = 1.42;
const ODD = 0.4;
const PER_ORDER = 0.25;
const POWER = 6;

const t3 = Math.sqrt(3) / 2;
const k = 1 / Math.sqrt(3);
/** The even arrangements, with the places a lone pair takes first. */
const EVEN: Vec[][] = [
  [],
  [[1, 0, 0]],
  [[-1, 0, 0], [1, 0, 0]],
  [[0, 1, 0], [-t3, -0.5, 0], [t3, -0.5, 0]],
  [[k, k, k], [-k, k, -k], [-k, -k, k], [k, -k, -k]],
  // Three around the middle first: a lone pair sits there, where it has the most room.
  [[1, 0, 0], [-0.5, 0, t3], [-0.5, 0, -t3], [0, 1, 0], [0, -1, 0]],
  // Two lone pairs sit opposite each other.
  [[0, 1, 0], [0, -1, 0], [1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 0, -1]],
  [[0, 1, 0], [0, -1, 0], ...[0, 1, 2, 3, 4].map((i): Vec => [Math.cos((i * 2 * Math.PI) / 5), 0, Math.sin((i * 2 * Math.PI) / 5)])],
];

function spread(n: number, lone: number): Vec[] {
  // Six bonds and a lone pair: the pair comes out through a face of the octahedron.
  if (n === 7 && lone === 1) return [[k, k, k], ...EVEN[6]!];
  if (n < EVEN.length) return EVEN[n]!.map((v): Vec => [...v]);
  return Array.from({ length: n }, (_, i): Vec => {
    const y = 1 - (2 * (i + 0.5)) / n, r = Math.sqrt(1 - y * y), a = i * 2.399963;
    return [r * Math.cos(a), y, r * Math.sin(a)];
  });
}

/** Lets the groups push each other until nothing moves. The first `fixed` stay where they are. */
function settle(dirs: Vec[], weights: number[], fixed = 0): void {
  for (let round = 0; round < 600; round++) {
    let most = 0;
    let stiff = 0;
    const push = dirs.map((a, i): Vec => {
      let f: Vec = [0, 0, 0];
      let own = 0;
      if (i < fixed) return f;
      for (let j = 0; j < dirs.length; j++) {
        if (j === i) continue;
        const d = sub(a, dirs[j]!);
        const l = Math.max(0.2, len(d));
        const w = (weights[i]! * weights[j]!) / l ** (POWER + 2);
        f = add(f, mul(d, w));
        own += w * (POWER + 1);
      }
      stiff = Math.max(stiff, own);
      return sub(f, mul(a, dot(f, a)));
    });
    for (const f of push) most = Math.max(most, len(f));
    if (most < 1e-7) break;
    // The longest step that cannot overshoot, and never more than a few degrees at once.
    const go = Math.min(0.45 / stiff, 0.12 / most);
    for (let i = fixed; i < dirs.length; i++) dirs[i] = unit(add(dirs[i]!, mul(push[i]!, go)));
  }
}

export interface Around {
  /** Average order of each bond, in the order of the neighbours. */
  orders: number[];
  /** The neighbours' pull on electrons: the strongest take the ends of a bipyramid. */
  pulls: number[];
  lonePairs: number;
  odd: boolean;
  /** Measured angle between the bonds, where repulsion alone misses it (hydrogen sulfide is 92). */
  angle?: number;
}

/** Unit directions of the bonds (in the order given) and then of the lone pairs. */
export function groupDirections(a: Around): { bonds: Vec[]; lone: Vec[] } {
  const n = a.orders.length, lone = a.lonePairs + (a.odd ? 1 : 0), all = n + lone;
  const dirs = spread(all, lone);
  // Lone pairs take the first places; the roomier places left go to multiple bonds, the far ends to the strongest pullers.
  const order = a.orders.map((_, i) => i).sort((i, j) => a.orders[j]! - a.orders[i]! || (all === 5 ? a.pulls[i]! - a.pulls[j]! : 0) || i - j);
  const weights = [...Array.from({ length: lone }, (_, i) => (a.odd && i === lone - 1 ? ODD : LONE)), ...order.map((i) => 1 + PER_ORDER * (a.orders[i]! - 1))];
  settle(dirs, weights);
  const bonds: Vec[] = [];
  order.forEach((i, at) => (bonds[i] = dirs[lone + at]!));
  if (a.angle && all <= 4 && (n === 2 || n === 3)) setAngle(bonds, a.angle);
  const pairs = dirs.slice(0, a.lonePairs);
  return { bonds, lone: a.angle && pairs.length ? loneDirections(bonds, pairs.length, pairs) : pairs };
}

/** Closes or opens the bonds evenly about their shared axis until the angle between them is `angle`. */
function setAngle(bonds: Vec[], angle: number): void {
  const axis = unit(bonds.reduce(add, [0, 0, 0]));
  const half = (angle * Math.PI) / 360;
  const polar = bonds.length === 2 ? half : Math.asin(Math.min(1, Math.sin(half) / t3));
  bonds.forEach((b, i) => {
    const out = unit(sub(b, mul(axis, dot(b, axis))));
    bonds[i] = add(mul(axis, Math.cos(polar)), mul(out, Math.sin(polar)));
  });
}

/** Where `count` lone pairs go round an atom whose bonds already point along `bonds`. */
export function loneDirections(bonds: Vec[], count: number, start?: Vec[]): Vec[] {
  if (!count) return [];
  const away = unit(mul(bonds.reduce(add, [0, 0, 0]), -1));
  const axis = bonds.length ? away : ([0, 1, 0] as Vec);
  const side = bonds.length > 1 ? unit(cross(bonds[0]!, bonds[1]!)) : square(axis);
  const first = start ?? (count === 1 ? [axis] : Array.from({ length: count }, (_, i) => unit(add(mul(axis, count > 3 ? 0.01 : 0.6), spin(side, axis, (i * 2 * Math.PI) / count)))));
  const dirs = [...bonds, ...first];
  settle(dirs, [...bonds.map(() => 1), ...first.map(() => LONE)], bonds.length);
  return dirs.slice(bonds.length);
}

/* ---------------------------------------------------------- whole molecule */

export interface Site {
  element: string;
  /** Indexes of the atoms it is joined to. */
  to: number[];
  around: Around;
  /** All its bonds lie in one plane with its neighbours (a double bond, or a nitrogen beside one). */
  flat: boolean;
}

export interface Link {
  a: number;
  b: number;
  length: number;
  /** Does not turn: a double or shared bond. */
  stiff: boolean;
  /** Turns, but rests with both ends in one plane (the C to O bond of an acid). */
  eased: boolean;
}

/** Positions in angstroms, centred. `centre`: the atom all the others are joined to, if there is one. */
export function place(sites: Site[], links: Link[], centre: number | null): Vec[] {
  const n = sites.length;
  if (n === 1) return [[0, 0, 0]];
  const local = sites.map((s) => groupDirections(s.around).bonds);
  const length = new Map<number, number>();
  for (const l of links) length.set(l.a * n + l.b, l.length).set(l.b * n + l.a, l.length);
  const far = (i: number, j: number) => length.get(i * n + j)!;

  const leaves = sites.every((s, i) => i === centre || s.to.length === 1);
  if (centre !== null && leaves) {
    const at: Vec[] = sites.map(() => [0, 0, 0]);
    const dirs = upright(local[centre]!, sites[centre]!.around);
    sites[centre]!.to.forEach((j, g) => (at[j] = mul(dirs[g]!, far(centre, j))));
    return at;
  }
  if (n === 2) return middle([[0, 0, 0], [links[0]!.length, 0, 0]], null);

  const rings = links.length >= n;
  const start = centre ?? sites.reduce((best, s, i) => (s.to.length > sites[best]!.to.length ? i : best), 0);
  const springs = targets(sites, links, local, far);
  let best: Vec[] | null = null;
  let least = Infinity;
  // Chains settle from one start; rings may tangle, so the best of several wins.
  for (let attempt = 0; attempt < (rings ? 8 : 3); attempt++) {
    const at = grow(sites, local, far, start, attempt);
    const energy = relax(at, springs, rings ? 700 : 500);
    // The same resting place twice: that is the one.
    if (best && Math.abs(energy - least) < 0.03 * least + 1e-3) break;
    if (energy < least - 1e-4) {
      least = energy;
      best = at;
    }
    // Fused rings never fit perfectly; a tangled one misses by ten times this.
    if (least < Math.max(0.02, 0.011 * springs.pairs.length)) break;
  }
  return middle(best!, centre);
}

/** The way textbooks stand them: a tetrahedron on three legs, a pyramid under its lone pair, a bent molecule with its ends down. */
function upright(dirs: Vec[], a: Around): Vec[] {
  const all = dirs.length + a.lonePairs + (a.odd ? 1 : 0);
  const sum = dirs.reduce(add, [0, 0, 0]);
  if (dirs.length === 2 && len(sum) > 0.05) {
    const y = unit(mul(sum, -1)), x = unit(sub(dirs[1]!, dirs[0]!)), z = cross(x, y);
    return dirs.map((d): Vec => [dot(d, x), dot(d, y), dot(d, z)]);
  }
  if (all !== 4 || dirs.length < 3) return dirs;
  const up = dirs.length === 4 ? dirs[0]! : unit(mul(sum, -1));
  return dirs.map((d) => align(d, up, [0, 1, 0]));
}

/** Moves the molecule so its centre atom, or its middle, is at the origin, and lays it flat to the viewer. */
function middle(at: Vec[], centre: number | null): Vec[] {
  const c = centre !== null ? at[centre]! : mul(at.reduce(add, [0, 0, 0]), 1 / at.length);
  return facing(at.map((p) => sub(p, c)));
}

/** Turns the longest spread to x, the next to y, so a flat molecule faces the viewer. */
export function facing(at: Vec[]): Vec[] {
  const axis = (pts: Vec[], not: Vec | null): Vec => {
    let v: Vec = not ? square(not) : [0.8, 0.5, 0.3];
    for (let i = 0; i < 60; i++) {
      let next: Vec = [0, 0, 0];
      for (const p of pts) next = add(next, mul(p, dot(p, v)));
      if (not) next = sub(next, mul(not, dot(next, not)));
      if (len(next) < 1e-6) break;
      v = unit(next);
    }
    return v;
  };
  const x = axis(at, null), y = axis(at, x), z = cross(x, y);
  return at.map((p): Vec => [dot(p, x), dot(p, y), dot(p, z)]);
}

interface Springs {
  pairs: [i: number, j: number, d: number, k: number][];
  /** Four atoms that should lie in one plane. */
  planes: [number, number, number, number, number][];
  /** Everything else keeps apart; opposite charges a little less. */
  apart: [i: number, j: number, q: number][];
}

function targets(sites: Site[], links: Link[], local: Vec[][], far: (i: number, j: number) => number): Springs {
  const n = sites.length;
  const pairs: Springs['pairs'] = links.map((l) => [l.a, l.b, l.length, 10]);
  const near = new Set(links.map((l) => Math.min(l.a, l.b) * n + Math.max(l.a, l.b)));
  const planes: Springs['planes'] = [];
  sites.forEach((s, c) => {
    for (let i = 0; i < s.to.length; i++)
      for (let j = i + 1; j < s.to.length; j++) {
        const a = s.to[i]!, b = s.to[j]!;
        const key = Math.min(a, b) * n + Math.max(a, b);
        if (near.has(key)) continue;
        near.add(key);
        pairs.push([a, b, len(sub(mul(local[c]![i]!, far(c, a)), mul(local[c]![j]!, far(c, b)))), 3]);
      }
    if (s.flat && s.to.length === 3) planes.push([c, s.to[0]!, s.to[1]!, s.to[2]!, 0.3]);
  });
  for (const l of links) {
    if (!l.stiff && !l.eased) {
      // Two atoms with lone pairs side by side (O to O, S to S) rest about a right angle apart.
      const A = sites[l.a]!, B = sites[l.b]!;
      if (A.around.lonePairs === 2 && B.around.lonePairs === 2 && A.to.length === 2 && B.to.length === 2) {
        const i = A.to.find((x) => x !== l.b)!, j = B.to.find((x) => x !== l.a)!;
        pairs.push([i, j, twisted(far(i, l.a), l.length, far(l.b, j), A.element === 'O' ? 111 : 90), 2]);
        near.add(Math.min(i, j) * n + Math.max(i, j));
      }
      continue;
    }
    for (const i of sites[l.a]!.to) for (const j of sites[l.b]!.to) if (i !== l.b && j !== l.a && i !== j) planes.push([i, l.a, l.b, j, l.stiff ? 0.2 : 0.05]);
  }
  const charge = (i: number) => (sites[i]!.element === 'H' && 'NOF'.includes(sites[sites[i]!.to[0]!]!.element) ? 1 : 'NOF'.includes(sites[i]!.element) ? -1 : 0);
  const apart: Springs['apart'] = [];
  for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) if (!near.has(i * n + j)) apart.push([i, j, charge(i) * charge(j)]);
  return { pairs, planes, apart };
}

/** The distance between the ends of i-a-b-j for right-ish angles of 104 and the given twist. */
function twisted(ia: number, ab: number, bj: number, twist: number): number {
  const t = (104 * Math.PI) / 180, w = (twist * Math.PI) / 180;
  const i: Vec = [ia * Math.cos(t), ia * Math.sin(t), 0];
  const j: Vec = [ab - bj * Math.cos(t), bj * Math.sin(t) * Math.cos(w), bj * Math.sin(t) * Math.sin(w)];
  return len(sub(i, j));
}

/** A first guess: walks out from `start`, giving each atom its own directions and the turn with the most room. */
function grow(sites: Site[], local: Vec[][], far: (i: number, j: number) => number, start: number, attempt: number): Vec[] {
  const at: Vec[] = sites.map(() => [0, 0, 0]);
  const done = new Set([start]);
  const queue: [number, number][] = [[start, -1]];
  let seed = 7 + attempt * 101;
  const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  while (queue.length) {
    const [i, from] = queue.shift()!;
    const s = sites[i]!;
    const back = from < 0 ? null : unit(sub(at[from]!, at[i]!));
    const own = back ? local[i]!.map((d) => align(d, local[i]![s.to.indexOf(from)]!, back)) : local[i]!;
    const free = s.to.filter((j) => !done.has(j));
    let turn = 0, most = -Infinity;
    for (let t = 0; back && free.length && t < 24; t++) {
      const angle = (t * Math.PI) / 12 + (attempt ? random() * 0.5 : 0);
      let room = attempt ? random() * attempt * 0.6 : 0;
      for (const j of free) {
        const p = add(at[i]!, mul(spin(own[s.to.indexOf(j)]!, back, angle), far(i, j)));
        for (const q of done) if (q !== i) room -= 1 / Math.max(0.3, len(sub(p, at[q]!))) ** 2;
      }
      if (room > most + 1e-6) {
        most = room;
        turn = angle;
      }
    }
    for (const j of free) {
      const d = own[s.to.indexOf(j)]!;
      at[j] = add(at[i]!, mul(back ? spin(d, back, turn) : d, far(i, j)));
      at[j] = add(at[j], [(random() - 0.5) * 0.06, (random() - 0.5) * 0.06, (random() - 0.5) * 0.06]);
      done.add(j);
      queue.push([j, i]);
    }
  }
  return at;
}

/** Follows the forces downhill; returns what is left of the energy of the pairs and planes. */
function relax(at: Vec[], s: Springs, rounds: number): number {
  const n = at.length;
  const v: Vec[] = at.map(() => [0, 0, 0]);
  let energy = 0;
  for (let round = 0; round < rounds; round++) {
    const f: Vec[] = at.map(() => [0, 0, 0]);
    energy = 0;
    for (const [i, j, d, kk] of s.pairs) {
      const u = sub(at[i]!, at[j]!), l = Math.max(1e-3, len(u)), off = l - d;
      energy += kk * off * off;
      const g = mul(u, (-2 * kk * off) / l);
      f[i] = add(f[i]!, g);
      f[j] = sub(f[j]!, g);
    }
    // Rings close first, from lengths and angles alone; pressed flat too early they tangle.
    const press = Math.min(1, Math.max(0, (round / rounds - 0.3) * 4));
    for (const [a, b, c, d, full] of s.planes) {
      const kk = full * press;
      if (!kk) break;
      const p = sub(at[b]!, at[a]!), q = sub(at[c]!, at[a]!), r = sub(at[d]!, at[a]!);
      const vol = dot(p, cross(q, r));
      energy += kk * vol * vol;
      const g = -2 * kk * vol;
      const gb = mul(cross(q, r), g), gc = mul(cross(r, p), g), gd = mul(cross(p, q), g);
      f[b] = add(f[b]!, gb);
      f[c] = add(f[c]!, gc);
      f[d] = add(f[d]!, gd);
      f[a] = sub(f[a]!, add(gb, add(gc, gd)));
    }
    // The push between atoms that are not joined fades at the end, so the angles come out clean.
    const soft = round < rounds * 0.7 ? 1 : 0.12;
    for (const [i, j, q] of s.apart) {
      const u = sub(at[i]!, at[j]!), l = Math.max(0.5, len(u));
      const g = mul(u, (soft * (1.2 / l ** 4 + (0.25 * q) / l ** 2)) / l);
      f[i] = add(f[i]!, g);
      f[j] = sub(f[j]!, g);
    }
    for (let i = 0; i < n; i++) {
      v[i] = add(mul(v[i]!, 0.86), mul(f[i]!, 0.012));
      const l = len(v[i]!);
      if (l > 0.15) v[i] = mul(v[i]!, 0.15 / l);
      at[i] = add(at[i]!, v[i]!);
    }
  }
  return energy;
}
