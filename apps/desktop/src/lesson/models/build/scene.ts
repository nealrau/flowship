/* A free scene of plain shapes with labels: a cell, a volcano, an engine. */
import { BoxGeometry, type BufferGeometry, CatmullRomCurve3, ConeGeometry, CylinderGeometry, Group, PlaneGeometry, TorusGeometry, TubeGeometry, Vector3 } from 'three';
import type { ModelSpec, ScenePart } from '../../ops';
import { cap } from '../elements';
import { type Ink, type Kit, hull } from '../kit';
import { SET, paintOf } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { fade, grow, num } from './common';

const MOST = 150;

const point = (p: unknown, usual: [number, number, number] = [0, 0, 0]): [number, number, number] => {
  const a = Array.isArray(p) ? p : [];
  return usual.map((u, i) => num(a[i], u, -1e5, 1e5)) as [number, number, number];
};

/** The shape at its own origin, and how far it reaches along each axis. */
function shapeOf(p: ScenePart): { geometry: BufferGeometry | null; reach: Vector3; smooth: boolean; from?: Vector3 } {
  const s = (Array.isArray(p.size) ? p.size : [p.size]).map((n) => num(n, NaN, 1e-4, 1e5)).filter(Number.isFinite);
  const a = s[0] ?? 1;
  switch (p.shape) {
    case 'sphere':
      return { geometry: null, reach: new Vector3(a, a, a), smooth: true };
    case 'box': {
      const [x, y, z] = [a, s[1] ?? a, s[2] ?? s[1] ?? a];
      return { geometry: new BoxGeometry(x, y, z), reach: new Vector3(x, y, z).multiplyScalar(0.5), smooth: false };
    }
    case 'cylinder': {
      const h = s[1] ?? a * 2;
      return { geometry: new CylinderGeometry(a, a, h, 56), reach: new Vector3(a, h / 2, a), smooth: false };
    }
    case 'cone': {
      const h = s[1] ?? a * 2;
      return { geometry: new ConeGeometry(a, h, 56), reach: new Vector3(a, h / 2, a), smooth: false };
    }
    case 'torus': {
      const t = Math.min(a * 0.95, s[1] ?? a * 0.25);
      return { geometry: new TorusGeometry(a, t, 24, 72).rotateX(Math.PI / 2), reach: new Vector3(a + t, t, a + t), smooth: true };
    }
    case 'tube': {
      const at = point(p.at);
      const points = [at, ...(Array.isArray(p.path) ? p.path.map((q) => point(q)) : [])].map((q) => new Vector3(...q).sub(new Vector3(...at)));
      const run = points.filter((q, i) => i === 0 || q.distanceTo(points[i - 1]!) > 1e-6).slice(0, 200);
      if (run.length < 2) run.push(new Vector3(0, a * 4, 0));
      const thin = Math.min(a, 1e4);
      const curve = new CatmullRomCurve3(run, false, 'centripetal');
      const reach = run.reduce((m, q) => m.max(new Vector3(Math.abs(q.x), Math.abs(q.y), Math.abs(q.z))), new Vector3()).addScalar(thin);
      return { geometry: new TubeGeometry(curve, Math.min(400, run.length * 14), thin, 14), reach, smooth: true, from: curve.getPointAt(0.5) };
    }
    case 'plane': {
      const z = s[1] ?? a;
      return { geometry: new PlaneGeometry(a, z).rotateX(-Math.PI / 2), reach: new Vector3(a / 2, 0, z / 2), smooth: true };
    }
    default:
      throw new Error(`Flow does not have a shape called "${String(p.shape)}".`);
  }
}

export function buildScene(kit: Kit, spec: Extract<ModelSpec, { kind: 'scene' }>): Built {
  const list = (Array.isArray(spec.parts) ? spec.parts : []).filter((p) => p && typeof p === 'object').slice(0, MOST);
  if (!list.length) throw new Error('A scene needs at least one part.');
  const root = new Group(), inner = new Group();
  root.add(inner);
  const parts: Part[] = [];
  const steps: Step[] = [];
  const tags: Tag[] = [];
  const low = new Vector3(Infinity, Infinity, Infinity), high = new Vector3(-Infinity, -Infinity, -Infinity);
  const balls: { group: Group; r: number; offset: Vector3 }[] = [];

  list.forEach((p, i) => {
    const { geometry, reach, smooth, from } = shapeOf(p);
    const group = new Group();
    const at = new Vector3(...point(p.at)), turn = point(p.rot);
    group.position.copy(at);
    group.rotation.set(...(turn.map((d) => (d * Math.PI) / 180) as [number, number, number]));
    const opacity = num(p.opacity, 1, 0.05, 1);
    const ink = kit.solid(paintOf(p.color, SET[i % SET.length]!), { opacity, sheet: p.shape === 'plane' });
    const clear = opacity < 1;
    // A clear part draws its own rim; an outline behind it would fill it in.
    let edge: Ink | null = null;
    if (p.shape !== 'plane' && !clear) {
      edge = kit.outline();
      edge.userData.width = 1.1;
    }
    const g = geometry ? kit.keep(geometry) : kit.ball();
    const mesh = kit.mesh(g, ink, edge, smooth || !edge ? g : kit.keep(hull(g)));
    if (!geometry) mesh.scale.setScalar(reach.x);
    if (clear) {
      mesh.renderOrder = 1 + reach.length() * 1e-3;
      // What is inside is meant to be seen and picked.
      mesh.userData.ghost = opacity < 0.6;
    }
    group.add(mesh);
    inner.add(group);
    const when = list.length < 2 ? 0 : (0.85 * i) / (list.length - 1);
    if (clear) steps.push(fade(ink, when));
    else steps.push(grow(group, when));

    // How far it reaches once it is turned.
    const spread = new Vector3();
    for (const x of [-1, 1]) for (const y of [-1, 1]) for (const z of [-1, 1]) {
      const c = new Vector3(x * reach.x, y * reach.y, z * reach.z).applyEuler(group.rotation);
      spread.max(new Vector3(Math.abs(c.x), Math.abs(c.y), Math.abs(c.z)));
    }
    if (p.shape === 'sphere') spread.copy(reach);
    const anchor = new Group();
    if (p.shape === 'tube' && geometry) {
      geometry.computeBoundingBox();
      const { min, max } = geometry.boundingBox!;
      for (const c of [min, max]) {
        const w = c.clone().applyEuler(group.rotation).add(at);
        low.min(w);
        high.max(w);
      }
      anchor.position.copy(from!);
    } else {
      low.min(at.clone().sub(spread));
      high.max(at.clone().add(spread));
    }
    group.add(anchor);
    const r = p.shape === 'tube' ? num(Array.isArray(p.size) ? p.size[0] : p.size, 1, 1e-4, 1e5) * 1.5 : p.shape === 'sphere' ? reach.x : Math.min(reach.length(), Math.max(reach.x, reach.y, reach.z));
    balls.push({ group, r: p.shape === 'tube' ? reach.length() / 2 : r, offset: anchor.position.clone() });
    const id = String(p.id ?? `part ${i + 1}`);
    const label = p.label ? String(p.label) : cap(id.replace(/[_-]+/g, ' '));
    parts.push({ id, label, anchor, radius: r, inks: edge ? [ink, edge] : [ink], quiet: !p.label && list.length > 12 });
    // The line ends inside the part, so it needs how wide the part is where it is named, not how far it reaches.
    if (p.label) tags.push({ text: String(p.label), anchor, radius: p.shape === 'sphere' || p.shape === 'tube' ? r : Math.min(reach.x, reach.z) * (p.shape === 'cone' ? 0.5 : 1), part: id, side: 'call', step: Math.min(1, when + 0.1), small: list.filter((q) => q.label).length > 7 });
  });

  const centre = low.clone().add(high).multiplyScalar(0.5), half = high.clone().sub(low).multiplyScalar(0.5);
  inner.position.copy(centre).negate();
  // A true radius about the axis is often much less than the corner of the box.
  const wide = Math.max(1e-4, ...balls.map(({ group, r, offset }) => Math.hypot(group.position.x + offset.x - centre.x, group.position.z + offset.z - centre.z) + r));
  const r = Math.min(Math.hypot(half.x, half.z), wide);
  // Only the outermost parts rest a shadow; a nucleus inside a cell does not.
  const outer = balls.filter((b, i) => !balls.some((o, j) => i !== j && (o.r > b.r || (o.r === b.r && j < i)) && o.group.position.distanceTo(b.group.position) + b.r < o.r * 1.02));
  const named = list.filter((p) => p.label).map((p) => String(p.label));
  return {
    root,
    parts,
    summary: named.length ? `A model with ${named.slice(0, 12).join(', ')}${named.length > 12 ? ' and more' : ''}` : `A model with ${list.length} part${list.length > 1 ? 's' : ''}`,
    frame: { kind: 'drum', r: Math.max(r, half.y * 0.05, 1e-4), h: Math.max(half.y, r * 0.05) },
    turns: 'upright',
    yaw: -0.4,
    pitch: 0.12,
    steps,
    tags,
    casters: outer.map(({ group, r, offset }) => ({ object: group, radius: r * 0.9, offset })),
    floor: -Math.max(half.y, r * 0.05) * 1.02,
    spin: spec.spin ? 0.25 : undefined,
    pad: tags.length ? [Math.min(120, 22 + 7 * Math.max(...tags.map((t) => t.text.length))), 16] : [14, 14],
  };
}
