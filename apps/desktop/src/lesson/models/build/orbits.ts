/* Bodies going round a centre, lit by it when it is a star. Distances and sizes are the lesson's, not nature's. */
import { Group, type PerspectiveCamera, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { cap } from '../elements';
import type { Ink, Kit } from '../kit';
import { MUTED, SET, YELLOW, paintOf } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { circle, fade, grow, num, show } from './common';

type Spec = Extract<ModelSpec, { kind: 'orbits' }>;
const FULL = 6;

export function buildOrbits(kit: Kit, spec: Spec): Built {
  const bodies = (Array.isArray(spec.bodies) ? spec.bodies : []).slice(0, 12);
  if (!bodies.length) throw new Error('An orbit needs at least one body going round.');
  const far = Math.max(...bodies.map((b) => num(b.distance, 1, 0.01, 1e9)));
  const k = FULL / far;
  const root = new Group();
  const parts: Part[] = [];
  const steps: Step[] = [];
  const tags: Tag[] = [];
  const moving: { group: Group; r: number; rate: number; start: number }[] = [];
  const lit: { ink: Ink; group: Group }[] = [];

  const centre = new Group();
  const name = String(spec.center?.name ?? 'Center');
  const star = /\b(sun|star|sol)\b/i.test(name);
  const nearest = Math.min(...bodies.map((b) => num(b.distance, 1, 0.01, 1e9))) * k;
  const size = Math.max(0.16, Math.min(nearest * 0.55, num(spec.center?.size, far * 0.15, 0, 1e9) * k));
  const body = (group: Group, label: string, r: number, ink: Ink, when: number, names: string[] = []) => {
    const edge = kit.outline();
    edge.userData.width = 1.1;
    const ball = kit.mesh(kit.ball(), ink, edge);
    ball.scale.setScalar(r);
    group.add(ball);
    steps.push(grow(group, when));
    parts.push({ id: label, label, names, anchor: group, radius: r, inks: [ink, edge] });
  };
  body(centre, name, size, kit.solid(paintOf(spec.center?.color, star ? YELLOW : SET[0]!), { glow: star ? 0.75 : 0 }), 0, ['center', 'centre', 'middle']);
  root.add(centre);
  tags.push({ text: name, anchor: centre, radius: size, side: 'down', part: name, step: 0.1 });

  const ring = (parent: Group, r: number, label: string, when: number, width: number) => {
    const ink = kit.line(MUTED, width, { opacity: 0.6 });
    parent.add(kit.lines(circle(r, 128), ink, true));
    steps.push(fade(ink, when));
    const on = new Group();
    on.position.set(0, 0, r);
    parent.add(on);
    parts.push({ id: `${label} orbit`, label: `Orbit of ${label}`, names: ['orbit', 'orbits', 'path', `orbit of ${label}`], anchor: on, radius: 0.3, inks: [ink], quiet: true });
  };
  bodies.forEach((b, i) => {
    const label = cap(String(b.name ?? `Body ${i + 1}`));
    const plane = new Group();
    plane.rotation.x = (num(b.tilt, 0, -90, 90) * Math.PI) / 180;
    root.add(plane);
    const r = num(b.distance, 1, 0.01, 1e9) * k;
    const radius = Math.max(0.09, Math.min(r * 0.4, num(b.size, 0.5, 0, 1e9) * k));
    const when = 0.15 + (0.7 * i) / bodies.length;
    ring(plane, r, label, when, 1.2);
    const group = new Group();
    plane.add(group);
    const ink = kit.solid(paintOf(b.color, SET[i % SET.length]!));
    body(group, label, radius, ink, when + 0.06);
    if (star) lit.push({ ink, group });
    tags.push({ text: label, anchor: group, radius, side: 'down', part: label, step: when, small: bodies.length > 5 });
    moving.push({ group, r, rate: (2 * Math.PI) / num(b.period, 10, 1.5, 600), start: i * 2.4 + 0.5 });
    (Array.isArray(b.moons) ? b.moons : []).slice(0, 6).forEach((m, j) => {
      const called = cap(String(m.name ?? `Moon ${j + 1}`));
      const size = Math.max(0.055, Math.min(radius * 0.7, num(m.size, 0.2, 0, 1e9) * k));
      const away = Math.max(radius + size * 1.6 + j * size * 2.2, num(m.distance, 1, 0.01, 1e9) * k);
      const moon = new Group();
      ring(group, away, called, when + 0.1, 0.9);
      group.add(moon);
      const skin = kit.solid(paintOf(m.color, [0xc9c0b0, 0xb5ac9c]));
      body(moon, called, size, skin, Math.min(1, when + 0.12), ['moon', 'moons']);
      if (star) lit.push({ ink: skin, group: moon });
      tags.push({ text: called, anchor: moon, radius: size, side: 'up', part: called, small: true, step: Math.min(1, when + 0.12) });
      moving.push({ group: moon, r: away, rate: (2 * Math.PI) / num(m.period, 4, 1.5, 600), start: j * 2 + 0.6 });
    });
  });

  const reach = FULL + 0.5;
  const list = bodies.map((b, i) => `${cap(String(b.name ?? `Body ${i + 1}`))} once in ${show(num(b.period, 10, 1.5, 600))} seconds here`);
  const sun = new Vector3(), at = new Vector3();
  return {
    root,
    parts,
    summary: `${list.join(', ')}, going round ${/^the\b/i.test(name) || !star ? name : `the ${name}`}. Sizes, distances and times are not to scale`,
    frame: { kind: 'drum', r: reach, h: Math.max(size, 0.6) },
    turns: 'upright',
    pitch: 0.42,
    steps,
    tags,
    tick(t) {
      // Counterclockwise seen from the north, as the planets go.
      for (const m of moving) {
        const a = m.start + t * m.rate;
        m.group.position.set(m.r * Math.cos(a), 0, -m.r * Math.sin(a));
      }
    },
    before(camera: PerspectiveCamera) {
      if (!lit.length) return;
      centre.getWorldPosition(sun);
      for (const { ink, group } of lit) {
        const dir = ink.uniforms.uLight!.value as Vector3;
        dir.copy(sun).sub(group.getWorldPosition(at)).normalize().transformDirection(camera.matrixWorldInverse);
      }
    },
    pad: [16, 16],
  };
}
