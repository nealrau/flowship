/**
 * The dictation streak and usage totals behind the fire icon.
 * Pure helpers shared by the browser preview and the screens; the app keeps the same totals in
 * its database so they outlive history retention.
 */
import type { UsageDay, UsageStats } from '@/bridge/types';

/** Days of activity the calendar shows (12 weeks). */
export const CALENDAR_DAYS = 84;

/** Tokens in text, estimated the usual way for English: about four characters per token. */
export function estimateTokens(text: string): number {
  const trimmed = text.trim();
  return trimmed ? Math.max(1, Math.ceil(trimmed.length / 4)) : 0;
}

/** A local calendar date as YYYY-MM-DD. */
export function localDate(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

function addDays(date: string, n: number): string {
  const [y, m, d] = date.split('-').map(Number);
  return localDate(new Date(y ?? 1970, (m ?? 1) - 1, (d ?? 1) + n));
}

/**
 * The current streak: consecutive active days ending today, or ending yesterday when today has
 * nothing yet (so the streak is not lost before the day is over).
 */
export function currentStreak(active: ReadonlySet<string>, today: string): number {
  let day = active.has(today) ? today : addDays(today, -1);
  let n = 0;
  while (active.has(day)) {
    n++;
    day = addDays(day, -1);
  }
  return n;
}

/** The longest run of consecutive active days ever. */
export function bestStreak(active: ReadonlySet<string>): number {
  let best = 0;
  for (const day of active) {
    if (active.has(addDays(day, -1))) continue;
    let n = 0;
    let d = day;
    while (active.has(d)) {
      n++;
      d = addDays(d, 1);
    }
    best = Math.max(best, n);
  }
  return best;
}

/** Builds the stats from per-day totals (any order, any span). */
export function usageStats(days: readonly UsageDay[], now: Date = new Date()): UsageStats {
  const today = localDate(now);
  const byDate = new Map(days.map((d) => [d.date, d]));
  const active = new Set(days.filter((d) => d.words > 0).map((d) => d.date));
  const calendar: UsageDay[] = [];
  for (let i = CALENDAR_DAYS - 1; i >= 0; i--) {
    const date = addDays(today, -i);
    calendar.push(byDate.get(date) ?? { date, words: 0, tokens: 0, seconds: 0 });
  }
  const sorted = [...active].sort();
  return {
    streak: currentStreak(active, today),
    bestStreak: bestStreak(active),
    activeToday: active.has(today),
    totalWords: days.reduce((s, d) => s + d.words, 0),
    totalTokens: days.reduce((s, d) => s + d.tokens, 0),
    totalSeconds: days.reduce((s, d) => s + d.seconds, 0),
    since: sorted[0] ?? null,
    days: calendar,
  };
}
