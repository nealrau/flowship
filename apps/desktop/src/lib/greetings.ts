/**
 * Greetings by local time, personalized with the name from Settings (displayName).
 * Each part of the day has a few lines; the pick is stable for that part of the day, so the
 * heading does not change on every render, and it is fresh the next day.
 */

interface Band {
  /** First hour of the band, local time, 0 to 23. */
  from: number;
  lines: readonly string[];
}

const BANDS: readonly Band[] = [
  { from: 0, lines: ['Up late, {name}', 'Fresh day, {name}', 'Night owl hours, {name}', 'Still up, {name}?'] },
  { from: 5, lines: ['Early start, {name}', 'Up with the sun, {name}', 'Good morning, {name}'] },
  { from: 9, lines: ['Good morning, {name}', 'Morning, {name}', 'Ready when you are, {name}'] },
  { from: 12, lines: ['Good afternoon, {name}', 'Afternoon, {name}', 'Back at it, {name}'] },
  { from: 17, lines: ['Good evening, {name}', 'Evening, {name}', 'Winding down, {name}?'] },
  { from: 21, lines: ['Late shift, {name}', 'Still going, {name}?', 'Quiet hours, {name}'] },
];

function bandFor(hour: number): Band {
  let pick = BANDS[0] as Band;
  for (const band of BANDS) if (hour >= band.from) pick = band;
  return pick;
}

/** A small stable hash so the same day and band always pick the same line. */
function seed(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

/** The greeting for a moment and a name. With no name, ", {name}" drops out ("Up late", "Still up?"). */
export function greeting(name: string, now: Date = new Date()): string {
  const band = bandFor(now.getHours());
  const day = `${now.getFullYear()}-${now.getMonth()}-${now.getDate()}-${band.from}`;
  const line = band.lines[seed(day) % band.lines.length] ?? band.lines[0] ?? '';
  const first = name.trim().split(/\s+/)[0] ?? '';
  return first ? line.replace('{name}', first) : line.replace(', {name}', '');
}

/** Milliseconds until the next band starts, so a screen can refresh its greeting exactly then. */
export function msUntilNextGreeting(now: Date = new Date()): number {
  const hour = now.getHours();
  const next = BANDS.find((b) => b.from > hour)?.from ?? 24;
  const at = new Date(now);
  at.setHours(next, 0, 0, 0);
  return Math.max(1000, at.getTime() - now.getTime());
}
