/* Ball and stick: atoms as matte balls with their letters, bonds as bare sticks, lone pairs as soft lobes with two dots. */
import { Group, LatheGeometry, Mesh, Vector2, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { describe, molecule } from '../chem';
import { bondLength, cap, chargeText, elementName } from '../elements';
import { type Ink, Kit, between } from '../kit';
import { BONE, INK, YELLOW, elementPaint } from '../paint';
import { loneDirections, type Vec } from '../shape';
import type { Molecule } from '../types';
import type { Built, Part, Step } from '../view';
import { extend, fade, grow } from './common';

const STICK = 0.085;
const THIN = 0.06;
const GAP = 0.125;

const ballSize = (symbol: string): number => 0.2 + 0.13 * bondLength(symbol, symbol, 1);

export function buildMolecule(kit: Kit, spec: Extract<ModelSpec, { kind: 'molecule' }>): Built {
  const m = molecule(spec);
  const root = new Group();
  const at = m.atoms.map((a) => new Vector3(...a.at));
  const to: number[][] = m.atoms.map(() => []);
  for (const b of m.bonds) to[b.a]!.push(b.b), to[b.b]!.push(b.a);
  const order = walk(m, to);
  const first = order[0]!;
  const single = m.geometry !== '' && m.atoms.length > 2;
  const when = (i: number) => (order.length < 2 ? 0 : (order.indexOf(i) / (order.length - 1)) * 0.82);

  const parts: Part[] = [];
  const steps: Step[] = [];
  const groups: Group[] = [];
  const many = m.atoms.length > 14;
  let reach = 0;
  let pairs = 0;
  const lobe = kit.shape('lobe', () => new LatheGeometry(Array.from({ length: 22 }, (_, i) => new Vector2(0.9 * (i / 21) ** 1.1 * Math.sqrt(Math.max(0, 1 - i / 21)), i / 21)), 26));

  m.atoms.forEach((a, i) => {
    const group = new Group();
    group.position.copy(at[i]!);
    groups.push(group);
    const r = ballSize(a.element);
    const paint = elementPaint(a.element);
    const ink = kit.solid(paint), edge = outline(kit);
    const ball = kit.mesh(kit.ball(), ink, edge);
    ball.scale.setScalar(r);
    const letter = kit.letter(a.element, kit.on(paint), r * (a.element.length > 1 ? 1.6 : 1.9), r * 1.02);
    group.add(ball, letter);
    root.add(group);
    steps.push(grow(group, when(i)));
    const inks: Ink[] = [ink, edge, letter.material];
    reach = Math.max(reach, at[i]!.length() + r);

    // The pairs on the middle atom shape the molecule, so they always show; the rest come when they are asked for.
    const rest = i === first && single ? 1 : 0;
    const bonds = to[i]!.map((j): Vec => at[j]!.clone().sub(at[i]!).normalize().toArray() as Vec);
    loneDirections(bonds, a.lonePairs).forEach((d) => {
      const dir = new Vector3(...d);
      const pair = new Group();
      const size = r + 0.62;
      const skin = kit.solid(YELLOW, { opacity: 0.42 }), dots = kit.solid(INK);
      between(pair, new Vector3(), dir, 1);
      const body = new Mesh(lobe, skin);
      body.scale.setScalar(size);
      body.renderOrder = 1;
      pair.add(body);
      for (const side of [-1, 1]) {
        const dot = new Mesh(kit.ball(), dots);
        dot.position.set(side * 0.1, size * 0.7, 0);
        dot.scale.setScalar(0.045);
        pair.add(dot);
      }
      group.add(pair);
      for (const k of [skin, dots]) kit.rest(k, rest);
      if (rest) inks.push(skin, dots);
      const tip = new Group();
      tip.position.y = size * 0.68;
      pair.add(tip);
      parts.push({ id: `lone pair ${++pairs}`, label: `Lone pair on ${a.id}`, names: ['lone pair', 'lone pairs', 'electron pair', 'electron pairs', 'nonbonding pairs', `lone pairs on ${a.id}`], anchor: tip, radius: 0.24, inks: [skin, dots], quiet: true });
      if (rest) reach = Math.max(reach, at[i]!.length() + size * 0.95);
    });

    const name = cap(elementName(a.element));
    const numbered = a.id.length > a.element.length ? ` ${a.id.slice(a.element.length)}` : '';
    const centre = i === first && single ? ['central atom', 'center atom', 'centre atom', 'center', 'centre', 'middle'] : [];
    parts.push({ id: a.id, label: name + numbered, names: [a.element, name, ...centre, 'atom', 'atoms'], anchor: group, radius: r, inks, quiet: many && a.element === 'H' });
  });

  m.bonds.forEach((b) => {
    // Grows out of the atom that is already there.
    const [from, end] = when(b.a) <= when(b.b) ? [b.a, b.b] : [b.b, b.a];
    const bond = new Group();
    between(bond, at[from]!, at[end]!, 1);
    const length = bond.scale.y;
    bond.scale.set(1, 1, 1);
    const ink = kit.solid(BONE), edge = outline(kit);
    const side = aside(m, to, at, from, end);
    const turned = side.clone().applyQuaternion(bond.quaternion.clone().invert());
    const stick = (off: number, thick: number, y0 = 0, y1 = length) => {
      const s = kit.mesh(kit.stick(), ink, edge);
      s.scale.set(thick, y1 - y0, thick);
      s.position.copy(turned).multiplyScalar(off).setY(y0);
      bond.add(s);
    };
    if (b.resonant) {
      // One whole line and one broken one: the second bond is spread over several places.
      stick(-GAP * 0.8, THIN);
      const a0 = ballSize(m.atoms[from]!.element) * 0.9, a1 = length - ballSize(m.atoms[end]!.element) * 0.9;
      const dashes = 4, step = (a1 - a0) / (dashes - 0.35);
      for (let k = 0; k < dashes; k++) stick(GAP * 0.95, THIN * 0.92, a0 + k * step, a0 + k * step + step * 0.62);
    } else if (b.order === 1) stick(0, STICK);
    else if (b.order === 2) stick(-GAP, THIN), stick(GAP, THIN);
    else stick(-GAP * 1.35, THIN * 0.92), stick(0, THIN * 0.92), stick(GAP * 1.35, THIN * 0.92);
    root.add(bond);
    steps.push(extend(bond, Math.max(0, when(end) - 0.1)));
    const [x, y] = [m.atoms[from]!.id, m.atoms[end]!.id];
    const kind = b.resonant ? ['shared bond', 'shared bonds', 'resonance', 'resonant bond', 'resonant bonds', 'partial double bond'] : [['single bond', 'single bonds'], ['double bond', 'double bonds'], ['triple bond', 'triple bonds']][b.order - 1]!;
    parts.push({ id: `${x}-${y}`, label: `Bond from ${x} to ${y}`, names: [`${y}-${x}`, 'bond', 'bonds', ...kind], anchor: bond, offset: new Vector3(0, length / 2, 0), radius: Math.max(0.18, length * 0.22), inks: [ink, edge], quiet: true });
  });

  const flat = m.geometry === 'trigonal planar' || m.geometry === 'bent' || m.geometry === 'linear' || !single;
  return {
    root,
    parts,
    groups: [...(m.bonds.length ? [{ id: 'bonds', label: 'Bonds' }] : []), ...(pairs ? [{ id: 'lone pairs', label: 'Lone pairs' }] : [])],
    summary: describe(m),
    frame: { kind: 'ball', r: reach },
    turns: 'free',
    yaw: flat ? -0.38 : -0.3,
    pitch: flat ? 0.06 : 0.04,
    steps,
    casters: m.atoms.map((a, i) => ({ object: groups[i]!, radius: ballSize(a.element) })),
    floor: -reach * 0.98,
    brackets: m.charge ? { text: chargeText(m.charge).replace('-', '\u2212'), around: groups.map((object, i) => ({ object, radius: ballSize(m.atoms[i]!.element) })) } : undefined,
    pad: m.charge ? [34, 20] : [14, 12],
  };
}

const outline = (kit: Kit): Ink => {
  const ink = kit.outline();
  ink.userData.width = 1.1;
  return ink;
};

/** The order the atoms appear in: the most joined one first, then outward. */
function walk(m: Molecule, to: number[][]): number[] {
  const start = to.reduce((best, t, i) => (t.length > to[best]!.length ? i : best), 0);
  const out = [start];
  for (let k = 0; k < out.length; k++) for (const j of to[out[k]!]!) if (!out.includes(j)) out.push(j);
  return out.length === m.atoms.length ? out : m.atoms.map((_, i) => i);
}

/** Which way the lines of a double bond lie apart: in the plane of the neighbours, the broken one toward the inside of a ring. */
function aside(m: Molecule, to: number[][], at: Vector3[], a: number, b: number): Vector3 {
  const along = at[b]!.clone().sub(at[a]!).normalize();
  const flat = (v: Vector3) => v.sub(along.clone().multiplyScalar(v.dot(along)));
  const inner = new Vector3();
  const others: Vector3[] = [];
  for (const [i, not] of [[a, b], [b, a]] as const)
    for (const j of to[i]!) {
      if (j === not) continue;
      const d = flat(at[j]!.clone().sub(at[i]!).normalize());
      inner.addScaledVector(d, m.atoms[j]!.element === 'H' ? 0.05 : 1);
      if (d.length() > 0.2) others.push(d);
    }
  if (inner.length() > 0.4) return inner.normalize();
  // Round a flat centre all the same way, so nitrate looks like a wheel.
  if (others.length > 1 && others[0]!.dot(others[1]!) < 0) {
    const hub = to[a]!.length >= to[b]!.length ? a : b;
    const [p, q] = to[hub]!;
    const up = at[p!]!.clone().sub(at[hub]!).cross(at[q!]!.clone().sub(at[hub]!));
    const out = at[hub === a ? b : a]!.clone().sub(at[hub]!);
    if (up.length() > 0.1) return flat(up.cross(out)).normalize();
  }
  return (others[0] ?? flat(new Vector3(Math.abs(along.y) < 0.9 ? 0 : 1, Math.abs(along.y) < 0.9 ? 1 : 0, 0))).normalize();
}
