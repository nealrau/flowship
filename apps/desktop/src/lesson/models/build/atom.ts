/* The shell model of an atom: a nucleus, a ring for each shell, and the outer shell set apart in orange. */
import { Group, SphereGeometry, Vector3 } from 'three';
import type { ModelSpec } from '../../ops';
import { atomicNumber, cap, chargeText, elementName, findElement, shells } from '../elements';
import type { Kit } from '../kit';
import { BLUE, INK, MUTED, ORANGE, elementPaint } from '../paint';
import type { Built, Part, Step, Tag } from '../view';
import { circle, fade, grow, scatter } from './common';

const ORDINAL = ['first', 'second', 'third', 'fourth', 'fifth', 'sixth', 'seventh', 'eighth'];

/** Negative ions have names of their own. */
const NEGATIVE: Record<string, string> = { H: 'hydride', C: 'carbide', N: 'nitride', O: 'oxide', F: 'fluoride', P: 'phosphide', S: 'sulfide', Cl: 'chloride', Se: 'selenide', Br: 'bromide', Te: 'telluride', I: 'iodide' };

export function buildAtom(kit: Kit, spec: Extract<ModelSpec, { kind: 'atom' }>): Built {
  const symbol = findElement(String(spec.element ?? '').replace(/[^A-Za-z]/g, ''));
  if (!symbol) throw new Error(`There is no element "${String(spec.element ?? '')}".`);
  const charge = Math.round(Number(spec.charge) || 0);
  const counts = shells(symbol, charge);
  const z = atomicNumber(symbol);
  const root = new Group();
  const parts: Part[] = [];
  const steps: Step[] = [];
  const tags: Tag[] = [];

  const paint = elementPaint(symbol);
  const core = new Group();
  const ink = kit.solid(paint), edge = kit.outline();
  edge.userData.width = 1.1;
  const ball = kit.mesh(kit.ball(), ink, edge);
  const letter = kit.letter(symbol, kit.on(paint), symbol.length > 1 ? 1.35 : 1.6, 1.02);
  core.add(ball, letter);
  const size = 0.46;
  ball.scale.setScalar(size);
  letter.scale.setScalar(size);
  root.add(core);
  steps.push(grow(core, 0));
  parts.push({ id: 'nucleus', label: 'Nucleus', names: ['protons', 'proton', 'neutrons', symbol, elementName(symbol)], anchor: core, radius: size, inks: [ink, edge, letter.material] });

  const small = kit.shape('electron', () => new SphereGeometry(1, 18, 12));
  const step = counts.length > 5 ? 0.42 : 0.56;
  const radius = (n: number) => 1.02 + step * n;
  const spins: { group: Group; speed: number }[] = [];
  counts.forEach((count, n) => {
    if (!count) return;
    const outer = n === counts.length - 1;
    const r = radius(n);
    const ring = kit.line(outer ? ORANGE : MUTED, outer ? 2 : 1.2, { opacity: outer ? 0.95 : 0.6 });
    root.add(kit.lines(circle(r), ring, true));
    const group = new Group();
    const dot = counts.length > 5 ? 0.085 : 0.11;
    const at = Array.from({ length: count }, (_, i) => {
      const a = (i / count) * 2 * Math.PI + n * 0.7;
      return new Vector3(r * Math.cos(a), 0, r * Math.sin(a));
    });
    const skin = kit.solid(outer ? ORANGE : BLUE), line = kit.outline(0.9);
    line.userData.width = 0.9;
    group.add(kit.mesh(kit.keep(scatter(small, at, dot)), skin, line));
    root.add(group);
    spins.push({ group, speed: 0.75 / (n + 1) ** 0.7 });
    const when = 0.2 + (0.65 * (n + 1)) / counts.length;
    steps.push(fade(ring, when - 0.1), grow(group, when));
    const inks = [ring, skin, line];
    const names = [`${ORDINAL[n]} shell`, `shell ${n + 1}`, 'shell', 'shells', 'electrons', ...(n === 0 ? ['inner shell', 'innermost shell'] : outer ? [] : ['inner shell', 'inner shells']), ...(outer ? ['valence', 'valence shell', 'outer shell', 'outermost shell', 'valence electrons', 'outer electrons'] : [])];
    parts.push({ id: `shell ${n + 1}`, label: `${cap(ORDINAL[n]!)} shell, ${count} electron${count > 1 ? 's' : ''}`, names, anchor: root, radius: r, inks });
    const one = new Group();
    one.position.copy(at[0]!);
    group.add(one);
    parts.push({ id: `electron in shell ${n + 1}`, label: 'Electron', names: ['electron', 'an electron', ...(outer ? ['valence electron', 'outer electron'] : [])], anchor: one, radius: dot * 1.6, inks, quiet: true });
    // The count sits just outside its ring, clear of the electrons going by.
    const a = -2.45;
    tags.push({ text: String(count), anchor: root, offset: new Vector3(Math.cos(a), 0, Math.sin(a)).multiplyScalar(r + step * 0.45), radius: 0, side: 'at', small: true, part: `shell ${n + 1}`, step: when });
  });

  const edgeOf = counts.length ? radius(counts.length - 1) + 0.15 : 0.8;
  const electrons = counts.reduce((a, b) => a + b, 0);
  const last = counts[counts.length - 1] ?? 0;
  const name = cap((charge < 0 && NEGATIVE[symbol]) || elementName(symbol));
  const summary = `${name}${charge ? ` ion, ${symbol} ${chargeText(charge)}` : `, ${symbol}`}: ${z} proton${z > 1 ? 's' : ''}, ${electrons ? `${electrons} electron${electrons > 1 ? 's' : ''} in shells of ${counts.join(', ')}; ${last} in the outer shell` : 'no electrons left'} (a simplified shell model)`;
  const rim = circle(edgeOf, 12).map((p) => {
    const g = new Group();
    g.position.copy(p);
    root.add(g);
    return { object: g, radius: 0.05 };
  });
  return {
    root,
    parts,
    groups: counts.length ? [{ id: 'valence shell', label: 'Outer shell' }] : [],
    summary,
    frame: { kind: 'drum', r: edgeOf, h: 0.12 },
    turns: 'upright',
    pitch: 0.72,
    steps,
    tags,
    casters: [{ object: core, radius: size * 1.2 }],
    floor: -0.5,
    tick(t) {
      for (const s of spins) s.group.rotation.y = t * s.speed;
    },
    brackets: charge ? { text: chargeText(charge).replace('-', '\u2212'), around: rim } : undefined,
    pad: charge ? [34, 12] : [12, 12],
  };
}
