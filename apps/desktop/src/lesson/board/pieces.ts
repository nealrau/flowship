/*
 * The pieces on the board as page elements: each has a place, a layer its
 * strokes are drawn on, and parts that can be pointed at. A piece can be
 * built again for a narrower board and looks the same.
 */
import type { CreateModel, ModelPart, ModelView } from '../models/types';
import type { LessonOp, ModelSpec, Place } from '../ops';
import { CAPS, buildShapes, captionItems, findPart, inkOf, PEN, sketchFrame, sketchRoom, str, type Built, type Part, type SketchFrame } from './build';
import { bounds, box, handBox, random, seedOf, shift, union, type Box, type Pt } from './geometry';
import { findWords, handwrite, plain, type HandText } from './hand';
import { judge, underline } from './marks';
import { svg, Track, writeItems, type Item, type PenMoved } from './pen';
import type { Room } from './room';
import type { Targetable } from './targets';
import type { Action, AskOp } from '../player';

/** What every piece needs from the board. */
export interface Desk {
  /** Reduce Motion: things appear instead of being drawn. */
  still(): boolean;
  dark(): boolean;
  /** Where the pen is, or null when nobody holds it. */
  pen(): Pt | null;
  moved: PenMoved;
  models(): Promise<CreateModel>;
  /** A 3D model stands on the board. */
  onModel(): void;
  onChoose(choice: number): void;
  /** Tells when an element comes into view and leaves it. */
  watch(el: Element, seen: (visible: boolean) => void): () => void;
}

export abstract class Piece implements Targetable {
  readonly el = document.createElement('section');
  protected svg = svg('svg');
  protected layer = svg('g');
  box: Box = box(0, 0, 0, 0);
  /** A line of writing, which stands close to the one above it. */
  readonly line: boolean = false;
  w = 0;
  h = 0;

  constructor(
    readonly id: string,
    readonly place: Place | undefined,
    protected readonly desk: Desk,
  ) {
    this.el.className = 'lesson-piece';
    this.svg.setAttribute('aria-hidden', 'true');
    this.svg.append(this.layer);
    this.el.append(this.svg);
  }

  /** Works the piece out for this much width. */
  abstract build(room: number): void;
  abstract play(): Action;
  /** What is drawn of it, without the space around: a mark fits this. */
  get ink(): Box {
    return this.box;
  }

  abstract part(name: string): { box: Box; round?: boolean; frame?: Box } | null;
  abstract words(text: string): Box[] | null;
  /** Fills in what it covers. */
  occupy(room: Room): void {
    room.solid(this.box);
  }

  put(at: Box): void {
    this.box = at;
    this.el.style.transform = `translate(${at.x}px, ${at.y}px)`;
    this.el.style.width = `${at.w}px`;
    this.el.style.height = `${at.h}px`;
  }

  protected clear(): void {
    this.layer.remove();
    this.layer = svg('g');
    this.svg.append(this.layer);
  }

  protected name(alt: string, role = 'img'): void {
    this.el.setAttribute('role', role);
    this.el.setAttribute('aria-label', alt);
  }

  protected track(items: readonly Item[], layer = this.layer): Track {
    return new Track(layer, items, { origin: this.box, pen: this.desk.pen(), moved: this.desk.moved, still: this.desk.still() });
  }

  /** Goes on after a pause. */
  resume(): void {}
  pause(): void {}
  /** Stops and frees what it holds; its picture stays where it can. */
  halt(): void {}
  theme(): void {}
  dispose(): void {
    this.halt();
    this.el.remove();
  }
}

/** Anything drawn whole from one op: writing, Lewis structures, diagrams, plots. */
export class DrawnPiece extends Piece {
  protected built: Built | null = null;

  constructor(
    id: string,
    place: Place | undefined,
    desk: Desk,
    private readonly make: (room: number) => Built,
    private readonly solid = false,
    override readonly line = false,
  ) {
    super(id, place, desk);
  }

  build(room: number): void {
    this.clear();
    this.built = this.make(room);
    this.w = this.built.w;
    this.h = this.built.h;
    this.name(this.built.alt);
  }

  get items(): readonly Item[] {
    return this.built?.items ?? [];
  }

  /** The layer it is drawn on. */
  get ground(): SVGGElement {
    return this.layer;
  }

  override get ink(): Box {
    const lines = this.built!.items.flatMap((i) => (i.kind === 'ink' && !i.group?.startsWith('resonance') ? [bounds(i.line)] : []));
    const all = [...lines, ...this.built!.texts.flatMap((t) => t.text.words.map((w) => shift(w.box, t.x, t.y)))];
    return all.length ? shift(union(all), this.box.x, this.box.y) : this.box;
  }

  play(): Action {
    return this.track(this.built!.items);
  }

  part(name: string) {
    const p = findPart(this.built!.parts, name);
    return p ? { box: shift(p.box, this.box.x, this.box.y), round: p.round } : null;
  }

  words(text: string): Box[] | null {
    for (const t of this.built!.texts) {
      const found = findWords(t.text, text);
      if (found) return found.map((b) => shift(b, this.box.x + t.x, this.box.y + t.y));
    }
    return null;
  }

  override occupy(room: Room): void {
    if (this.solid) room.soft(this.box);
    for (const i of this.built!.items) if (i.kind === 'ink') room.ink(i.line, this.box.x, this.box.y);
    for (const t of this.built!.texts) for (const w of t.text.words) room.solid(shift(w.box, this.box.x + t.x, this.box.y + t.y));
  }
}

/**
 * A drawing that grows: `draw` ops add shapes to it. Models sometimes draw
 * outside the space they asked for, so the frame shows everything that is
 * known to come, and grows if something later still does not fit.
 */
export class SketchPiece extends Piece {
  private shapes: unknown[] = [];
  private frame: SketchFrame = { w: 0, h: 0, scale: 1, x: 0, y: 0 };
  private parts: Part[] = [];
  private texts: Built['texts'] = [];
  private items: Item[] = [];
  private caption: ReturnType<typeof captionItems> = null;
  private taken = sketchRoom();
  private readonly coming: unknown[];
  private readonly seed: number;

  constructor(
    private readonly op: Extract<LessonOp, { op: 'sketch' }>,
    desk: Desk,
    /** Shapes that have arrived and are not drawn yet. */
    coming: readonly unknown[] = [],
  ) {
    super(str(op.id), op.place, desk);
    this.coming = [...coming];
    this.seed = seedOf(`${op.id}${op.w}`) % 100_000;
  }

  build(room: number): void {
    this.frame = sketchFrame(this.op, room, [...this.shapes, ...this.coming]);
    this.caption = captionItems(this.op.caption, this.frame.w, this.frame.h + 8);
    this.w = this.frame.w;
    this.h = this.frame.h + (this.caption ? this.caption.h + 8 : 0);
    this.redo();
    this.name(this.alt());
  }

  /** These shapes reach outside the frame. They are kept in mind for the next `build`. */
  outgrows(shapes: unknown): boolean {
    const list = Array.isArray(shapes) ? shapes : [];
    const now = sketchFrame(this.op, this.frame.w, [...this.shapes, ...this.coming]);
    const then = sketchFrame(this.op, this.frame.w, [...this.shapes, ...this.coming, ...list]);
    if (then.x === now.x && then.y === now.y && Math.abs(then.scale - now.scale) < now.scale * 0.005 && Math.abs(then.h - now.h) < 1) return false;
    this.coming.push(...list);
    return true;
  }

  private redo(): void {
    this.clear();
    this.taken = sketchRoom();
    const all = buildShapes(this.shapes, this.frame, this.seed, this.taken);
    this.parts = all.parts;
    this.texts = all.texts;
    this.items = [...all.items, ...(this.shapes.length ? (this.caption?.items ?? []) : [])];
  }

  /** Everything so far at once (a board laid out again). A new sketch is an empty space: nothing to draw yet. */
  play(): Action {
    return this.track(this.items);
  }

  add(shapes: unknown, room: Room): Action {
    const list = Array.isArray(shapes) ? shapes : [];
    const first = this.shapes.length;
    // The caption is written once there is something over it.
    const caption = first === 0 ? (this.caption?.items ?? []) : [];
    this.shapes.push(...list);
    const more = buildShapes(list, this.frame, this.seed + first, this.taken);
    this.parts.push(...more.parts);
    this.texts.push(...more.texts);
    this.items.push(...more.items, ...caption);
    this.fill(more.items, more.texts, room);
    this.name(this.alt());
    const layer = svg('g');
    this.layer.append(layer);
    return this.track([...more.items, ...caption], layer);
  }

  /** Where the shapes just added are, for the camera. */
  get drawn(): Box {
    return this.box;
  }

  private alt(): string {
    const said = this.texts.map((t) => t.text.words.map((w) => w.text).join(' '));
    return [plain(str(this.op.caption)) || 'Sketch', said.length ? `Labels: ${said.join(', ')}` : ''].filter(Boolean).join('. ');
  }

  private fill(items: readonly Item[], texts: Built['texts'], room: Room): void {
    for (const i of items) if (i.kind === 'ink' && !i.under) room.ink(i.line, this.box.x, this.box.y);
    for (const t of texts) for (const w of t.text.words) room.solid(shift(w.box, this.box.x + t.x, this.box.y + t.y));
  }

  override occupy(room: Room): void {
    room.soft(box(this.box.x, this.box.y, this.frame.w, this.frame.h));
    this.fill(this.items, this.texts, room);
    this.expect(this.coming, room);
  }

  /** Shapes on their way: notes keep clear of where they will be. */
  expect(shapes: readonly unknown[], room: Room): void {
    const next = buildShapes(shapes, this.frame, this.seed);
    this.fill(next.items, next.texts, room);
  }

  part(name: string) {
    const p = findPart(this.parts, name);
    return p ? { box: shift(p.box, this.box.x, this.box.y), round: p.round } : null;
  }

  words(text: string): Box[] | null {
    for (const t of this.texts) {
      const found = findWords(t.text, text);
      if (found) return found.map((b) => shift(b, this.box.x + t.x, this.box.y + t.y));
    }
    if (!this.caption) return null;
    const found = findWords(this.caption.text, text);
    return found?.map((b) => shift(b, this.box.x + this.caption!.x, this.box.y + this.frame.h + 8)) ?? null;
  }
}

/** The lesson's title, there at once, with the pencil's line under it. */
export class TitlePiece extends Piece {
  private text: HandText | null = null;

  constructor(
    public title: string,
    desk: Desk,
  ) {
    super('title', undefined, desk);
    this.el.classList.add('lesson-title');
  }

  build(room: number): void {
    this.clear();
    const cap = room < 620 ? CAPS.title * 0.8 : CAPS.title;
    this.text = handwrite(this.title, { cap, maxWidth: room });
    this.w = this.text.w;
    this.h = this.text.h + 8;
    const words = svg('g');
    this.layer.append(words);
    new Track(words, writeItems(this.text, inkOf('ink'), PEN.title)).finish();
    this.el.setAttribute('role', 'heading');
    this.el.setAttribute('aria-level', '1');
    this.el.setAttribute('aria-label', this.title);
  }

  play(): Action {
    const line = svg('g');
    this.layer.append(line);
    const last = this.text!.words.at(-1)?.box;
    // Under the last line of a title that wraps.
    const row = union(this.text!.words.map((w) => w.box).filter((b) => last && b.y + b.h > last.y + 2));
    return this.track([{ kind: 'ink', line: underline(row), color: inkOf('orange'), width: 3, speed: 0.6 }], line);
  }

  part() {
    return null;
  }

  words(text: string): Box[] | null {
    const found = this.text ? findWords(this.text, text) : null;
    return found?.map((b) => shift(b, this.box.x, this.box.y)) ?? null;
  }
}

/** Plain words in the interface's font: what the learner asked, or why something could not be drawn. */
export class TextPiece extends Piece {
  constructor(
    id: string,
    private readonly text: string,
    desk: Desk,
    private readonly kind: 'request' | 'problem' | 'source' = 'problem',
    place?: Place,
  ) {
    super(id, place, desk);
    const p = document.createElement('p');
    p.className = `lesson-${kind}`;
    p.textContent = text;
    this.el.append(p);
  }

  build(room: number): void {
    const p = this.el.lastElementChild as HTMLElement;
    p.style.maxWidth = `${Math.min(room, 620)}px`;
    this.w = Math.ceil(p.offsetWidth);
    this.h = Math.ceil(p.offsetHeight);
  }

  play(): Action {
    const p = this.el.lastElementChild as HTMLElement;
    return fade(p, 160);
  }

  part() {
    return null;
  }

  words() {
    return null;
  }
}

const fade = (el: HTMLElement, ms: number): Action => ({
  ms,
  seek: (t) => {
    el.style.opacity = t >= ms ? '' : String(t / ms);
  },
  finish: () => {
    el.style.opacity = '';
  },
});

/** An equation: real math type, uncovered left to right as the pencil passes over it. */
export class EquationPiece extends Piece {
  private readonly math = document.createElement('div');

  constructor(
    id: string,
    place: Place | undefined,
    desk: Desk,
    private readonly tex: string,
    html: string,
  ) {
    super(id, place, desk);
    this.math.className = 'lesson-math';
    // MathML that temml made from the source, which it escapes; commands that could carry a link are off (trust: false).
    this.math.innerHTML = html;
    this.el.append(this.math);
  }

  build(room: number): void {
    Object.assign(this.math.style, { fontSize: '', marginLeft: '' });
    const w = this.width();
    if (w > room) this.math.style.fontSize = `${Math.max(14, Math.floor((31 * room) / w))}px`;
    this.w = this.width();
    this.h = Math.ceil(this.math.offsetHeight);
    this.name(`Equation: ${this.tex}`);
  }

  /** The width of what is drawn, moved to start at the left edge. WebKit centres a formula with a root in a box wider than it. */
  private width(): number {
    this.math.style.marginLeft = '';
    const all = [...this.math.querySelectorAll('mi, mn, mo, mtext, msqrt, mfrac')].map((el) => el.getBoundingClientRect()).filter((r) => r.width > 0);
    if (!all.length) return Math.ceil(this.math.offsetWidth);
    const left = Math.min(...all.map((r) => r.left));
    this.math.style.marginLeft = `${(this.math.getBoundingClientRect().left - left).toFixed(1)}px`;
    return Math.ceil(Math.max(...all.map((r) => r.right)) - left);
  }

  play(): Action {
    const { w, h } = this;
    const seek = (t: number) => {
      this.math.style.clipPath = t >= 1 ? '' : `inset(-12px ${(w * (1 - t)).toFixed(1)}px -12px -6px)`;
    };
    if (!this.desk.still()) seek(0);
    const path = (t: number): Pt => ({ x: w * t, y: h * (0.5 + 0.26 * Math.sin((w * t) / 8)) });
    if (this.desk.still()) return fade(this.math, 140);
    return this.track([{ kind: 'act', ms: Math.max(380, Math.min(1900, w * 3.4)), seek, path }]);
  }

  part(name: string) {
    return this.find(name);
  }

  words(text: string): Box[] | null {
    const found = this.find(text);
    return found ? [found.box] : null;
  }

  /** A symbol or a group in the equation, by how it reads: "c", "c^2". */
  private find(name: string): { box: Box } | null {
    const flat = (s: string) => s.replace(/[\s{}^_\\\u2061-\u2064]/g, '').toLowerCase();
    const want = flat(name);
    if (!want) return null;
    const home = this.el.getBoundingClientRect();
    for (const el of this.math.querySelectorAll('mi, mn, mo, mtext, msup, msub, msubsup, mfrac, msqrt, mrow')) {
      if (flat(el.textContent ?? '') !== want) continue;
      const r = el.getBoundingClientRect();
      if (r.width > 0) return { box: box(this.box.x + r.left - home.left, this.box.y + r.top - home.top, r.width, r.height) };
    }
    return null;
  }
}

const FRAME_INSET = 5;

/** A 3D model in a pencil-drawn frame. Its code loads on first use, and it only draws while it is seen. */
export class ModelPiece extends Piece {
  private readonly stage = document.createElement('div');
  private readonly said = document.createElement('p');
  private readonly again = document.createElement('button');
  private canvas: HTMLCanvasElement | null = null;
  private view: ModelView | null = null;
  private items: Item[] = [];
  private size = { w: 0, h: 0 };
  private caption: ReturnType<typeof captionItems> = null;
  private visible = true;
  private paused = false;
  private unwatch: () => void;
  private run = 0;
  private problem: string | null = null;
  /** Settled when the model stands, or could not be built. */
  ready: Promise<void> = Promise.resolve();

  constructor(
    id: string,
    place: Place | undefined,
    desk: Desk,
    private readonly spec: ModelSpec,
    private readonly label: string,
    /** The reset button's icon, drawn by the page. */
    private readonly icon: () => SVGElement,
  ) {
    super(id, place, desk);
    this.stage.className = 'lesson-model';
    this.said.className = 'lesson-model-part';
    this.said.hidden = true;
    this.again.type = 'button';
    this.again.className = 'lesson-model-reset';
    this.again.title = 'Reset the view';
    this.again.setAttribute('aria-label', 'Reset the view');
    this.again.hidden = true;
    this.again.append(icon());
    this.again.addEventListener('click', () => void this.load(0));
    this.stage.append(this.said, this.again);
    this.el.prepend(this.stage);
    this.unwatch = desk.watch(this.el, (visible) => {
      this.visible = visible;
      this.drive();
    });
  }

  build(room: number): void {
    this.clear();
    const w = Math.min(room, 430);
    const h = Math.round(Math.max(250, Math.min(330, w * 0.76)));
    this.size = { w, h };
    this.caption = captionItems(this.label, w, h + 8);
    this.w = w;
    this.h = h + (this.caption ? this.caption.h + 8 : 0);
    this.items = [{ kind: 'ink', line: handBox(box(1, 1, w - 2, h - 2), random(seedOf(this.id)), 8), color: 'var(--ink-faint)', width: 1.6, speed: 3.4 }, ...(this.caption?.items ?? [])];
    Object.assign(this.stage.style, { width: `${w - FRAME_INSET * 2}px`, height: `${h - FRAME_INSET * 2}px`, left: `${FRAME_INSET}px`, top: `${FRAME_INSET}px` });
    this.view?.resize(w - FRAME_INSET * 2, h - FRAME_INSET * 2);
    this.name(this.view?.summary || plain(this.label) || '3D model', 'group');
  }

  play(): Action {
    const drawn = this.track(this.items);
    if (!this.view && this.problem === null) this.ready = this.load(this.desk.still() ? 0 : 900);
    // The pencil stays with the model while it builds up.
    const hold = this.desk.still() ? 0 : 750;
    return { ms: drawn.ms + hold, seek: (t) => drawn.seek(Math.min(t, drawn.ms)), finish: () => drawn.finish() };
  }

  private async load(reveal: number): Promise<void> {
    const run = ++this.run;
    this.free();
    try {
      const createModel = await this.desk.models();
      if (run !== this.run) return;
      const canvas = document.createElement('canvas');
      canvas.tabIndex = 0;
      const [w, h] = [this.size.w - FRAME_INSET * 2, this.size.h - FRAME_INSET * 2];
      canvas.style.width = `${w}px`;
      canvas.style.height = `${h}px`;
      this.stage.prepend(canvas);
      this.canvas = canvas;
      this.view = createModel(canvas, this.spec, { dark: this.desk.dark(), reducedMotion: this.desk.still(), onPick: (part) => this.pick(part) });
      this.view.resize(w, h);
      this.view.reveal(reveal);
      this.again.hidden = false;
      canvas.setAttribute('aria-label', `${this.view.summary}. Drag to turn it.`);
      canvas.setAttribute('role', 'img');
      this.name(this.view.summary || plain(this.label), 'group');
      this.drive();
      this.desk.onModel();
    } catch (e) {
      if (run !== this.run) return;
      this.free();
      this.problem = e instanceof Error && e.message ? e.message : 'This model could not be built.';
      const p = document.createElement('p');
      p.className = 'lesson-problem';
      p.textContent = this.problem;
      this.stage.append(p);
      this.stage.classList.add('lesson-model-empty');
    }
  }

  private pick(part: ModelPart | null): void {
    this.said.hidden = part === null;
    this.said.textContent = part?.label ?? '';
  }

  private drive(): void {
    if (!this.view) return;
    if (this.visible && !this.paused) this.view.resume();
    else this.view.pause();
  }

  get showing(): boolean {
    return this.view !== null && this.visible && !this.paused;
  }

  light(part: string | null): void {
    this.view?.light(part);
    const found = part ? this.view?.parts.find((p) => p.id.toLowerCase() === part.toLowerCase() || p.label.toLowerCase() === part.toLowerCase()) : null;
    this.pick(found ?? null);
  }

  /** Where a part is now, on the board. */
  locate(name: string): { x: number; y: number; r: number } | null {
    const p = this.view?.locate(name);
    return p ? { x: this.box.x + FRAME_INSET + p.x, y: this.box.y + FRAME_INSET + p.y, r: p.r } : null;
  }

  part(name: string) {
    const p = this.locate(name);
    if (!p) return null;
    const r = Math.max(6, p.r);
    return { box: box(p.x - r, p.y - r, r * 2, r * 2), round: true, frame: box(this.box.x, this.box.y, this.size.w, this.size.h) };
  }

  override occupy(room: Room): void {
    room.veil(box(this.box.x, this.box.y, this.size.w, this.size.h));
    if (this.caption) for (const w of this.caption.text.words) room.solid(shift(w.box, this.box.x + this.caption.x, this.box.y + this.size.h + 8));
  }

  words() {
    return null;
  }

  override resume(): void {
    this.paused = false;
    this.drive();
  }

  override pause(): void {
    this.paused = true;
    this.drive();
  }

  override theme(): void {
    this.view?.setTheme(this.desk.dark());
    this.view?.setReducedMotion(this.desk.still());
  }

  private free(): void {
    this.view?.pause();
    this.view?.dispose();
    this.view = null;
    this.canvas?.remove();
    this.canvas = null;
    this.again.hidden = true;
    this.said.hidden = true;
    this.stage.classList.remove('lesson-model-empty');
    this.stage.querySelector('.lesson-problem, .lesson-model-show')?.remove();
  }

  /** Frees the 3D code's memory; a button brings the model back if the learner wants it. */
  override halt(): void {
    const had = this.view !== null;
    this.run += 1;
    this.free();
    if (!had) return;
    const show = document.createElement('button');
    show.type = 'button';
    show.className = 'lesson-model-show';
    show.textContent = 'Show the model';
    show.addEventListener('click', () => {
      this.paused = false;
      void this.load(0);
    });
    this.stage.append(show);
    this.stage.classList.add('lesson-model-empty');
  }

  override dispose(): void {
    this.unwatch();
    super.dispose();
  }
}

/** A question to the learner, written by the pencil. Each choice is a real button under its handwriting. */
export class AskPiece extends Piece {
  private items: Item[] = [];
  private choices: Box[] = [];
  private buttons: HTMLButtonElement[] = [];
  private why: { items: Item[]; h: number } | null = null;
  /** Undefined while it waits. */
  private picked: number | null | undefined;

  constructor(
    readonly op: AskOp,
    desk: Desk,
  ) {
    super('', undefined, desk);
    this.el.classList.add('lesson-ask');
    const list = Array.isArray(op.choices) ? op.choices : [];
    this.buttons = list.map((choice, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'lesson-choice';
      b.setAttribute('aria-label', plain(str(choice)));
      b.addEventListener('click', () => this.picked === undefined && desk.onChoose(i));
      return b;
    });
    // Buttons lie under the ink, so the ink stays crisp and the whole row can be pressed.
    this.el.prepend(...this.buttons);
  }

  build(room: number): void {
    this.clear();
    const question = handwrite(str(this.op.text), { cap: CAPS.text, maxWidth: Math.min(room, 640) });
    this.items = writeItems(question, inkOf('ink'), PEN.text, 0, 0, 'q', 1.3);
    let y = question.h + 8;
    let w = question.w;
    this.choices = this.op.choices.map((choice, i) => {
      const letter = handwrite(String.fromCharCode(65 + i), { cap: 17 });
      const text = handwrite(str(choice), { cap: 18, maxWidth: Math.min(room, 600) - 66 });
      const ink = union(text.words.map((b) => b.box));
      this.items.push(...writeItems(letter, 'var(--ink-faint)', PEN.note, 6, y + 4, `k${i}`, 1.6), ...writeItems(text, inkOf('ink'), PEN.note, 46, y + 2, `c${i}`, 1.6));
      const row = box(0, y, 46 + text.w + 22, Math.max(40, text.h + 6));
      Object.assign(this.buttons[i]!.style, { left: '0px', top: `${row.y}px`, width: `${row.w}px`, height: `${row.h}px` });
      y += row.h + 2;
      w = Math.max(w, row.w);
      return shift(ink, 46, row.y + 2);
    });
    const why = str(this.op.why);
    const said = why ? handwrite(why, { cap: CAPS.note + 1, maxWidth: Math.min(room, 600) }) : null;
    this.why = said ? { items: writeItems(said, 'var(--ink-muted)', PEN.note, 10, y + 8, 'why', 1.5), h: said.h + 8 } : null;
    this.w = w;
    // Room for the answer is kept from the start, so nothing moves when it comes.
    this.h = y + (this.why?.h ?? 0);
    this.name(plain(str(this.op.text)), 'group');
  }

  play(): Action {
    const question = this.track(this.items);
    if (this.picked === undefined) return question;
    const verdict = this.verdict();
    return { ms: 0, seek: () => {}, finish: () => (question.finish(), verdict.finish()) };
  }

  /** Rings the right answer and strikes a wrong one, then writes why. */
  answer(picked: number | null): Action {
    this.picked = picked;
    this.buttons.forEach((b, i) => {
      b.disabled = true;
      if (i === this.op.answer) b.setAttribute('aria-label', `${plain(str(this.op.choices[i]))}, the answer`);
    });
    return this.verdict();
  }

  private verdict(): Action {
    const { answer } = this.op;
    const wrong = this.picked !== null && this.picked !== undefined && this.picked !== answer ? (this.choices[this.picked] ?? null) : null;
    const g = svg('g');
    this.layer.append(g);
    return this.track([...judge(this.choices[answer] ?? null, wrong), ...(this.why?.items ?? [])], g);
  }

  /** The learner went on without answering. */
  close(): void {
    if (this.picked !== undefined) return;
    this.buttons.forEach((b) => (b.disabled = true));
  }

  /** The number keys pick too. */
  press(choice: number): void {
    if (this.picked === undefined && this.buttons[choice] && !this.buttons[choice].disabled) this.desk.onChoose(choice);
  }

  part(name: string) {
    const i = this.op.choices.findIndex((c) => str(c).toLowerCase() === name.trim().toLowerCase());
    return i >= 0 ? { box: shift(this.choices[i]!, this.box.x, this.box.y) } : null;
  }

  words() {
    return null;
  }
}

