/*
 * Turns what Flow wrote (ops.ts) into pen strokes and named places, for the
 * pieces that are drawn by hand. Nothing here touches the page. Everything in
 * an op comes from a language model, so nothing in it is trusted to be there
 * or to be a number.
 */
import { INK_VAR, type Ink, type LessonOp, type SketchShape } from '../ops';
import type { Molecule } from '../models/types';
import { layoutDiagram } from './diagram';
import { arrowHead, bounds, box, corners, handBox, handEllipse, handLine, handPoly, hatch, lengthOf, pad, random, scribble, seedOf, shift, smooth, toPoints, union, type Box, type Line, type Pt } from './geometry';
import { handwrite, plain, type HandText } from './hand';
import { layoutLewis } from './lewis';
import { layoutPlot } from './plot';
import { writeItems, type Item } from './pen';
import { Room } from './room';

export interface Part {
  /** What it may be called: "N", "N1". */
  names: string[];
  box: Box;
  round?: boolean;
}

/** A drawn piece, from (0, 0). */
export interface Built {
  w: number;
  h: number;
  items: Item[];
  parts: Part[];
  /** Handwriting whose words can be pointed at, and where it starts. */
  texts: { text: HandText; x: number; y: number }[];
  /** For screen readers. */
  alt: string;
}

/** Capital heights, in pixels. */
export const CAPS = { title: 40, heading: 30, text: 22, note: 16, label: 15 };
export const PEN = { title: 3, heading: 2.6, text: 2.2, note: 1.9, shape: 2.2, thin: 1.6 };

const MUTED = 'var(--ink-muted)';

export const num = (v: unknown, or: number): number => (typeof v === 'number' && Number.isFinite(v) ? v : or);
export const str = (v: unknown): string => (typeof v === 'string' ? v.trim() : typeof v === 'number' ? String(v) : '');
export const inkOf = (c: unknown, or: Ink = 'ink'): string => INK_VAR[typeof c === 'string' && Object.hasOwn(INK_VAR, c) ? (c as Ink) : or];
/** Yellow is too pale for a line of ink, so writing in yellow is orange. */
const lineInk = (c: unknown, or: Ink = 'ink'): string => inkOf(c === 'yellow' ? 'orange' : c, or);
const numbers = (v: unknown): number[] => (Array.isArray(v) ? v.filter((n): n is number => typeof n === 'number' && Number.isFinite(n)) : []);

type Op<K extends LessonOp['op']> = Extract<LessonOp, { op: K }>;

/* ----------------------------------------------------------------- writing */

export function buildWrite(op: Op<'write'>, room: number): Built {
  const as = op.as === 'heading' || op.as === 'note' ? op.as : 'text';
  const cap = CAPS[as];
  const text = handwrite(str(op.text), { cap, maxWidth: Math.min(room, as === 'heading' ? 900 : 640) });
  const color = op.color ? lineInk(op.color) : as === 'note' ? MUTED : inkOf('ink');
  return { w: text.w, h: text.h, items: writeItems(text, color, PEN[as], 0, 0, 'w', as === 'heading' ? 1.5 : 1.15), parts: [], texts: [{ text, x: 0, y: 0 }], alt: plain(str(op.text)) };
}

/** A small line of handwriting under a drawing, centred on it. */
export function captionItems(caption: unknown, width: number, y: number): { items: Item[]; h: number; text: HandText; x: number } | null {
  const said = str(caption);
  if (!said) return null;
  const text = handwrite(said, { cap: CAPS.note, maxWidth: Math.max(width, 160), align: 'center' });
  const x = Math.max(0, (width - text.w) / 2);
  return { items: writeItems(text, MUTED, PEN.note, x, y, 'caption', 1.4), h: text.h, text, x };
}

/* ---------------------------------------------------------------- sketches */

export interface SketchFrame {
  w: number;
  h: number;
  /** Pixels a unit, and the unit at the top left corner. */
  scale: number;
  x: number;
  y: number;
}

export function sketchFrame(op: Op<'sketch'>, room: number, shapes: readonly unknown[] = []): SketchFrame {
  const seen = extent(op, shapes);
  const scale = Math.min(Math.min(room, 600) / seen.w, 400 / seen.h);
  return { w: seen.w * scale, h: seen.h * scale, scale, x: seen.x, y: seen.y };
}

/** The sketch's own space, grown to take in shapes that stick out of it. */
function extent(op: Op<'sketch'>, shapes: readonly unknown[]): Box {
  const w = Math.max(1, num(op.w, 100));
  const h = Math.max(1, num(op.h, 60));
  const own = box(0, 0, w, h);
  const edge = Math.max(w, h) * 0.015;
  const out = [own];
  for (const s of shapes as SketchShape[]) {
    if (!s || typeof s !== 'object') continue;
    let b: Box | null = null;
    if ('p' in s) {
      const p = numbers(s.p);
      b = p.length >= 2 ? bounds(p.slice(0, p.length - (p.length % 2))) : null;
    } else {
      const [x, y] = [num(numbers(s.at)[0], 0), num(numbers(s.at)[1], 0)];
      if (s.t === 'circle') b = pad(box(x, y, 0, 0), num(s.r, 5));
      else if (s.t === 'ellipse') b = pad(box(x, y, 0, 0), num(numbers(s.r)[0], 5), num(numbers(s.r)[1], 5));
      else if (s.t === 'rect') b = box(x, y, num(numbers(s.size)[0], 0), num(numbers(s.size)[1], 0));
    }
    // One stray number must not shrink everything else to a dot.
    if (b && b.w <= w * 3 && b.h <= h * 3 && (b.x < 0 || b.y < 0 || b.x + b.w > w || b.y + b.h > h)) out.push(pad(b, edge));
  }
  const all = union(out);
  return all.w > w * 2.5 || all.h > h * 2.5 ? own : all;
}

/** A fill: yellow and colors as a soft marker wash, ink as hatching. */
export function fillItems(outline: Pt[], fill: unknown, rand: () => number, group: string): Item[] {
  if (!fill || outline.length < 3) return [];
  const around = bounds(outline.flatMap((p) => [p.x, p.y]));
  if (around.w < 2 || around.h < 2) return [];
  const size = Math.min(around.w, around.h);
  if (fill === 'ink') {
    const gap = Math.max(3.2, Math.min(7, size / 7));
    return hatch(outline, gap, rand).map((line) => ({ kind: 'ink', line, color: inkOf('ink'), width: 1.5, opacity: 0.8, group: `${group}:fill`, speed: 3.4 }));
  }
  const width = Math.max(4, Math.min(16, size / 4));
  const line = scribble(pad(around, width * 0.2 + around.h * 0.09, width * 0.2), width * 0.72, rand, 0.18);
  const within = outline.flatMap((p) => [p.x, p.y]);
  return [{ kind: 'ink', line, color: inkOf(fill, 'yellow'), width, opacity: fill === 'yellow' ? 'var(--lesson-wash)' : 0.24, group: `${group}:fill`, speed: Math.max(3, lengthOf(line) / 420), within, under: true, tool: 'highlighter' }];
}

/** Keeps a label off the labels before it, and off lines when a small step is enough. */
function clearSpot(b: Box, frame: SketchFrame, taken: Room): Box {
  const cost = (at: Box) => taken.cost(pad(at, 5, 2));
  const start = cost(b);
  if (start === 0) return b;
  let best = b;
  let bestCost = start * 5;
  for (const reach of [0.5, 0.9, 1.3, 1.8]) {
    for (const [ux, uy] of [[0, -1], [0, 1], [1, 0], [-1, 0], [0.8, -0.8], [-0.8, -0.8], [0.8, 0.8], [-0.8, 0.8]] as const) {
      const [dx, dy] = [ux * (b.w * 0.5 + b.h * 0.5) * reach, uy * b.h * reach];
      const to = shift(b, dx, dy);
      if (to.x < 0 || to.y < 0 || to.x + to.w > frame.w || to.y + to.h > frame.h) continue;
      const now = cost(to) * 5 + Math.hypot(dx, dy) * 1.1;
      if (now < bestCost) {
        bestCost = now;
        best = to;
      }
    }
  }
  return best;
}

/** What labels keep clear of in a sketch, filled as its shapes are built. */
export const sketchRoom = (): Room => new Room(1e6, 4);

/** Shapes in a sketch as strokes, in pixels. `seed` keeps each shape's wobble its own. */
export function buildShapes(shapes: unknown, frame: SketchFrame, seed: number, taken: Room = sketchRoom()): { items: Item[]; parts: Part[]; texts: Built['texts'] } {
  const items: Item[] = [];
  const parts: Part[] = [];
  const texts: Built['texts'] = [];
  const k = frame.scale;
  const px = (p: unknown): Pt => {
    const n = numbers(p);
    return { x: (num(n[0], 0) - frame.x) * k, y: (num(n[1], 0) - frame.y) * k };
  };
  (Array.isArray(shapes) ? shapes : []).forEach((shape: SketchShape, i) => {
    if (!shape || typeof shape !== 'object') return;
    const rand = random(seed + i * 977);
    const color = lineInk(shape.color);
    const width = Math.max(1.2, Math.min(7, num(shape.width, 1) <= 1 ? PEN.shape : 1.4 + num(shape.width, 1)));
    const group = `s${seed + i}`;
    const ink = (line: Line, speed = 2): Item => {
      taken.ink(line);
      return { kind: 'ink', line, color, width, group, speed };
    };
    const name = str(shape.id);
    const part = (b: Box, round = false) => parts.push({ names: name ? [name] : [], box: b, round });
    switch (shape.t) {
      case 'line':
      case 'arrow': {
        const p = toPoints(numbers(shape.p)).map((q) => ({ x: (q.x - frame.x) * k, y: (q.y - frame.y) * k }));
        if (p.length < 2) return;
        const line = p.length === 2 ? handLine(p[0]!, p[1]!, rand) : handPoly(p, false, rand);
        items.push(ink(line));
        if (shape.t === 'arrow') items.push(ink(arrowHead(line, Math.max(8, Math.min(14, lengthOf(line) * 0.22)), rand)));
        part(bounds(line));
        return;
      }
      case 'curve': {
        const p = toPoints(numbers(shape.p)).map((q) => ({ x: (q.x - frame.x) * k, y: (q.y - frame.y) * k }));
        if (p.length < 2) return;
        const line = smooth(p, 2.5);
        items.push(ink(line));
        part(bounds(line));
        return;
      }
      case 'poly': {
        const p = toPoints(numbers(shape.p)).map((q) => ({ x: (q.x - frame.x) * k, y: (q.y - frame.y) * k }));
        if (p.length < 2) return;
        const closed = shape.closed !== false && p.length > 2;
        const line = handPoly(p, closed, rand);
        items.push(ink(line), ...fillItems(p, closed && shape.fill, rand, group));
        part(bounds(line));
        return;
      }
      case 'circle':
      case 'ellipse': {
        const c = px(shape.at);
        const r = numbers(shape.r);
        const rx = Math.max(1, (shape.t === 'circle' ? num(shape.r, num(r[0], 5)) : num(r[0], num(shape.r, 5))) * k);
        const ry = Math.max(1, shape.t === 'circle' ? rx : num(r[1], num(r[0], 5)) * k);
        const line = handEllipse(c, rx, ry, rand);
        const round = Array.from({ length: 48 }, (_, j) => ({ x: c.x + rx * Math.cos((j / 48) * Math.PI * 2), y: c.y + ry * Math.sin((j / 48) * Math.PI * 2) }));
        items.push(ink(line), ...fillItems(round, shape.fill, rand, group));
        part(box(c.x - rx, c.y - ry, rx * 2, ry * 2), true);
        return;
      }
      case 'rect': {
        const a = px(shape.at);
        const size = numbers(shape.size);
        const s = { x: num(size[0], 0) * k, y: num(size[1], 0) * k };
        const b = box(Math.min(a.x, a.x + s.x), Math.min(a.y, a.y + s.y), Math.max(1, Math.abs(s.x)), Math.max(1, Math.abs(s.y)));
        items.push(ink(handPoly(corners(b), true, rand)), ...fillItems(corners(b), shape.fill, rand, group));
        part(b);
        return;
      }
      case 'text': {
        const said = str(shape.text);
        if (!said) return;
        const cap = Math.max(13, Math.min(30, shape.size === undefined ? CAPS.note : num(shape.size, 5) * k * 0.72));
        const text = handwrite(said, { cap, maxWidth: frame.w, align: 'center', seed: seed + i });
        const ink = union(text.words.map((w) => w.box));
        const c = px(shape.at);
        // Centred on its ink, and kept inside the sketch.
        const at = clearSpot(box(Math.max(0, Math.min(frame.w - ink.w, c.x - ink.w / 2)), Math.max(0, Math.min(frame.h - ink.h, c.y - ink.h / 2)), ink.w, ink.h), frame, taken);
        taken.solid(at);
        const [x, y] = [at.x - ink.x, at.y - ink.y];
        items.push(...writeItems(text, color, cap > 20 ? PEN.text : PEN.note, x, y, group, 1.3));
        texts.push({ text, x, y });
        part(at);
        return;
      }
    }
  });
  return { items, parts, texts };
}

/* ------------------------------------------------------------------- lewis */

/** "2−", "+", "3+". */
export const chargeText = (charge: number): string => (charge === 0 ? '' : `${Math.abs(charge) === 1 ? '' : Math.abs(charge)}${charge > 0 ? '+' : '−'}`);

export function buildLewis(molecule: Molecule, name: string, room: number): Built {
  const laid = layoutLewis(molecule);
  const rand = random(seedOf(molecule.formula + name));
  const charged = molecule.charge !== 0;
  const cap = 23;
  const step = Math.min(66, (Math.min(room, 620) - 110) / Math.max(1, laid.w));
  const edge = charged ? 46 : 30;
  const at = laid.at.map((p) => ({ x: p.x * step + edge, y: p.y * step + edge }));
  const w = laid.w * step + edge * 2;
  const h = laid.h * step + edge * 2;
  const items: Item[] = [];
  const parts: Part[] = [];
  const color = inkOf('ink');
  const letter = (i: number, group: string) => {
    const atom = molecule.atoms[i]!;
    const text = handwrite(atom.element, { cap, seed: seedOf(atom.id) });
    const ink = union(text.words.map((x) => x.box));
    const [x, y] = [at[i]!.x - ink.x - ink.w / 2, at[i]!.y - ink.y - ink.h / 2];
    items.push(...writeItems(text, color, PEN.heading, x, y, group));
    return { ...ink, x: ink.x + x, y: ink.y + y };
  };
  const seen = new Map<string, number>();
  laid.order.forEach((i) => {
    const atom = molecule.atoms[i]!;
    const group = `a${i}`;
    // The bond is drawn out to each atom, then the atom, then its lone pairs.
    molecule.bonds.forEach((bond, b) => {
      const other = bond.a === i ? bond.b : bond.b === i ? bond.a : -1;
      if (other < 0 || laid.order.indexOf(other) > laid.order.indexOf(i)) return;
      items.push(...bondItems(at[other]!, at[i]!, bond.order, rand, `b${b}`));
      const line = box(Math.min(at[other]!.x, at[i]!.x), Math.min(at[other]!.y, at[i]!.y), Math.abs(at[other]!.x - at[i]!.x), Math.abs(at[other]!.y - at[i]!.y));
      parts.push({ names: [`bond${b + 1}`, `${molecule.atoms[other]!.id}-${atom.id}`, `${atom.id}-${molecule.atoms[other]!.id}`], box: pad(line, 6) });
    });
    const ink = letter(i, group);
    const count = (seen.get(atom.element) ?? 0) + 1;
    seen.set(atom.element, count);
    parts.push({ names: [atom.id, `${atom.element}${count}`, atom.element], box: pad(ink, 3), round: true });
    for (const a of laid.pairs[i]!) {
      const out = { x: at[i]!.x + Math.cos(a) * 24, y: at[i]!.y + Math.sin(a) * 24 };
      for (const side of [-1, 1]) {
        const d = { x: out.x - Math.sin(a) * 4.6 * side, y: out.y + Math.cos(a) * 4.6 * side };
        items.push({ kind: 'ink', line: [d.x, d.y, d.x + 0.5, d.y + 0.4], color, width: 4.4, group, speed: 1 });
      }
    }
    if (laid.pairs[i]!.length) parts.push({ names: [`${atom.id} pair`, 'lone pair', 'lone pairs'], box: box(at[i]!.x + Math.cos(laid.pairs[i]![0]!) * 24 - 9, at[i]!.y + Math.sin(laid.pairs[i]![0]!) * 24 - 9, 18, 18), round: true });
  });
  let right = w;
  if (charged) {
    const b = box(8, 4, w - 16, h - 8);
    const arm = 11;
    items.push({ kind: 'ink', line: handPoly([{ x: b.x + arm, y: b.y }, { x: b.x, y: b.y }, { x: b.x, y: b.y + b.h }, { x: b.x + arm, y: b.y + b.h }], false, rand, 0.6), color, width: PEN.shape, group: 'bracket', speed: 2 });
    items.push({ kind: 'ink', line: handPoly([{ x: b.x + b.w - arm, y: b.y }, { x: b.x + b.w, y: b.y }, { x: b.x + b.w, y: b.y + b.h }, { x: b.x + b.w - arm, y: b.y + b.h }], false, rand, 0.6), color, width: PEN.shape, group: 'bracket', speed: 2 });
    const text = handwrite(chargeText(molecule.charge), { cap: 17 });
    const ink = union(text.words.map((x) => x.box));
    const [x, y] = [w + 2 - ink.x, 2 - ink.y];
    items.push(...writeItems(text, color, PEN.text, x, y, 'charge'));
    parts.push({ names: ['charge'], box: { ...ink, x: ink.x + x, y: ink.y + y }, round: true });
    right = w + 4 + ink.w;
  }
  // The double bond could stand elsewhere: said in words under the structure, where it is in nobody's way.
  let foot = h;
  if (molecule.bonds.some((b) => b.resonant)) {
    const text = handwrite('resonance', { cap: CAPS.label });
    const ink = union(text.words.map((x) => x.box));
    const arrow = 30;
    const x = Math.max(0, (w - arrow - 9 - ink.w) / 2);
    const y = foot + 4 + ink.h / 2;
    const line = handLine({ x, y }, { x: x + arrow, y }, rand, 0.5);
    const back = handLine({ x: x + arrow, y }, { x, y }, rand, 0.5);
    for (const l of [line, arrowHead(line, 7, rand), arrowHead(back, 7, rand)]) items.push({ kind: 'ink', line: l, color: MUTED, width: PEN.note, group: 'resonance', speed: 2 });
    items.push(...writeItems(text, MUTED, PEN.note, x + arrow + 9 - ink.x, y - ink.h / 2 - ink.y, 'resonance', 1.5));
    foot += ink.h + 14;
  }
  const caption = captionItems(name, right, foot + 6);
  if (caption) items.push(...caption.items);
  const pairs = molecule.atoms.filter((a) => a.lonePairs).map((a) => `${a.id} has ${a.lonePairs} lone ${a.lonePairs === 1 ? 'pair' : 'pairs'}`);
  return {
    w: Math.max(right, caption ? caption.x + caption.text.w : 0),
    h: foot + (caption ? caption.h + 6 : 0),
    items,
    parts,
    texts: caption ? [{ text: caption.text, x: caption.x, y: foot + 6 }] : [],
    alt: `Lewis structure of ${name || molecule.name || molecule.formula}${charged ? `, charge ${chargeText(molecule.charge)}` : ''}. ${pairs.join(', ')}${foot > h ? '. One of several resonance structures' : ''}`,
  };
}

/** One line for each pair of electrons. A Lewis structure shows one way to share them, so nothing here is dashed. */
function bondItems(from: Pt, to: Pt, order: number, rand: () => number, group: string): Item[] {
  const d = Math.hypot(to.x - from.x, to.y - from.y) || 1;
  const u = { x: (to.x - from.x) / d, y: (to.y - from.y) / d };
  const clear = Math.min(19, d * 0.32);
  const lines = Math.max(1, Math.min(3, Math.round(order)));
  return Array.from({ length: lines }, (_, k): Item => {
    const off = (k - (lines - 1) / 2) * 7;
    const a = { x: from.x + u.x * clear - u.y * off, y: from.y + u.y * clear + u.x * off };
    const b = { x: to.x - u.x * clear - u.y * off, y: to.y - u.y * clear + u.x * off };
    return { kind: 'ink', line: handLine(a, b, rand, 0.5), color: inkOf('ink'), width: PEN.shape, group, speed: 1.2 };
  });
}

/* ----------------------------------------------------------------- diagram */

export function buildDiagram(op: Op<'diagram'>, room: number): Built {
  const list = (Array.isArray(op.nodes) ? op.nodes : []).filter((n) => n && str(n.id));
  const texts = new Map(list.map((n) => [str(n.id), handwrite(str(n.text) || str(n.id), { cap: 18, maxWidth: 148, align: 'center', leading: 1.5 })]));
  const ink = (t: HandText) => union(t.words.map((w) => w.box));
  const edges = (Array.isArray(op.edges) ? op.edges : []).filter((e) => Array.isArray(e)).map((e) => ({ from: str(e[0]), to: str(e[1]), said: str(e[2]) }));
  const labels = edges.map((e) => (e.said ? handwrite(e.said, { cap: 13, maxWidth: 130, align: 'center', leading: 1.5 }) : null));
  const laid = layoutDiagram(
    list.map((n) => {
      const b = ink(texts.get(str(n.id))!);
      return { id: str(n.id), w: Math.max(64, b.w + 30), h: Math.max(44, b.h + 26) };
    }),
    edges.map((e, i) => ({ from: e.from, to: e.to, label: labels[i] ? { w: ink(labels[i]!).w, h: ink(labels[i]!).h } : undefined })),
    op.dir === 'down' ? 'down' : 'right',
    room,
  );
  const rand = random(seedOf(list.map((n) => n.id).join()));
  const items: Item[] = [];
  const out: Built['texts'] = [];
  const parts: Part[] = [];
  const drawn = new Set<string>();
  const node = (id: string) => {
    const n = list.find((x) => str(x.id) === id);
    const b = laid.nodes.get(id);
    if (!n || !b || drawn.has(id)) return;
    drawn.add(id);
    const color = lineInk(n.color);
    const text = texts.get(id)!;
    const t = ink(text);
    const [x, y] = [b.x + b.w / 2 - t.x - t.w / 2, b.y + b.h / 2 - t.y - t.h / 2];
    items.push(...writeItems(text, color, PEN.text, x, y, `n${id}`, 1.5), { kind: 'ink', line: handBox(b, rand, 9), color, width: PEN.shape, group: `n${id}`, speed: 2.4 });
    out.push({ text, x, y });
    parts.push({ names: [id, str(n.text)], box: b });
  };
  // Told in the order things lead to each other: a box, its arrow, the next box.
  const arrow = (e: (typeof laid.edges)[number]) => {
    const i = edges.findIndex((x, k) => x.from === e.from && x.to === e.to && !used.has(k));
    used.add(i);
    items.push({ kind: 'ink', line: e.line, color: MUTED, width: 2, group: `e${i}`, speed: 2.4 }, { kind: 'ink', line: arrowHead(e.line, 10, rand), color: MUTED, width: 2, group: `e${i}`, speed: 1.6 });
    const said = labels[i];
    if (!said || !e.label) return;
    const t = ink(said);
    const [x, y] = [e.label.x - t.x, e.label.y - t.y];
    items.push(...writeItems(said, MUTED, 1.7, x, y, `l${i}`, 1.6));
    out.push({ text: said, x, y });
    parts.push({ names: [`${e.from}-${e.to}`, str(edges[i]?.said)], box: e.label });
  };
  const used = new Set<number>();
  const left = [...laid.edges];
  for (const n of list) {
    node(str(n.id));
    for (let k = 0; k < left.length; ) {
      const e = left[k]!;
      if (e.from !== str(n.id)) {
        k += 1;
        continue;
      }
      left.splice(k, 1);
      arrow(e);
      node(e.to);
    }
  }
  left.forEach(arrow);
  const alt = `Diagram: ${list.map((n) => str(n.text)).join(', ')}. ${edges.map((e) => `${nameOf(list, e.from)} ${e.said || 'leads to'} ${nameOf(list, e.to)}`).join('. ')}`;
  return { w: laid.w, h: laid.h, items, parts, texts: out, alt };
}

const nameOf = (nodes: Op<'diagram'>['nodes'], id: string) => str(nodes.find((n) => str(n.id) === id)?.text) || id;

/* -------------------------------------------------------------------- plot */

export function buildPlot(op: Op<'plot'>, room: number, compile: (src: string, vars: string[]) => (...args: number[]) => number): Built {
  const fns = (Array.isArray(op.fns) ? op.fns : []).slice(0, 5).map((f, i) => {
    const colors: Ink[] = ['blue', 'orange', 'green', 'brown', 'ink'];
    const label = str(f?.label) || (op.fns.length > 1 ? `y = ${str(f?.fn)}` : '');
    let fn: ((x: number) => number) | null = null;
    try {
      fn = compile(str(f?.fn), ['x']);
    } catch {
      fn = null;
    }
    return { fn, color: lineInk(f?.color, colors[i % colors.length]), label };
  });
  const good = fns.filter((f): f is typeof f & { fn: (x: number) => number } => f.fn !== null);
  const labels = good.map((f) => (f.label ? handwrite(f.label.replace(/\*/g, '·'), { cap: CAPS.label, maxWidth: 150 }) : null));
  const marks = (Array.isArray(op.points) ? op.points : []).filter((p) => Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1])).map((p) => ({ x: p[0], y: p[1], label: str(p[2]) }));
  const width = Math.min(room, 560);
  const side = Math.min(150, Math.max(0, ...labels.map((l) => (l ? l.w : 0))));
  const laid = layoutPlot({ fns: good.map((f) => f.fn), x: op.x, y: op.y, points: marks, w: width - (side ? side + 16 : 8), h: Math.min(320, width * 0.62) });
  const rand = random(seedOf(JSON.stringify(op.fns ?? '')));
  const items: Item[] = [];
  const parts: Part[] = [];
  const texts: Built['texts'] = [];
  const axis = (a: Pt, b: Pt): Item[] => {
    const line = handLine(a, b, rand, 0.4);
    return [{ kind: 'ink', line, color: inkOf('ink'), width: 1.9, group: 'axis', speed: 2.4 }, { kind: 'ink', line: arrowHead(line, 9, rand), color: inkOf('ink'), width: 1.9, group: 'axis', speed: 2 }];
  };
  items.push(...axis(laid.xAxis[0], laid.xAxis[1]), ...axis(laid.yAxis[0], laid.yAxis[1]));
  for (const t of laid.ticks) {
    items.push({ kind: 'ink', line: [t.from.x, t.from.y, t.to.x, t.to.y], color: inkOf('ink'), width: 1.5, group: 'ticks', speed: 3 });
    const text = handwrite(t.text, { cap: 11, seed: seedOf(t.text + t.axis) });
    const b = union(text.words.map((w) => w.box));
    const [x, y] = t.axis === 'x' ? [t.at.x - b.x - b.w / 2, t.at.y - b.y] : [t.at.x - b.x - b.w, t.at.y - b.y - b.h / 2];
    items.push(...writeItems(text, MUTED, 1.5, x, y, 'ticks', 2.6));
  }
  let spot = -Infinity;
  good.forEach((f, i) => {
    const runs = laid.curves[i]!;
    for (const line of runs) items.push({ kind: 'ink', line, color: f.color, width: 2.5, group: `f${i}`, speed: 1.5 });
    const all = runs.length ? union(runs.map(bounds)) : null;
    if (all) parts.push({ names: [f.label, str(op.fns[i]?.fn), `f${i + 1}`].filter(Boolean), box: all });
  });
  // Each curve's name sits at its right end; names keep a line apart.
  const named = good.map((f, i) => ({ f, text: labels[i], end: laid.curves[i]!.at(-1)?.slice(-2) })).filter((n) => n.text && n.end);
  named.sort((a, b) => a.end![1]! - b.end![1]!);
  for (const n of named) {
    const b = union(n.text!.words.map((w) => w.box));
    const y = Math.max(spot + 8, n.end![1]! - b.h / 2);
    spot = y + b.h;
    const x = Math.min(n.end![0]! + 12, width - b.w);
    items.push(...writeItems(n.text!, n.f.color, PEN.note, x - b.x, y - b.y, 'names', 1.5));
    texts.push({ text: n.text!, x: x - b.x, y: y - b.y });
  }
  const taken = new Room(width);
  for (const line of laid.curves.flat()) taken.ink(line);
  for (const t of laid.ticks) taken.solid(box(t.at.x - (t.axis === 'x' ? 8 : 16), t.at.y - (t.axis === 'x' ? 0 : 6), 16, 12));
  taken.ink(handLine(laid.xAxis[0], laid.xAxis[1], () => 0.5));
  taken.ink(handLine(laid.yAxis[0], laid.yAxis[1], () => 0.5));
  laid.points.forEach((p, i) => {
    items.push({ kind: 'ink', line: handEllipse(p, 2.4, 2.4, rand, 0.2), color: inkOf('orange'), width: 4, group: `p${i}`, speed: 1 });
    const said = marks[i]!.label;
    const around = box(p.x - 6, p.y - 6, 12, 12);
    if (said) {
      const text = handwrite(said, { cap: CAPS.label });
      const b = union(text.words.map((w) => w.box));
      // Beside the point, on the side with the least in the way.
      const spots = [[p.x + 9, p.y - b.h - 9], [p.x - 9 - b.w, p.y - b.h - 9], [p.x + 11, p.y + 10], [p.x - 11 - b.w, p.y + 10], [p.x - b.w / 2, p.y - b.h - 16]].filter(([x, y]) => x! >= 0 && x! + b.w <= width && y! >= 0);
      const [x, y] = (spots.sort((s, t) => taken.cost(box(s[0]!, s[1]!, b.w, b.h)) - taken.cost(box(t[0]!, t[1]!, b.w, b.h)))[0] ?? [p.x + 9, p.y + 10]) as [number, number];
      taken.solid(box(x, y, b.w, b.h));
      items.push(...writeItems(text, inkOf('ink'), PEN.note, x - b.x, y - b.y, `p${i}`, 1.4));
      texts.push({ text, x: x - b.x, y: y - b.y });
    }
    parts.push({ names: [said, `p${i + 1}`].filter(Boolean), box: around, round: true });
  });
  const range = `x from ${laid.x[0]} to ${laid.x[1]}`;
  const alt = `Plot of ${good.map((f, i) => f.label || `y = ${str(op.fns[i]?.fn)}`).join(' and ') || 'points'}, ${range}${marks.length ? `. Points: ${marks.map((p) => `${p.label || 'point'} at ${p.x}, ${p.y}`).join('; ')}` : ''}`;
  if (good.length < fns.length && good.length === 0 && marks.length === 0) throw new Error('This plot could not be read.');
  return { w: width, h: laid.h, items, parts, texts, alt };
}

/** Finds a part by name: exact first, then without case, spaces or signs. */
export function findPart(parts: readonly Part[], name: string): Part | null {
  const flat = (s: string) => s.toLowerCase().replace(/[\s_{}^]/g, '');
  const want = name.trim();
  return parts.find((p) => p.names.includes(want)) ?? parts.find((p) => p.names.some((n) => flat(n) === flat(want))) ?? null;
}

