/*
 * Flow pointing at things: circles, boxes, underlines, highlights, arrows
 * and crosses, with a note beside them where there is room, and arrows from
 * one piece to another. Pure: boxes in, pen strokes out.
 */
import type { Ink, LessonOp } from '../ops';
import { CAPS, inkOf, PEN, str } from './build';
import { arrowHead, bend, bounds, box, centre, corners, edgeToward, handBox, handEllipse, handLine, handPoly, pad, random, scribble, seedOf, union, type Box, type Line, type Pt } from './geometry';
import { handwrite, type HandText } from './hand';
import { writeItems, type Item } from './pen';
import { route, type Room } from './room';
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
    // Words get an oval that clears their corners; a round part gets a circle.
    const [rx, ry] = target.round ? [r, r] : [b.w * 0.56 + 12, b.h * 0.6 + 9];
    items.push(ink(handEllipse(c, rx, ry, rand, 1.3)));
    edge = box(c.x - rx, c.y - ry, rx * 2, ry * 2);
    round = true;
  } else if (how === 'box') {
    edge = pad(b, 8, 6);
    items.push(ink(handBox(edge, rand, 5)));
  } else if (how === 'underline') {
    const y = b.y + b.h + 5;
    items.push(ink(handLine({ x: b.x - 3, y }, { x: b.x + b.w + 4, y: y - 1 }, rand, 1.2)));
    edge = { ...b, h: b.h + 7 };
  } else if (how === 'cross') {
    edge = pad(b, 3);
    const [p, q, r, s] = corners(edge);
    items.push(ink(handLine(p!, r!, rand)), ink(handLine(q!, s!, rand)));
  } else if (how === 'highlight') {
    const width = Math.min(26, Math.max(10, b.h * 0.92));
    const area = pad(b, 3, 1);
    const line = b.h > 40 ? scribble(area, width * 0.8, rand) : handLine({ x: b.x - 2, y: c.y + 1 }, { x: b.x + b.w + 3, y: c.y }, rand, 1.4);
    under.push({ kind: 'ink', line, color: inkOf(op.color, 'yellow'), width, opacity: op.color && op.color !== 'yellow' ? 0.3 : 0.62, group: 'highlight', speed: 1.5, tool: 'highlighter' });
    edge = pad(b, 4);
  }

  const said = str(op.note);
  const text = said ? handwrite(said, { cap: CAPS.note, maxWidth: Math.min(220, room.width * 0.45), seed: seedOf(said) }) : null;
  const size = text ? { w: text.w, h: union(text.words.map((w) => w.box)).h } : { w: 8, h: 8 };
  let note: Marked['note'] = null;
  const leader: Item[] = [];
  let place: Box | null = null;
  if (text || how === 'arrow') {
    place = room.near(edge, size.w, size.h, { gap: how === 'arrow' ? 40 : 16 });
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
  const tip = round ? onCircle(c, Math.max(to.w, to.h) / 2 + 3, start) : edgeToward(pad(to, 4), start);
  const d = Math.hypot(tip.x - start.x, tip.y - start.y) || 1;
  const bow = d * 0.14 * (rand() > 0.5 ? 1 : -1);
  const mid = { x: (start.x + tip.x) / 2 - ((tip.y - start.y) / d) * bow, y: (start.y + tip.y) / 2 + ((tip.x - start.x) / d) * bow };
  return bend(start, mid, tip, 3);
}

const onCircle = (c: Pt, r: number, from: Pt): Pt => {
  const d = Math.hypot(from.x - c.x, from.y - c.y) || 1;
  return { x: c.x + ((from.x - c.x) / d) * r, y: c.y + ((from.y - c.y) / d) * r };
};

/** The thin line from a note to what it is about. */
export function leaderLine(note: Box, mark: Box, round: boolean): Line {
  const from = edgeToward(pad(note, 5), centre(mark));
  const c = centre(mark);
  const to = round ? onCircle(c, Math.min(mark.w, mark.h) / 2 + 1, from) : edgeToward(mark, from);
  return [from.x, from.y, (from.x + to.x) / 2, (from.y + to.y) / 2, to.x, to.y];
}

export function buildConnect(op: Extract<LessonOp, { op: 'connect' }>, from: Target, to: Target, room: Room, seed: string): Marked {
  const rand = random(seedOf(seed));
  const color = markInk(op.color);
  const line = route(from.box, to.box, room);
  const items: Item[] = [
    { kind: 'ink', line, color, width: 2.3, group: 'mark', speed: 2.2 },
    { kind: 'ink', line: arrowHead(line, 11, rand), color, width: 2.3, group: 'mark', speed: 1.6 },
  ];
  const said = str(op.note);
  let note: Marked['note'] = null;
  if (said) {
    const text = handwrite(said, { cap: CAPS.note, maxWidth: 200, seed: seedOf(said) });
    const k = Math.floor(line.length / 4) * 2;
    const ink = union(text.words.map((w) => w.box));
    // The arrow itself is in the way of its own note.
    room.ink(line);
    const at = room.near(box(line[k]! - 1, line[k + 1]! - 1, 2, 2), ink.w, ink.h, { gap: 10 });
    note = { items: writeText(text, at, color), box: at };
  }
  return { items, under: [], note, leader: [], box: union([bounds(line), ...(note ? [note.box] : [])]) };
}

/** The pencil's verdict on an answer: a ring round the right one, a line through the wrong one. */
export function judge(right: Box | null, wrong: Box | null): Item[] {
  const rand = random(right ? Math.round(right.y * 7 + right.w) : 1);
  const out: Item[] = [];
  if (wrong) {
    const y = wrong.y + wrong.h / 2;
    out.push({ kind: 'ink', line: handLine({ x: wrong.x - 5, y: y + 2 }, { x: wrong.x + wrong.w + 6, y: y - 2 }, rand, 1.4), color: inkOf('orange'), width: 2.4, group: 'wrong', speed: 1.6 });
  }
  if (right) out.push({ kind: 'ink', line: handEllipse(centre(right), right.w * 0.54 + 14, right.h * 0.58 + 9, rand, 1.3), color: inkOf('green'), width: 2.6, group: 'right', speed: 1.7 });
  return out;
}

/** The pencil's line under the title. */
export const underline = (b: Box): Line => handPoly([{ x: b.x - 2, y: b.y + b.h + 9 }, { x: b.x + b.w + 6, y: b.y + b.h + 7 }], false, random(seedOf(`title${Math.round(b.w)}`)), 1.6);
