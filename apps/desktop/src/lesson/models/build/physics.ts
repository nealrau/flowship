/*
 * Five moving demonstrations, each from its own equation of motion with real
 * units. Where the real thing is too quick or too slow to follow, it is shown
 * at another speed and the summary says so.
 */
import { BoxGeometry, CatmullRomCurve3, Group, TubeGeometry, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { Arrow, type Ink, type Kit, between, hull } from '../kit';
import { BLUE, BONE, BROWN, GREEN, INK, MUTED, ORANGE, SET, type Paint } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { fade, grow, num, show } from './common';

type Params = Record<string, number>;
const G = 9.8;

/* ------------------------------------------------------------ equations */

/** A pendulum's true period, for any size of swing: the small-swing formula over the mean of 1 and cos(a/2). */
export function pendulumPeriod(length: number, degrees: number, gravity: number): number {
  let a = 1, b = Math.cos((degrees * Math.PI) / 360);
  for (let i = 0; i < 12; i++) [a, b] = [(a + b) / 2, Math.sqrt(a * b)];
  return (2 * Math.PI * Math.sqrt(length / gravity)) / a;
}

/** Angle and its rate through one swing, let go from rest. Fourth-order steps of angle'' = -(g/L) sin(angle). */
export function pendulumSwing(length: number, degrees: number, gravity: number, samples = 480): { angle: number; rate: number }[] {
  const h = pendulumPeriod(length, degrees, gravity) / samples, k = gravity / length;
  const pull = (a: number) => -k * Math.sin(a);
  let angle = (degrees * Math.PI) / 180, rate = 0;
  return Array.from({ length: samples }, () => {
    const now = { angle, rate };
    const a1 = rate, r1 = pull(angle);
    const a2 = rate + (h / 2) * r1, r2 = pull(angle + (h / 2) * a1);
    const a3 = rate + (h / 2) * r2, r3 = pull(angle + (h / 2) * a2);
    const a4 = rate + h * r3, r4 = pull(angle + h * a3);
    angle += (h / 6) * (a1 + 2 * a2 + 2 * a3 + a4);
    rate += (h / 6) * (r1 + 2 * r2 + 2 * r3 + r4);
    return now;
  });
}

/** How far, how high and how long a thrown thing goes, with no air. */
export function throwOf(speed: number, degrees: number, gravity: number, height = 0): { time: number; range: number; top: number } {
  const a = (degrees * Math.PI) / 180, up = speed * Math.sin(a);
  const time = (up + Math.sqrt(up * up + 2 * gravity * height)) / gravity;
  return { time, range: speed * Math.cos(a) * time, top: height + (up * up) / (2 * gravity) };
}

/** Speeds after two bodies meet head on. `bounce`: 1 keeps all the motion energy, 0 and they go on together. */
export function collide(m1: number, v1: number, m2: number, v2: number, bounce: number): [number, number] {
  const p = m1 * v1 + m2 * v2, m = m1 + m2;
  return [(p + m2 * bounce * (v2 - v1)) / m, (p + m1 * bounce * (v1 - v2)) / m];
}

/* ------------------------------------------------------------- staging */

/** How fast to play something that really takes `seconds`, so it lasts between `low` and `high`. */
const pace = (seconds: number, low: number, high: number) => (seconds < low ? seconds / low : seconds > high ? seconds / high : 1);
const paced = (p: number) => (Math.abs(p - 1) < 0.02 ? '' : `; shown at ${show(p)} times its real speed`);

class Bench {
  readonly root = new Group();
  readonly parts: Part[] = [];
  readonly steps: Step[] = [];
  readonly tags: Tag[] = [];
  constructor(readonly kit: Kit) {}

  ball(id: string, label: string, paint: Paint, r: number, names: string[] = [], when = 0.3): Group {
    const g = new Group(), inner = new Group();
    const ink = this.kit.solid(paint), edge = this.edge();
    const m = this.kit.mesh(this.kit.ball(), ink, edge);
    m.scale.setScalar(r);
    inner.add(m);
    g.add(inner);
    this.root.add(g);
    this.steps.push(grow(inner, when));
    this.parts.push({ id, label, names, anchor: g, radius: r, inks: [ink, edge] });
    return g;
  }
  box(paint: Paint, x: number, y: number, z: number, part?: { id: string; label: string; names?: string[] }, when = 0): Group {
    const g = new Group(), inner = new Group();
    const unit = this.kit.shape('box', () => new BoxGeometry(1, 1, 1));
    const ink = this.kit.solid(paint), edge = this.edge();
    const m = this.kit.mesh(unit, ink, edge, this.kit.shape('box hull', () => hull(unit)));
    m.scale.set(x, y, z);
    inner.add(m);
    g.add(inner);
    this.root.add(g);
    this.steps.push(grow(inner, when));
    if (part) this.parts.push({ ...part, anchor: g, radius: Math.min(x, Math.max(y, z)) / 2, inks: [ink, edge] });
    return g;
  }
  arrow(id: string, label: string, paint: Paint, names: string[] = [], thick = 0.028, when = 0.7): (from: Vector3, to: Vector3) => void {
    const g = new Group(), middle = new Group();
    const ink = this.kit.solid(paint), edge = this.kit.outline(0.8);
    const a = new Arrow(this.kit, g, ink, edge, thick);
    this.root.add(g, middle);
    this.steps.push({ at: when, set: (s) => void (g.visible = s > 0.5) });
    this.parts.push({ id, label, names, anchor: middle, radius: 0.14, inks: [ink, edge] });
    return (from, to) => {
      a.set(from, to);
      middle.position.copy(from).lerp(to, 0.6);
    };
  }
  line(points: Vector3[], paint: Paint, width: number, dash = 0, run = true, when = 0.4, opacity = 0.75): Ink {
    const ink = this.kit.line(paint, width, { dash, opacity });
    this.root.add(this.kit.lines(points, ink, run));
    this.steps.push(fade(ink, when));
    return ink;
  }
  at(v: Vector3): Group {
    const g = new Group();
    g.position.copy(v);
    this.root.add(g);
    return g;
  }
  private edge(): Ink {
    const e = this.kit.outline();
    e.userData.width = 1.1;
    return e;
  }
}

const v = (x: number, y: number, z = 0) => new Vector3(x, y, z);

export function buildPhysics(kit: Kit, spec: Extract<ModelSpec, { kind: 'physics' }>): Built {
  const p = (spec.params && typeof spec.params === 'object' ? spec.params : {}) as Params;
  const demos: Record<string, (b: Bench, p: Params) => Omit<Built, 'root' | 'parts' | 'steps' | 'tags' | 'turns'>> = { pendulum, projectile, spring, wave, collision };
  const demo = Object.hasOwn(demos, spec.demo) ? demos[spec.demo] : undefined;
  if (!demo) throw new Error(`Flow does not have a demonstration called "${String(spec.demo)}".`);
  const bench = new Bench(kit);
  const made = demo(bench, p);
  return { root: bench.root, parts: bench.parts, steps: bench.steps, tags: bench.tags, turns: 'upright', ...made };
}

function pendulum(b: Bench, p: Params): ReturnType<typeof make> {
  const length = num(p.length, 1, 0.05, 1000), degrees = Math.abs(num(p.angle, 30, -170, 170)) || 30, g = num(p.gravity, G, 0.01, 1000);
  const period = pendulumPeriod(length, degrees, g), small = 2 * Math.PI * Math.sqrt(length / g);
  const swing = pendulumSwing(length, degrees, g);
  const L = 2, a0 = (degrees * Math.PI) / 180, top = 1, r = 0.2;
  const at = (a: number) => v(L * Math.sin(a), top - L * Math.cos(a));
  const speed = pace(period, 1.8, 5);

  b.box(BONE, 0.9, 0.1, 0.4).position.set(0, top + 0.05, 0);
  const string = b.kit.solid(MUTED);
  const rod = b.kit.mesh(b.kit.stick(), string, null);
  b.root.add(rod);
  const middle = b.at(v(0, 0));
  b.parts.push({ id: 'string', label: 'String', names: ['rod', 'length'], anchor: middle, radius: 0.2, inks: [string] });
  const bob = b.ball('bob', 'Bob', SET[0]!, r, ['mass', 'weight on the string', 'ball'], 0.2);
  b.steps.push({ at: 0.15, set: (s) => void (rod.visible = s > 0.01) });
  b.line([v(0, top), v(0, top - L - 0.35)], MUTED, 1.2, 0.09, true, 0.5, 0.6);
  const path = b.line(Array.from({ length: 49 }, (_, i) => at(-a0 + (2 * a0 * i) / 48)), INK, 1.2, 0.07, true, 0.6, 0.5);
  b.parts.push({ id: 'path', label: 'Path', names: ['arc', 'swing'], anchor: b.at(at(0)), radius: 0.3, inks: [path] });
  const velocity = b.arrow('velocity', 'Velocity', GREEN, ['speed', 'velocity arrow']);
  const weight = b.arrow('gravity', 'Pull of gravity', BROWN, ['weight', 'gravity arrow', 'force']);
  b.tags.push({ text: `${show(length)} m`, anchor: middle, radius: 0.04, small: true, part: 'string', step: 0.6 });
  const fastest = Math.max(...swing.map((s) => Math.abs(s.rate)));
  const low = top - L - r - 0.6;
  const reach = L * Math.sin(Math.min(a0, Math.PI / 2)) + r;
  return make({
    summary: `Pendulum: ${show(length)} m long, let go at ${show(degrees)} degrees, one full swing takes ${show(period)} s${degrees > 15 ? ` (${show(small)} s for a small swing)` : ''}, with gravity ${show(g)} m/s\u00b2${paced(speed)}`,
    frame: { kind: 'box', x: Math.max(1, reach), y: Math.max(top + 0.15, -low, degrees > 90 ? L + top : 0), z: 0.3 },
    floor: low,
    casters: [{ object: bob, radius: r }],
    yaw: 0.22,
    still: 0,
    tick(t) {
      const f = (((t * speed) / period) % 1) * swing.length, i = Math.floor(f) % swing.length, n = swing[(i + 1) % swing.length]!, s = swing[i]!;
      const a = s.angle + (n.angle - s.angle) * (f % 1), rate = s.rate + (n.rate - s.rate) * (f % 1);
      const end = at(a);
      between(rod, v(0, top), end, 0.018);
      bob.position.copy(end);
      middle.position.copy(end).lerp(v(0, top), 0.5);
      velocity(end, end.clone().add(v(Math.cos(a), Math.sin(a)).multiplyScalar((0.95 * rate) / fastest)));
      weight(end, end.clone().add(v(0, -0.62)));
    },
  });
}

function projectile(b: Bench, p: Params): ReturnType<typeof make> {
  const speed = num(p.speed, 10, 0.1, 1e5), degrees = num(p.angle, 45, 0, 90), g = num(p.gravity, G, 0.01, 1000);
  const height = num(p.height, degrees < 1 ? 5 : 0, 0, 1e5);
  const { time, range, top } = throwOf(speed, degrees, g, height);
  const k = Math.min(4.4 / Math.max(range, 1e-6), 2.4 / Math.max(top, 1e-6));
  const a = (degrees * Math.PI) / 180, vx = speed * Math.cos(a), vy = speed * Math.sin(a);
  const W = range * k, H = top * k, x0 = -W / 2, y0 = -H / 2;
  const at = (t: number) => v(x0 + vx * t * k, y0 + (height + vy * t - (g * t * t) / 2) * k);
  const run = pace(time, 2.2, 5), lasts = time / run, rest = 0.9;

  const ground = b.line([v(x0 - 0.4, y0), v(-x0 + 0.4, y0)], INK, 1.6, 0, true, 0, 0.8);
  b.parts.push({ id: 'ground', label: 'Ground', anchor: b.at(v(0, y0)), radius: 0.2, inks: [ground] });
  if (height > 0) b.box(BONE, 0.5, height * k, 0.5, { id: 'ledge', label: 'Ledge', names: ['cliff', 'table'] }).position.set(x0 - 0.2, y0 + (height * k) / 2, 0);
  const points = Array.from({ length: 65 }, (_, i) => at((time * i) / 64));
  const faint = b.line(points, MUTED, 1.2, 0.08, true, 0.35, 0.55);
  const trail = b.kit.line(ORANGE, 2);
  const drawn = b.kit.lines(points, trail, true);
  b.root.add(drawn);
  b.steps.push(fade(trail, 0.6));
  b.parts.push({ id: 'path', label: 'Path', names: ['trajectory', 'parabola', 'arc'], anchor: b.at(at(time * 0.7)), radius: 0.25, inks: [faint, trail] });
  const ball = b.ball('ball', 'Ball', SET[0]!, 0.13, ['projectile']);
  const along = b.arrow('horizontal velocity', 'Horizontal velocity', BLUE, ['vx', 'horizontal', 'horizontal speed'], 0.02);
  const up = b.arrow('vertical velocity', 'Vertical velocity', BROWN, ['vy', 'vertical', 'vertical speed'], 0.02);
  const velocity = b.arrow('velocity', 'Velocity', GREEN, ['speed', 'velocity arrow']);
  const peak = b.at(at(Math.max(0, vy / g)));
  b.parts.push({ id: 'highest point', label: 'Highest point', names: ['top', 'peak', 'apex', 'maximum height'], anchor: peak, radius: 0.16, inks: [faint, trail] });
  if (vy > 0) b.tags.push({ text: `${show(top)} m high`, anchor: peak, radius: 0.12, side: 'up', small: true, part: 'highest point', step: 0.8 });
  b.tags.push({ text: `${show(range)} m`, anchor: b.at(v(0, y0)), radius: 0.02, side: 'down', small: true, step: 0.8 });
  const arrow = 0.95 / Math.max(speed, Math.hypot(vx, vy - g * time));
  return make({
    summary: `Projectile: thrown at ${show(speed)} m/s, ${show(degrees)} degrees up${height ? ` from ${show(height)} m` : ''}; it lands ${show(range)} m away after ${show(time)} s and climbs to ${show(top)} m, with gravity ${show(g)} m/s\u00b2 and no air${paced(run)}`,
    frame: { kind: 'box', x: W / 2 + 0.75, y: H / 2 + 0.35, z: 0.2 },
    floor: y0,
    casters: [{ object: ball, radius: 0.13 }],
    yaw: 0.12,
    still: lasts * 0.35,
    pad: [12, 22],
    tick(t) {
      const now = Math.min(1, (t % (lasts + rest)) / lasts) * time;
      const c = at(now);
      ball.position.copy(c);
      const w = vy - g * now;
      along(c, c.clone().add(v(vx * arrow, 0)));
      up(c, c.clone().add(v(0, w * arrow)));
      velocity(c, c.clone().add(v(vx * arrow, w * arrow)));
      drawn.geometry.setDrawRange(0, Math.floor((now / time) * 64) * 6);
    },
  });
}

function spring(b: Bench, p: Params): ReturnType<typeof make> {
  const mass = num(p.mass, 1, 0.001, 1e6), stiffness = num(p.stiffness, 20, 0.001, 1e7), amplitude = Math.abs(num(p.amplitude, 0.1, -1e4, 1e4)) || 0.1;
  const w = Math.sqrt(stiffness / mass), period = (2 * Math.PI) / w;
  const speed = pace(period, 1.6, 5);
  const A = 0.72, wall = -2, size = 0.62, y = 0;
  b.box(BONE, 0.12, 1.3, 0.9).position.set(wall - 0.06, 0.2, 0);
  b.box(BONE, 4.5, 0.08, 0.9).position.set(wall + 2.19, -size / 2 - 0.04, 0);
  const coil = new Group(), ink = b.kit.solid(MUTED), edge = b.kit.outline(0.8);
  const turns = 10;
  const wire = new CatmullRomCurve3(Array.from({ length: turns * 12 + 1 }, (_, i) => {
    const f = i / (turns * 12), a = f * turns * 2 * Math.PI, r = 0.17 * Math.min(1, f * 14, (1 - f) * 14);
    return v(f, r * Math.cos(a), r * Math.sin(a));
  }));
  coil.add(b.kit.mesh(b.kit.keep(new TubeGeometry(wire, turns * 22, 0.026, 7)), ink, edge));
  coil.position.set(wall, y, 0);
  b.root.add(coil);
  b.steps.push({ at: 0.2, set: (s) => void (coil.visible = s > 0.02) });
  const middle = b.at(v(-1, y));
  b.parts.push({ id: 'spring', label: 'Spring', names: ['coil'], anchor: middle, radius: 0.3, inks: [ink, edge] });
  const block = b.box(SET[0]!, size, size, size, { id: 'block', label: 'Block', names: ['mass', 'weight'] }, 0.3);
  b.line([v(0, -size / 2, 0.46), v(0, 0.95, 0.46)], MUTED, 1.2, 0.08, true, 0.5, 0.7);
  b.tags.push({ text: 'rest', anchor: b.at(v(0, 0.95, 0.46)), radius: 0.02, side: 'up', small: true, step: 0.7 }, { text: `${show(mass)} kg`, anchor: block, radius: size * 0.62, side: 'down', small: true, part: 'block', step: 0.7 });
  const force = b.arrow('force', 'Force of the spring', ORANGE, ['spring force', 'restoring force', 'pull']);
  const velocity = b.arrow('velocity', 'Velocity', GREEN, ['speed', 'velocity arrow']);
  const most = stiffness * amplitude;
  return make({
    summary: `Mass on a spring: ${show(mass)} kg on ${show(stiffness)} N/m, pulled ${show(amplitude)} m; one swing takes ${show(period)} s (2\u03c0 times the square root of m/k), the greatest force is ${show(most)} N and the greatest speed ${show(w * amplitude)} m/s${paced(speed)}`,
    frame: { kind: 'box', x: 2.3, y: 0.95, z: 0.5 },
    floor: -size / 2 - 0.1,
    casters: [{ object: block, radius: size * 0.6 }],
    yaw: 0.3,
    pitch: 0.06,
    still: 0,
    tick(t) {
      const a = w * t * speed, x = A * Math.cos(a), s = -Math.sin(a);
      block.position.set(x, y, 0);
      coil.scale.x = x - size / 2 - wall;
      middle.position.x = (wall + x - size / 2) / 2;
      const top = v(x, size / 2 + 0.16);
      force(top, top.clone().add(v(-Math.cos(a) * 0.85, 0)));
      const side = v(x, size / 2 + 0.36);
      velocity(side, side.clone().add(v(s * 0.85, 0)));
    },
  });
}

function wave(b: Bench, p: Params): ReturnType<typeof make> {
  const amplitude = Math.abs(num(p.amplitude, 1, -1e4, 1e4)) || 1, wavelength = Math.abs(num(p.wavelength, 2, -1e5, 1e5)) || 2;
  const speed = Math.abs(num(p.speed, num(p.frequency, 0.5, 1e-4, 1e5) * wavelength, -1e6, 1e6)) || 1;
  const frequency = speed / wavelength, run = pace(1 / frequency, 1.8, 5);
  const lambda = 2, A = Math.min(0.75, Math.max(0.25, (amplitude / wavelength) * lambda)), half = 2.5, count = 61;
  const k = (2 * Math.PI) / lambda;
  const rope = b.kit.solid(SET[0]!), edge = b.kit.outline(0.8);
  edge.userData.width = 0.8;
  const all = new Group();
  const beads = Array.from({ length: count }, (_, i) => {
    const m = b.kit.mesh(b.kit.ball(), rope, edge);
    m.scale.setScalar(0.052);
    m.position.x = -half + (2 * half * i) / (count - 1);
    all.add(m);
    return m;
  });
  b.root.add(all);
  b.steps.push({ at: 0, set: (s) => beads.forEach((m, i) => (m.visible = s * count > i || s >= 1)) });
  const middle = b.at(v(0, 0));
  b.parts.push({ id: 'wave', label: 'Wave', names: ['rope', 'string', 'medium'], anchor: middle, radius: 0.6, inks: [rope, edge] });
  const one = b.ball('particle', 'One point of the rope', ORANGE, 0.1, ['point', 'bead', 'one point'], 0.4);
  const px = beads[42]!.position.x;
  b.line([v(px, -A, -0.01), v(px, A, -0.01)], ORANGE, 1.4, 0.07, true, 0.5, 0.8);
  b.line([v(-half, 0), v(half, 0)], MUTED, 1.1, 0.09, true, 0.1, 0.6);
  const long = b.arrow('wavelength', 'Wavelength', GREEN, ['lambda'], 0.018), back = b.arrow('wavelength end', 'Wavelength', GREEN, ['wavelength'], 0.018);
  b.parts[b.parts.length - 1]!.quiet = true;
  const high = b.arrow('amplitude', 'Amplitude', BROWN, ['height'], 0.018);
  const crest = b.at(v(0, 0));
  b.parts.push({ id: 'crest', label: 'Crest', names: ['peak', 'top'], anchor: crest, radius: 0.16, inks: [rope, edge] });
  const label = b.at(v(0, 0));
  b.tags.push({ text: `\u03bb = ${show(wavelength)} m`, anchor: label, radius: 0.03, side: 'up', small: true, part: 'wavelength', step: 0.8 });
  const tall = b.at(v(-half - 0.22, A / 2));
  b.tags.push({ text: `${show(amplitude)} m`, anchor: tall, radius: 0.04, side: 'out', small: true, part: 'amplitude', step: 0.8 });
  return make({
    summary: `Traveling wave: wavelength ${show(wavelength)} m, amplitude ${show(amplitude)} m, speed ${show(speed)} m/s, so each point goes up and down ${show(frequency)} times a second; the wave moves along, the rope only up and down${paced(run)}${Math.abs(A - (amplitude / wavelength) * lambda) > 0.01 ? '; height not to scale' : ''}`,
    frame: { kind: 'box', x: half + 0.45, y: A + 0.5, z: 0.2 },
    floor: -A - 0.35,
    casters: beads.filter((_, i) => i % 3 === 1).map((object) => ({ object, radius: 0.12 })),
    yaw: 0.2,
    pad: [34, 14],
    still: 0.3,
    tick(t) {
      const phase = 2 * Math.PI * frequency * t * run;
      const y = (x: number) => A * Math.cos(k * x - phase);
      for (const m of beads) m.position.y = y(m.position.x), (m.userData.full = 0.052);
      one.position.set(px, y(px), 0);
      // The measuring arrow rides with two crests.
      const from = ((((phase / k + lambda * 0.9) % lambda) + lambda) % lambda) - lambda * 0.9;
      const m = v(from + lambda / 2, A + 0.2);
      long(m, v(from + lambda, A + 0.2));
      back(m, v(from, A + 0.2));
      label.position.copy(m);
      crest.position.set(from, A, 0);
      high(v(-half - 0.22, 0), v(-half - 0.22, A));
    },
  });
}

function collision(b: Bench, p: Params): ReturnType<typeof make> {
  const m1 = num(p.mass, num(p.mass1, 1, 0.001, 1e6), 0.001, 1e6), m2 = num(p.mass2, 1, 0.001, 1e6);
  const v1 = num(p.speed, num(p.speed1, 2, -1e5, 1e5), -1e5, 1e5) || 2, v2 = num(p.speed2, 0, -1e5, 1e5);
  const bounce = num(p.bounce ?? p.restitution ?? p.elasticity, 1, 0, 1);
  if (v1 <= v2) throw new Error('The two bodies never meet: the first must move toward the second faster than the second moves away.');
  const [u1, u2] = collide(m1, v1, m2, v2, bounce);
  const big = Math.max(m1, m2);
  const size = (m: number) => Math.max(0.16, 0.42 * Math.cbrt(m / big));
  const r1 = size(m1), r2 = size(m2);
  const half = 2.5, top = Math.max(Math.abs(v1), Math.abs(v2), Math.abs(u1), Math.abs(u2));
  // One length of the picture a second for the fastest.
  const k = 1.5 / top, before = 1.5, after = 1.9, rest = 0.5;
  // They meet so that both stay in view.
  const meet = Math.max(-half + r1 + Math.max(0, v1 * k * before) , Math.min(0, half - r2 * 2 - Math.max(0, u2 * k * after)));
  b.box(BONE, 2 * half + 0.6, 0.07, 0.95).position.y = -0.035 - Math.max(r1, r2);
  const ground = -Math.max(r1, r2);
  const one = b.ball('first ball', 'First ball', SET[0]!, r1, ['ball 1', 'first', 'ball', 'first body']), two = b.ball('second ball', 'Second ball', SET[4]!, r2, ['ball 2', 'second', 'second body']);
  const a1 = b.arrow('first velocity', 'Velocity of the first', GREEN, ['velocity', 'speed', 'velocities']), a2 = b.arrow('second velocity', 'Velocity of the second', GREEN, ['velocity', 'velocities']);
  b.tags.push({ text: `${show(m1)} kg`, anchor: one, radius: r1, side: 'down', small: true, part: 'first ball', step: 0.6 }, { text: `${show(m2)} kg`, anchor: two, radius: r2, side: 'down', small: true, part: 'second ball', step: 0.6 });
  const energy = (a: number, c: number) => (m1 * a * a + m2 * c * c) / 2;
  const kind = bounce > 0.999 ? 'Elastic collision' : bounce < 0.001 ? 'Perfectly inelastic collision' : 'Inelastic collision';
  return make({
    summary: `${kind}: ${show(m1)} kg at ${show(v1)} m/s meets ${show(m2)} kg at ${show(v2)} m/s; afterward ${show(u1)} m/s and ${show(u2)} m/s. Momentum stays ${show(m1 * v1 + m2 * v2)} kg m/s; motion energy goes from ${show(energy(v1, v2))} J to ${show(energy(u1, u2))} J`,
    frame: { kind: 'box', x: half + 0.3, y: Math.max(r1, r2) + 0.45, z: 0.5 },
    floor: ground,
    casters: [{ object: one, radius: r1 }, { object: two, radius: r2 }],
    yaw: 0.16,
    still: 0.4,
    pad: [10, 22],
    tick(t) {
      const now = Math.min(before + after, t % (before + after + rest)) - before;
      const [s1, s2] = now < 0 ? [v1, v2] : [u1, u2];
      one.position.set(meet + s1 * k * now, ground + r1, 0);
      two.position.set(meet + r1 + r2 + s2 * k * now, ground + r2, 0);
      for (const [body, r, s, arrow] of [[one, r1, s1, a1], [two, r2, s2, a2]] as const) {
        const from = body.position.clone().add(v(0, r + 0.16));
        arrow(from, from.clone().add(v((s / top) * 1.0, 0)));
      }
    },
  });
}

const make = (o: Omit<Built, 'root' | 'parts' | 'steps' | 'tags' | 'turns'>) => o;
