/*
 * The notch shape's motion: one spring that moves the outline's size and
 * corners together, outside React.
 *
 * - One animation at most: a new target while the shape moves changes where
 *   the spring heads, from the outline on screen and with its speed, so a
 *   quick hover on, off and on again reverses smoothly and never restarts or
 *   jumps. There is never a second loop.
 * - Time-based: each frame advances the spring by the real time since the
 *   last one (in small steps), so a slow frame moves it further, not later.
 * - It writes the outline straight to the DOM through `draw`; no React
 *   render per frame. Nothing runs at rest.
 * - Where frames are held back (a window not on screen), a watchdog puts the
 *   shape at its target.
 *
 * Each finished movement is reported once (`onDone`): how long it took, how
 * many frames it drew, the longest gap between two frames and how often it
 * was redirected. The app writes one log line from it (src-tauri notch.rs
 * `notch_motion`), the proof on the owner's Mac that it is not throttled.
 *
 * The outline cannot move on the compositor: its concave ears and smooth
 * corners change radius with its size, which no transform or opacity can
 * express, and WebKit animates a clip-path path() on the main thread too.
 * Opacity (the content's cross-fade) does play on the compositor.
 */
import type { Outline } from './geometry';

/** A spring's stiffness as a natural frequency (radians a second) and its damping ratio. */
export interface Spring {
  omega: number;
  zeta: number;
}

/** Growing: a soft spring with a small overshoot (about 4 percent), most of the way in 0.3 s, at rest in about 0.5 s. */
export const GROW: Spring = { omega: 18, zeta: 0.72 };
/** Shrinking: quicker and nearly still at the end, at rest in about 0.35 s. */
export const SHRINK: Spring = { omega: 20, zeta: 0.92 };
/** Each frame's time is simulated in steps no longer than this, in seconds. */
const STEP = 1 / 480;
/** Closer than this to the target (points, half a pixel on a Retina display), and slower than SETTLE_SPEED (points a second): at rest. */
const SETTLE_DISTANCE = 0.25;
const SETTLE_SPEED = 12;
/** No frame for this long while moving: frames are held back, so the shape goes to its target at once. */
export const WATCHDOG_MS = 400;
/** A gap longer than this between two frames is not simulated step by step: the shape goes to its target. */
const LONGEST_SIMULATED_S = 1;

const KEYS = ['width', 'height', 'top', 'radius', 'ear'] as const;
type Key = (typeof KEYS)[number];

/** One finished movement. */
export interface MotionReport {
  /** What it moved to (the page's name for the state: open, card, wings (listening), idle). */
  to: string;
  /** From the first target to rest, in ms. */
  ms: number;
  /** Frames drawn. */
  frames: number;
  /** The longest gap between two frames (the first counted from the start), in ms. */
  longestMs: number;
  /** How often a new target came while it moved. */
  retargets: number;
  /** Frames were held back and the shape was put at its target by the watchdog. */
  heldBack: boolean;
}

/** What the motion needs from the page; tests pass their own. */
export interface MotionClock {
  now(): number;
  frame(fn: (at: number) => void): number;
  cancelFrame(id: number): void;
  later(fn: () => void, ms: number): unknown;
  cancelLater(id: unknown): void;
}

const pageClock: MotionClock = {
  now: () => performance.now(),
  frame: (fn) => requestAnimationFrame(fn),
  cancelFrame: (id) => cancelAnimationFrame(id),
  later: (fn, ms) => window.setTimeout(fn, ms),
  cancelLater: (id) => window.clearTimeout(id as number),
};

const zero = (): Outline => ({ width: 0, height: 0, top: 0, radius: 0, ear: 0 });
const area = (o: Outline) => Math.max(0, o.width) * Math.max(0, o.height);

/** The spring for heading from `from` to `to`: grow when the target is larger. */
export function springFor(from: Outline, to: Outline): Spring {
  return area(to) >= area(from) ? GROW : SHRINK;
}

/** Advances one spring by `seconds`, in small steps (semi-implicit Euler: stable at these frequencies). */
export function advance(pos: Outline, vel: Outline, target: Outline, spring: Spring, seconds: number): void {
  const k = spring.omega * spring.omega;
  const c = 2 * spring.zeta * spring.omega;
  let left = seconds;
  while (left > 1e-9) {
    const dt = Math.min(STEP, left);
    left -= dt;
    for (const key of KEYS) {
      const a = -k * (pos[key] - target[key]) - c * vel[key];
      vel[key] += a * dt;
      pos[key] += vel[key] * dt;
    }
  }
}

export function atRest(pos: Outline, vel: Outline, target: Outline): boolean {
  return KEYS.every((key: Key) => Math.abs(pos[key] - target[key]) < SETTLE_DISTANCE && Math.abs(vel[key]) < SETTLE_SPEED);
}

/** The outline `ms` into a movement from rest at `from` toward `to` (previews and tests): the same spring the page plays. */
export function outlineAt(from: Outline, to: Outline, ms: number): Outline {
  const pos = { ...from };
  const vel = zero();
  advance(pos, vel, to, springFor(from, to), Math.max(0, ms) / 1000);
  return pos;
}

export class ShapeMotion {
  private pos: Outline;
  private vel: Outline = zero();
  private target: Outline;
  private spring: Spring = GROW;
  private label = '';
  private frameId: number | null = null;
  private watchdog: unknown = null;
  private last = 0;
  private run: { began: number; frames: number; longest: number; retargets: number } | null = null;
  /** Movements started (a new target from rest) and redirected (a new target while moving). */
  started = 0;
  redirected = 0;
  /** Animation loops running now, and the most ever at once (1 by design). */
  inFlight = 0;
  maxInFlight = 0;

  constructor(
    start: Outline,
    private readonly draw: (o: Outline) => void,
    private readonly onDone: (report: MotionReport) => void = () => {},
    private readonly clock: MotionClock = pageClock,
  ) {
    this.pos = { ...start };
    this.target = { ...start };
  }

  /** The outline on screen now. */
  get current(): Outline {
    return { ...this.pos };
  }

  get moving(): boolean {
    return this.frameId !== null;
  }

  /** The target it heads for (or rests at). */
  get heading(): Outline {
    return { ...this.target };
  }

  /** Starts the counters again (the preview's stress run). */
  resetStats(): void {
    this.started = 0;
    this.redirected = 0;
    this.maxInFlight = this.inFlight;
  }

  /** Heads for `target` from where the shape is, keeping its speed. Nothing happens if it is already the target. */
  to(target: Outline, label: string): void {
    if (KEYS.every((key) => target[key] === this.target[key])) return;
    this.target = { ...target };
    this.label = label;
    this.spring = springFor(this.pos, target);
    if (this.run) {
      this.run.retargets++;
      this.redirected++;
      return;
    }
    this.started++;
    this.run = { began: this.clock.now(), frames: 0, longest: 0, retargets: 0 };
    this.last = this.run.began;
    this.inFlight++;
    this.maxInFlight = Math.max(this.maxInFlight, this.inFlight);
    this.frameId = this.clock.frame(this.step);
    this.arm();
  }

  /** Puts the shape at `target` at once (reduced motion, a frozen preview, another screen): any movement ends unreported. */
  jump(target: Outline): void {
    this.stop();
    this.target = { ...target };
    this.pos = { ...target };
    this.vel = zero();
    this.draw(this.pos);
  }

  dispose(): void {
    this.stop();
  }

  private readonly step = (at: number) => {
    const run = this.run;
    if (!run) return;
    const gap = Math.max(0, at - this.last);
    this.last = at;
    run.frames++;
    run.longest = Math.max(run.longest, gap);
    if (gap / 1000 > LONGEST_SIMULATED_S) {
      this.settle(at, false);
      return;
    }
    advance(this.pos, this.vel, this.target, this.spring, gap / 1000);
    if (atRest(this.pos, this.vel, this.target)) {
      this.settle(at, false);
      return;
    }
    this.draw(this.pos);
    this.frameId = this.clock.frame(this.step);
    this.arm();
  };

  /** The watchdog: re-armed on every frame; fires only when frames stop coming. */
  private arm(): void {
    if (this.watchdog !== null) this.clock.cancelLater(this.watchdog);
    this.watchdog = this.clock.later(() => {
      this.watchdog = null;
      if (this.run) this.settle(this.clock.now(), true);
    }, WATCHDOG_MS);
  }

  private settle(at: number, heldBack: boolean): void {
    const run = this.run;
    this.pos = { ...this.target };
    this.vel = zero();
    this.draw(this.pos);
    this.stop();
    if (run) this.onDone({ to: this.label, ms: Math.round(at - run.began), frames: run.frames, longestMs: Math.round(run.longest * 10) / 10, retargets: run.retargets, heldBack });
  }

  private stop(): void {
    if (this.frameId !== null) {
      this.clock.cancelFrame(this.frameId);
      this.frameId = null;
    }
    if (this.watchdog !== null) {
      this.clock.cancelLater(this.watchdog);
      this.watchdog = null;
    }
    if (this.run) {
      this.run = null;
      this.inFlight--;
    }
  }
}
