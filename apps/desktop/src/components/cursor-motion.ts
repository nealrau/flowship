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
