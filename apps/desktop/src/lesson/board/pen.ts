/*
 * The pen: plays strokes onto an SVG layer, one after another. A track is
 * the whole of one drawing; `seek` shows it as it is after that long. Only
 * the stroke being drawn changes in a frame. Finished strokes are folded into
 * one still path a group (a word, a shape), so a full board costs nothing.
 *
 * A hand slows down in bends and at corners and speeds up on the straights,
 * so each point of a stroke has its own time.
 */
import type { Action } from '../player';
import { fittsMs, motionPoint } from '../../components/cursor-motion';
import { lengthOf, type Line, type Pt } from './geometry';
import { isRun, SYSTEM_FONT, type HandText, type SystemRun } from './hand';

export type Tool = 'pencil' | 'highlighter' | 'eraser' | 'pointer';

export type Item =
  | {
      kind: 'ink';
      line: Line;
      color: string;
      width: number;
      /** Strokes of one group share one path: a word, a shape. */
      group?: string;
      opacity?: number;
      dash?: string;
      tool?: Tool;
      /** The outline it stays inside: a wash in its shape. */
      within?: Line;
      /** How much faster than writing: 1 is handwriting. */
      speed?: number;
      /** Drawn under what is there already. */
      under?: boolean;
    }
  | { kind: 'run'; run: SystemRun; color: string; group?: string }
  /** Anything else that happens over time. The pencil follows `path`. */
  | { kind: 'act'; ms: number; seek: (t: number) => void; path?: (t: number) => Pt; tool?: Tool };

/** Where the pen is now, in board pixels. `down` is true while it touches the board. */
export type PenMoved = (at: Pt, tool: Tool, down: boolean) => void;

const NS = 'http://www.w3.org/2000/svg';
export const svg = <K extends keyof SVGElementTagNameMap>(name: K, attrs: Record<string, string | number> = {}): SVGElementTagNameMap[K] => {
  const el = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  return el;
};

/** Pixels a second for handwriting. */
const PEN_SPEED = 560;
/** A bend costs this many pixels of travel a radian. */
const BEND_COST = 2.4;
const LONGEST_STROKE_MS = 1100;

const round = (v: number) => Math.round(v * 10) / 10;

export function pathOf(line: Line, points = line.length / 2): string {
  if (points < 1) return '';
  let d = `M${round(line[0]!)} ${round(line[1]!)}`;
  // A dot still needs a segment for its round cap to show.
  if (points === 1) return `${d}h0.01`;
  for (let i = 1; i < points; i++) d += `L${round(line[i * 2]!)} ${round(line[i * 2 + 1]!)}`;
  return d;
}

/** The share of a stroke's time (0 to 1) at which the pen reaches each of its points. */
export function timing(line: Line): number[] {
  const n = line.length / 2;
  const out = [0];
  let sum = 0;
  for (let i = 1; i < n; i++) {
    const dx = line[i * 2]! - line[i * 2 - 2]!;
    const dy = line[i * 2 + 1]! - line[i * 2 - 1]!;
    let cost = Math.hypot(dx, dy);
    if (i > 1) {
      const px = line[i * 2 - 2]! - line[i * 2 - 4]!;
      const py = line[i * 2 - 1]! - line[i * 2 - 3]!;
      cost += Math.abs(Math.atan2(px * dy - py * dx, px * dx + py * dy)) * BEND_COST;
    }
    sum += cost;
    out.push(sum);
  }
  return sum === 0 ? out.map(() => 0) : out.map((v) => v / sum);
}

/** Starts and lands softly on a long stroke; a letter is too short for it to matter. */
const ease = (t: number, length: number): number => {
  const k = Math.min(0.55, length / 700);
  return t * (1 - k) + t * t * (3 - 2 * t) * k;
};

export const strokeMs = (line: Line, speed = 1): number => Math.max(26, Math.min(LONGEST_STROKE_MS, (lengthOf(line) / (PEN_SPEED * speed)) * 1000 + 14));

/** Lifting the pen to the next stroke: quick inside a word, the cursor's own glide across the board. */
export const liftMs = (distance: number): number => (distance < 1 ? 0 : distance < 60 ? 12 + distance * 0.95 : fittsMs(distance, 24) * 0.9);

interface Step {
  item: Item;
  /** When the lift to it starts, when it starts, when it ends. */
  from: number;
  at: number;
  end: number;
  start: Pt;
  stop: Pt;
  times: number[];
  length: number;
}

export interface TrackOptions {
  /** The layer's place on the board, added to what `pen` hears. */
  origin?: Pt;
  /** Where the pen is when this starts. */
  pen?: Pt | null;
  moved?: PenMoved;
  /** Reduce Motion: everything appears together in a short fade. */
  still?: boolean;
}

export class Track implements Action {
  ms = 0;
  private steps: Step[] = [];
  private next = 0;
  private live: SVGPathElement | null = null;
  private drawn = 0;
  private liveD = '';
  private groups = new Map<string, { el: SVGPathElement; d: string }>();
  private runs = new Map<Item, { el: SVGTextElement; clip: SVGRectElement }>();
  private clipped = new Set<Line>();
  private done = false;

  constructor(
    private readonly layer: SVGGElement,
    items: readonly Item[],
    private readonly options: TrackOptions = {},
  ) {
    const o = options.origin ?? { x: 0, y: 0 };
    let pen = options.pen ? { x: options.pen.x - o.x, y: options.pen.y - o.y } : null;
    let t = 0;
    for (const item of items) {
      if (item.kind === 'ink' && item.line.length < 2) continue;
      const [start, stop] = ends(item);
      const from = t;
      const lift = pen && start ? liftMs(Math.hypot(start.x - pen.x, start.y - pen.y)) : 0;
      const ms = item.kind === 'ink' ? strokeMs(item.line, item.speed) : item.kind === 'run' ? Math.max(160, item.run.w * 2.1) : item.ms;
      t += lift + ms;
      this.steps.push({ item, from, at: from + lift, end: t, start: start ?? pen ?? { x: 0, y: 0 }, stop: stop ?? pen ?? { x: 0, y: 0 }, times: item.kind === 'ink' ? timing(item.line) : [], length: item.kind === 'ink' ? lengthOf(item.line) : 0 });
      pen = stop ?? pen;
    }
    this.ms = options.still ? (this.steps.length ? 140 : 0) : t;
  }

  seek(ms: number): void {
    if (this.done) return;
    if (this.options.still) {
      if (this.next === 0) this.complete();
      this.layer.style.opacity = String(Math.min(1, this.ms ? ms / this.ms : 1));
      if (ms >= this.ms) this.end();
      return;
    }
    while (this.next < this.steps.length && ms >= this.steps[this.next]!.end) this.fold(this.steps[this.next++]!);
    const step = this.steps[this.next];
    if (!step) {
      const last = this.steps.at(-1);
      if (last) this.tell(last.stop, toolOf(last.item), false);
      this.end();
      return;
    }
    if (ms < step.at) {
      const from = this.next > 0 ? this.steps[this.next - 1]!.stop : this.penAtStart(step);
      const t = (ms - step.from) / (step.at - step.from);
      const d = Math.hypot(step.start.x - from.x, step.start.y - from.y);
      // Within a word the pen hops straight across; further than that it glides like Flow's cursor.
      const p = d < 60 ? { x: from.x + (step.start.x - from.x) * t, y: from.y + (step.start.y - from.y) * t } : motionPoint(from, step.start, t);
      this.tell(p, toolOf(step.item), false);
      return;
    }
    this.draw(step, step.end > step.at ? (ms - step.at) / (step.end - step.at) : 1);
  }

  finish(): void {
    if (this.done) return;
    this.complete();
    this.layer.style.opacity = '';
    this.end();
  }

  private penAtStart(step: Step): Pt {
    const { pen, origin = { x: 0, y: 0 } } = this.options;
    return pen ? { x: pen.x - origin.x, y: pen.y - origin.y } : step.start;
  }

  private complete(): void {
    while (this.next < this.steps.length) this.fold(this.steps[this.next++]!);
  }

  private end(): void {
    this.done = true;
    this.live?.remove();
    this.live = null;
    this.layer.style.opacity = '';
  }

  private tell(p: Pt, tool: Tool, down: boolean): void {
    const o = this.options.origin ?? { x: 0, y: 0 };
    this.options.moved?.({ x: p.x + o.x, y: p.y + o.y }, tool, down);
  }

  private draw(step: Step, t: number): void {
    const { item } = step;
    if (item.kind === 'act') {
      item.seek(t);
      if (item.path) this.tell(item.path(t), toolOf(item), true);
      return;
    }
    if (item.kind === 'run') {
      const shown = item.run.w * t;
      const r = this.runOf(item);
      r.clip.setAttribute('width', String(round(shown + 2)));
      if (item.run.rtl) r.clip.setAttribute('x', String(round(item.run.x + item.run.w - shown)));
      const x = item.run.rtl ? item.run.x + item.run.w - shown : item.run.x + shown;
      this.tell({ x, y: item.run.y - item.run.size * (0.32 + 0.3 * Math.sin(shown / 4)) }, 'pencil', true);
      return;
    }
    const { line } = item;
    const e = ease(t, step.length);
    const { times } = step;
    const path = this.liveOf(item);
    while (this.drawn < times.length && times[this.drawn]! <= e) {
      this.liveD += `${this.drawn === 0 ? 'M' : 'L'}${round(line[this.drawn * 2]!)} ${round(line[this.drawn * 2 + 1]!)}`;
      this.drawn += 1;
    }
    // The tip lies between two points, and the ink ends exactly there.
    const k = Math.min(this.drawn, times.length - 1);
    const j = Math.max(0, k - 1);
    const span = times[k]! - times[j]!;
    const f = span > 0 ? Math.max(0, Math.min(1, (e - times[j]!) / span)) : 1;
    const x = line[j * 2]! + (line[k * 2]! - line[j * 2]!) * f;
    const y = line[j * 2 + 1]! + (line[k * 2 + 1]! - line[j * 2 + 1]!) * f;
    path.setAttribute('d', `${this.liveD}L${round(x)} ${round(y)}`);
    this.tell({ x, y }, toolOf(item), true);
  }

  /** Puts a finished step into its still path. */
  private fold(step: Step): void {
    const { item } = step;
    if (item.kind === 'act') {
      item.seek(1);
      return;
    }
    if (item.kind === 'run') {
      const r = this.runOf(item);
      r.el.removeAttribute('clip-path');
      r.clip.parentElement?.remove();
      return;
    }
    this.live?.remove();
    this.live = null;
    this.drawn = 0;
    this.liveD = '';
    // Only strokes that look alike can share a path.
    const key = `${item.group ?? ''}|${item.color}|${item.width}|${item.opacity ?? 1}|${item.within ? clipFor(item.within) : ''}|${item.dash ?? ''}`;
    let g = this.groups.get(key);
    if (!g) {
      this.clip(item);
      const el = inkPath(item);
      if (item.group) el.dataset.group = item.group;
      if (item.under) this.layer.prepend(el);
      else this.layer.append(el);
      g = { el, d: '' };
      this.groups.set(key, g);
    }
    g.d += pathOf(item.line);
    g.el.setAttribute('d', g.d);
  }

  /** The clip path a wash needs, put on the layer once. */
  private clip(item: Extract<Item, { kind: 'ink' }>): void {
    if (!item.within || this.clipped.has(item.within)) return;
    this.clipped.add(item.within);
    const el = svg('clipPath', { id: clipFor(item.within) });
    el.append(svg('path', { d: `${pathOf(item.within)}Z` }));
    this.layer.append(el);
  }

  private liveOf(item: Extract<Item, { kind: 'ink' }>): SVGPathElement {
    if (!this.live) {
      this.clip(item);
      this.live = inkPath(item);
      if (item.under) this.layer.prepend(this.live);
      else this.layer.append(this.live);
    }
    return this.live;
  }

  private runOf(item: Extract<Item, { kind: 'run' }>): { el: SVGTextElement; clip: SVGRectElement } {
    let r = this.runs.get(item);
    if (!r) {
      const { run } = item;
      const id = `lesson-run-${++clips}`;
      const el = svg('text', { x: run.rtl ? run.x + run.w : run.x, y: run.y, 'font-size': run.size, 'clip-path': `url(#${id})` });
      el.style.fontFamily = SYSTEM_FONT;
      el.style.fill = item.color;
      if (run.rtl) el.style.direction = 'rtl';
      if (item.group) el.dataset.group = item.group;
      el.textContent = run.text;
      const clipPath = svg('clipPath', { id });
      const clip = svg('rect', { x: run.x - 1, y: run.y - run.size * 1.1, width: 0, height: run.size * 1.6 });
      clipPath.append(clip);
      this.layer.append(clipPath, el);
      r = { el, clip };
      this.runs.set(item, r);
    }
    return r;
  }
}

let clips = 0;
const clipIds = new WeakMap<Line, string>();
/** The clip path's id for an outline, the same one each time. */
function clipFor(outline: Line): string {
  let id = clipIds.get(outline);
  if (!id) {
    id = `lesson-clip-${++clips}`;
    clipIds.set(outline, id);
  }
  return id;
}

const toolOf = (item: Item): Tool => (item.kind === 'run' ? 'pencil' : (item.tool ?? 'pencil'));

function ends(item: Item): [Pt | null, Pt | null] {
  if (item.kind === 'ink') {
    const l = item.line;
    return [{ x: l[0]!, y: l[1]! }, { x: l[l.length - 2]!, y: l[l.length - 1]! }];
  }
  if (item.kind === 'run') {
    const { run } = item;
    const a = { x: run.x, y: run.y - run.size * 0.3 };
    const b = { x: run.x + run.w, y: a.y };
    return run.rtl ? [b, a] : [a, b];
  }
  return item.path ? [item.path(0), item.path(1)] : [null, null];
}

function inkPath(item: Extract<Item, { kind: 'ink' }>): SVGPathElement {
  const el = svg('path', { fill: 'none', 'stroke-width': item.width, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' });
  // A token, so ink follows the theme without drawing again.
  el.style.stroke = item.color;
  if (item.opacity !== undefined && item.opacity < 1) el.style.opacity = String(item.opacity);
  if (item.within) el.setAttribute('clip-path', `url(#${clipFor(item.within)})`);
  if (item.dash) el.setAttribute('stroke-dasharray', item.dash);
  return el;
}

/** Handwriting as pen items, moved to (dx, dy). Words are groups, so one can be erased or marked. */
export function writeItems(text: HandText, color: string, width: number, dx = 0, dy = 0, group = 'w', speed = 1): Item[] {
  return text.ink.map((i): Item =>
    isRun(i)
      ? { kind: 'run', run: { ...i, x: i.x + dx, y: i.y + dy }, color, group: `${group}${i.word}` }
      : { kind: 'ink', line: i.line.map((v, k) => (k % 2 ? v + dy : v + dx)), color, width, group: `${group}${i.word}`, speed },
  );
}
