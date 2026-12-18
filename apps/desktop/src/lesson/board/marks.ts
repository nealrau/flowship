/*
 * Flow pointing at things: circles, boxes, underlines, highlights, arrows
 * and crosses, with a note beside them where there is room, and arrows from
 * one piece to another. Pure: boxes in, pen strokes out.
 */
import type { Ink, LessonOp } from '../ops';
import { CAPS, inkOf, PEN, str } from './build';
import { arrowHead, bend, bounds, box, centre, corners, edgeToward, handBox, handEllipse, handLine, handPoly, onOval, pad, random, ring, scribble, seedOf, union, type Box, type Line, type Pt } from './geometry';
import { handwrite, type HandText } from './hand';
import { writeItems, type Item } from './pen';
import { route, ways, type Room } from './room';
import type { Target } from './targets';

type MarkOp = Extract<LessonOp, { op: 'mark' }>;

export interface Marked {
  /** Strokes on the target, over the pieces. They follow a part of a 3D model as it turns. */
  items: Item[];
  /** Strokes behind the pieces: a highlight under its words. */
  under: Item[];
  /** The note, and the line that joins it to the mark. */
  note: { items: Item[]; box: Box } | null;
  leader: Item[];
  /** Everything it covers, for the camera. */
  box: Box;
}

const markInk = (c: Ink | undefined) => inkOf(c === 'yellow' ? 'orange' : c, 'orange');

const gapBetween = (a: Box, b: Box): number => Math.hypot(Math.max(0, a.x - b.x - b.w, b.x - a.x - a.w), Math.max(0, a.y - b.y - b.h, b.y - a.y - a.h));

export function buildMark(op: MarkOp, target: Target, room: Room, seed: string): Marked {
  const rand = random(seedOf(seed));
  const color = markInk(op.color);
  const b = target.box;
  const c = centre(b);
  const items: Item[] = [];
  const under: Item[] = [];
  const ink = (line: Line, speed = 1.7): Item => ({ kind: 'ink', line, color, width: 2.5, group: 'mark', speed });
  let edge = b;
  let round = false;
  const how = op.how;
  if (how === 'circle') {
    const r = Math.max(b.w, b.h) / 2 + 7;
    const oval = target.round ? { line: handEllipse(c, r, r, rand, 1.3), box: box(c.x - r, c.y - r, r * 2, r * 2) } : ring(b, rand, target.part !== null && b.h < 60);
    items.push(ink(oval.line));
    edge = oval.box;
    round = true;
  } else if (how === 'box') {
    edge = pad(b, 8, 6);
    items.push(ink(handBox(edge, rand, 5)));
  } else if (how === 'underline') {
    for (const l of target.lines) items.push(ink(handLine({ x: l.x - 3, y: l.y + l.h + 5 }, { x: l.x + l.w + 4, y: l.y + l.h + 4 }, rand, 1.2)));
    edge = { ...b, h: b.h + 7 };
  } else if (how === 'cross') {
    edge = pad(b, 3);
    const [p, q, r, s] = corners(edge);
    items.push(ink(handLine(p!, r!, rand)), ink(handLine(q!, s!, rand)));
  } else if (how === 'highlight') {
    for (const l of target.lines) {
      const width = Math.min(26, Math.max(10, l.h * 0.92));
      // The marker's tip is round, so it stops short of the ends of the words.
      const inset = width / 2 - 4;
      const y = centre(l).y;
      const line = l.h > 40 ? scribble(pad(l, 3, 1), width * 0.8, rand) : handLine({ x: l.x + inset, y: y + 1 }, { x: Math.max(l.x + inset + 1, l.x + l.w - inset), y }, rand, 1.4);
      const yellow = !op.color || op.color === 'yellow';
      under.push({ kind: 'ink', line, color: inkOf(op.color, 'yellow'), width, opacity: yellow ? 'var(--lesson-highlight)' : 0.3, group: 'highlight', speed: 1.5, tool: 'highlighter' });
    }
    edge = pad(b, 4);
  }

  const said = str(op.note);
  const { frame } = target;
  // Beside a model's frame a note may be narrow; anywhere else it keeps a comfortable width.
  const beside = frame ? room.width - frame.x - frame.w - 18 : 0;
  const text = said ? handwrite(said, { cap: CAPS.note, maxWidth: beside >= 90 ? Math.min(220, beside) : Math.min(220, room.width * 0.45), seed: seedOf(said) }) : null;
  const size = text ? { w: text.w, h: union(text.words.map((w) => w.box)).h } : { w: 8, h: 8 };
  let note: Marked['note'] = null;
  const leader: Item[] = [];
  let place: Box | null = null;
  if (text || how === 'arrow') {
    place = frame && text ? room.besideFrame(frame, edge, size.w, size.h) : room.near(edge, size.w, size.h, { gap: how === 'arrow' ? 40 : 16 });
    if (text) note = { items: writeText(text, place, color), box: place };
  }
  if (how === 'arrow' && place) {
    const line = pointer(text ? pad(place, 6) : place, b, target.round, rand);
    items.push(ink(line), ink(arrowHead(line, 11, rand)));
  } else if (note && place && gapBetween(place, edge) > 20) {
    leader.push({ kind: 'ink', line: leaderLine(place, edge, round), color, width: 1.6, group: 'leader', speed: 2.4 });
  }
  return { items, under, note, leader, box: union([edge, ...(place ? [place] : []), ...items.flatMap((i) => (i.kind === 'ink' ? [bounds(i.line)] : []))]) };
}

function writeText(text: HandText, at: Box, color: string): Item[] {
  const ink = union(text.words.map((w) => w.box));
  return writeItems(text, color, PEN.note, at.x - ink.x, at.y - ink.y, 'note', 1.3);
}

/** A bent arrow from a note to its target, its tip just touching the target's edge. */
function pointer(from: Box, to: Box, round: boolean, rand: () => number): Line {
  const c = centre(to);
  const start = edgeToward(from, c);
  const tip = round ? onOval(to, start, 3) : edgeToward(pad(to, 4), start);
  const d = Math.hypot(tip.x - start.x, tip.y - start.y) || 1;
  const bow = d * 0.14 * (rand() > 0.5 ? 1 : -1);
  const mid = { x: (start.x + tip.x) / 2 - ((tip.y - start.y) / d) * bow, y: (start.y + tip.y) / 2 + ((tip.x - start.x) / d) * bow };
  return bend(start, mid, tip, 3);
}

/** The thin line from a note to what it is about. */
export function leaderLine(note: Box, mark: Box, round: boolean): Line {
  const from = edgeToward(pad(note, 5), centre(mark));
  const to = round ? onOval(mark, from, 1) : edgeToward(mark, from);
  return [from.x, from.y, (from.x + to.x) / 2, (from.y + to.y) / 2, to.x, to.y];
}

export function buildConnect(op: Extract<LessonOp, { op: 'connect' }>, from: Target, to: Target, room: Room, seed: string): Marked {
  const rand = random(seedOf(seed));
  const color = markInk(op.color);
  const said = str(op.note);
  const text = said ? handwrite(said, { cap: CAPS.note, maxWidth: 200, seed: seedOf(said) }) : null;
  const size = text ? union(text.words.map((w) => w.box)) : null;
  // The way and the note are chosen together: a short way with no room for its words is not the best one.
  let line: Line = [];
  let at: Box | null = null;
  let best = Infinity;
  for (const way of ways(from.box, to.box, room).slice(0, size ? 14 : 1)) {
    if (way.cost >= best) break;
    if (!size) {
      line = way.line;
      break;
    }
    const spot = beside(way.line, size.w, size.h, room);
    if (way.cost + spot.cost >= best) continue;
    best = way.cost + spot.cost;
    line = way.line;
    at = spot.box;
  }
  if (!line.length) line = route(from.box, to.box, room);
  const items: Item[] = [
    { kind: 'ink', line, color, width: 2.3, group: 'mark', speed: 2.2 },
    { kind: 'ink', line: arrowHead(line, 11, rand), color, width: 2.3, group: 'mark', speed: 1.6 },
  ];
  const note = text && at ? { items: writeText(text, at, color), box: at } : null;
  return { items, under: [], note, leader: [], box: union([bounds(line), ...(note ? [note.box] : [])]) };
}

/** Room for words along a line: close to it, on either side, and not on it. */
function beside(line: Line, w: number, h: number, room: Room): { box: Box; cost: number } {
  let best = { box: box(0, 0, w, h), cost: Infinity };
  const on = (b: Box) => line.some((v, i) => i % 2 === 0 && v > b.x && v < b.x + b.w && line[i + 1]! > b.y && line[i + 1]! < b.y + b.h);
  for (const t of [0.5, 0.4, 0.6, 0.28, 0.72]) {
    const k = Math.floor((line.length / 2 - 1) * t) * 2;
    const [x, y] = [line[k]!, line[k + 1]!];
    for (const b of [box(x + 12, y - h / 2, w, h), box(x - 12 - w, y - h / 2, w, h), box(x - w / 2, y - 10 - h, w, h), box(x - w / 2, y + 10, w, h)]) {
      if (b.x < 0 || b.x + w > room.width || b.y < 0 || on(pad(b, 5))) continue;
      const cost = room.cost(pad(b, 4)) * 8 + Math.abs(t - 0.5) * 20;
      if (cost < best.cost) best = { box: b, cost };
    }
  }
  return best;
}

/** The pencil's verdict on an answer: a ring round the right one, a line through the wrong one. */
export function judge(right: Box | null, wrong: Box | null): Item[] {
  const rand = random(right ? Math.round(right.y * 7 + right.w) : 1);
  const out: Item[] = [];
  if (wrong) {
    const y = wrong.y + wrong.h / 2;
    out.push({ kind: 'ink', line: handLine({ x: wrong.x - 5, y: y + 2 }, { x: wrong.x + wrong.w + 6, y: y - 2 }, rand, 1.4), color: inkOf('orange'), width: 2.4, group: 'wrong', speed: 1.6 });
  }
  if (right) out.push({ kind: 'ink', line: ring(right, rand).line, color: inkOf('green'), width: 2.6, group: 'right', speed: 1.7 });
  return out;
}

/** The pencil's line under the title. */
export const underline = (b: Box): Line => handPoly([{ x: b.x - 2, y: b.y + b.h + 9 }, { x: b.x + b.w + 6, y: b.y + b.h + 7 }], false, random(seedOf(`title${Math.round(b.w)}`)), 1.6);
