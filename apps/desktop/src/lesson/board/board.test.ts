import { describe, expect, it } from 'vitest';
import { GLYPHS } from './hand-glyphs';
import { molecule } from '../models/chem';
import { buildLewis, buildShapes, buildWrite, fillItems, sketchFrame, sketchRoom } from './build';
import { layoutDiagram, type DiagramNode } from './diagram';
import { Flow } from './flow';
import { arrowHead, box, bounds, handLine, overlaps, pad, random, ring, type Box } from './geometry';
import { findWords, handwrite, isRun, plain, readable, spoken, writes } from './hand';
import { layoutLewis } from './lewis';
import { liftMs, strokeMs, timing } from './pen';
import { layoutPlot, niceTicks, tickText } from './plot';
import { Room, route } from './room';
import { resolveTarget, type Targetable } from './targets';

describe('handwriting', () => {
  it('writes all of printable ASCII, Greek, signs and accented letters', () => {
    for (let c = 33; c < 127; c++) expect(writes(String.fromCharCode(c)), String.fromCharCode(c)).toBe(true);
    for (const ch of 'αβγδεζηθικλμνξπρστυφχψωΓΔΘΛΞΠΣΦΨΩ→←↑↓↔⇌±−×÷°·≤≥≠≈√∞éèêëñüöåçčšžőůĩÀÉÎÕÜßæø') expect(writes(ch), ch).toBe(true);
    expect(writes('水')).toBe(false);
    for (const [ch, strokes] of Object.entries(GLYPHS)) expect(strokes, ch).toMatch(/^(-?[\d.]+,-?[\d.]+!?)([ |]+-?[\d.]+,-?[\d.]+!?)*$/);
  });

  it('is the same every time, and no two of one letter are quite alike', () => {
    expect(handwrite('nitrate', { cap: 22 })).toEqual(handwrite('nitrate', { cap: 22 }));
    const strokes = handwrite('oo', { cap: 22 }).ink.map((i) => (isRun(i) ? [] : i.line));
    const shape = (l: number[]) => l.map((v, i) => Math.round((v - l[i % 2]!) * 100));
    expect(shape(strokes[0]!)).not.toEqual(shape(strokes[1]!));
  });

  it('puts subscripts below and superscripts above, one over the other', () => {
    const [word] = handwrite('SO_4^{2-}', { cap: 22 }).words;
    const at = (ch: string) => word!.chars.find((c) => c.ch === ch)!.box;
    expect(at('4').y).toBeGreaterThan(at('O').y + 8);
    expect(at('2').y + at('2').h).toBeLessThan(at('4').y + 1);
    expect(Math.abs(at('2').x - at('4').x)).toBeLessThan(4);
    expect(at('4').h).toBeLessThan(at('O').h * 0.75);
    expect(word!.text).toBe('SO42-');
  });

  it('reads the ways a model writes a charge', () => {
    for (const s of ['SO_4^{2-}', 'SO_4^2-', 'SO₄²⁻']) expect(plain(s)).toBe('SO42-');
    expect(readable('SO_4^2-')).toBe('SO₄²⁻');
    expect(spoken('Sulfate is SO_4^{2-}, and NH_4^+.')).toBe('Sulfate is SO 4 2 minus, and NH 4 plus.');
    expect(plain('a_')).toBe('a_');
  });

  it('wraps inside its width and breaks a word that is too long', () => {
    const t = handwrite('A polyatomic ion is a group of atoms that share one charge', { cap: 22, maxWidth: 260 });
    expect(t.lines).toBeGreaterThan(2);
    for (const w of t.words) expect(w.box.x + w.box.w).toBeLessThanOrEqual(262);
    expect(handwrite('x'.repeat(80), { cap: 22, maxWidth: 200 }).lines).toBeGreaterThan(3);
  });

  it('keeps letters apart', () => {
    for (const w of handwrite('Mill Toy AVATAR fjord illicit', { cap: 22 }).words) {
      for (let i = 1; i < w.chars.length; i++) expect(w.chars[i]!.box.x, `${w.text} ${i}`).toBeGreaterThan(w.chars[i - 1]!.box.x);
    }
  });

  it('shows a script it cannot write as system text, Arabic as one run in its own order', () => {
    const t = handwrite('水 means water, سلام عليكم', { cap: 22 });
    const runs = t.ink.filter(isRun);
    expect(runs.map((r) => r.text)).toEqual(['水', 'سلام عليكم']);
    expect(runs[1]!.rtl).toBe(true);
  });

  it('keeps a wide gap that was typed', () => {
    const gap = (s: string) => {
      const [a, b] = handwrite(s, { cap: 22 }).words;
      return b!.box.x - a!.box.x - a!.box.w;
    };
    expect(gap('total   partial')).toBeGreaterThan(gap('total partial') * 2);
  });
});

describe('the pen', () => {
  it('spends more time in bends than on straights', () => {
    const corner = timing([0, 0, 10, 0, 20, 0, 20, 10]);
    expect(corner.at(-1)).toBe(1);
    expect(corner[3]! - corner[2]!).toBeGreaterThan(corner[2]! - corner[1]!);
  });

  it('lifts quickly inside a word and glides across the board', () => {
    expect(liftMs(8)).toBeLessThan(25);
    expect(liftMs(600)).toBeGreaterThan(150);
    expect(strokeMs([0, 0, 4000, 0])).toBeLessThanOrEqual(1100);
  });

  it('ends lines and arrows exactly where they were asked to', () => {
    const rand = random(4);
    const l = handLine({ x: 3, y: 5 }, { x: 203, y: 95 }, rand);
    expect([l[0], l[1], l.at(-2), l.at(-1)]).toEqual([3, 5, 203, 95]);
    const head = arrowHead(l, 10, rand);
    expect(head.some((v, i) => i % 2 === 0 && v === 203 && head[i + 1] === 95)).toBe(true);
  });
});

describe('rings', () => {
  it('go round every corner of a line of words', () => {
    for (const b of [box(0, 0, 400, 22), box(0, 0, 430, 52), box(0, 0, 90, 20)]) {
      const r = ring(b, random(1));
      for (const [x, y] of [[0, 0], [b.w, 0], [b.w, b.h], [0, b.h]] as const) {
        // Inside the drawn ring: some of it lies beyond the corner in its own direction.
        const outside = r.line.some((v, i) => i % 2 === 0 && Math.sign(v - b.w / 2) === Math.sign(x - b.w / 2) && Math.abs(v - x) < 14 && Math.sign(r.line[i + 1]! - b.h / 2) === Math.sign(y - b.h / 2) && Math.abs(r.line[i + 1]! - b.h / 2) >= b.h / 2 - 1);
        expect(outside, `${b.w}x${b.h} ${x},${y}`).toBe(true);
      }
    }
  });
});

describe('places on the board', () => {
  it('sets a piece beside the last when it fits and below when it does not', () => {
    const f = new Flow(900);
    const a = f.add(430, 300, undefined);
    const b = f.add(200, 40, 'right');
    expect(b.x).toBeGreaterThan(a.x + a.w);
    expect(b.y).toBeLessThan(a.y + a.h);
    // A short piece goes under the one beside a tall piece.
    const c = f.add(200, 40, 'right');
    expect([c.x, c.y > b.y + b.h]).toEqual([b.x, true]);
    const d = f.add(700, 40, 'right');
    expect(d.x).toBe(0);
    expect(d.y).toBeGreaterThan(a.y + a.h);
    expect(new Flow(500).add(430, 300, 'right').x).toBe(0);
  });

  it('starts later pieces below a note', () => {
    const f = new Flow(900);
    f.add(300, 50, undefined);
    f.keep(box(320, 40, 100, 60));
    expect(f.add(300, 50, undefined).y).toBeGreaterThanOrEqual(100);
  });

  it('gives an erased last piece’s place to the next one', () => {
    const f = new Flow(900);
    f.add(300, 50, undefined);
    const b = f.add(300, 50, undefined);
    const note = box(320, b.y, 80, 90);
    f.keep(note);
    f.forget([note]);
    f.free(b);
    expect(f.add(300, 50, undefined).y).toBe(b.y);
  });

  it('puts a note where there is room', () => {
    const room = new Room(900);
    const target = box(300, 200, 40, 20);
    room.solid(target);
    room.solid(box(345, 150, 300, 120));
    const at = room.near(target, 100, 20);
    expect(room.cost(at)).toBe(0);
    expect(overlaps(at, target)).toBe(false);
  });

  it('ends an arrow just clear of the nearest side of its target', () => {
    const room = new Room(900);
    const [from, frame, to] = [box(480, 60, 60, 24), box(0, 0, 430, 330), box(10, 380, 160, 150)];
    room.solid(from);
    room.veil(frame);
    room.solid(to);
    const line = route(from, to, room);
    const [x, y] = [line.at(-2)!, line.at(-1)!];
    const gap = Math.hypot(Math.max(to.x - x, 0, x - to.x - to.w), Math.max(to.y - y, 0, y - to.y - to.h));
    expect(gap).toBeGreaterThan(4);
    expect(gap).toBeLessThan(12);
    // It never enters the target or the model on its way.
    expect(line.some((v, i) => i % 2 === 0 && [to, frame].some((b) => v > b.x && v < b.x + b.w && line[i + 1]! > b.y && line[i + 1]! < b.y + b.h))).toBe(false);
  });

  it('leads an arrow round words instead of across them', () => {
    const room = new Room(900);
    const [a, b, between] = [box(100, 0, 100, 30), box(100, 300, 100, 30), box(60, 140, 180, 30)];
    for (const x of [a, b, between]) room.solid(x);
    const line = route(a, b, room);
    const crosses = line.some((v, i) => i % 2 === 0 && v > between.x && v < between.x + between.w && line[i + 1]! > between.y && line[i + 1]! < between.y + between.h);
    expect(crosses).toBe(false);
  });
});

describe('targets', () => {
  const text = handwrite('NO_3^- nitrate has one charge', { cap: 22, maxWidth: 190 });
  const pieces: Record<string, Targetable> = {
    w1: { id: 'w1', box: box(0, 0, text.w, text.h), part: () => null, words: (w) => findWords(text, w) },
    m1: { id: 'm1', box: box(0, 100, 400, 300), part: (n) => (n === 'N' ? { box: box(200, 200, 20, 20), round: true } : null), words: () => null },
    'a.b': { id: 'a.b', box: box(0, 500, 10, 10), part: () => null, words: () => null },
  };
  const look = (on: unknown) => resolveTarget(on, (id) => pieces[id]);

  it('finds a piece, a part, and words', () => {
    expect(look('m1')).toMatchObject({ piece: 'm1', part: null, box: pieces.m1!.box });
    expect(look('m1.N')).toMatchObject({ part: 'N', round: true });
    expect(look('w1:nitrate')!.box).toEqual(text.words[1]!.box);
    expect(look('w1:NO3')!.box.w).toBeLessThan(text.words[0]!.box.w + 0.01);
    expect(look('w1.nitrate')!.part).toBe('nitrate');
    expect(look('a.b')!.piece).toBe('a.b');
  });

  it('gives one box a line for words that wrap', () => {
    const t = look('w1:nitrate has one')!;
    expect(t.lines.length).toBeGreaterThan(1);
  });

  it('falls back to the whole piece, and skips what does not exist', () => {
    expect(look('m1.Xe')).toMatchObject({ piece: 'm1', part: null });
    // One letter never matches inside a word.
    expect(look('w1.r')!.part).toBeNull();
    for (const bad of ['zz', 'zz.N', '', 7, null]) expect(look(bad)).toBeNull();
  });
});

describe('diagrams', () => {
  const node = (id: string, w = 110, h = 44): DiagramNode => ({ id, w, h });
  const clear = (boxes: Box[]) => boxes.every((a, i) => boxes.every((b, j) => j <= i || !overlaps(pad(a, 4), b)));

  it('never overlaps boxes or labels, in either direction', () => {
    const nodes = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'].map((id, i) => node(id, 80 + i * 9));
    const label = { w: 70, h: 14 };
    const edges = [['a', 'b'], ['a', 'c'], ['b', 'd'], ['c', 'd'], ['a', 'd'], ['d', 'e'], ['e', 'f'], ['d', 'f'], ['g', 'h'], ['f', 'a']].map(([from, to]) => ({ from: from!, to: to!, label }));
    for (const dir of ['right', 'down'] as const) {
      for (const width of [900, 500]) {
        const l = layoutDiagram(nodes, edges, dir, width);
        expect(l.nodes.size).toBe(8);
        expect(clear([...l.nodes.values()]), `${dir} ${width}`).toBe(true);
        for (const b of l.nodes.values()) expect(b.x >= -0.01 && b.y >= -0.01).toBe(true);
      }
    }
  });

  it('runs along the arrows, level when one follows another', () => {
    const l = layoutDiagram([node('a'), node('b', 140, 70), node('c')], [{ from: 'a', to: 'b' }, { from: 'b', to: 'c' }], 'right', 900);
    const mid = (id: string) => l.nodes.get(id)!.y + l.nodes.get(id)!.h / 2;
    expect(l.nodes.get('a')!.x).toBeLessThan(l.nodes.get('b')!.x);
    expect(mid('a')).toBeCloseTo(mid('b'));
    expect(mid('b')).toBeCloseTo(mid('c'));
  });

  it('turns downward when it is too wide, and draws a cycle as a ring', () => {
    const chain = ['a', 'b', 'c', 'd', 'e'];
    const edges = chain.slice(1).map((to, i) => ({ from: chain[i]!, to }));
    expect(layoutDiagram(chain.map((c) => node(c)), edges, 'right', 480).w).toBeLessThanOrEqual(480);
    const ring = layoutDiagram(chain.slice(0, 4).map((c) => node(c)), [...edges.slice(0, 3), { from: 'd', to: 'a' }], 'right', 900);
    expect(new Set([...ring.nodes.values()].map((b) => Math.round(b.y))).size).toBe(3);
    expect(clear([...ring.nodes.values()])).toBe(true);
  });

  it('survives arrows to nowhere and to themselves', () => {
    expect(layoutDiagram([node('a')], [{ from: 'a', to: 'zz' }, { from: 'a', to: 'a' }], 'right', 900).edges).toEqual([]);
    expect(layoutDiagram([], [], 'right', 900).nodes.size).toBe(0);
  });
});

describe('sketches', () => {
  const op = { op: 'sketch', id: 's', w: 100, h: 60 } as const;

  it('grows its frame for shapes drawn outside it', () => {
    const f = sketchFrame(op, 600, [{ t: 'rect', at: [-20, 40], size: [30, 40] }]);
    expect(f.x).toBeLessThan(-19);
    expect(f.w).toBeLessThanOrEqual(600.01);
    const { parts } = buildShapes([{ t: 'rect', id: 'r', at: [-20, 40], size: [30, 40] }], f, 1);
    expect(parts[0]!.box.x).toBeGreaterThanOrEqual(0);
    // One wild number does not shrink the rest to a dot.
    expect(sketchFrame(op, 600, [{ t: 'line', p: [0, 0, 1e6, 5] }]).scale).toBe(6);
  });

  it('moves a label off the one it would cover', () => {
    const taken = sketchRoom();
    const { parts } = buildShapes([{ t: 'text', at: [50, 30], text: 'b = 3' }, { t: 'text', at: [48, 30], text: '9' }], sketchFrame(op, 600), 1, taken);
    expect(overlaps(parts[0]!.box, parts[1]!.box)).toBe(false);
  });

  it('skips what a model got wrong', () => {
    const bad = [null, 4, { t: 'line' }, { t: 'line', p: [1] }, { t: 'poly', p: ['a', 'b'] }, { t: 'text', at: [1, 1] }, { t: 'hexagon' }, { t: 'circle', at: null, r: 'x' }];
    expect(() => buildShapes(bad, sketchFrame(op, 600), 1)).not.toThrow();
    expect(fillItems([], 'blue', random(1), 'g')).toEqual([]);
    expect(buildWrite({ op: 'write', text: 'x', color: 'nope' as never }, 600).items[0]).toMatchObject({ color: 'var(--ink)' });
  });
});

describe('plots', () => {
  it('uses round steps', () => {
    expect(niceTicks(0, 10, 5)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceTicks(-0.3, 0.3, 6)).toContain(0.1);
    expect(tickText(-2)).toBe('−2');
    expect(tickText(1500000)).toBe('1.5×10^{6}');
  });

  it('breaks a curve at a jump instead of drawing through it', () => {
    const l = layoutPlot({ fns: [(x) => 1 / x, Math.tan, () => NaN], x: [-3, 3], y: [-5, 5], points: [], w: 400, h: 260 });
    expect(l.curves[0]!.length).toBe(2);
    expect(l.curves[2]).toEqual([]);
    for (const line of l.curves.flat()) expect(bounds(line).h).toBeLessThanOrEqual(260);
  });

  it('fits its range to the curves', () => {
    const l = layoutPlot({ fns: [(x) => x * x], x: [-3, 3], y: undefined, points: [], w: 400, h: 260 });
    expect(l.y[0]).toBeLessThanOrEqual(0);
    expect(l.y[1]).toBeGreaterThan(9);
  });
});

describe('Lewis structures', () => {
  const atom = (element: string, lonePairs: number) => ({ id: element, element, lonePairs, formalCharge: 0, at: [0, 0, 0] as [number, number, number] });
  const bond = (a: number, b: number) => ({ a, b, order: 1, resonant: false });
  const apart = (at: { x: number; y: number }[]) => Math.min(...at.flatMap((p, i) => at.slice(i + 1).map((q) => Math.hypot(p.x - q.x, p.y - q.y))));

  it('draws four groups as a cross and three as a star', () => {
    const sulfate = layoutLewis({ atoms: [atom('S', 0), ...Array.from({ length: 4 }, () => atom('O', 3))], bonds: [1, 2, 3, 4].map((i) => bond(0, i)) });
    expect(sulfate.w).toBeCloseTo(2);
    expect(sulfate.h).toBeCloseTo(2);
    expect(sulfate.pairs[1]).toHaveLength(3);
    const nitrate = layoutLewis({ atoms: [atom('N', 0), atom('O', 2), atom('O', 3), atom('O', 3)], bonds: [1, 2, 3].map((i) => bond(0, i)) });
    expect(apart(nitrate.at)).toBeGreaterThan(0.95);
  });

  it('keeps atoms apart in a chain and in a ring', () => {
    // Ethanol: C C O and six hydrogens.
    const ethanol = layoutLewis({ atoms: [atom('C', 0), atom('C', 0), atom('O', 2), ...Array.from({ length: 6 }, () => atom('H', 0))], bonds: [[0, 1], [1, 2], [0, 3], [0, 4], [0, 5], [1, 6], [1, 7], [2, 8]].map(([a, b]) => bond(a!, b!)) });
    expect(apart(ethanol.at)).toBeGreaterThan(0.7);
    expect(new Set(ethanol.order).size).toBe(9);
    const benzene = layoutLewis({ atoms: [...Array.from({ length: 6 }, () => atom('C', 0)), ...Array.from({ length: 6 }, () => atom('H', 0))], bonds: Array.from({ length: 6 }, (_, i) => [bond(i, (i + 1) % 6), bond(i, i + 6)]).flat() });
    expect(apart(benzene.at)).toBeGreaterThan(0.95);
  });

  it('draws one true structure: whole bonds that match the lone pairs, and says when others are possible', () => {
    const electrons: [string, number, number, boolean][] = [['NO3', -1, 24, true], ['SO4', -2, 32, true], ['CO3', -2, 24, true], ['NO2', -1, 18, true], ['O3', 0, 18, true], ['NH4', 1, 8, false], ['C6H6', 0, 30, true]];
    for (const [formula, charge, count, resonance] of electrons) {
      const m = molecule({ formula, charge });
      const built = buildLewis(m, '', 900);
      const lines = new Set(built.items.flatMap((i) => (i.kind === 'ink' && i.group?.startsWith('b') && i.group !== 'bracket' ? [i] : []))).size;
      // A lone pair is two dots: strokes as short as a touch of the pen.
      const dots = built.items.filter((i) => i.kind === 'ink' && i.line.length === 4 && i.width === 4.4).length;
      expect(lines * 2 + dots, formula).toBe(count);
      expect(built.items.some((i) => i.kind === 'ink' && i.group === 'resonance'), formula).toBe(resonance);
      expect(built.parts.some((p) => p.names.includes('charge')), formula).toBe(charge !== 0);
    }
  });

  it('points lone pairs away from bonds', () => {
    const water = layoutLewis({ atoms: [atom('O', 2), atom('H', 0), atom('H', 0)], bonds: [bond(0, 1), bond(0, 2)] });
    for (const a of water.pairs[0]!) expect(Math.abs(Math.sin(a))).toBeGreaterThan(0.9);
  });
});
