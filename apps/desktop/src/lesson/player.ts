/*
 * Plays a lesson (docs/lessons.md): keeps what Flow says and what Flow draws
 * together, one beat at a time. Pure: the board, the voice and the clock are
 * given to it, so tests run it without a page.
 *
 * Time only passes in frames. There are no timers and no waiting promises
 * that could outlive a stop: `halt` cancels the one frame there is, and a
 * late answer from the voice or the board is ignored.
 */
import { readable, spoken } from './board/hand';
import type { LessonEvent, LessonMark, LessonOp, LessonState } from './ops';

export interface Clock {
  /** Milliseconds, only ever growing. */
  now(): number;
  /** Runs `cb` at the next frame. Returns how to cancel it. */
  frame(cb: () => void): () => void;
}

/** Something the board does over time. `seek(ms)` is final at the end, whatever was skipped. */
export interface Action {
  /** How long it takes at the pen's normal speed. */
  ms: number;
  seek(ms: number): void;
  /** Shows the finished result at once. */
  finish(): void;
}

export type AskOp = Extract<LessonOp, { op: 'ask' }>;

/** The board, as the player uses it. */
export interface Stage {
  open(title: string): void;
  /** Starts an op. Null when there is nothing to draw (a target that is gone). */
  begin(op: LessonOp): Action | null | Promise<Action | null>;
  /** An op is on its way: load what it needs. */
  preload(op: LessonOp): void;
  /** What the learner asked, shown on the board. */
  request(text: string): void;
  /** Shows how a question was answered. `picked` is null when nobody did. */
  answered(op: AskOp, picked: number | null): Action | null;
  /** Nothing to draw yet, but more is coming: the pencil keeps moving. */
  idle(on: boolean): void;
  pause(): void;
  resume(): void;
  /** Stops and frees everything, now. What is drawn stays. */
  halt(): void;
}

export interface Voice {
  /** Resolves true when it was said, false at once when voice is off or it was cut. */
  say(text: string): Promise<boolean>;
  quiet(): void;
}

export interface PlayerView {
  state: LessonState;
  title: string;
  /** The sentence being said. */
  caption: string;
  /** The caption is still being written. */
  partial: boolean;
  ask: { op: AskOp; picked: number | null } | null;
  ideas: string[];
  /** Why it failed or stopped, in plain words. */
  problem: string | null;
  halted: Extract<LessonEvent, { kind: 'halt' }>['reason'] | null;
}

export interface PlayerOptions {
  onChange?: (view: PlayerView) => void;
  onMark?: (name: LessonMark, ms: number) => void;
  /** An op was shown. */
  onPlayed?: (turn: number, n: number) => void;
  /** A wrong answer: Flow explains again. */
  onWrong?: (note: string, played: number) => void;
}

interface Queued {
  n: number;
  op: LessonOp;
}

interface Beat {
  turn: number;
  say: string | null;
  sayN: number;
  ops: Queued[];
  /** Nothing more belongs to it. */
  closed: boolean;
  /** It asks something, so the next words are not its own. */
  asks?: boolean;
  /** Flow's answer to a choice, which a new turn does not cut off. */
  feedback: boolean;
}

/** Reading speed, for a lesson without voice. */
const READ_WPM = 190;
const READ_MIN_MS = 1400;
/** Roughly how fast Flow speaks: only used to pace the pencil. */
const SPEAK_WPM = 165;
const FASTEST = 3.2;
/** The longest step one frame may take, so a page that slept does not leap. */
const MAX_STEP_MS = 300;

const words = (text: string) => text.trim().split(/\s+/).filter(Boolean).length;
/** Time to read a line without voice. */
export const readingMs = (text: string): number => Math.max(READ_MIN_MS, (words(text) / READ_WPM) * 60_000 + 350);
const speakingMs = (text: string): number => Math.max(900, (words(text) / SPEAK_WPM) * 60_000);

/** About how long an op takes to draw, for one that has not begun. */
export function roughMs(op: LessonOp): number {
  switch (op.op) {
    case 'write':
      return 200 + (op.text?.length ?? 0) * 85;
    case 'eq':
      return 900;
    case 'model':
      return 1400;
    case 'lewis':
      return 2600;
    case 'draw':
      return (op.shapes?.length ?? 0) * 420;
    case 'diagram':
      return (op.nodes?.length ?? 0) * 900;
    case 'plot':
      return 2600;
    case 'mark':
    case 'connect':
      return 700;
    case 'erase':
      return 600;
    default:
      return 0;
  }
}

/** The question is already in what Flow just said, so it is not said twice. */
export function alreadySaid(question: string, said: string): boolean {
  const list = (s: string) => s.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
  const have = new Set(list(said));
  const want = list(question);
  return want.length > 0 && want.filter((w) => have.has(w)).length / want.length >= 0.6;
}

/** How the note about a wrong answer starts. The board does not show it: the learner did not write it. */
const NOTE = 'I chose ';
const isNote = (request: string) => request.startsWith(`${NOTE}"`);

const REPLAYED: Action = { ms: 0, seek: () => {}, finish: () => {} };

export class Player {
  private queue: Beat[] = [];
  private beat: Beat | null = null;
  /** The op being drawn, and how far it is. */
  private action: Action | null = null;
  private actionOp: Queued | null = null;
  private at = 0;
  /** Waiting for the board to get an op ready. */
  private waiting = false;
  private rate = 1;
  /** Time in this beat, not counting pauses. */
  private elapsed = 0;
  private speech: 'none' | 'saying' | 'reading' | 'done' = 'none';
  private asking: { op: AskOp; n: number } | null = null;
  /** A question to say once the words before it have ended. */
  private toSay: string | null = null;
  private cancelFrame: (() => void) | null = null;
  private last = 0;
  private paused = false;
  private idling = false;
  /** Goes up whenever what was running no longer counts. */
  private run = 0;
  private sayRun = 0;
  private turn = -1;
  /** Ops of earlier turns are ignored. */
  private floor = 0;
  private turnEnded = false;
  private turnError: string | null = null;
  private said = false;
  private played = -1;
  private since = 0;
  private marked = new Set<LessonMark>();
  private view: PlayerView = { state: 'preparing', title: '', caption: '', partial: false, ask: null, ideas: [], problem: null, halted: null };

  constructor(
    private readonly stage: Stage,
    private readonly voice: Voice,
    private readonly clock: Clock,
    private readonly options: PlayerOptions = {},
  ) {}

  /* ------------------------------------------------------------- outside */

  get current(): PlayerView {
    return this.view;
  }

  /** The last op that was shown, for `lesson.ask`. */
  get lastPlayed(): number {
    return this.played;
  }

  onEvent(e: LessonEvent): void {
    switch (e.kind) {
      case 'open':
        this.reset();
        this.start();
        this.stage.open(e.title);
        this.set({ state: 'preparing', title: e.title, caption: '', partial: false, ask: null, ideas: [], problem: null, halted: null });
        this.idle(true);
        return;
      case 'turn':
        this.beginTurn(e.turn, e.request);
        return;
      case 'partial':
        // Words show at once only when there is nothing else to listen to.
        if (e.turn < this.floor || this.paused || this.beat?.say || this.queue.some((b) => b.say) || this.view.halted || !e.text) return;
        this.mark('firstText');
        this.set({ caption: e.text, partial: true });
        return;
      case 'op':
        if (e.turn < this.floor || this.view.halted) return;
        this.stage.preload(e.op);
        this.add(e.turn, { n: e.n, op: e.op });
        this.kick();
        return;
      case 'turnEnd':
        if (e.turn < this.floor || this.view.halted) return;
        this.turnEnded = true;
        this.turnError = e.ok ? null : (e.error ?? 'The lesson stopped before it was finished.');
        this.close();
        this.kick();
        return;
      case 'halt':
        this.halt(e.reason);
        return;
    }
  }

  pause(): void {
    if (this.paused || this.view.halted || !['teaching', 'preparing', 'waiting'].includes(this.view.state)) return;
    this.paused = true;
    this.stopFrames();
    this.sayRun += 1;
    this.voice.quiet();
    this.stage.pause();
    this.set({ state: 'paused' });
  }

  resume(): void {
    if (!this.paused) return;
    this.paused = false;
    this.stage.resume();
    this.set({ state: this.asking ? 'waiting' : this.beat || this.queue.length ? 'teaching' : this.turnEnded ? 'done' : 'preparing' });
    // The sentence that was cut is said again from its start.
    if (this.beat && this.speech === 'saying' && this.beat.say) this.speak(this.beat.say);
    this.kick();
  }

  /**
   * The learner asks something: the pencil finishes its stroke, the voice
   * stops, and what was not shown yet is dropped. The turn that answers
   * arrives as an event.
   */
  interrupt(): void {
    this.drop(false);
    this.floor = this.turn + 1;
    this.turnEnded = false;
    this.turnError = null;
    if (this.paused || this.view.halted) {
      this.paused = false;
      this.stage.resume();
    }
    this.start();
    this.set({ state: 'preparing', caption: '', partial: false, ask: null, ideas: [], problem: null, halted: null });
    this.idle(true);
  }

  /** The learner picked an answer. The right one goes on by itself; a wrong one asks Flow to explain again. */
  choose(choice: number): void {
    const asked = this.asking;
    if (!asked || this.paused) return;
    this.asking = null;
    this.toSay = null;
    this.action?.finish();
    this.action = null;
    const { op, n } = asked;
    const right = choice === op.answer;
    this.show(n);
    this.set({ ask: { op, picked: choice }, state: 'teaching' });
    const answer = op.choices[op.answer];
    const why = op.why?.trim() ?? '';
    const line = right ? `Right. ${why}`.trim() : `${answer ? `Not quite. It is ${answer}.` : 'Not quite.'} ${why}`.trim();
    const rest = this.beat;
    const feedback: Beat = { turn: this.turn, say: line, sayN: n, ops: [], closed: true, feedback: true };
    // What was left of this beat follows the answer.
    if (rest?.ops.length) this.queue.unshift({ ...rest, say: null, ops: rest.ops });
    else if (rest && !rest.closed) this.queue.unshift({ ...rest, say: null, ops: [] });
    if (!right) {
      this.queue = [];
      this.floor = this.turn + 1;
      this.turnEnded = false;
    }
    this.enter(feedback);
    const drawn = this.stage.answered(op, choice);
    if (drawn) this.run_(drawn, null);
    if (!right) this.options.onWrong?.(`${NOTE}"${op.choices[choice] ?? ''}", and the answer is "${answer ?? ''}". Explain that idea in another way, briefly.`, this.played);
    this.kick();
  }

  /** Could not reach Flow after all. */
  fail(problem: string): void {
    this.drop(false);
    // Lines still on their way belong to what failed.
    this.floor = this.turn + 1;
    this.idle(false);
    this.set({ state: 'failed', problem, caption: '', partial: false });
  }

  /** Everything stops where it is, before this returns. */
  halt(reason: NonNullable<PlayerView['halted']>): void {
    if (this.view.halted) return;
    this.drop(true);
    this.idling = false;
    this.paused = false;
    this.floor = this.turn + 1;
    this.stage.halt();
    this.set({ state: 'stopped', halted: reason, ask: null, partial: false, caption: '' });
  }

  /** Cancels everything without telling anyone: the page is going away. */
  dispose(): void {
    this.drop(true);
    this.stage.halt();
  }

  /**
   * Shows a lesson that is already under way. Ops up to `seen` appear at once;
   * the rest play. Pass null when nothing has been shown yet.
   */
  async replay(events: readonly LessonEvent[], seen: { turn: number; n: number } | null): Promise<void> {
    const run = ++this.run;
    let k = 0;
    const past = (e: LessonEvent) => seen !== null && e.kind === 'op' && (e.turn < seen.turn || (e.turn === seen.turn && e.n <= seen.n));
    const lastPast = events.findLastIndex(past);
    let asked: AskOp | null = null;
    const ideas: string[] = [];
    for (; k <= lastPast; k++) {
      const e = events[k]!;
      if (e.kind === 'open' || e.kind === 'turn') {
        this.onEvent(e);
        this.run = run;
        this.idle(false);
      } else if (e.kind === 'op') {
        if (asked) this.stage.answered(asked, null)?.finish();
        asked = null;
        this.said ||= e.op.op === 'say';
        if (e.op.op === 'title') this.set({ title: e.op.text });
        if (e.op.op === 'next') ideas.splice(0, ideas.length, ...e.op.ideas);
        if (e.op.op !== 'say' && e.op.op !== 'next') {
          const action = await this.stage.begin(e.op);
          if (run !== this.run) return;
          action?.finish();
        }
        if (e.op.op === 'ask') asked = e.op;
        this.show(e.n);
      }
    }
    if (asked) this.stage.answered(asked, null)?.finish();
    if (lastPast >= 0) this.set({ state: 'teaching', ideas });
    for (; k < events.length; k++) this.onEvent(events[k]!);
    // Nothing left to play: a lesson that had finished is finished.
    if (!this.beat && !this.queue.length && !this.view.halted) this.kick();
  }

  /* -------------------------------------------------------------- turns */

  private start(): void {
    this.since = this.clock.now();
    this.marked.clear();
  }

  private reset(): void {
    this.drop(true);
    this.paused = false;
    this.turn = -1;
    this.floor = 0;
    this.turnEnded = false;
    this.turnError = null;
    this.said = false;
    this.played = -1;
  }

  private beginTurn(turn: number, request: string | null): void {
    if (turn < this.turn) return;
    const keep = this.beat?.feedback ? this.beat : null;
    if (turn > this.turn && this.turn >= 0 && !keep) this.drop(false);
    if (keep) this.queue = [];
    const wasHalted = this.view.halted !== null;
    this.turn = turn;
    this.floor = turn;
    this.turnEnded = false;
    this.turnError = null;
    this.said = false;
    if (this.paused) {
      this.paused = false;
      this.stage.resume();
    }
    if (wasHalted) this.stage.resume();
    this.start();
    if (request && !isNote(request)) this.stage.request(request);
    this.set({ state: keep ? 'teaching' : 'preparing', ideas: [], problem: null, halted: null, ...(keep ? {} : { caption: '', partial: false, ask: null }) });
    if (!keep) this.idle(true);
  }

  private add(turn: number, q: Queued): void {
    const tail = this.queue.at(-1) ?? (this.beat?.feedback ? null : this.beat);
    if (q.op.op !== 'say') {
      const asks = q.op.op === 'ask';
      if (tail && !tail.closed) {
        tail.ops.push(q);
        tail.asks ||= asks;
      } else this.queue.push({ turn, say: null, sayN: -1, ops: [q], closed: false, asks, feedback: false });
      return;
    }
    // Lines before the first words (the title) are drawn while those words are said.
    if (tail && !tail.closed && tail.say === null && !tail.asks && !this.said) {
      this.said = true;
      tail.say = q.op.text;
      tail.sayN = q.n;
      if (tail === this.beat) {
        this.elapsed = 0;
        this.speak(q.op.text);
        this.caption(q.op.text);
        this.show(q.n);
      }
      return;
    }
    this.said = true;
    if (tail) tail.closed = true;
    this.queue.push({ turn, say: q.op.text, sayN: q.n, ops: [], closed: false, feedback: false });
  }

  private close(): void {
    const tail = this.queue.at(-1) ?? (this.beat?.feedback ? null : this.beat);
    if (tail) tail.closed = true;
  }

  /** Forgets everything that is playing or waiting to. `still`: leave the stroke as it is. */
  private drop(still: boolean): void {
    this.run += 1;
    this.sayRun += 1;
    this.stopFrames();
    const action = this.action;
    this.action = null;
    this.actionOp = null;
    this.waiting = false;
    this.asking = null;
    this.toSay = null;
    this.beat = null;
    this.queue = [];
    if (this.speech === 'saying') this.voice.quiet();
    this.speech = 'none';
    if (!still) action?.finish();
  }

  /* -------------------------------------------------------------- playing */

  private stopFrames(): void {
    this.cancelFrame?.();
    this.cancelFrame = null;
  }

  private kick(): void {
    if (this.cancelFrame || this.paused || this.view.halted) return;
    if (!this.beat && !this.queue.length && !this.turnEnded) return;
    this.last = this.clock.now();
    // The first step happens now, so words and pencil start without waiting a frame.
    this.step(0);
  }

  private tick = (): void => {
    this.cancelFrame = null;
    const now = this.clock.now();
    const dt = Math.max(0, Math.min(MAX_STEP_MS, now - this.last));
    this.last = now;
    this.step(dt);
  };

  private step(dt: number): void {
    if (!this.beat) {
      const next = this.queue.shift();
      if (!next) {
        this.settle();
        return;
      }
      this.enter(next);
    }
    this.elapsed += dt;
    this.hear();
    this.draw(dt);
    if (this.paused || this.view.halted) return;
    const beat = this.beat;
    if (beat && !this.action && !this.waiting && !this.asking && beat.ops.length === 0) {
      const quiet = this.speech === 'done' || this.speech === 'none';
      if (quiet && beat.closed) {
        this.beat = null;
        // Straight into the next beat, in the same frame.
        if (this.queue.length) {
          this.step(0);
          return;
        }
        this.settle();
        return;
      }
      // Said and drawn, and the next line is not here yet.
      if (quiet) this.idle(true);
    }
    if (this.asking && !this.action && !this.toSay && this.speech !== 'saying' && this.speech !== 'reading') {
      // Nothing moves until the learner answers, so no frames run.
      if (this.view.state !== 'waiting') this.set({ state: 'waiting' });
      return;
    }
    this.cancelFrame ??= this.clock.frame(this.tick);
  }

  private enter(beat: Beat): void {
    this.beat = beat;
    this.elapsed = 0;
    this.rate = 1;
    this.speech = 'none';
    this.idle(false);
    if (this.view.state !== 'teaching') this.set({ state: 'teaching' });
    if (beat.say) {
      this.speak(beat.say);
      this.caption(beat.say);
      if (!beat.feedback) this.show(beat.sayN);
    }
  }

  private speak(text: string): void {
    const id = ++this.sayRun;
    this.speech = 'saying';
    this.voice.say(spoken(text)).then(
      (said) => {
        if (id === this.sayRun) this.speech = said ? 'done' : 'reading';
      },
      () => {
        if (id === this.sayRun) this.speech = 'reading';
      },
    );
  }

  /** Ends the words' part of a beat: read long enough without voice, or a voice that never answered. */
  private hear(): void {
    const text = this.beat?.say ?? '';
    if (this.speech === 'reading' && this.elapsed >= readingMs(text)) this.speech = 'done';
    if (this.speech === 'saying' && this.elapsed > speakingMs(text) * 3 + 8000) {
      this.sayRun += 1;
      this.speech = 'done';
    }
    if (this.toSay && this.beat && (this.speech === 'done' || this.speech === 'none')) {
      const question = this.toSay;
      this.toSay = null;
      this.beat.say = question;
      this.elapsed = 0;
      this.speak(question);
      this.caption(question);
    }
  }

  /** How fast the pen goes: its own pace, or quicker when the drawing would badly outlast the words. */
  private pace(dt: number): number {
    const beat = this.beat!;
    const left = (this.action ? this.action.ms - this.at : 0) + beat.ops.reduce((sum, q) => sum + roughMs(q.op), 0);
    const text = beat.say ?? '';
    const total = this.speech === 'reading' ? readingMs(text) : speakingMs(text);
    // Half a second late is fine; much later is not.
    const time = this.speech === 'saying' || this.speech === 'reading' ? Math.max(700, total - this.elapsed + 500) : beat.say ? 900 : 2600;
    const want = Math.max(1, Math.min(FASTEST, left / time));
    this.rate += (want - this.rate) * Math.min(1, dt / 180);
    return this.rate;
  }

  private draw(dt: number): void {
    let left = dt * (this.beat ? this.pace(dt) : 1);
    // Short ops may finish within one frame; the next starts with the time that is left.
    for (let guard = 0; guard < 60; guard++) {
      if (this.action) {
        const ms = this.action.ms;
        this.at += left;
        if (this.at < ms) {
          this.action.seek(this.at);
          return;
        }
        left = Math.max(0, this.at - ms);
        const done = this.action;
        const op = this.actionOp;
        this.action = null;
        this.actionOp = null;
        done.seek(ms);
        if (op) this.show(op.n);
      }
      const beat = this.beat;
      if (!beat || this.waiting || this.asking) return;
      const q = beat.ops.shift();
      if (!q) return;
      this.beginOp(q);
      if (!this.action) {
        if (this.waiting || this.asking) return;
        continue;
      }
    }
  }

  private beginOp(q: Queued): void {
    this.idle(false);
    if (q.op.op === 'next') {
      this.set({ ideas: q.op.ideas });
      this.show(q.n);
      return;
    }
    if (q.op.op === 'title') this.set({ title: q.op.text });
    const started = this.stage.begin(q.op);
    if (!(started instanceof Promise)) {
      this.run_(started, q);
      return;
    }
    const run = this.run;
    this.waiting = true;
    started.then(
      (action) => {
        if (run !== this.run) return;
        this.waiting = false;
        this.run_(action, q);
      },
      () => {
        if (run !== this.run) return;
        this.waiting = false;
        this.show(q.n);
      },
    );
  }

  private run_(action: Action | null, q: Queued | null): void {
    if (q?.op.op === 'ask') {
      const op = q.op;
      this.asking = { op, n: q.n };
      this.set({ ask: { op, picked: null } });
      // Asked aloud once the words before it end, unless they already asked it.
      this.toSay = alreadySaid(op.text, this.beat?.say ?? '') ? null : op.text;
    }
    this.action = action ?? (q ? REPLAYED : null);
    this.actionOp = q;
    this.at = 0;
    if (action) {
      this.mark('firstStroke');
      action.seek(0);
    }
  }

  /** There is nothing to play. */
  private settle(): void {
    if (!this.turnEnded) {
      this.idle(true);
      return;
    }
    this.idle(false);
    if (this.turnError !== null) {
      this.set({ state: 'failed', problem: this.turnError, caption: '', partial: false });
      return;
    }
    if (this.view.state === 'done') return;
    this.mark('turnPlayed');
    this.set({ state: 'done', partial: false });
  }

  /* --------------------------------------------------------------- telling */

  private show(n: number): void {
    if (n < 0) return;
    this.played = n;
    this.options.onPlayed?.(this.turn, n);
  }

  private caption(text: string): void {
    this.mark('firstText');
    this.set({ caption: readable(text), partial: false });
  }

  mark(name: LessonMark): void {
    if (this.marked.has(name)) return;
    this.marked.add(name);
    this.options.onMark?.(name, Math.round(this.clock.now() - this.since));
  }

  private idle(on: boolean): void {
    if (on === this.idling) return;
    this.idling = on;
    this.stage.idle(on);
  }

  private set(patch: Partial<PlayerView>): void {
    this.view = { ...this.view, ...patch };
    this.options.onChange?.(this.view);
  }
}
