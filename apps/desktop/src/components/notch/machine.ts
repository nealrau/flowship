/*
 * What the notch shows, decided in two parts that hold no React state:
 *
 * - activityOf: idle, listening, speaking or working, from what the app says
 *   is going on. The person's own voice comes first (they are talking now),
 *   then Flow's (it is talking now), then work in progress.
 * - HoverMachine: whether the panel is open. The pointer on the notch opens it
 *   after a moment (a pointer passing on its way to the menu bar does not);
 *   leaving closes it after a short delay, so a slip off the edge does not.
 *   While the person types in the chat field it stays open whatever the
 *   pointer does; a pin (the demo's "open", or a warning that must be read)
 *   holds it open too. `close` ends every hold at once: a click away from
 *   the shape, Esc, another app, Space, sleep or lock.
 *
 * Timers are passed in, so the tests drive them.
 */
import type { BubbleState } from '@/bridge/types';
import type { NotchActivity } from './geometry';

/**
 * The dwell before the panel opens. 200 ms: the owner's log (13:40) shows it
 * opening for a pointer that was on the notch about 190 ms on its way past;
 * a real hover rests longer than that, and the grow starts right after.
 */
export const OPEN_DELAY_MS = 200;
export const CLOSE_DELAY_MS = 450;
/** How long a finished task's result stays on the card before the notch goes quiet by itself. */
export const RESULT_MS = 4000;
/** How long the notch keeps the last state's shape after listening or speaking ends, so a quick hand-over (you stop, Flow answers) does not flicker. */
export const SETTLE_MS = 700;

/**
 * What the notch shows, by itself or on hover:
 * - idle: nothing but the notch;
 * - wings: listening or speaking, beside the camera;
 * - card: a task running, or its result for RESULT_MS: a small card grown out of the notch with the title, a status, Flow's current words and progress;
 * - open: the full panel (the pointer is on it, or it is pinned).
 */
export type NotchDisplay = 'idle' | 'wings' | 'card' | 'open';

export function displayOf(activity: NotchActivity, open: boolean, resultShowing: boolean): NotchDisplay {
  if (open) return 'open';
  if (activity === 'listening' || activity === 'speaking') return 'wings';
  if (activity === 'working' || resultShowing) return 'card';
  return 'idle';
}

/** Whether a task's result still shows at `now`. */
export function resultShows(result: { at: number } | null, now: number): boolean {
  return result !== null && now - result.at >= 0 && now - result.at < RESULT_MS;
}

export interface NotchSignals {
  /** The dictation popup's state ('bubble' events). */
  bubble: BubbleState;
  /** Flow is saying something now ('speech' events). */
  speaking: boolean;
  /** Flow is working on a task, another agent drives Flow, or Ghost mode waits for an app. */
  working: boolean;
}

/** The person talking (dictating, or to Flow) and the words being written out. */
const LISTENING = new Set<BubbleState>(['listening', 'handsfree', 'command', 'processing']);

export function activityOf(s: NotchSignals): NotchActivity {
  if (LISTENING.has(s.bubble)) return 'listening';
  if (s.speaking) return 'speaking';
  if (s.working) return 'working';
  return 'idle';
}

export interface Timers {
  set(fn: () => void, ms: number): unknown;
  clear(id: unknown): void;
}

const realTimers: Timers = {
  set: (fn, ms) => setTimeout(fn, ms),
  clear: (id) => clearTimeout(id as ReturnType<typeof setTimeout>),
};

export class HoverMachine {
  private pointer = false;
  private typing = false;
  private pinned = false;
  private shown = false;
  private timer: unknown = null;

  constructor(
    private readonly onChange: (open: boolean) => void,
    private readonly timers: Timers = realTimers,
    private readonly delays = { open: OPEN_DELAY_MS, close: CLOSE_DELAY_MS },
  ) {}

  get open(): boolean {
    return this.shown;
  }

  /** The pointer came onto the notch. */
  enter(): void {
    this.pointer = true;
    this.cancel();
    if (!this.shown) this.later(this.delays.open, () => this.set(true));
  }

  /** The pointer left the notch. */
  leave(): void {
    this.pointer = false;
    this.cancel();
    this.settle();
  }

  /** The person clicked into the chat field (true) or is done with it. */
  setTyping(on: boolean): void {
    this.typing = on;
    if (on) {
      this.cancel();
      this.set(true);
    } else this.settle();
  }

  /** Holds the panel open (true) or lets it close once nothing else keeps it. */
  setPinned(on: boolean): void {
    this.pinned = on;
    if (on) {
      this.cancel();
      this.set(true);
    } else this.settle();
  }

  /** Closes at once, whatever holds it (Esc, or the task the panel was about ended and the pointer is gone). */
  close(): void {
    this.cancel();
    this.typing = false;
    this.pinned = false;
    this.set(false);
  }

  dispose(): void {
    this.cancel();
  }

  /** Closes after the delay when nothing keeps the panel open. */
  private settle(): void {
    if (!this.shown || this.pointer || this.typing || this.pinned) return;
    this.cancel();
    this.later(this.delays.close, () => this.set(false));
  }

  private later(ms: number, fn: () => void): void {
    this.timer = this.timers.set(() => {
      this.timer = null;
      fn();
    }, ms);
  }

  private cancel(): void {
    if (this.timer !== null) this.timers.clear(this.timer);
    this.timer = null;
  }

  private set(open: boolean): void {
    if (this.shown === open) return;
    this.shown = open;
    this.onChange(open);
  }
}
