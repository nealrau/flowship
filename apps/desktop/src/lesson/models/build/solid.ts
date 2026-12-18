/*
 * Solids of geometry. A flat-sided one is worked out from its corners alone:
 * the faces are the planes with every corner on one side, so the counts of
 * corners, edges and faces are counted, not typed in.
 */
import { BufferAttribute, BufferGeometry, ConeGeometry, CylinderGeometry, Group, Mesh, TorusGeometry, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { cap } from '../elements';
import { type Ink, type Kit, hull } from '../kit';
import { INK, ORANGE, STONE } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { circle, fade, grow, num, show } from './common';

type Spec = Extract<ModelSpec, { kind: 'solid' }>;

export interface Poly {
  points: Vector3[];
  /** Each face's corners in order round it, seen from outside. */
  faces: number[][];
  edges: [number, number][];
  volume: number;
  area: number;
}

/** The convex solid with these corners. */
export function polyhedron(points: Vector3[]): Poly {
  const n = points.length;
  const size = Math.max(...points.map((p) => p.length()));
  const near = size * 1e-5;
  const faces = new Map<string, { at: number[]; normal: Vector3 }>();
  for (let i = 0; i < n; i++)
    for (let j = i + 1; j < n; j++)
      for (let k = j + 1; k < n; k++) {
        const normal = points[j]!.clone().sub(points[i]!).cross(points[k]!.clone().sub(points[i]!));
        if (normal.length() < near * size) continue;
        normal.normalize();
        const d = normal.dot(points[i]!);
        const side = points.map((p) => p.dot(normal) - d);
        if (side.some((s) => s > near) && side.some((s) => s < -near)) continue;
        if (side.some((s) => s > near)) normal.negate();
        const at = side.map((s, x) => (Math.abs(s) <= near ? x : -1)).filter((x) => x >= 0);
        faces.set(at.join(), { at, normal });
      }
  const out: Poly = { points, faces: [], edges: [], volume: 0, area: 0 };
  const edges = new Map<string, [number, number]>();
  for (const { at, normal } of faces.values()) {
    const mid = at.reduce((s, i) => s.add(points[i]!), new Vector3()).divideScalar(at.length);
    const u = points[at[0]!]!.clone().sub(mid).normalize(), v = normal.clone().cross(u);
    const turn = (i: number) => {
      const p = points[i]!.clone().sub(mid);
      return Math.atan2(p.dot(v), p.dot(u));
    };
    const round = [...at].sort((a, b) => turn(a) - turn(b));
    out.faces.push(round);
    let area = 0;
    round.forEach((a, i) => {
      const b = round[(i + 1) % round.length]!;
      edges.set([Math.min(a, b), Math.max(a, b)].join(), [Math.min(a, b), Math.max(a, b)]);
      area += points[a]!.clone().sub(mid).cross(points[b]!.clone().sub(mid)).length() / 2;
    });
    out.area += area;
    out.volume += (area * normal.dot(mid)) / 3;
  }
  out.edges = [...edges.values()];
  return out;
}

const PHI = (1 + Math.sqrt(5)) / 2;

/** Corners with edges of length `edge`, standing on a face or a point as books draw them. */
export function corners(shape: string, sides: number, size: number[]): Vector3[] {
  const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
  const signs = [-1, 1];
  const [a, b, c] = size as [number, number, number];
  const ring = (r: number, y: number) => Array.from({ length: sides }, (_, i) => v(r * Math.sin(((i + 0.5) / sides) * 2 * Math.PI), y, r * Math.cos(((i + 0.5) / sides) * 2 * Math.PI)));
  const scaled = (points: Vector3[], edge: number) => points.map((p) => p.multiplyScalar(a / edge));
  switch (shape) {
    case 'cube':
      return signs.flatMap((y) => [v(-a / 2, (y * a) / 2, a / 2), v(a / 2, (y * a) / 2, a / 2), v(a / 2, (y * a) / 2, -a / 2), v(-a / 2, (y * a) / 2, -a / 2)]);
    case 'box':
      return signs.flatMap((y) => [v(-a / 2, (y * b) / 2, c / 2), v(a / 2, (y * b) / 2, c / 2), v(a / 2, (y * b) / 2, -c / 2), v(-a / 2, (y * b) / 2, -c / 2)]);
    case 'tetrahedron': {
      const r = a / Math.sqrt(3), h = a * Math.sqrt(2 / 3);
      return [...[0, 1, 2].map((i) => v(r * Math.sin((i * 2 * Math.PI) / 3 + Math.PI / 3), -h / 4, r * Math.cos((i * 2 * Math.PI) / 3 + Math.PI / 3))), v(0, (3 * h) / 4, 0)];
    }
    case 'octahedron':
      return scaled([v(1, 0, 0), v(0, 0, 1), v(-1, 0, 0), v(0, 0, -1), v(0, 1, 0), v(0, -1, 0)], Math.SQRT2);
    case 'icosahedron':
      return scaled(signs.flatMap((s) => signs.flatMap((t) => [v(0, s, t * PHI), v(s, t * PHI, 0), v(t * PHI, 0, s)])), 2);
    case 'dodecahedron':
      return scaled([...signs.flatMap((x) => signs.flatMap((y) => signs.map((z) => v(x, y, z)))), ...signs.flatMap((s) => signs.flatMap((t) => [v(0, s / PHI, t * PHI), v(s / PHI, t * PHI, 0), v(t * PHI, 0, s / PHI)]))], 2 / PHI);
    case 'prism':
      return [...ring(a, -b / 2), ...ring(a, b / 2)];
    default:
      // A pyramid, about the middle of its height.
      return [...ring(a, -b / 2), v(0, b / 2, 0)];
  }
}

const SIDED: Record<number, string> = { 3: 'triangular', 4: 'square', 5: 'pentagonal', 6: 'hexagonal', 7: 'heptagonal', 8: 'octagonal', 9: 'nonagonal', 10: 'decagonal', 12: 'dodecagonal' };
const letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';

export function buildSolid(kit: Kit, spec: Spec): Built {
  const given = (Array.isArray(spec.size) ? spec.size : [spec.size]).map((n) => num(n, NaN, 0.01, 1000)).filter(Number.isFinite);
  const flat = ['cube', 'box', 'tetrahedron', 'octahedron', 'dodecahedron', 'icosahedron', 'prism', 'pyramid'].includes(spec.shape);
  if (flat) return flatSided(kit, spec, given);
  if (['sphere', 'cylinder', 'cone', 'torus'].includes(spec.shape)) return curved(kit, spec, given);
  throw new Error(`Flow does not have a solid called "${String(spec.shape)}".`);
}

function flatSided(kit: Kit, spec: Spec, given: number[]): Built {
  const sides = Math.round(num(spec.sides, spec.shape === 'prism' ? 3 : 4, 3, 12));
  const one = given[0] ?? (spec.shape === 'box' ? 3 : spec.shape === 'prism' || spec.shape === 'pyramid' ? 1 : 2);
  const size = spec.shape === 'box' ? [one, given[1] ?? one * 0.6, given[2] ?? one * 0.7] : [one, given[1] ?? one * (spec.shape === 'pyramid' ? 1.7 : 1.8), one];
  const poly = polyhedron(corners(spec.shape, sides, size));
  const root = new Group();
  const parts: Part[] = [];
  const steps: Step[] = [];
  const tags: Tag[] = [];
  const reach = Math.max(...poly.points.map((p) => p.length()));
  const corner = kit.solid(ORANGE), ring = kit.outline(0.9);

  poly.faces.forEach((face, f) => {
    const g = kit.keep(new BufferGeometry());
    const p: number[] = [], index: number[] = [];
    for (const i of face) p.push(...poly.points[i]!.toArray());
    for (let i = 1; i + 1 < face.length; i++) index.push(0, i, i + 1);
    g.setAttribute('position', new BufferAttribute(new Float32Array(p), 3));
    g.setIndex(index);
    g.computeVertexNormals();
    const ink = kit.solid(STONE);
    const middle = new Group();
    middle.position.copy(face.reduce((s, i) => s.add(poly.points[i]!), new Vector3()).divideScalar(face.length));
    const mesh = new Mesh(g, ink);
    mesh.position.copy(middle.position).negate();
    middle.add(mesh);
    root.add(middle);
    steps.push(grow(middle, 0.35 + (0.5 * f) / poly.faces.length));
    const round = Math.min(...face.map((i) => poly.points[i]!.distanceTo(middle.position)));
    parts.push({ id: `face ${f + 1}`, label: `Face ${f + 1}`, names: ['face', 'faces', 'side', 'sides', ...(middle.position.y < 0 && face.every((i) => Math.abs(poly.points[i]!.y - middle.position.y) < reach * 1e-4) ? ['base', 'bottom'] : []), face.map((i) => letters[i]).join('')].filter(Boolean), anchor: middle, radius: round * 0.7, inks: [ink], quiet: poly.faces.length > 8 });
  });
  poly.edges.forEach(([a, b], e) => {
    const [p, q] = [poly.points[a]!, poly.points[b]!];
    const front = kit.line(INK, 1.7), back = kit.line(INK, 1.1, { hidden: true, dash: reach * 0.09, opacity: 0.4 });
    const line = kit.lines([p, q], front);
    root.add(line, kit.lines([p, q], back));
    steps.push(fade(front, (0.35 * e) / poly.edges.length), fade(back, 0.6));
    const middle = new Group();
    middle.position.copy(p).add(q).multiplyScalar(0.5);
    root.add(middle);
    parts.push({ id: `edge ${e + 1}`, label: `Edge ${letters[a] ?? ''}${letters[b] ?? ''}`, names: ['edge', 'edges', `${letters[a]}${letters[b]}`, `${letters[b]}${letters[a]}`], anchor: middle, radius: p.distanceTo(q) * 0.12, inks: [front, back], quiet: true });
  });
  poly.points.forEach((p, i) => {
    const group = new Group();
    group.position.copy(p);
    const dot = kit.mesh(kit.ball(), corner, ring);
    dot.scale.setScalar(reach * 0.032);
    dot.userData.full = reach * 0.032;
    group.add(dot);
    root.add(group);
    steps.push(grow(group, 0.1 + (0.4 * i) / poly.points.length));
    parts.push({ id: `vertex ${i + 1}`, label: `Corner ${letters[i] ?? i + 1}`, names: ['vertex', 'vertices', 'corner', 'corners', letters[i] ?? '', ...(spec.shape === 'pyramid' && i === poly.points.length - 1 ? ['apex', 'tip', 'top'] : [])].filter(Boolean), anchor: group, radius: reach * 0.06, inks: [corner, ring], quiet: true });
    if (spec.labels && i < 26) tags.push({ text: letters[i]!, anchor: group, radius: reach * 0.05, small: true, part: `vertex ${i + 1}`, step: 0.75 });
  });

  const low = Math.min(...poly.points.map((p) => p.y));
  const name = spec.shape === 'prism' || spec.shape === 'pyramid' ? `${cap(SIDED[sides] ?? `${sides}-sided`)} ${spec.shape}` : cap(spec.shape);
  const measure = spec.shape === 'box' ? `${size.map(show).join(' by ')}` : spec.shape === 'prism' || spec.shape === 'pyramid' ? `base radius ${show(size[0]!)}, height ${show(size[1]!)}` : `edge ${show(size[0]!)}`;
  return {
    root,
    parts,
    groups: [{ id: 'faces', label: 'Faces' }, { id: 'edges', label: 'Edges' }, { id: 'vertices', label: 'Corners' }],
    summary: `${name}: ${poly.points.length} corners, ${poly.edges.length} edges, ${poly.faces.length} faces; ${measure}, volume ${show(poly.volume)}, surface ${show(poly.area)}`,
    frame: { kind: 'ball', r: reach },
    turns: 'upright',
    yaw: -0.52,
    pitch: 0.2,
    steps,
    tags,
    casters: [{ object: root, radius: Math.max(...poly.points.map((p) => Math.hypot(p.x, p.z))) * 0.95, offset: new Vector3(0, low, 0) }],
    floor: low - reach * 0.02,
    pad: spec.labels ? [22, 20] : [14, 14],
  };
}

function curved(kit: Kit, spec: Spec, given: number[]): Built {
  const root = new Group(), body = new Group();
  const ink = kit.solid(STONE), edge = kit.outline(1.5);
  edge.userData.width = 1.5;
  const r = given[0] ?? (spec.shape === 'torus' ? 1.4 : 1), h = given[1] ?? (spec.shape === 'torus' ? r * 0.35 : r * 2);
  const parts: Part[] = [];
  const steps: Step[] = [grow(body, 0)];
  const tags: Tag[] = [];
  root.add(body);
  const front = kit.line(INK, 1.4), back = kit.line(INK, 1, { hidden: true, dash: r * 0.1, opacity: 0.4 });
  const curve = (points: Vector3[], a: Ink = front, b: Ink | null = back) => {
    root.add(kit.lines(points, a, true));
    if (b) root.add(kit.lines(points, b, true));
  };
  steps.push(fade(front, 0.4), fade(back, 0.6));
  const measure = (id: string, label: string, text: string, from: Vector3, to: Vector3) => {
    const line = kit.line(ORANGE, 2), ghost = kit.line(ORANGE, 1.6, { hidden: true, dash: r * 0.08, opacity: 0.9 });
    root.add(kit.lines([from, to], line), kit.lines([from, to], ghost));
    const middle = new Group();
    middle.position.copy(from).add(to).multiplyScalar(0.5);
    root.add(middle);
    steps.push(fade(line, 0.7), fade(ghost, 0.7));
    parts.push({ id, label, anchor: middle, radius: from.distanceTo(to) * 0.18, inks: [line, ghost] });
    if (spec.labels !== false) tags.push({ text, anchor: middle, radius: r * 0.03, side: 'up', small: true, part: id, step: 0.8 });
  };
  const say = (label: string, n: number) => `${label} = ${show(n)}`;
  const top = new Vector3(0, h / 2, 0), bottom = new Vector3(0, -h / 2, 0);
  let summary: string, frame: Built['frame'], low: number;
  const { PI } = Math;
  const place = (y: number, radius: number, id: string, label: string, names: string[]) => {
    const g = new Group();
    g.position.y = y;
    root.add(g);
    parts.push({ id, label, names, anchor: g, radius, inks: [ink, edge, front, back] });
  };
  if (spec.shape === 'sphere') {
    const ball = kit.mesh(kit.ball(), ink, edge);
    ball.scale.setScalar(r);
    body.add(ball);
    curve(circle(r * 1.001));
    measure('radius', 'Radius', say('r', r), new Vector3(), new Vector3(r, 0, 0));
    place(0, r, 'surface', 'Surface', ['sphere', 'ball']);
    parts.push({ id: 'equator', label: 'Equator', names: ['great circle'], anchor: root, radius: r, inks: [front, back] });
    summary = `Sphere: radius ${show(r)}, volume ${show((4 / 3) * PI * r ** 3)}, surface ${show(4 * PI * r * r)}`;
    frame = { kind: 'ball', r };
    low = -r;
  } else if (spec.shape === 'torus') {
    const t = Math.min(h, r * 0.95);
    const g = kit.keep(new TorusGeometry(r, t, 36, 96).rotateX(PI / 2));
    body.add(kit.mesh(g, ink, edge));
    measure('radius', 'Radius', say('R', r), new Vector3(), new Vector3(r, 0, 0));
    place(0, r + t, 'surface', 'Surface', ['torus', 'ring']);
    summary = `Torus: radius ${show(r)} to the middle of the tube, tube radius ${show(t)}, volume ${show(2 * PI * PI * r * t * t)}, surface ${show(4 * PI * PI * r * t)}`;
    frame = { kind: 'drum', r: r + t, h: t };
    low = -t;
  } else {
    const cone = spec.shape === 'cone';
    const g = kit.keep(cone ? new ConeGeometry(r, h, 72) : new CylinderGeometry(r, r, h, 72));
    body.add(kit.mesh(g, ink, edge, kit.keep(hull(g))));
    curve(circle(r, 96, -h / 2));
    if (!cone) curve(circle(r, 96, h / 2));
    measure('height', 'Height', say('h', h), bottom, top);
    measure('radius', 'Radius', say('r', r), bottom, new Vector3(r, -h / 2, 0));
    place(-h / 2, r, 'base', 'Base', ['bottom']);
    place(h / 2, cone ? r * 0.1 : r, cone ? 'apex' : 'top', cone ? 'Tip' : 'Top', cone ? ['tip', 'top', 'point'] : ['top face']);
    place(0, r, 'side', 'Side', ['curved surface', 'lateral surface']);
    const slant = Math.hypot(r, h);
    summary = cone
      ? `Cone: radius ${show(r)}, height ${show(h)}, slant height ${show(slant)}, volume ${show((PI * r * r * h) / 3)}, surface ${show(PI * r * (r + slant))}`
      : `Cylinder: radius ${show(r)}, height ${show(h)}, volume ${show(PI * r * r * h)}, surface ${show(2 * PI * r * (r + h))}`;
    frame = { kind: 'drum', r, h: h / 2 };
    low = -h / 2;
  }
  const wide = frame.kind === 'drum' ? frame.r : r;
  return { root, parts, summary, frame, turns: 'upright', yaw: -0.4, pitch: 0.16, steps, tags, casters: [{ object: body, radius: wide, offset: new Vector3(0, low + wide * 0.1, 0) }], floor: low - wide * 0.02, pad: [18, 18] };
}
