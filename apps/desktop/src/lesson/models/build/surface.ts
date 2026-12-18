/* z = f(x, y) as a sheet over its own square of table, colored by height in three inks, with fine lines every few steps. */
import { BufferAttribute, BufferGeometry, Group, Mesh, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { compile } from '../expr';
import { Arrow, type Kit, uniform } from '../kit';
import { INK, ORANGE, type Paint } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { fade, grow, show } from './common';

const N = 72;
/** Half the width of the longer side. */
const HALF = 1.5;
const LOW: Paint = [0x6f8fa6, 0x5f7f96];
const MIDDLE: Paint = [0xe2d6bc, 0xb9ad95];
const HIGH: Paint = [0xb98348, 0xd0a064];

const span = (r: unknown): [number, number] => {
  const [a, b] = Array.isArray(r) ? r.map(Number) : [];
  return Number.isFinite(a) && Number.isFinite(b) && a !== b ? [Math.min(a!, b!), Math.max(a!, b!)] : [-3, 3];
};

export function buildSurface(kit: Kit, spec: Extract<ModelSpec, { kind: 'surface' }>): Built {
  const f = compile(String(spec.fn ?? ''), ['x', 'y']);
  const [x0, x1] = span(spec.x), [y0, y1] = span(spec.y);
  const z: number[] = [];
  for (let j = 0; j <= N; j++) for (let i = 0; i <= N; i++) z.push(f(x0 + ((x1 - x0) * i) / N, y0 + ((y1 - y0) * j) / N));
  const real = z.filter(Number.isFinite).sort((a, b) => a - b);
  if (real.length < N) throw new Error(`z = ${spec.fn} has no value over this range of x and y.`);
  // A pole would flatten everything else, so a few wild values are cut off.
  let low = real[0]!, high = real[real.length - 1]!;
  const a = real[Math.floor(real.length * 0.04)]!, b = real[Math.floor(real.length * 0.96)]!;
  const cut = high - low > 6 * (b - a) && b > a;
  if (cut) [low, high] = [a - (b - a) * 0.15, b + (b - a) * 0.15];
  const dx = x1 - x0, dy = y1 - y0, dz = high - low;
  const wide = (2 * HALF) / Math.max(dx, dy);
  // Sides far from equal are each stretched to fill, as on any graph.
  const sx = dx < dy / 4 ? (2 * HALF) / dx : wide, sy = dy < dx / 4 ? (2 * HALF) / dy : wide;
  const natural = dz * wide;
  const tall = dz < 1e-9 ? 0 : natural > 0.8 && natural < 2.2 ? natural : 1.5;
  const sz = dz < 1e-9 ? 1 : tall / dz;
  const X = (x: number) => (x - (x0 + x1) / 2) * sx, Z = (y: number) => -(y - (y0 + y1) / 2) * sy, Y = (v: number) => (v - low) * sz - tall / 2;
  const W = (dx * sx) / 2, D = (dy * sy) / 2, floor = -tall / 2 - 0.22;

  const count = (N + 1) ** 2;
  const position = new Float32Array(count * 3), tone = new Float32Array(count);
  const fits = (v: number) => Number.isFinite(v) && v >= low - dz * 0.02 - 1e-9 && v <= high + dz * 0.02 + 1e-9;
  z.forEach((v, k) => {
    const i = k % (N + 1), j = Math.floor(k / (N + 1));
    position.set([X(x0 + (dx * i) / N), fits(v) ? Y(v) : 0, Z(y0 + (dy * j) / N)], k * 3);
    tone[k] = dz < 1e-9 ? 0.5 : Math.min(1, Math.max(0, (v - low) / dz)) || 0;
  });
  const index: number[] = [];
  for (let j = 0; j < N; j++)
    for (let i = 0; i < N; i++) {
      const k = j * (N + 1) + i;
      const quad = [k, k + 1, k + N + 2, k + N + 1] as const;
      if (quad.every((q) => fits(z[q]!))) index.push(quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]);
    }
  const g = kit.keep(new BufferGeometry());
  g.setAttribute('position', new BufferAttribute(position, 3));
  g.setAttribute('tone', new BufferAttribute(tone, 1));
  g.setIndex(index);
  g.computeVertexNormals();

  const root = new Group();
  const sheet = kit.solid(LOW, { sheet: true, tones: [MIDDLE, HIGH] });
  const mesh = new Mesh(g, sheet);
  root.add(mesh);
  const at = (i: number, j: number): Vector3 | null => (fits(z[j * (N + 1) + i]!) ? new Vector3().fromArray(position, (j * (N + 1) + i) * 3) : null);
  const ribs: Vector3[] = [];
  for (let s = 0; s <= N; s += 6)
    for (let t = 0; t < N; t++)
      for (const [p, q] of [[at(s, t), at(s, t + 1)], [at(t, s), at(t + 1, s)]] as const) if (p && q) ribs.push(p, q);
  const fine = kit.line(INK, 0.9, { opacity: 0.34, bias: 0.0001 });
  root.add(kit.lines(ribs, fine, false, true));

  const table = kit.line(INK, 1, { opacity: 0.35 });
  const c = [new Vector3(-W, floor, D), new Vector3(W, floor, D), new Vector3(W, floor, -D), new Vector3(-W, floor, -D)] as const;
  root.add(kit.lines([c[2], c[3], c[3], c[0]], table));
  const full = Math.hypot(W, D);
  const steps: Step[] = [{ at: 0.2, set: (s) => void (uniform(sheet, 'uCut').value = s >= 1 ? 1e9 : s * full, (mesh.visible = s > 0)) }, fade(fine, 0.9), fade(table, 0)];
  const tags: Tag[] = [];
  const parts: Part[] = [];
  const axis = (id: string, from: Vector3, to: Vector3, min: number, max: number) => {
    const group = new Group(), ink = kit.solid(INK);
    const end = to.clone().addScaledVector(to.clone().sub(from).normalize(), 0.3);
    new Arrow(kit, group, ink, null, 0.011).set(from, end);
    root.add(group);
    const tip = new Group(), middle = new Group();
    tip.position.copy(end);
    middle.position.copy(from).lerp(to, 0.5);
    root.add(tip, middle);
    steps.push(grow(group, 0));
    parts.push({ id, label: `${id} axis`, names: [`${id} axis`, `${id}-axis`, 'axis', 'axes'], anchor: middle, radius: 0.14, inks: [ink] });
    const down = id === 'x' ? new Vector3(0, 0, 0.24) : id === 'y' ? new Vector3(0.24, 0, 0) : new Vector3(-0.17, 0, 0.1);
    tags.push({ text: id, anchor: tip, radius: 0.04, part: id, small: false, side: id === 'z' ? 'up' : 'out', step: 0.1 });
    tags.push({ text: show(min), anchor: root, offset: from.clone().add(down), radius: 0, side: 'at', small: true, part: id, step: 0.2 }, { text: show(max), anchor: root, offset: to.clone().add(down), radius: 0, side: 'at', small: true, part: id, step: 0.2 });
  };
  axis('x', c[0], c[1], x0, x1);
  axis('y', c[1], c[2], y0, y1);
  axis('z', c[0].clone().setY(-tall / 2), c[0].clone().setY(tall / 2), low, high);
  root.add(kit.lines([c[0], c[0].clone().setY(tall / 2)], table));

  parts.unshift({ id: 'surface', label: 'Surface', names: ['graph', 'sheet', 'z', 'function'], anchor: root, radius: Math.min(W, D), inks: [sheet, fine] });
  const extreme = (id: string, label: string, v: number, names: string[]) => {
    const k = z.indexOf(v);
    const p = new Group();
    p.position.fromArray(position, k * 3);
    const ink = kit.solid(ORANGE), edge = kit.outline(0.9);
    for (const x of [ink, edge]) kit.rest(x, 0);
    ink.transparent = true;
    const dot = kit.mesh(kit.ball(), ink, edge);
    dot.scale.setScalar(0.055);
    p.add(dot);
    root.add(p);
    const i = k % (N + 1), j = Math.floor(k / (N + 1));
    const where = `(${show(x0 + (dx * i) / N)}, ${show(y0 + (dy * j) / N)}, ${show(v)})`;
    parts.push({ id, label, names, anchor: p, radius: 0.12, inks: [ink, edge, fine] });
    tags.push({ text: where, anchor: p, radius: 0.08, side: 'up', small: true, part: id, asked: true });
  };
  if (!cut && dz > 1e-9) {
    extreme('highest point', 'Highest point', high, ['max', 'maximum', 'peak', 'top', 'highest']);
    extreme('lowest point', 'Lowest point', low, ['min', 'minimum', 'valley', 'bottom', 'lowest']);
  }
  return {
    root,
    parts,
    summary: `z = ${String(spec.fn).replace(/^\s*[a-z]\s*(\([^)]*\))?\s*=/i, '').trim()}, for x from ${show(x0)} to ${show(x1)} and y from ${show(y0)} to ${show(y1)}; ${cut ? `heights beyond ${show(low)} and ${show(high)} are cut off` : `z runs from ${show(low)} to ${show(high)}`}`,
    frame: { kind: 'drum', r: Math.hypot(W, D) * 0.97, h: tall / 2 + 0.3 },
    turns: 'upright',
    yaw: -0.62,
    pitch: 0.34,
    steps,
    tags,
    casters: [{ object: root, radius: Math.min(W, D) * 1.1, offset: new Vector3(0, floor, 0) }],
    floor,
    pad: [20, 14],
  };
}
