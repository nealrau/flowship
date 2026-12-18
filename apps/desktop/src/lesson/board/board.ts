/*
 * The board itself: puts pieces on it, draws marks over them, moves the
 * camera and Flow's hand. The player (player.ts) decides when; this decides
 * where and how. Everything is kept as a list, so a new width lays the whole
 * board out again and draws it at once.
 */
import type { CreateModel } from '../models/types';
import type { LessonOp } from '../ops';
import type { Action, AskOp, Clock, Stage } from '../player';
import { buildDiagram, buildLewis, buildPlot, buildWrite, CAPS, PEN, str } from './build';
import { Camera } from './camera';
import { TeachingCursor } from './cursor';
import { Flow, LINE_GAP, ROW_GAP } from './flow';
import { bounds, box, centre, pad, scribble, random, union, type Box, type Pt } from './geometry';
import { handwrite, plain } from './hand';
import { buildConnect, buildMark, leaderLine, type Marked } from './marks';
import { fittsMs, motionPoint } from '../../components/cursor-motion';
import { AskPiece, DrawnPiece, EquationPiece, ModelPiece, SketchPiece, TextPiece, TitlePiece, type Desk, type Piece } from './pieces';
import { pathOf, svg, Track, writeItems, type PenMoved } from './pen';
import { Room } from './room';
import { resolveTarget, type Target } from './targets';

export interface BoardHost {
  /** The element that scrolls. */
  scroller: HTMLElement;
  /** An empty element inside it: the column the pieces stand in. */
  page: HTMLElement;
  clock: Clock;
  /** Motion is off (Reduce Motion, or the app's own switch). */
  still(): boolean;
  dark(): boolean;
  resetIcon(): SVGElement;
  onChoose(choice: number): void;
  onModel(): void;
  onFollow(following: boolean): void;
  /** Pixels at the bottom of the scroller covered by the bar. */
  covered(): number;
}

type MarkOp = Extract<LessonOp, { op: 'mark' }>;
type ConnectOp = Extract<LessonOp, { op: 'connect' }>;

type Entry = { piece: Piece } | { mark: MarkOp | ConnectOp; seed: string; about: string[]; els: SVGElement[]; kept: Box[]; followed: Followed | null };

/** A mark on a part of a 3D model, which moves as the model turns. */
interface Followed {
  model: ModelPiece;
  part: string;
  from: Pt;
  group: SVGGElement;
  mark: Box;
  leader: { el: SVGGElement; note: Box } | null;
}

/** The 3D code, the chemistry, the math: each is loaded when a lesson first needs it. */
class Library {
  temml: typeof import('temml').default | null = null;
  chem: typeof import('../models/chem') | null = null;
  expr: typeof import('../models/expr') | null = null;
  private model: Promise<CreateModel> | null = null;
  private loading = new Map<string, Promise<void>>();

  /** Loads what an op needs. Null when it is here already, or nothing is needed. */
  need(op: LessonOp): Promise<void> | null {
    if (op.op === 'eq' && !this.temml) return this.once('temml', async () => void (this.temml = (await import('temml')).default));
    if (op.op === 'lewis' && !this.chem) return this.once('chem', async () => void (this.chem = await import('../models/chem')));
    if (op.op === 'plot' && !this.expr) return this.once('expr', async () => void (this.expr = await import('../models/expr')));
    if (op.op === 'model') void this.models().catch(() => undefined);
    return null;
  }

  models(): Promise<CreateModel> {
    this.model ??= import('../models/index').then((m) => m.createModel);
    return this.model;
  }

  private once(name: string, load: () => Promise<void>): Promise<void> {
    let p = this.loading.get(name);
    if (!p) {
      p = load();
      // A failed load can be tried again by the next op.
      p.catch(() => this.loading.delete(name));
      this.loading.set(name, p);
    }
    return p;
  }
}

const library = new Library();

/** How far below the last piece the board goes on, as a share of the view. */
const BELOW = 0.5;

export class Board implements Stage {
  private readonly under = svg('svg', { class: 'lesson-layer' });
  private readonly pieces = document.createElement('div');
  private readonly over = svg('svg', { class: 'lesson-layer' });
  private readonly cursor = new TeachingCursor();
  private readonly camera: Camera;
  private flow = new Flow(0);
  private room = new Room(0);
  private entries: Entry[] = [];
  private byId = new Map<string, Piece>();
  /** Shapes that have arrived for each sketch, drawn or not. */
  private coming = new Map<string, unknown[]>();
  private title: TitlePiece | null = null;
  private width = 0;
  private count = 0;
  /** The player's action, wrapped so the board can end it early. */
  private live: { finish(): void } | null = null;
  /** What moves by itself between ops: the title's line, the hand settling. */
  private loose: { action: Action; at: number } | null = null;
  private cancelTick: (() => void) | null = null;
  private last = 0;
  private stopped = false;
  private paused = false;
  private stillFrames = 0;
  private readonly observers: { disconnect(): void }[] = [];
  private readonly seen = new Map<Element, (visible: boolean) => void>();
  private readonly sight: IntersectionObserver | null;
  private readonly desk: Desk;

  constructor(private readonly host: BoardHost) {
    const { page, scroller } = host;
    this.pieces.className = 'lesson-pieces';
    for (const layer of [this.under, this.over]) layer.setAttribute('aria-hidden', 'true');
    page.replaceChildren(this.under, this.pieces, this.over, this.cursor.el);
    this.camera = new Camera(scroller, host.clock, () => host.still(), host.onFollow);
    this.sight =
      typeof IntersectionObserver === 'undefined'
        ? null
        : new IntersectionObserver((list) => list.forEach((e) => this.seen.get(e.target)?.(e.isIntersecting)), { root: scroller, rootMargin: '80px' });
    this.desk = {
      still: host.still,
      dark: host.dark,
      pen: () => (this.cursor.visible ? this.cursor.at : null),
      moved: this.moved,
      models: () => library.models(),
      onModel: host.onModel,
      onChoose: host.onChoose,
      watch: (el, cb) => {
        this.seen.set(el, cb);
        this.sight?.observe(el);
        return () => {
          this.seen.delete(el);
          this.sight?.unobserve(el);
        };
      },
    };
    this.width = page.clientWidth;
    this.reset();
    if (typeof ResizeObserver !== 'undefined') {
      const size = new ResizeObserver(() => this.resize());
      size.observe(page);
      size.observe(scroller);
      this.observers.push(size);
    }
    const theme = new MutationObserver(() => this.theme());
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-motion'] });
    this.observers.push(theme);
    const dark = window.matchMedia?.('(prefers-color-scheme: dark)');
    dark?.addEventListener('change', this.theme);
    this.observers.push({ disconnect: () => dark?.removeEventListener('change', this.theme) });
  }

  /* ---------------------------------------------------------------- stage */

  open(title: string): void {
    this.reset();
    this.stopped = false;
    this.title = new TitlePiece(title, this.desk);
    const action = this.add(this.title);
    if (this.host.still()) action.finish();
    else {
      // The pencil is at work from the first frame.
      this.cursor.to({ x: this.title.box.x, y: this.title.box.y + this.title.box.h }, 'pencil');
      this.play(action);
    }
  }

  preload(op: LessonOp): void {
    if (op.op === 'draw' && Array.isArray(op.shapes)) {
      const on = str(op.on);
      this.coming.set(on, [...(this.coming.get(on) ?? []), ...op.shapes]);
      const sketch = this.find(on);
      if (sketch instanceof SketchPiece) sketch.expect(op.shapes, this.room);
    }
    library.need(op)?.catch(() => undefined);
  }

  begin(op: LessonOp): Action | null | Promise<Action | null> {
    const wait = library.need(op) ?? this.modelOf(op)?.ready;
    const go = () => {
      const action = this.make(op);
      return action ? this.lead(action) : null;
    };
    // A mark on a model waits for the model; everything else that is loaded starts now.
    if (wait && !(op.op !== 'eq' && op.op !== 'lewis' && op.op !== 'plot' && this.modelOf(op)?.showing)) return wait.then(go, go);
    return go();
  }

  request(text: string): void {
    this.closeAsks();
    const action = this.add(new TextPiece('', `You: ${text}`, this.desk, 'request'));
    this.play(action);
  }

  answered(op: AskOp, picked: number | null): Action | null {
    const piece = this.entries.findLast((e): e is { piece: AskPiece } => 'piece' in e && e.piece instanceof AskPiece && e.piece.op === op)?.piece;
    if (!piece) return null;
    this.camera.watch(piece.box, this.top());
    return this.lead(piece.answer(picked));
  }

  idle(on: boolean): void {
    if (this.host.still()) return;
    this.cursor.idle(on);
    if (on && !this.cursor.visible && this.title) this.cursor.show();
  }

  /** The lesson is over: Flow puts the pencil down. */
  rest(): void {
    this.settleLoose();
    this.cursor.hide();
  }

  pause(): void {
    this.paused = true;
    this.host.page.classList.add('lesson-paused');
    this.stopTicking();
    this.camera.stop();
    this.eachPiece((p) => p.pause());
  }

  resume(): void {
    this.stopped = false;
    this.paused = false;
    this.host.page.classList.remove('lesson-paused');
    this.eachPiece((p) => p.resume());
    this.tickSoon();
  }

  halt(): void {
    this.stopped = true;
    this.live = null;
    this.loose = null;
    this.stopTicking();
    this.camera.stop();
    this.cursor.hide();
    this.closeAsks();
    this.eachPiece((p) => p.halt());
    for (const e of this.entries) if ('mark' in e) e.followed = null;
  }

  /** The learner wants the camera back on Flow. */
  follow(): void {
    this.camera.follow();
  }

  /** A number key while a question waits. */
  press(choice: number): void {
    const ask = this.entries.findLast((e): e is { piece: AskPiece } => 'piece' in e && e.piece instanceof AskPiece)?.piece;
    ask?.press(choice);
  }

  /** The title has scrolled out of view. */
  titleGone(): boolean {
    return this.title !== null && this.host.scroller.scrollTop > this.title.box.y + this.title.box.h + this.top() - 12;
  }

  dispose(): void {
    this.halt();
    this.camera.dispose();
    for (const o of this.observers) o.disconnect();
    this.sight?.disconnect();
    this.eachPiece((p) => p.dispose());
    this.host.page.replaceChildren();
  }

  /* ---------------------------------------------------------------- pieces */

  private make(op: LessonOp): Action | null {
    // The title arrives during the first sentence. It takes no time and lets the pencil be.
    if (op.op === 'title') {
      this.retitle(str(op.text), Array.isArray(op.plan) ? op.plan.map(str).filter(Boolean) : []);
      return null;
    }
    this.settleLoose();
    const id = 'id' in op ? str(op.id) : '';
    switch (op.op) {
      case 'write':
        return str(op.text) ? this.add(new DrawnPiece(id, op.place, this.desk, (room) => buildWrite(op, room), false, op.as !== 'heading')) : null;
      case 'eq':
        return this.add(this.equation(op, id));
      case 'model':
        if (!op.model || typeof op.model !== 'object') return null;
        return this.add(new ModelPiece(id, op.place, this.desk, op.model, str(op.caption) || (op.model.kind === 'molecule' ? str(op.model.name) : ''), this.host.resetIcon));
      case 'lewis': {
        try {
          const molecule = library.chem!.molecule(op);
          return this.add(new DrawnPiece(id, op.place, this.desk, (room) => buildLewis(molecule, str(op.name), room)));
        } catch (e) {
          return this.sorry(e, id);
        }
      }
      case 'sketch':
        return this.add(new SketchPiece(op, this.desk, this.coming.get(id)));
      case 'draw': {
        const sketch = this.find(str(op.on));
        if (!(sketch instanceof SketchPiece)) return null;
        if (sketch.outgrows(op.shapes)) this.relay();
        this.camera.watch(this.focus(sketch.drawn), this.top());
        return sketch.add(op.shapes, this.room);
      }
      case 'diagram':
        return this.add(new DrawnPiece(id, op.place, this.desk, (room) => buildDiagram(op, room), true));
      case 'plot': {
        try {
          const compile = library.expr!.compile;
          buildPlot(op, 400, compile);
          return this.add(new DrawnPiece(id, op.place, this.desk, (room) => buildPlot(op, room, compile), true));
        } catch (e) {
          return this.sorry(e, id);
        }
      }
      case 'mark':
      case 'connect':
        return this.mark(op, true);
      case 'show':
        return this.showPart(op);
      case 'erase':
        return this.erase(str(op.on));
      case 'ask':
        return Array.isArray(op.choices) ? this.add(new AskPiece(op, this.desk)) : null;
      default:
        return null;
    }
  }

  private equation(op: Extract<LessonOp, { op: 'eq' }>, id: string): Piece {
    const tex = str(op.tex).replace(/^\$+|\$+$/g, '');
    try {
      const html = library.temml!.renderToString(tex, { displayMode: true, throwOnError: true, trust: false });
      return new EquationPiece(id, op.place, this.desk, tex, html);
    } catch {
      return new TextPiece(id, tex, this.desk, 'source', op.place);
    }
  }

  /** Something could not be drawn: one quiet line, and the lesson goes on. */
  private sorry(e: unknown, id: string): Action {
    return this.add(new TextPiece(id, e instanceof Error && e.message ? e.message : 'This could not be drawn.', this.desk));
  }

  private add(piece: Piece): Action {
    this.pieces.append(piece.el);
    this.entries.push({ piece });
    if (piece.id) this.byId.set(piece.id, piece);
    this.settle(piece);
    this.camera.watch(this.focus(piece.box), this.top());
    const action = piece.play();
    piece.occupy(this.room);
    return action;
  }

  /** Sizes a piece for the room there is and gives it its place. */
  private settle(piece: Piece): void {
    let room = this.flow.room(piece.place);
    piece.build(room);
    let place = piece.place;
    if (place === 'right' && (piece.w > room || room === this.width)) {
      place = room === this.width ? place : 'below';
      if (place === 'below') {
        room = this.width;
        piece.build(room);
      }
    }
    // Lines of writing under each other belong together.
    const before = this.entries.findLast((e): e is { piece: Piece } => 'piece' in e && e.piece !== piece)?.piece;
    piece.put(this.flow.add(piece.w, piece.h, place, piece.line && before?.line ? LINE_GAP : ROW_GAP));
    this.grow();
  }

  private retitle(text: string, plan: string[]): void {
    const title = this.title;
    if (title && text && text !== title.title) {
      title.title = text;
      this.relay();
      // The pencil was under the old words.
      if (this.cursor.visible) this.cursor.to({ x: title.box.x + title.box.w + 8, y: title.box.y + title.box.h }, 'pencil');
    }
    if (!plan.length || this.byId.has('plan')) return;
    // What is coming, in small writing under the title.
    const make = (room: number) => {
      const lines = plan.slice(0, 6).map((line, i) => ({ n: handwrite(`${i + 1}`, { cap: CAPS.note }), text: handwrite(line, { cap: CAPS.note, maxWidth: Math.min(room, 560) - 30 }) }));
      let y = 0;
      const items = [];
      const texts = [];
      for (const l of lines) {
        items.push(...writeItems(l.n, 'var(--ink-faint)', PEN.note, 2, y, `n${y}`, 1.7), ...writeItems(l.text, 'var(--ink-muted)', PEN.note, 30, y, `p${y}-`, 1.7));
        texts.push({ text: l.text, x: 30, y });
        y += l.text.h + 3;
      }
      return { w: 30 + Math.max(...lines.map((l) => l.text.w)), h: y, items, parts: [], texts, alt: `Plan: ${plan.map(plain).join(', ')}` };
    };
    const piece = new DrawnPiece('plan', undefined, this.desk, make);
    piece.el.classList.add('lesson-appear');
    this.pieces.append(piece.el);
    this.entries.push({ piece });
    this.byId.set(piece.id, piece);
    this.settle(piece);
    new Track(piece.ground, piece.items).finish();
    piece.occupy(this.room);
  }

  private find(id: string): Piece | undefined {
    return this.byId.get(id);
  }

  private modelOf(op: LessonOp): ModelPiece | null {
    if (op.op !== 'mark' && op.op !== 'show' && op.op !== 'connect') return null;
    for (const on of op.op === 'connect' ? [op.from, op.to] : [op.on]) {
      const target = typeof on === 'string' ? [...this.byId.keys()].filter((id) => on === id || on.startsWith(`${id}.`) || on.startsWith(`${id}:`)).sort((a, b) => b.length - a.length)[0] : undefined;
      const piece = target ? this.find(target) : undefined;
      if (piece instanceof ModelPiece) return piece;
    }
    return null;
  }

  /* ----------------------------------------------------------------- marks */

  private mark(op: MarkOp | ConnectOp, watch: boolean): Action | null {
    const look = (on: string) => resolveTarget(on, (id) => this.find(id));
    let made: Marked;
    let target: Target | null;
    const seed = `${op.op}${this.count++}`;
    if (op.op === 'mark') {
      target = look(op.on);
      if (!target) return null;
      let how = op.how;
      const asked = target.part === null && str(op.on) !== target.piece;
      if (asked && target.box.h > 120) {
        // The part is not there. Its note may name one that is; failing that, the note points at the piece instead of ringing all of it.
        const id = target.piece;
        const named = plain(str(op.note)).match(/[\p{L}\p{N}]{3,}/gu)?.map((word) => look(`${id}.${word}`)).find((t) => t?.part);
        if (named) target = named;
        else if (!str(op.note)) return null;
        else how = 'arrow';
      }
      made = buildMark({ ...op, how }, target, this.room, seed);
    } else {
      target = look(op.from);
      const to = look(op.to);
      if (!target || !to || target.piece === to.piece && target.part === to.part) return null;
      made = buildConnect(op, target, to, this.room, seed);
    }
    const groups = { under: svg('g'), marks: svg('g'), note: svg('g'), leader: svg('g') };
    const model = this.find(target.piece);
    // On a 3D model a highlight goes over the picture: nothing shows through from behind it.
    const onModel = op.op === 'mark' && model instanceof ModelPiece;
    (onModel ? this.over : this.under).append(groups.under);
    this.over.append(groups.leader, groups.marks, groups.note);
    const followed: Followed | null =
      onModel && target.part
        ? { model, part: target.part, from: centre(target.box), group: groups.marks, mark: union([target.box, ...(made.items.length ? [pad(target.box, 7)] : [])]), leader: made.note ? { el: groups.leader, note: made.note.box } : null }
        : null;
    const entry: Entry = { mark: op, seed, about: [target.piece, ...(op.op === 'connect' ? [look(op.to)!.piece] : [])], els: Object.values(groups), kept: [], followed };
    this.entries.push(entry);
    if (made.note) {
      this.room.solid(made.note.box);
      entry.kept.push(made.note.box);
    }
    for (const i of made.items) if (i.kind === 'ink') this.room.ink(i.line);
    // A ring may reach out of its piece; what comes next starts below it.
    if (op.op === 'mark') entry.kept.push(union([target.box, ...made.items.flatMap((i) => (i.kind === 'ink' ? [bounds(i.line)] : []))]));
    entry.kept.forEach((b) => this.flow.keep(b));
    this.grow();
    if (watch) this.camera.watch(this.focus(made.box), this.top());

    const still = this.host.still();
    let pen = this.desk.pen();
    const tracks: Track[] = [];
    for (const [items, layer] of [[made.under, groups.under], [made.items, groups.marks], [made.leader, groups.leader], [made.note?.items ?? [], groups.note]] as const) {
      if (!items.length) continue;
      const track = new Track(layer, items, { pen, moved: this.moved, still });
      tracks.push(track);
      const last = items.at(-1)!;
      if (last.kind === 'ink') pen = { x: last.line.at(-2)!, y: last.line.at(-1)! };
    }
    if (followed) this.tickSoon();
    return chain(tracks);
  }

  private showPart(op: Extract<LessonOp, { op: 'show' }>): Action | null {
    const piece = this.find(str(op.on).split(/[.:]/)[0] ?? '') ?? this.find(str(op.on));
    if (!(piece instanceof ModelPiece)) return op.part ? this.mark({ op: 'mark', how: 'circle', on: `${op.on}.${op.part}`, note: op.note }, true) : null;
    const part = str(op.part) || null;
    piece.light(part);
    this.camera.watch(this.focus(piece.box), this.top());
    if (!part) return null;
    if (str(op.note)) return this.mark({ op: 'mark', how: 'circle', on: `${piece.id}.${part}`, note: op.note }, true);
    // Flow points at the part it lit.
    const from = this.desk.pen();
    if (!from || this.host.still()) return null;
    const to = () => piece.locate(part) ?? centre(piece.box);
    const ms = Math.max(260, fittsMs(Math.hypot(to().x - from.x, to().y - from.y), 24, 'deliberate'));
    const seek = (t: number) => this.moved(motionPoint(from, to(), Math.min(1, t / ms)), 'pointer', false);
    return { ms: ms + 240, seek, finish: () => seek(ms) };
  }

  private erase(on: string): Action | null {
    const target = resolveTarget(on, (id) => this.find(id));
    if (!target) return null;
    const piece = this.find(target.piece)!;
    const whole = target.part === null;
    const els: { el: Element & ElementCSSInlineStyle; x: number }[] = [];
    const home = this.host.page.getBoundingClientRect();
    const take = (root: Element) => {
      for (const el of root.querySelectorAll<SVGElement>('path, text')) {
        if (el.closest('clipPath')) continue;
        const r = el.getBoundingClientRect();
        const [x, y] = [r.left - home.left + r.width / 2, r.top - home.top + r.height / 2];
        const b = target.box;
        if (whole || (x >= b.x - 2 && x <= b.x + b.w + 2 && y >= b.y - 2 && y <= b.y + b.h + 2)) els.push({ el, x });
      }
    };
    take(piece.el);
    // What was drawn about a piece goes with it.
    const gone = this.entries.filter((e) => whole && 'mark' in e && e.about.includes(piece.id));
    for (const e of gone) if ('mark' in e) for (const el of e.els) els.push({ el, x: target.box.x + target.box.w / 2 });
    const html = whole ? [...piece.el.children].filter((c): c is HTMLElement => c instanceof HTMLElement) : [];
    const finish = () => {
      for (const { el } of els) el.style.visibility = 'hidden';
      if (!whole) return;
      piece.dispose();
      for (const e of gone) if ('mark' in e) e.els.forEach((el) => el.remove());
      this.entries = this.entries.filter((e) => !gone.includes(e) && !('piece' in e && e.piece === piece));
      if (this.byId.get(piece.id) === piece) this.byId.delete(piece.id);
      for (const e of gone) if ('mark' in e) this.flow.forget(e.kept);
      this.flow.free(piece.box);
    };
    const area = pad(target.box, 2);
    const line = scribble(area, 34, random(7), 0.2);
    const track = new Track(svg('g'), [{ kind: 'act', ms: Math.max(320, Math.min(900, area.w * 1.7)), tool: 'eraser', path: (t) => along(line, t), seek: (t) => {
      const x = area.x + area.w * t;
      for (const e of els) if (e.x <= x) e.el.style.visibility = 'hidden';
      for (const el of html) el.style.opacity = String(1 - t);
      if (t >= 1) finish();
    } }], { pen: this.desk.pen(), moved: this.moved, still: this.host.still() });
    return track;
  }

  /* ---------------------------------------------------------------- layout */

  private reset(): void {
    this.live = null;
    this.loose = null;
    this.stopTicking();
    this.eachPiece((p) => p.dispose());
    this.entries = [];
    this.byId.clear();
    this.coming.clear();
    this.title = null;
    this.count = 0;
    this.under.replaceChildren();
    this.over.replaceChildren();
    this.paused = false;
    this.host.page.classList.remove('lesson-paused');
    this.flow = new Flow(this.width);
    this.room = new Room(this.width);
    this.cursor.hide();
    this.camera.reset();
    this.grow();
  }

  private resize(): void {
    const width = this.host.page.clientWidth;
    if (!width) return;
    if (Math.abs(width - this.width) < 1) {
      this.grow();
      return;
    }
    this.width = width;
    this.relay();
  }

  /** Lays the whole board out again for the width there is now, and shows it at once. */
  private relay(): void {
    this.live?.finish();
    this.settleLoose();
    const list = this.entries;
    this.entries = [];
    this.count = 0;
    this.flow = new Flow(this.width);
    this.room = new Room(this.width);
    this.under.replaceChildren();
    this.over.replaceChildren();
    for (const e of list) {
      if ('piece' in e) {
        this.settle(e.piece);
        e.piece.play().finish();
        e.piece.occupy(this.room);
        this.entries.push(e);
      } else this.mark(e.mark, false)?.finish();
    }
    this.grow();
    const end = this.entries.findLast((e): e is { piece: Piece } => 'piece' in e)?.piece;
    if (end && this.cursor.visible) this.cursor.to({ x: Math.min(this.width - 24, end.box.x + end.box.w + 10), y: end.box.y + end.box.h }, 'pencil');
  }

  private grow(): void {
    const view = this.host.scroller.clientHeight;
    this.host.page.style.height = `${Math.ceil(this.flow.bottom + Math.max(160, view * BELOW))}px`;
  }

  /** Where the column starts inside the scroller. */
  private top(): number {
    return this.host.page.offsetTop;
  }

  /** The part of a tall box worth bringing into view at once. */
  private focus(b: Box): Box {
    const view = this.host.scroller.clientHeight - this.host.covered();
    return box(b.x, b.y, b.w, Math.min(b.h + 24, view * 0.66));
  }

  private theme = (): void => {
    this.eachPiece((p) => p.theme());
  };

  private eachPiece(cb: (p: Piece) => void): void {
    for (const e of this.entries) if ('piece' in e) cb(e.piece);
  }

  private closeAsks(): void {
    this.eachPiece((p) => p instanceof AskPiece && p.close());
  }

  /* ---------------------------------------------------------------- moving */

  private moved: PenMoved = (p, tool, down) => {
    if (this.host.still() || this.stopped) return;
    this.cursor.to(p, tool);
    // A tall drawing is followed down as it is drawn.
    if (down) this.camera.keep(p.y + this.top());
  };

  /** Wraps the action the player runs, so a resize can end it and the hand settles after it. */
  private lead(action: Action): Action {
    let over = false;
    const end = (how: () => void) => {
      if (over) return;
      over = true;
      how();
      this.live = null;
      this.unhand();
    };
    const wrapped: Action = {
      get ms() {
        return over ? 0 : action.ms;
      },
      seek: (t) => {
        if (over) return;
        if (t >= action.ms) end(() => action.seek(action.ms));
        else action.seek(t);
      },
      finish: () => end(() => action.finish()),
    };
    this.live = wrapped;
    return wrapped;
  }

  /** When nothing follows for a moment, the hand moves off what it just drew. */
  private unhand(): void {
    // A pointer stays on what it points at.
    if (this.host.still() || this.stopped || !this.cursor.visible || this.cursor.pointing) return;
    const from = { ...this.cursor.at };
    const to = { x: Math.min(this.width + 20, from.x + 20), y: from.y + 24 };
    const wait = 420;
    const ms = 340;
    this.play({ ms: wait + ms, seek: (t) => t > wait && this.cursor.to(motionPoint(from, to, (t - wait) / ms), 'pencil'), finish: () => {} });
  }

  private play(action: Action): void {
    this.settleLoose();
    this.loose = { action, at: 0 };
    action.seek(0);
    this.tickSoon();
  }

  private settleLoose(): void {
    const loose = this.loose;
    this.loose = null;
    loose?.action.finish();
  }

  private tickSoon(): void {
    this.stillFrames = 0;
    if (this.cancelTick || this.stopped || this.paused) return;
    this.last = this.host.clock.now();
    this.cancelTick = this.host.clock.frame(this.tick);
  }

  private stopTicking(): void {
    this.cancelTick?.();
    this.cancelTick = null;
  }

  private tick = (): void => {
    this.cancelTick = null;
    const now = this.host.clock.now();
    const dt = Math.min(100, now - this.last);
    this.last = now;
    if (this.loose) {
      const l = this.loose;
      l.at += dt;
      if (l.at >= l.action.ms) {
        this.loose = null;
        l.action.seek(l.action.ms);
      } else l.action.seek(l.at);
    }
    const following = this.followModels();
    if (this.loose || following) this.cancelTick = this.host.clock.frame(this.tick);
  };

  /** Keeps marks on the parts of a model that is turning. False once there is nothing to keep up with. */
  private followModels(): boolean {
    let any = false;
    let moved = false;
    for (const e of this.entries) {
      if (!('mark' in e) || !e.followed) continue;
      const f = e.followed;
      if (!f.model.showing) continue;
      any = true;
      const p = f.model.locate(f.part);
      if (!p) continue;
      const [dx, dy] = [p.x - f.from.x, p.y - f.from.y];
      const value = `translate(${dx.toFixed(1)} ${dy.toFixed(1)})`;
      if (f.group.getAttribute('transform') === value) continue;
      moved = true;
      f.group.setAttribute('transform', value);
      const line = f.leader?.el.querySelector('path');
      if (line && f.leader) line.setAttribute('d', pathOf(leaderLine(f.leader.note, { ...f.mark, x: f.mark.x + dx, y: f.mark.y + dy }, true)));
    }
    if (!any) return false;
    // A model at rest is looked at again only when something wakes it.
    this.stillFrames = moved ? 0 : this.stillFrames + 1;
    return this.stillFrames < 90;
  }

  /** The learner touched the board: a model may start to turn. */
  wake = (): void => {
    if (this.entries.some((e) => 'mark' in e && e.followed)) this.tickSoon();
  };
}

/** A point along a line, by its points. */
function along(line: readonly number[], t: number): Pt {
  const n = line.length / 2 - 1;
  const at = Math.max(0, Math.min(1, t)) * n;
  const k = Math.min(n - 1, Math.floor(at));
  const f = at - k;
  return { x: line[k * 2]! + (line[k * 2 + 2]! - line[k * 2]!) * f, y: line[k * 2 + 1]! + (line[k * 2 + 3]! - line[k * 2 + 1]!) * f };
}

/** Tracks played one after another as one action. */
function chain(tracks: readonly Track[]): Action | null {
  if (!tracks.length) return null;
  const starts = tracks.map((_, i) => tracks.slice(0, i).reduce((s, t) => s + t.ms, 0));
  const ms = tracks.reduce((s, t) => s + t.ms, 0);
  return {
    ms,
    seek: (t) => tracks.forEach((track, i) => t >= starts[i]! && track.seek(Math.min(track.ms, t - starts[i]!))),
    finish: () => tracks.forEach((t) => t.finish()),
  };
}
