/*
 * DNA in its usual form: right-handed, 10.5 pairs a turn, 0.34 nm between
 * pairs, 2 nm across, with a wide and a narrow groove (the strands stand about
 * 146 degrees apart at one height). A faces T with two hydrogen bonds, G faces
 * C with three, and the larger base of each pair is A or G.
 */
import { BoxGeometry, CatmullRomCurve3, Group, Matrix4, TubeGeometry, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { type Kit, hull } from '../kit';
import { BLUE, BROWN, type Paint } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { extend, fade, grow, num, show } from './common';

const RISE = 0.34;
const PER_TURN = 10.5;
const ACROSS = 2.54;
const SEQUENCE = 'ATGCCGTAACGTTAGCATCGGATC';
const OTHER: Record<string, string> = { A: 'T', T: 'A', G: 'C', C: 'G' };
const BASES: Record<string, { name: string; paint: Paint }> = {
  A: { name: 'adenine', paint: [0x7e9a62, 0x94ad78] },
  T: { name: 'thymine', paint: [0xdcb95a, 0xdebd66] },
  G: { name: 'guanine', paint: [0x6f8fa6, 0x84a3b8] },
  C: { name: 'cytosine', paint: [0xb87a62, 0xc48b74] },
};

export function buildHelix(kit: Kit, spec: Extract<ModelSpec, { kind: 'helix' }>): Built {
  const n = Math.round(num(spec.pairs, 12, 3, 24));
  const root = new Group();
  const parts: Part[] = [];
  const steps: Step[] = [];
  const tags: Tag[] = [];
  const tall = (n - 1) * RISE;
  const turn = (i: number) => (i * 2 * Math.PI) / PER_TURN;
  // x = sin, z = cos turns to the right as it climbs.
  const on = (i: number, off: number, r = 1) => new Vector3(r * Math.sin(turn(i) + off), i * RISE - tall / 2, r * Math.cos(turn(i) + off));

  [0, -ACROSS].forEach((off, s) => {
    const path = Array.from({ length: (n + 1) * 4 + 1 }, (_, k) => on(-0.5 + (k / ((n + 1) * 4)) * n, off));
    const g = kit.keep(new TubeGeometry(new CatmullRomCurve3(path), n * 12, 0.085, 12));
    const ink = kit.solid(s ? BROWN : BLUE), edge = kit.outline();
    edge.userData.width = 1.1;
    const tube = new Group(), lift = new Group();
    tube.add(kit.mesh(g, ink, edge));
    tube.position.y = tall / 2 + RISE / 2;
    lift.position.y = -tall / 2 - RISE / 2;
    lift.add(tube);
    root.add(lift);
    steps.push(extend(lift, 0));
    const middle = new Group();
    middle.position.copy(on(Math.floor(n / 2), off));
    root.add(middle);
    parts.push({ id: `strand ${s + 1}`, label: s ? 'Second strand' : 'First strand', names: ['backbone', 'backbones', 'strand', 'strands', 'sugar-phosphate backbone', 'sugar phosphate backbone', s ? 'second strand' : 'first strand'], anchor: middle, radius: 0.16, inks: [ink, edge] });
    // The strands run opposite ways: the second one's 5' end is at the top.
    for (const top of [false, true]) {
      const end = new Group();
      end.position.copy(on(top ? n - 0.5 : -0.5, off));
      root.add(end);
      tags.push({ text: top === Boolean(s) ? "5'" : "3'", anchor: end, radius: 0.1, small: true, side: top ? 'up' : 'down', part: `strand ${s + 1}`, step: 0.8 });
    }
  });

  const plate = kit.shape('plate', () => new BoxGeometry(1, 1, 1).translate(0, 0.5, 0));
  const plateHull = kit.shape('plate hull', () => hull(plate));
  const seen: Record<string, number> = {};
  for (let i = 0; i < n; i++) {
    const left = SEQUENCE[i % SEQUENCE.length]!, right = OTHER[left]!;
    const a = on(i, 0, 0.95), b = on(i, -ACROSS, 0.95);
    const along = b.clone().sub(a), length = along.length();
    along.normalize();
    const middle = new Group();
    middle.position.copy(a).add(b).multiplyScalar(0.5);
    root.add(middle);
    const when = 0.2 + (0.65 * i) / n;
    const pairInks = [];
    // A and G have two rings, T and C one: the gap sits nearer the smaller base.
    const big = 'AG'.includes(left) ? 0.5 : 0.32, gap = 0.17;
    for (const [letter, from, dir, share] of [[left, a, along, big], [right, b, along.clone().negate(), 0.82 - big]] as const) {
      const base = BASES[letter]!;
      const ink = kit.solid(base.paint), edge = kit.outline(0.9);
      edge.userData.width = 0.9;
      const group = new Group();
      const across = new Vector3(0, 1, 0).cross(dir).normalize();
      group.quaternion.setFromRotationMatrix(new Matrix4().makeBasis(across, dir, across.clone().cross(dir)));
      group.position.copy(from);
      const size = length * share;
      const slab = kit.mesh(plate, ink, edge, plateHull);
      slab.scale.set(0.34, size, 0.21);
      const tag = kit.letter(letter, kit.on(base.paint), 0.31, 0.36);
      const middle = new Group();
      middle.position.y = size * 0.6;
      middle.add(tag);
      group.add(slab, middle);
      root.add(group);
      steps.push(grow(group, when));
      const inks = [ink, edge, tag.material];
      pairInks.push(...inks);
      seen[letter] = (seen[letter] ?? 0) + 1;
      parts.push({ id: `${letter}${seen[letter]}`, label: `${base.name[0]!.toUpperCase()}${base.name.slice(1)} ${seen[letter]}`, names: [letter, base.name, 'base', 'bases', 'nucleotide', 'nucleotides'], anchor: middle, radius: 0.18, inks, quiet: true });
    }
    const bonds = kit.line([0x1d1a16, 0xf2eadb], 1.5, { dash: 0.06 });
    const start = a.clone().addScaledVector(along, length * big), end = a.clone().addScaledVector(along, length * (big + gap + 0.01));
    const side = new Vector3(0, 1, 0).cross(along).normalize();
    const three = left === 'G' || left === 'C';
    const runs = (three ? [-0.11, 0, 0.11] : [-0.06, 0.06]).flatMap((s) => [start.clone().addScaledVector(side, s), end.clone().addScaledVector(side, s)]);
    root.add(kit.lines(runs, bonds));
    steps.push(fade(bonds, Math.min(1, when + 0.1)));
    const link = new Group();
    link.position.copy(start).lerp(end, 0.5);
    root.add(link);
    parts.push({ id: `pair ${i + 1}`, label: `Base pair ${i + 1}, ${left} with ${right}`, names: ['pair', 'pairs', 'base pair', 'base pairs', 'rung', 'rungs', `${left}${right}`, `${left}-${right}`, `${right}-${left}`], anchor: middle, radius: 0.5, inks: [...pairInks, bonds], quiet: true });
    parts.push({ id: `hydrogen bonds ${i + 1}`, label: `${three ? 3 : 2} hydrogen bonds`, names: ['hydrogen bond', 'hydrogen bonds', 'h-bonds'], anchor: link, radius: 0.14, inks: [bonds], quiet: true });
  }
  return {
    root,
    parts,
    groups: [{ id: 'base pairs', label: 'Base pairs' }, { id: 'A', label: 'Adenine' }, { id: 'T', label: 'Thymine' }, { id: 'G', label: 'Guanine' }, { id: 'C', label: 'Cytosine' }, { id: 'hydrogen bonds', label: 'Hydrogen bonds' }],
    summary: `DNA: a right-handed double helix, ${n} base pairs, A with T and G with C; 2 nm across, ${show((n * RISE))} nm of it shown, one turn every ${PER_TURN} pairs`,
    frame: { kind: 'drum', r: 1.15, h: tall / 2 + 0.28 },
    turns: 'upright',
    yaw: 0.3,
    pitch: -0.1,
    steps,
    tags,
    casters: [{ object: root, radius: 1, offset: new Vector3(0, -tall / 2, 0) }],
    floor: -tall / 2 - 0.35,
    pad: [12, 20],
  };
}
