/*
 * Lays out a diagram: boxes in layers along the arrows, each layer ordered so
 * few arrows cross, and nothing overlapping. A plain cycle (the water cycle)
 * is drawn as a ring. Pure: sizes in, places out.
 */
import { bend, box, centre, edgeToward, smooth, type Box, type Line, type Pt } from './geometry';

export interface DiagramNode {
  id: string;
  w: number;
  h: number;
}

export interface DiagramEdge {
  from: string;
  to: string;
  /** Room its label needs. */
  label?: { w: number; h: number };
}

export interface DiagramLayout {
  w: number;
  h: number;
  nodes: Map<string, Box>;
  edges: { from: string; to: string; line: Line; label: Box | null }[];
}

const NODE_GAP = 26;
const LAYER_GAP = 62;

export function layoutDiagram(nodes: readonly DiagramNode[], edges: readonly DiagramEdge[], dir: 'right' | 'down', maxWidth: number): DiagramLayout {
  const known = new Map(nodes.map((n) => [n.id, n]));
  const good = edges.filter((e) => known.has(e.from) && known.has(e.to) && e.from !== e.to);
  const ring = cycleOf(nodes, good);
  if (ring) {
    const laid = layoutRing(ring.map((id) => known.get(id)!), good, maxWidth);
    if (laid) return laid;
  }
  if (dir === 'right') {
    const wide = layered(nodes, good, 'right');
    if (wide.w <= maxWidth) return wide;
  }
  const down = layered(nodes, good, 'down');
  if (down.w <= maxWidth) return down;
  // Too many side by side: one under another always fits.
  return layered(nodes, good, 'down', true);
}

/** The order round a diagram that is one closed loop, or null. */
function cycleOf(nodes: readonly DiagramNode[], edges: readonly DiagramEdge[]): string[] | null {
  if (nodes.length < 3 || edges.length !== nodes.length) return null;
  const next = new Map(edges.map((e) => [e.from, e.to]));
  if (next.size !== nodes.length || new Set(next.values()).size !== nodes.length) return null;
  const order = [nodes[0]!.id];
  for (let at = next.get(order[0]!); at && at !== order[0]; at = next.get(at)) {
    if (order.length > nodes.length) return null;
    order.push(at);
  }
  return order.length === nodes.length ? order : null;
}

function layoutRing(nodes: readonly DiagramNode[], edges: readonly DiagramEdge[], maxWidth: number): DiagramLayout | null {
  const widest = Math.max(...nodes.map((n) => n.w));
  const tallest = Math.max(...nodes.map((n) => n.h));
  const label = Math.max(0, ...edges.map((e) => e.label?.w ?? 0));
  const n = nodes.length;
  const apart = Math.sin(Math.PI / n);
  const rx = Math.min((maxWidth - widest) / 2, (widest + 70 + label * 0.5) / (2 * apart));
  const ry = Math.max(rx * 0.62, (tallest + 62) / (2 * apart) / 1.25);
  const places = new Map<string, Box>();
  nodes.forEach((node, i) => {
    const a = -Math.PI / 2 + (2 * Math.PI * i) / n;
    places.set(node.id, box(rx * Math.cos(a) - node.w / 2, ry * Math.sin(a) - node.h / 2, node.w, node.h));
  });
  const all = [...places.values()];
  if (all.some((a, i) => all.some((b, j) => j > i && a.x < b.x + b.w + 20 && b.x < a.x + a.w + 20 && a.y < b.y + b.h + 16 && b.y < a.y + a.h + 16))) return null;
  const lines = edges.map((e) => {
    const [a, b] = [places.get(e.from)!, places.get(e.to)!];
    const [p, q] = [centre(a), centre(b)];
    const mid = { x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 };
    const out = Math.hypot(mid.x, mid.y) || 1;
    // Arrows follow the ring, so they bow outward.
    const c = { x: mid.x * (1 + 26 / out), y: mid.y * (1 + 26 / out) };
    return { from: e.from, to: e.to, line: bend(clearOf(a, c), c, clearOf(b, c)), label: e.label ? { ...e.label, c: { x: mid.x * (1 - (e.label.w * 0.5 + 8) / out), y: mid.y * (1 - (e.label.h * 0.5 + 12) / out) } } : null };
  });
  return settle(places, lines.map((l) => ({ ...l, label: l.label ? box(l.label.c.x - l.label.w / 2, l.label.c.y - l.label.h / 2, l.label.w, l.label.h) : null })));
}

/** The point just outside a box on the way to `to`. */
function clearOf(b: Box, to: Pt, gap = 6): Pt {
  const p = edgeToward(b, to);
  const c = centre(b);
  const d = Math.hypot(p.x - c.x, p.y - c.y) || 1;
  return { x: p.x + ((p.x - c.x) / d) * gap, y: p.y + ((p.y - c.y) / d) * gap };
}

interface Cell {
  id: string;
  /** Size along the layers, and across them. */
  along: number;
  across: number;
  node: DiagramNode | null;
}

function layered(nodes: readonly DiagramNode[], edges: readonly DiagramEdge[], dir: 'right' | 'down', single = false): DiagramLayout {
  const right = dir === 'right';
  const ids = nodes.map((n) => n.id);
  const back = backEdges(ids, edges);
  const forward = edges.filter((e) => !back.has(e));

  // Each box goes one layer after the last one that points at it.
  const depth = new Map(ids.map((id) => [id, 0]));
  for (let pass = 0; pass < ids.length; pass++) for (const e of forward) depth.set(e.to, Math.max(depth.get(e.to)!, depth.get(e.from)! + 1));
  if (single) [...ids].sort((a, b) => depth.get(a)! - depth.get(b)!).forEach((id, i) => depth.set(id, i));

  const layers: Cell[][] = [];
  const put = (layer: number, cell: Cell) => (layers[layer] ??= []).push(cell);
  for (const n of nodes) put(depth.get(n.id)!, { id: n.id, along: right ? n.w : n.h, across: right ? n.h : n.w, node: n });
  for (let i = 0; i < layers.length; i++) layers[i] ??= [];

  // An arrow over several layers gets a slot in each, so it passes between boxes.
  const chains = new Map<DiagramEdge, string[]>();
  const links: [string, string][] = [];
  forward.forEach((e, k) => {
    const chain = [e.from];
    if (!single) {
      for (let l = depth.get(e.from)! + 1; l < depth.get(e.to)!; l++) {
        const id = ` ${k}:${l}`;
        put(l, { id, along: 0, across: 12, node: null });
        chain.push(id);
      }
    }
    chain.push(e.to);
    chains.set(e, chain);
    for (let i = 1; i < chain.length; i++) links.push([chain[i - 1]!, chain[i]!]);
  });

  order(layers, links);

  // Room between two layers: the widest label that crosses it.
  const gaps = layers.map((_, l) => {
    const labels = forward.filter((e) => e.label && depth.get(e.from)! <= l && depth.get(e.to)! > l && depth.get(e.to)! - depth.get(e.from)! === 1).map((e) => (right ? e.label!.w + 34 : e.label!.h + 26));
    return Math.max(LAYER_GAP, ...labels);
  });

  const at = positions(layers, links);
  const places = new Map<string, Box>();
  const spots = new Map<string, Pt>();
  let along = 0;
  layers.forEach((cells, l) => {
    const thick = Math.max(0, ...cells.map((c) => c.along));
    for (const c of cells) {
      const mid = at.get(c.id)!;
      const main = along + thick / 2;
      spots.set(c.id, right ? { x: main, y: mid } : { x: mid, y: main });
      if (c.node) places.set(c.id, right ? box(main - c.node.w / 2, mid - c.node.h / 2, c.node.w, c.node.h) : box(mid - c.node.w / 2, main - c.node.h / 2, c.node.w, c.node.h));
    }
    along += thick + (l < layers.length - 1 ? gaps[l]! : 0);
  });

  const all = [...places.values()];
  const reach = { x: Math.max(...all.map((b) => b.x + b.w)), y: Math.max(...all.map((b) => b.y + b.h)) };
  let lane = 0;
  const lines = edges.map((e) => {
    const [a, b] = [places.get(e.from)!, places.get(e.to)!];
    let line: Line;
    if (back.has(e) || (single && Math.abs(depth.get(e.to)! - depth.get(e.from)!) > 1)) {
      // Against the flow: round the outside.
      lane += 1;
      const out = 24 + lane * 16;
      if (right) {
        const y = reach.y + out;
        line = smooth([{ x: centre(a).x, y: a.y + a.h + 6 }, { x: centre(a).x - 8, y: y - 8 }, { x: (centre(a).x + centre(b).x) / 2, y }, { x: centre(b).x + 8, y: y - 8 }, { x: centre(b).x, y: b.y + b.h + 6 }], 4);
      } else {
        const x = reach.x + out;
        line = smooth([{ x: a.x + a.w + 6, y: centre(a).y }, { x: x - 8, y: centre(a).y + (centre(b).y > centre(a).y ? 8 : -8) }, { x, y: (centre(a).y + centre(b).y) / 2 }, { x: x - 8, y: centre(b).y + (centre(b).y > centre(a).y ? -8 : 8) }, { x: b.x + b.w + 6, y: centre(b).y }], 4);
      }
    } else {
      const chain = chains.get(e)!;
      const via = chain.slice(1, -1).map((id) => spots.get(id)!);
      const start = right ? { x: a.x + a.w + 6, y: centre(a).y } : { x: centre(a).x, y: a.y + a.h + 6 };
      const end = right ? { x: b.x - 6, y: centre(b).y } : { x: centre(b).x, y: b.y - 6 };
      if (via.length) line = smooth([start, ...via, end], 4);
      else {
        // A gentle S between boxes that are not level, straight between boxes that are.
        const [dx, dy] = [end.x - start.x, end.y - start.y];
        line = right
          ? smooth([start, { x: start.x + dx * 0.3, y: start.y + dy * 0.14 }, { x: start.x + dx * 0.7, y: start.y + dy * 0.86 }, end], 4)
          : smooth([start, { x: start.x + dx * 0.14, y: start.y + dy * 0.3 }, { x: start.x + dx * 0.86, y: start.y + dy * 0.7 }, end], 4);
      }
    }
    return { from: e.from, to: e.to, line, label: e.label ? labelSpot(line, e.label, right) : null };
  });
  return settle(places, lines);
}

/** Beside the middle of an arrow. */
function labelSpot(line: Line, size: { w: number; h: number }, right: boolean): Box {
  const k = Math.floor(line.length / 4) * 2;
  const m = { x: line[k]!, y: line[k + 1]! };
  return right ? box(m.x - size.w / 2, m.y - size.h - 7, size.w, size.h) : box(m.x + 10, m.y - size.h / 2, size.w, size.h);
}

/** Labels step off each other and off the boxes, then everything starts at (0, 0). */
function settle(places: Map<string, Box>, edges: DiagramLayout['edges']): DiagramLayout {
  const solid = [...places.values()];
  for (const e of edges) {
    if (!e.label) continue;
    const l = e.label;
    const hits = (b: Box) => solid.some((s) => b.x < s.x + s.w + 3 && s.x < b.x + b.w + 3 && b.y < s.y + s.h + 2 && s.y < b.y + b.h + 2);
    const tries = [0, 1, -1, 2, -2, 3, -3, 4, -4].map((k) => ({ ...l, y: l.y + k * (l.h * 0.6 + 3) }));
    tries.push(...[1, -1, 2, -2].map((k) => ({ ...l, x: l.x + k * (l.w * 0.6) })));
    e.label = tries.find((t) => !hits(t)) ?? l;
    solid.push(e.label);
  }
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  const see = (x: number, y: number) => {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  };
  for (const b of solid) {
    see(b.x, b.y);
    see(b.x + b.w, b.y + b.h);
  }
  for (const e of edges) for (let i = 0; i < e.line.length; i += 2) see(e.line[i]!, e.line[i + 1]!);
  if (!Number.isFinite(x0)) return { w: 0, h: 0, nodes: places, edges };
  const back = (b: Box): Box => ({ ...b, x: b.x - x0, y: b.y - y0 });
  return {
    w: x1 - x0,
    h: y1 - y0,
    nodes: new Map([...places].map(([id, b]) => [id, back(b)])),
    edges: edges.map((e) => ({ ...e, line: e.line.map((v, i) => (i % 2 ? v - y0 : v - x0)), label: e.label ? back(e.label) : null })),
  };
}

/** Arrows that close a loop, found walking from the first boxes. */
function backEdges(ids: readonly string[], edges: readonly DiagramEdge[]): Set<DiagramEdge> {
  const out = new Set<DiagramEdge>();
  const state = new Map<string, 1 | 2>();
  const visit = (id: string) => {
    state.set(id, 1);
    for (const e of edges) {
      if (e.from !== id) continue;
      if (state.get(e.to) === 1) out.add(e);
      else if (!state.has(e.to)) visit(e.to);
    }
    state.set(id, 2);
  };
  const entered = new Set(edges.map((e) => e.to));
  for (const id of [...ids.filter((i) => !entered.has(i)), ...ids]) if (!state.has(id)) visit(id);
  return out;
}

/** Orders each layer by the average place of its neighbours, a few times over. */
function order(layers: Cell[][], links: readonly [string, string][]): void {
  const place = new Map<string, number>();
  const index = () => layers.forEach((cells) => cells.forEach((c, i) => place.set(c.id, i - (cells.length - 1) / 2)));
  index();
  const before = new Map<string, string[]>();
  const after = new Map<string, string[]>();
  for (const [a, b] of links) {
    after.set(a, [...(after.get(a) ?? []), b]);
    before.set(b, [...(before.get(b) ?? []), a]);
  }
  for (let pass = 0; pass < 6; pass++) {
    const near = pass % 2 ? after : before;
    for (const cells of pass % 2 ? [...layers].reverse() : layers) {
      const pull = new Map(
        cells.map((c) => {
          const n = near.get(c.id) ?? [];
          return [c.id, n.length ? n.reduce((s, id) => s + place.get(id)!, 0) / n.length : place.get(c.id)!];
        }),
      );
      cells.sort((a, b) => pull.get(a.id)! - pull.get(b.id)!);
      cells.forEach((c, i) => place.set(c.id, i - (cells.length - 1) / 2));
    }
  }
}

/** Centres across the layers: packed first, then each pulled toward its neighbours without touching the next. */
function positions(layers: Cell[][], links: readonly [string, string][]): Map<string, number> {
  const at = new Map<string, number>();
  for (const cells of layers) {
    const total = cells.reduce((s, c) => s + c.across, 0) + NODE_GAP * Math.max(0, cells.length - 1);
    let y = -total / 2;
    for (const c of cells) {
      at.set(c.id, y + c.across / 2);
      y += c.across + NODE_GAP;
    }
  }
  const near = new Map<string, string[]>();
  for (const [a, b] of links) {
    near.set(a, [...(near.get(a) ?? []), b]);
    near.set(b, [...(near.get(b) ?? []), a]);
  }
  for (let pass = 0; pass < 8; pass++) {
    for (const cells of pass % 2 ? [...layers].reverse() : layers) {
      const want = cells.map((c) => {
        const n = near.get(c.id) ?? [];
        return n.length ? n.reduce((s, id) => s + at.get(id)!, 0) / n.length : at.get(c.id)!;
      });
      // Push apart going down, then centre what was pushed.
      const placed: number[] = [];
      cells.forEach((c, i) => {
        const least = i ? placed[i - 1]! + cells[i - 1]!.across / 2 + NODE_GAP + c.across / 2 : -Infinity;
        placed.push(Math.max(want[i]!, least));
      });
      const off = cells.length ? placed.reduce((s, p, i) => s + (p - want[i]!), 0) / cells.length : 0;
      cells.forEach((c, i) => at.set(c.id, placed[i]! - off));
    }
  }
  // A box that only follows one other, which leads nowhere else, stands level with it.
  const before = (id: string) => links.filter((l) => l[1] === id);
  const after = (id: string) => links.filter((l) => l[0] === id);
  for (const cells of layers) {
    cells.forEach((c, i) => {
      const from = before(c.id);
      if (from.length !== 1 || after(from[0]![0]).length !== 1) return;
      const y = at.get(from[0]![0])!;
      const clear = (n: Cell | undefined) => !n || Math.abs(at.get(n.id)! - y) >= (n.across + c.across) / 2 + NODE_GAP - 0.5;
      if (clear(cells[i - 1]) && clear(cells[i + 1])) at.set(c.id, y);
    });
  }
  return at;
}
