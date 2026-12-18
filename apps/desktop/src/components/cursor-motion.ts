/*
 * How Flow's cursor moves (user request: "Make the mouse movements smooth too.
 * Like they jump across the screen"): like a hand on a mouse, it speeds up and
 * settles (the minimum-jerk curve of a reaching hand) on a slight bow, and a
 * longer trip takes a little longer. Pure functions, used by agent-overlay.tsx
 * at the display's frame rate.
 */

/** How long a move takes, by its length: short hops are quick, long trips settle (0.22 to 0.65 s). */
export function glideMs(distance: number): number {
  return Math.round(Math.min(650, 220 + distance * 0.3));
}

/** Where a move is after `t` (0 to 1) of its time: it speeds up, then settles
 * (the minimum-jerk curve of a reaching hand), bowing slightly to one side. */
export function glidePoint(from: { x: number; y: number }, to: { x: number; y: number }, t: number): { x: number; y: number } {
  if (t >= 1) return { x: Math.round(to.x), y: Math.round(to.y) };
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const distance = Math.hypot(dx, dy);
  const s = t * t * t * (10 - 15 * t + 6 * t * t);
  // A wrist moves on a slight curve: up to 6% of the trip, at most 36 px, bowing upward.
  const bow = distance < 1 ? 0 : Math.min(36, distance * 0.06) * (dx >= 0 ? -1 : 1) * Math.sin(Math.PI * s);
  const nx = distance < 1 ? 0 : -dy / distance;
  const ny = distance < 1 ? 0 : dx / distance;
  return { x: Math.round(from.x + dx * s + nx * bow), y: Math.round(from.y + dy * s + ny * bow) };
}

/*
 * The shared motion model (crates/flowship-core/src/motion.rs has the same
 * math, and both test the same vectors): Fitts's law for the time, the
 * minimum-jerk curve on a slight bow for the path, a 1 to 3 point overshoot
 * that settles on long moves, and a start velocity so a new target mid-move
 * neither stops nor jumps. Nothing is rounded: the last point is exactly the
 * target, and every frame lands on a fraction of a pixel.
 */

export type Speed = 'deliberate' | 'balanced' | 'fast';
const FITTS_A = 46;
const FITTS_B = 42;
/** A target of unknown size counts as this wide, in points. */
export const DEFAULT_WIDTH = 24;
const OVERSHOOT_FROM = 600;
const REACH = 0.86;
const SPEED_FACTOR: Record<Speed, number> = { deliberate: 1.6, balanced: 1, fast: 0.7 };

/** How long a move takes, in milliseconds: a + b * log2(1 + distance / width). */
export function fittsMs(distance: number, width = DEFAULT_WIDTH, speed: Speed = 'balanced'): number {
  const w = Number.isFinite(width) && width >= 1 ? width : DEFAULT_WIDTH;
  const d = Number.isFinite(distance) ? Math.max(0, distance) : 0;
  if (d < 0.5) return 0;
  return (FITTS_A + FITTS_B * Math.log2(1 + d / w)) * SPEED_FACTOR[speed];
}

function minJerk(t: number): number {
  const c = Math.min(1, Math.max(0, t));
  return c * c * c * (10 - 15 * c + 6 * c * c);
}

function carryShare(t: number): number {
  const c = Math.min(1, Math.max(0, t));
  return c - 6 * c ** 3 + 8 * c ** 4 - 3 * c ** 5;
}

/** How far past the target a long move reaches, in points. */
export function overshoot(distance: number): number {
  return distance < OVERSHOOT_FROM ? 0 : Math.min(3, 1 + (distance - OVERSHOOT_FROM) / 600);
}

/** The point at `t` (0 to 1) of a move, with `carry` the start velocity times the move's duration, in points. */
export function motionPoint(from: { x: number; y: number }, to: { x: number; y: number }, t: number, carry: { x: number; y: number } = { x: 0, y: 0 }): { x: number; y: number } {
  if (t >= 1) return { x: to.x, y: to.y };
  const c = Math.max(0, t);
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const d = Math.hypot(dx, dy);
  if (d < 0.5) return { x: to.x + carry.x * carryShare(c), y: to.y + carry.y * carryShare(c) };
  const ux = dx / d;
  const uy = dy / d;
  const over = overshoot(d);
  const reach = over > 0 ? { x: to.x + ux * over, y: to.y + uy * over } : to;
  const s = minJerk(over > 0 ? Math.min(1, c / REACH) : c);
  const bow = Math.min(36, d * 0.06) * (dx >= 0 ? -1 : 1) * Math.sin(Math.PI * s);
  let x = from.x + (reach.x - from.x) * s - uy * bow + carry.x * carryShare(c);
  let y = from.y + (reach.y - from.y) * s + ux * bow + carry.y * carryShare(c);
  if (over > 0 && c > REACH) {
    const back = minJerk((c - REACH) / (1 - REACH));
    x -= ux * over * back;
    y -= uy * over * back;
  }
  return { x, y };
}
