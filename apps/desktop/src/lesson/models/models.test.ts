import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PerspectiveCamera, Vector3 } from 'three';
import type { ModelSpec } from '../ops';
import { build, modelMaker } from './index';
import { collide, pendulumPeriod, pendulumSwing, throwOf } from './build/physics';
import { corners, polyhedron } from './build/solid';
import { aim, project, type Frame } from './camera';
import { Kit } from './kit';
import { matchParts } from './match';
import { BLUE, BROWN, FAINT, GREEN, INK, MUTED, ORANGE, PAPER, YELLOW, paintOf } from './paint';
import { Stage, type Renderer } from './stage';

/* ------------------------------------------------- a page without a browser */

const nothing = () => {};
function context(): CanvasRenderingContext2D {
  return new Proxy({ measureText: (t: string) => ({ width: t.length * 7 }) } as unknown as CanvasRenderingContext2D, { get: (o, k) => Reflect.get(o, k) ?? nothing, set: (o, k, v) => Reflect.set(o, k, v) });
}
class FakeCanvas extends EventTarget {
  width = 300;
  height = 200;
  clientWidth = 300;
  clientHeight = 200;
  tabIndex = -1;
  style: Record<string, string> = {};
  attributes: Record<string, string> = {};
  private readonly ctx = context();
  getContext = () => this.ctx;
  setAttribute = (k: string, v: string) => void (this.attributes[k] = v);
  getBoundingClientRect = () => ({ left: 0, top: 0, width: 300, height: 200 });
}
class Pointer extends Event {
  constructor(type: string, readonly clientX: number, readonly clientY: number, readonly pointerId = 1, readonly button = 0) {
    super(type);
  }
}
const canvas = () => new FakeCanvas() as unknown as HTMLCanvasElement & FakeCanvas;

function rig() {
  const frames = new Map<number, (now: number) => void>();
  let id = 0, now = 0;
  const made: (Renderer & { drawn: number; freed: boolean; lost: boolean })[] = [];
  const stage = new Stage({
    raf: (cb) => (frames.set(++id, cb), id),
    caf: (i) => void frames.delete(i),
    makeRenderer: () => {
      const r = { domElement: canvas(), setSize: nothing, setViewport: nothing, setScissor: nothing, setScissorTest: nothing, render: () => void r.drawn++, dispose: () => void (r.freed = true), forceContextLoss: () => void (r.lost = true), drawn: 0, freed: false, lost: false };
      made.push(r);
      return r;
    },
  });
  /** Runs up to `n` frames; returns how many were asked for. */
  const run = (n: number) => {
    let ran = 0;
    while (ran < n && frames.size) {
      const [[i, cb]] = frames as unknown as [[number, (now: number) => void]];
      frames.delete(i);
      cb((now += 16));
      ran++;
    }
    return ran;
  };
  return { stage, create: modelMaker(stage), run, made, pending: () => frames.size };
}

beforeEach(() => void vi.stubGlobal('document', { createElement: () => canvas(), activeElement: null }));
afterEach(() => void vi.unstubAllGlobals());

const still = { dark: false, reducedMotion: false };
const SPECS: ModelSpec[] = [
  { kind: 'molecule', formula: 'SO4', charge: -2 },
  { kind: 'molecule', formula: 'C6H6' },
  { kind: 'atom', element: 'Na', charge: 1 },
  ...(['cube', 'box', 'tetrahedron', 'octahedron', 'dodecahedron', 'icosahedron', 'sphere', 'cylinder', 'cone', 'torus', 'prism', 'pyramid'] as const).map((shape): ModelSpec => ({ kind: 'solid', shape, labels: true })),
  { kind: 'surface', fn: '1/(x^2+y^2)' },
  { kind: 'orbits', center: { name: 'Sun' }, bodies: [{ name: 'Earth', distance: 5, size: 0.5, period: 10, moons: [{ name: 'Moon', distance: 1, size: 0.2, period: 3 }] }] },
  { kind: 'helix' },
  ...(['pendulum', 'projectile', 'spring', 'wave', 'collision'] as const).map((demo): ModelSpec => ({ kind: 'physics', demo })),
  { kind: 'scene', parts: (['sphere', 'box', 'cylinder', 'cone', 'torus', 'tube', 'plane'] as const).map((shape, i) => ({ id: shape, shape, at: [i, 0, 0], size: 1, label: shape, opacity: i % 2 ? 1 : 0.4 })) },
];

/* ------------------------------------------------------------------- tests */

describe('where a part is', () => {
  const W = 400, H = 260;
  const camera = (frame: Frame, zoom = 1, tip = 0) => {
    const c = new PerspectiveCamera();
    aim(c, frame, W, H, [14, 14], zoom, tip);
    return c;
  };

  it('agrees with the camera that draws it', () => {
    const c = camera({ kind: 'ball', r: 2 }, 1.4);
    for (const p of [new Vector3(0, 0, 0), new Vector3(1, 0.5, -0.7), new Vector3(-1.2, 1, 1)]) {
      const at = project(c, p, 0.3, W, H)!;
      const ndc = p.clone().project(c);
      expect(at.x).toBeCloseTo(((ndc.x + 1) / 2) * W, 6);
      expect(at.y).toBeCloseTo(((1 - ndc.y) / 2) * H, 6);
    }
  });

  it('gives the radius the sphere is drawn with', () => {
    const c = camera({ kind: 'ball', r: 2 });
    const eye = c.position.clone(), r = 0.5;
    const at = project(c, new Vector3(), r, W, H)!;
    // The highest point the eye can see on the sphere lies where the sight line just touches it.
    const d = eye.length(), toward = eye.clone().normalize(), up = new Vector3(0, 1, 0).applyQuaternion(c.quaternion);
    const touch = toward.multiplyScalar((r * r) / d).add(up.multiplyScalar(r * Math.sqrt(1 - (r / d) ** 2)));
    const top = project(c, touch, 0, W, H)!;
    expect(at.y - top.y).toBeCloseTo(at.r, 4);
  });

  it.each<[Frame, number]>([[{ kind: 'ball', r: 3 }, 0], [{ kind: 'drum', r: 4, h: 1 }, 0.6], [{ kind: 'box', x: 5, y: 0.5, z: 0.2 }, 0]])('keeps the whole frame in the canvas: %j', (frame, tip) => {
    const c = camera(frame, 1, tip);
    const axis = new Vector3(1, 0, 0);
    const far = frame.kind === 'box' ? [new Vector3(frame.x, frame.y, frame.z), new Vector3(-frame.x, -frame.y, frame.z)] : frame.kind === 'drum' ? [0, 1, 2, 3, 4, 5].map((i) => new Vector3(frame.r * Math.cos(i), frame.h, frame.r * Math.sin(i)).applyAxisAngle(axis, tip)) : [new Vector3(0, frame.r, 0), new Vector3(frame.r, 0, 0)];
    for (const p of far) {
      const at = project(c, p, 0, W, H)!;
      expect(at.x).toBeGreaterThan(5);
      expect(at.x).toBeLessThan(W - 5);
      expect(at.y).toBeGreaterThan(5);
      expect(at.y).toBeLessThan(H - 5);
    }
  });

  it('follows the model as it turns', () => {
    const { create, run } = rig();
    const c = canvas();
    const view = create(c, SPECS[0]!, still);
    run(5);
    const before = view.locate('O3')!;
    c.dispatchEvent(new Pointer('pointerdown', 100, 100));
    c.dispatchEvent(new Pointer('pointermove', 160, 100));
    const after = view.locate('O3')!;
    expect(Math.abs(after.x - before.x)).toBeGreaterThan(3);
    expect(view.locate('S')).toMatchObject({ x: view.locate('sulfur')!.x });
    expect(view.locate('unicorn')).toBeNull();
    view.dispose();
    expect(view.locate('S')).toBeNull();
  });
});

describe('naming a part', () => {
  const parts = [{ id: 'N', label: 'Nitrogen', names: ['N', 'central atom'] }, ...[1, 2, 3].map((i) => ({ id: `O${i}`, label: `Oxygen ${i}`, names: ['O', 'Oxygen', 'atom', 'bond angle'] })), { id: 'vertex 1', label: 'Corner A', names: ['vertex'] }];
  it.each([['N', 1], ['n', 1], ['O', 3], ['O2', 1], ['o2', 1], ['oxygens', 3], ['the oxygen atoms', 3], ['Oxygen 2', 1], ['central atom', 1], ['vertices', 1], ['', 0], ['carbon', 0]])('%s', (word, n) => {
    expect(matchParts(parts, word)).toHaveLength(n);
  });
});

describe('frames', () => {
  it.each(SPECS.map((s) => [JSON.stringify(s).slice(0, 60), s] as const))('builds, shows and frees %s', (_, spec) => {
    const { create, run, made, stage, pending } = rig();
    const c = canvas();
    const view = create(c, spec, still);
    view.reveal(300);
    expect(run(30)).toBeGreaterThan(15);
    expect(view.summary.length).toBeGreaterThan(8);
    expect(view.summary).not.toMatch(/NaN|undefined|Infinity/);
    expect(c.attributes).toMatchObject({ role: 'img', 'aria-label': view.summary });
    expect(c.tabIndex).toBe(0);
    expect(view.parts.length).toBeGreaterThan(0);
    for (const p of view.parts) {
      view.light(p.id);
      const at = view.locate(p.id);
      expect(at, p.id).not.toBeNull();
      expect(Number.isFinite(at!.x + at!.y + at!.r)).toBe(true);
    }
    view.light(null);
    view.setTheme(true);
    run(5);
    view.dispose();
    expect(pending()).toBe(0);
    expect(stage.live).toBe(false);
    expect(made).toHaveLength(1);
    expect(made[0]).toMatchObject({ freed: true, lost: true });
  });

  it('asks for none once it is still', () => {
    const { create, run, pending } = rig();
    const view = create(canvas(), SPECS[0]!, still);
    view.reveal(400);
    expect(run(1000)).toBeLessThan(40);
    expect(pending()).toBe(0);
    view.light('O2');
    expect(run(1000)).toBeLessThan(200);
    expect(pending()).toBe(0);
    view.dispose();
  });

  it('stops a running demonstration while paused, and for good with reduced motion', () => {
    const { create, run, pending } = rig();
    const view = create(canvas(), { kind: 'physics', demo: 'pendulum' }, still);
    expect(run(50)).toBe(50);
    view.pause();
    expect(pending()).toBe(0);
    view.light('bob');
    view.resize(500, 300);
    expect(pending()).toBe(0);
    view.resume();
    expect(run(50)).toBe(50);
    view.light(null);
    view.setReducedMotion(true);
    expect(run(50)).toBeLessThan(5);
    view.dispose();
  });

  it('glides after a quick drag and then rests', () => {
    const { create, run, pending } = rig();
    const c = canvas();
    const view = create(c, SPECS[0]!, still);
    run(10);
    c.dispatchEvent(new Pointer('pointerdown', 50, 50));
    for (let i = 1; i < 8; i++) c.dispatchEvent(new Pointer('pointermove', 50 + i * 12, 50));
    c.dispatchEvent(new Pointer('pointerup', 134, 50));
    expect(run(1000)).toBeGreaterThan(10);
    expect(pending()).toBe(0);
    view.dispose();
  });

  it('shares one renderer, keeps it while any model lives, and starts again after', () => {
    const { create, run, made, stage } = rig();
    const a = create(canvas(), SPECS[0]!, still), b = create(canvas(), SPECS[2]!, still);
    run(3);
    expect(made).toHaveLength(1);
    a.dispose();
    a.dispose();
    expect(stage.live).toBe(true);
    b.dispose();
    expect(stage.live).toBe(false);
    create(canvas(), SPECS[0]!, still).dispose();
    expect(made).toHaveLength(2);
    expect(made.every((r) => r.freed && r.lost)).toBe(true);
  });

  it('draws again when a lost context comes back, and makes a new one when it does not', () => {
    vi.useFakeTimers();
    const { create, run, made, pending } = rig();
    const view = create(canvas(), SPECS[0]!, still);
    run(50);
    const first = made[0]!;
    first.domElement.dispatchEvent(new Event('webglcontextlost'));
    view.light('S');
    expect(pending()).toBe(0);
    first.domElement.dispatchEvent(new Event('webglcontextrestored'));
    expect(run(2)).toBe(2);
    run(1000);
    first.domElement.dispatchEvent(new Event('webglcontextlost'));
    vi.advanceTimersByTime(1500);
    expect(made).toHaveLength(2);
    expect(first.freed).toBe(true);
    expect(run(5)).toBeGreaterThan(0);
    expect(made[1]!.drawn).toBeGreaterThan(0);
    view.dispose();
    vi.useRealTimers();
  });

  it('picks the part under a click, and none on empty paper', () => {
    const { create, run } = rig();
    const c = canvas();
    const onPick = vi.fn();
    const view = create(c, SPECS[0]!, { ...still, onPick });
    run(50);
    const click = (x: number, y: number) => (c.dispatchEvent(new Pointer('pointerdown', x, y)), c.dispatchEvent(new Pointer('pointerup', x, y)));
    const at = view.locate('O1')!;
    click(at.x, at.y);
    expect(onPick).toHaveBeenLastCalledWith({ id: 'O1', label: 'Oxygen 1' });
    click(2, 2);
    expect(onPick).toHaveBeenLastCalledWith(null);
    view.dispose();
  });

  it('turns a part that is behind the model to the front', () => {
    const { create, run } = rig();
    const view = create(canvas(), { kind: 'solid', shape: 'cube' }, still);
    run(5);
    for (let i = 1; i <= 6; i++) {
      view.light(`face ${i}`);
      run(1000);
    }
    view.dispose();
    const free = create(canvas(), { kind: 'molecule', formula: 'SF6' }, still);
    run(5);
    const size = (id: string) => free.locate(id)!.r;
    const back = ['F1', 'F2', 'F3', 'F4', 'F5', 'F6'].sort((a, b) => size(a) - size(b))[0]!;
    const before = size(back);
    free.light(back);
    run(1000);
    expect(size(back)).toBeGreaterThan(before);
    free.dispose();
  });

  it('leaves nothing behind when the spec cannot be built', () => {
    const { create, stage } = rig();
    for (const [spec, says] of [
      [{ kind: 'molecule', formula: 'CH5' }, 'at most 4 bonds'],
      [{ kind: 'atom', element: 'Zz' }, 'no element'],
      [{ kind: 'surface', fn: 'foo(x)' }, '"foo"'],
      [{ kind: 'surface', fn: 'sqrt(-1 - x^2)' }, 'no value'],
      [{ kind: 'solid', shape: 'teapot' }, 'teapot'],
      [{ kind: 'physics', demo: 'toString' }, 'toString'],
      [{ kind: 'scene', parts: [] }, 'at least one part'],
      [{ kind: 'orbits', center: { name: 'Sun' }, bodies: [] }, 'at least one body'],
      [{ kind: 'hologram' }, 'that kind of model'],
    ] as unknown as [ModelSpec, string][]) expect(() => create(canvas(), spec, still)).toThrow(says);
    expect(stage.live).toBe(false);
  });
});

describe('geometry', () => {
  it.each([['cube', 8, 12, 6, 8], ['tetrahedron', 4, 6, 4, 8 / (6 * Math.SQRT2)], ['octahedron', 6, 12, 8, (Math.SQRT2 / 3) * 8], ['dodecahedron', 20, 30, 12, ((15 + 7 * Math.sqrt(5)) / 4) * 8], ['icosahedron', 12, 30, 20, ((5 * (3 + Math.sqrt(5))) / 12) * 8]])('%s', (shape, v, e, f, volume) => {
    const p = polyhedron(corners(shape, 4, [2, 2, 2]));
    expect([p.points.length, p.edges.length, p.faces.length]).toEqual([v, e, f]);
    expect(p.volume).toBeCloseTo(volume, 6);
    for (const [a, b] of p.edges) expect(p.points[a]!.distanceTo(p.points[b]!)).toBeCloseTo(2, 6);
  });

  it('counts a hexagonal prism and a pentagonal pyramid', () => {
    const prism = polyhedron(corners('prism', 6, [1, 2, 1])), pyramid = polyhedron(corners('pyramid', 5, [1, 2, 1]));
    expect([prism.points.length, prism.edges.length, prism.faces.length]).toEqual([12, 18, 8]);
    expect([pyramid.points.length, pyramid.edges.length, pyramid.faces.length]).toEqual([6, 10, 6]);
  });

  it('winds DNA to the right with opposite strands', () => {
    const built = build(new Kit(false), { kind: 'helix', pairs: 12 });
    // Going up a right-handed helix, the turn about the upward axis is counterclockwise.
    const bases = built.parts.filter((p) => p.id.startsWith('pair ')).map((p) => p.anchor.getWorldPosition(new Vector3()));
    const turn = (p: Vector3) => Math.atan2(p.x, p.z);
    const step = turn(bases[4]!) - turn(bases[3]!);
    expect(bases[4]!.y).toBeGreaterThan(bases[3]!.y);
    expect(Math.atan2(Math.sin(step), Math.cos(step))).toBeCloseTo((2 * Math.PI) / 10.5, 3);
  });
});

describe('atoms', () => {
  it('names ions as chemists do', () => {
    const says = (element: string, charge: number) => build(new Kit(false), { kind: 'atom', element, charge }).summary;
    expect(says('Cl', -1)).toMatch(/^Chloride ion, Cl -: 17 protons, 18 electrons in shells of 2, 8, 8/);
    expect(says('Na', 1)).toMatch(/^Sodium ion, Na \+: 11 protons, 10 electrons in shells of 2, 8;/);
  });
});

describe('physics', () => {
  it('times a pendulum', () => {
    expect(pendulumPeriod(1, 1, 9.8)).toBeCloseTo(2 * Math.PI * Math.sqrt(1 / 9.8), 3);
    // The exact period at 90 degrees is 1.18034 times the small-swing one.
    expect(pendulumPeriod(1, 90, 9.8) / (2 * Math.PI * Math.sqrt(1 / 9.8))).toBeCloseTo(1.18034, 5);
    const swing = pendulumSwing(2, 60, 9.8);
    expect(swing[swing.length / 2]!.angle).toBeCloseTo(-Math.PI / 3, 4);
    expect(Math.max(...swing.map((s) => Math.abs(s.rate)))).toBeCloseTo(Math.sqrt((2 * 9.8 * (1 - Math.cos(Math.PI / 3))) / 2), 3);
  });

  it('lands a throw', () => {
    const t = throwOf(10, 45, 9.8);
    expect(t.range).toBeCloseTo(100 / 9.8, 6);
    expect(t.top).toBeCloseTo(50 / 19.6, 6);
    expect(throwOf(5, 0, 9.8, 4.9)).toMatchObject({ time: expect.closeTo(1, 6), range: expect.closeTo(5, 6) });
  });

  it('keeps momentum in a collision, and energy when it is elastic', () => {
    for (const bounce of [0, 0.5, 1]) {
      const [u1, u2] = collide(1, 4, 3, -1, bounce);
      expect(u1 + 3 * u2).toBeCloseTo(1, 9);
      expect(u2 - u1).toBeCloseTo(bounce * 5, 9);
    }
    const [u1, u2] = collide(2, 3, 2, 0, 1);
    expect([u1, u2]).toEqual([0, 3]);
  });
});

describe('colors', () => {
  it('match the tokens', async () => {
    // Read from disk, as Vitest empties imported stylesheets; by a name in a variable, as the page's types leave Node out.
    const name = 'node:fs';
    const { readFileSync } = (await import(/* @vite-ignore */ name)) as { readFileSync(path: URL, as: string): string };
    const tokens = readFileSync(new URL('../../../../../packages/ui/src/tokens.css', import.meta.url), 'utf8');
    const [light, dark] = [tokens.slice(0, tokens.indexOf('@media')), tokens.slice(tokens.indexOf(':root[data-theme="dark"]'))];
    const token = (css: string, name: string) => parseInt(new RegExp(`--${name}: #([0-9a-f]{6})`).exec(css)![1]!, 16);
    for (const [name, paint] of Object.entries({ paper: PAPER, ink: INK, 'ink-muted': MUTED, 'ink-faint': FAINT, slate: BLUE, moss: GREEN, sepia: BROWN, ember: ORANGE, mark: YELLOW })) expect([token(light, name), token(dark, name)], name).toEqual([...paint]);
  });

  it('calm a neon color and keep a quiet one', () => {
    expect(paintOf('blue', INK)).not.toBe(INK);
    expect(paintOf('constructor', INK)).toBe(INK);
    expect(paintOf('#c8b89a', INK)[0]).toBe(0xc8b89a);
    const [neon] = paintOf('#00ff00', INK);
    expect(((neon >> 8) & 255) - (neon >> 16)).toBeLessThan(140);
  });
});
