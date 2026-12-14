/*
 * The Agent-mode fade (Step 4): how Flow's screen elements come in when Agent
 * mode starts and go when it ends. One timing for every surface: the overlay
 * (the ring, Flow's cursor, the pointer companion), the notch's content, and
 * the preview route that freezes the entrance at a time (/fade-preview). The
 * real overlay and the preview read opacity from the same functions here.
 *
 * The entrance is staggered, so the elements do not land at once: the ring
 * first, then the notch's content, then the companion beside the pointer.
 * Each fades in with an ease-out curve. The exit runs the other way and
 * quicker. Under Reduce Motion it is one short plain cross-fade, no stagger.
 *
 * Each element keeps its own tween. A change of direction mid-fade starts
 * from the opacity on screen at that moment (no jump, no flash), with no
 * stagger delay and a duration scaled by the distance left. A toggle while an
 * element still waits for its turn leaves it where it is.
 *
 * This file is pure (no DOM, no clock of its own), so the tests drive it.
 */

export type FadePart = 'ring' | 'notch' | 'companion' | 'cursor';

/** One element's part of the entrance or the exit, in milliseconds from the change of mode. */
export interface FadeTiming {
  delay: number;
  duration: number;
}

/** The entrance: ring, then the notch's content, then the companion. Flow's cursor comes with its first action, without a wait. */
export const ENTER: Readonly<Record<FadePart, FadeTiming>> = {
  ring: { delay: 0, duration: 240 },
  notch: { delay: 100, duration: 220 },
  companion: { delay: 200, duration: 220 },
  cursor: { delay: 0, duration: 180 },
};

/** The exit, the other way round and quicker: the companion, then the notch's content, then the ring. */
export const EXIT: Readonly<Record<FadePart, FadeTiming>> = {
  companion: { delay: 0, duration: 150 },
  cursor: { delay: 0, duration: 150 },
  notch: { delay: 30, duration: 150 },
  ring: { delay: 60, duration: 160 },
};

/** Reduce Motion: a short plain cross-fade, every element at once. */
export const REDUCED_ENTER: FadeTiming = { delay: 0, duration: 120 };
export const REDUCED_EXIT: FadeTiming = { delay: 0, duration: 100 };

/** The elements of the choreographed entrance, in their order. */
export const STAGGER: readonly FadePart[] = ['ring', 'notch', 'companion'];

const end = (t: FadeTiming) => t.delay + t.duration;
/** The whole entrance, from the change of mode until the last element is in. */
export const ENTER_TOTAL = Math.max(...STAGGER.map((p) => end(ENTER[p])));
/** The whole exit. */
export const EXIT_TOTAL = Math.max(...STAGGER.map((p) => end(EXIT[p])));

/** Ease-out (cubic): quick at first, settling at the end. Used in both directions. */
export function easeOut(x: number): number {
  const c = Math.min(1, Math.max(0, x));
  return 1 - (1 - c) ** 3;
}

export function timingOf(part: FadePart, on: boolean, reduced: boolean): FadeTiming {
  if (reduced) return on ? REDUCED_ENTER : REDUCED_EXIT;
  return (on ? ENTER : EXIT)[part];
}

/** A tween of one element's opacity. `start` is in the page's clock (performance.now), in milliseconds. */
export interface Tween {
  from: number;
  to: number;
  start: number;
  delay: number;
  duration: number;
  /** Reduce Motion: a plain linear cross-fade. */
  linear: boolean;
}

/** The progress of the curve, 0 to 1, at a fraction of the tween's moving part. */
export function curve(x: number, linear: boolean): number {
  return linear ? Math.min(1, Math.max(0, x)) : easeOut(x);
}

/** The tween's opacity at `now`. */
export function valueAt(t: Tween, now: number): number {
  if (t.duration <= 0) return now >= t.start + t.delay ? t.to : t.from;
  const x = (now - t.start - t.delay) / t.duration;
  if (x <= 0) return t.from;
  if (x >= 1) return t.to;
  return t.from + (t.to - t.from) * curve(x, t.linear);
}

/** When the tween is over. */
export function endOf(t: Tween): number {
  return t.start + t.delay + t.duration;
}

/** A tween at rest at `value`. */
export function rest(value: number, now: number): Tween {
  return { from: value, to: value, start: now, delay: 0, duration: 0, linear: true };
}

export function settled(t: Tween, now: number): boolean {
  return t.from === t.to || now >= endOf(t);
}

/**
 * The tween for an element turning on (true) or off at `now`, from whatever
 * it shows now. From rest at the far end: the full timing, stagger included.
 * Mid-fade: at once, from the opacity on screen, for the share of the
 * duration the distance left needs. Already there (an element still waiting
 * for its turn, or a repeated toggle): it stays put.
 */
export function retarget(previous: Tween | null, now: number, on: boolean, part: FadePart, reduced: boolean): Tween {
  const current = previous ? valueAt(previous, now) : 0;
  const target = on ? 1 : 0;
  if (current === target) return rest(target, now);
  const timing = timingOf(part, on, reduced);
  const atRest = current === 1 - target;
  if (atRest) return { from: current, to: target, start: now, delay: timing.delay, duration: timing.duration, linear: reduced };
  return { from: current, to: target, start: now, delay: 0, duration: Math.max(1, Math.round(timing.duration * Math.abs(target - current))), linear: reduced };
}

/** The opacity of `part` at `t` ms after Agent mode starts, from nothing on screen: what the preview freezes. */
export function entranceOpacity(part: FadePart, t: number, reduced = false): number {
  const timing = timingOf(part, true, reduced);
  return valueAt({ from: 0, to: 1, start: 0, delay: timing.delay, duration: timing.duration, linear: reduced }, t);
}

/** The opacity of `part` at `t` ms after Agent mode ends, from everything on screen. */
export function exitOpacity(part: FadePart, t: number, reduced = false): number {
  const timing = timingOf(part, false, reduced);
  return valueAt({ from: 1, to: 0, start: 0, delay: timing.delay, duration: timing.duration, linear: reduced }, t);
}

/**
 * Keyframes for the Web Animations API, sampled from the same curve, so the
 * compositor plays exactly what `valueAt` says. The wait for the element's
 * turn is part of the keyframes (it holds `from`), so an animation started
 * at `start` with linear easing matches the tween frame for frame.
 */
export function keyframesOf(t: Tween, samples = 16): { offset: number; opacity: number }[] {
  const total = t.delay + t.duration;
  if (total <= 0 || t.duration <= 0) return [{ offset: 0, opacity: t.to }, { offset: 1, opacity: t.to }];
  const frames: { offset: number; opacity: number }[] = [{ offset: 0, opacity: t.from }];
  if (t.delay > 0) frames.push({ offset: t.delay / total, opacity: t.from });
  for (let k = 1; k <= samples; k++) {
    const x = k / samples;
    frames.push({ offset: (t.delay + x * t.duration) / total, opacity: round(t.from + (t.to - t.from) * curve(x, t.linear)) });
  }
  frames[frames.length - 1] = { offset: 1, opacity: t.to };
  return frames;
}

const round = (v: number) => Math.round(v * 10000) / 10000;

/* ------------------------------------------------------- frame timing */

/** One fade, measured with requestAnimationFrame (`flowship --fade-test`). */
export interface FrameReport {
  /** From the first frame of the fade to the last, in ms. */
  durationMs: number;
  /** Frame intervals measured. */
  frames: number;
  /** The page's frame interval at rest (the median before the runs), in ms. */
  intervalMs: number;
  worstMs: number;
  /** Intervals longer than 1.5 times the frame interval. */
  dropped: number;
}

/** Sums up frame timestamps (ms) against the page's frame interval. */
export function frameReport(stamps: readonly number[], intervalMs: number): FrameReport {
  const gaps: number[] = [];
  for (let i = 1; i < stamps.length; i++) gaps.push(stamps[i]! - stamps[i - 1]!);
  const worst = gaps.length ? Math.max(...gaps) : 0;
  return {
    durationMs: round1(stamps.length > 1 ? stamps[stamps.length - 1]! - stamps[0]! : 0),
    frames: gaps.length,
    intervalMs: round1(intervalMs),
    worstMs: round1(worst),
    dropped: gaps.filter((g) => g > intervalMs * 1.5).length,
  };
}

/** The median of frame intervals: the page's refresh interval. */
export function medianInterval(stamps: readonly number[]): number {
  const gaps: number[] = [];
  for (let i = 1; i < stamps.length; i++) gaps.push(stamps[i]! - stamps[i - 1]!);
  if (!gaps.length) return 1000 / 60;
  gaps.sort((a, b) => a - b);
  return gaps[Math.floor(gaps.length / 2)]!;
}

const round1 = (v: number) => Math.round(v * 10) / 10;
