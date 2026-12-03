/*
 * The dictation streak (decision D76): an animated pixel flame with the number of days in a
 * row you dictated, always in the sidebar, and a Streak page on Home with the totals: tokens
 * dictated, money saved against a paid dictation subscription, words, time spoken, and a
 * 12-week calendar. The numbers come from bridge.stats, which the app keeps apart from history.
 */
import { useEffect, useState } from 'react';
import { FLAME_NAME, FireIcon, flameTier, nextFlame } from '@ui/icons/FireIcon';
import { cn } from '@ui/components/cn';
import { bridge } from '@/bridge';
import type { UsageDay, UsageStats } from '@/bridge/types';
import { SAVINGS_BASIS, compactCount, dollarsSaved, formatDollars } from '@/lib/savings';
import { Stat } from './kit';

/** Live usage stats; null until they arrive, or when this build cannot count yet. */
export function useStats(): UsageStats | null {
  const [stats, setStats] = useState<UsageStats | null>(null);
  useEffect(() => {
    let live = true;
    bridge.stats
      .get()
      .then((s) => live && setStats(s))
      .catch(() => {});
    const off = bridge.on('stats', (s) => setStats(s));
    return () => {
      live = false;
      off();
    };
  }, []);
  return stats;
}

const days = (n: number) => `${n.toLocaleString()} ${n === 1 ? 'day' : 'days'}`;

/** The sidebar's flame and count. Opens the Streak page. */
export function StreakChip({ onOpen, className }: { onOpen: () => void; className?: string }) {
  const stats = useStats();
  if (!stats) return null;
  const lit = stats.streak > 0;
  const label = lit
    ? `Dictation streak: ${days(stats.streak)}${stats.activeToday ? '' : ', dictate today to keep it'}. Open your streak.`
    : 'No dictation streak yet. Open your streak.';
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-label={label}
      title={label}
      className={cn('group/streak relative isolate flex items-center gap-2 px-2 py-1.5 text-left', className)}
    >
      <FireIcon size={16} lit={lit} days={stats.streak} />
      <span className="font-pixel text-px-1 text-ink tabular-nums">{stats.streak}</span>
      <span className="text-[13px] leading-5 text-ink-muted">{stats.streak === 1 ? 'day' : 'days'}</span>
      {lit && !stats.activeToday && <span className="ml-auto text-[12px] leading-5 text-ink-muted">today?</span>}
    </button>
  );
}

/** Words in a day to a shade of the flame color: none, light, middle, full. */
function level(words: number): 0 | 1 | 2 | 3 {
  if (words <= 0) return 0;
  if (words < 150) return 1;
  if (words < 400) return 2;
  return 3;
}

const LEVEL_STYLE = [
  'bg-transparent [box-shadow:inset_0_0_0_1px_var(--rule)]',
  'bg-[color-mix(in_srgb,var(--ember)_30%,transparent)]',
  'bg-[color-mix(in_srgb,var(--ember)_62%,transparent)]',
  'bg-ember',
] as const;

function dayLabel(day: UsageDay): string {
  const [y, m, d] = day.date.split('-').map(Number);
  const when = new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1).toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
  return day.words > 0 ? `${when}: ${day.words.toLocaleString()} words` : `${when}: no dictation`;
}

/** Twelve weeks, one column per week, oldest on the left; today has a mark-yellow outline. */
function Calendar({ days: cal }: { days: readonly UsageDay[] }) {
  const weeks: UsageDay[][] = [];
  for (let i = 0; i < cal.length; i += 7) weeks.push(cal.slice(i, i + 7));
  const today = cal[cal.length - 1]?.date;
  return (
    <figure className="flex flex-col gap-2">
      <div role="img" aria-label="Days you dictated over the last twelve weeks" className="flex gap-[3px]">
        {weeks.map((week, w) => (
          <div key={w} className="flex flex-col gap-[3px]">
            {week.map((day) => (
              <span
                key={day.date}
                title={dayLabel(day)}
                className={cn('block size-3', LEVEL_STYLE[level(day.words)], day.date === today && 'outline outline-2 outline-offset-1 outline-mark')}
              />
            ))}
          </div>
        ))}
      </div>
      <figcaption className="text-[12px] leading-5 text-ink-muted">The last twelve weeks. Darker means more words.</figcaption>
    </figure>
  );
}

export function StreakPage() {
  const stats = useStats();
  if (!stats) return <p className="text-[14px] leading-6 text-ink-muted">Your streak starts with your first dictation.</p>;
  const lit = stats.streak > 0;
  const saved = dollarsSaved(stats.since);
  const minutes = Math.round(stats.totalSeconds / 60);
  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center gap-4">
        <FireIcon size={64} lit={lit} days={stats.streak} title={lit ? FLAME_NAME[flameTier(stats.streak)] : undefined} />
        <div className="flex flex-col gap-1">
          <p className="font-display text-disp-2 text-ink">{lit ? `${days(stats.streak)} in a row` : 'No streak yet'}</p>
          <p className="text-[14px] leading-5 text-ink-muted">
            {lit
              ? stats.activeToday
                ? `Today counts. Your best is ${days(stats.bestStreak)}.`
                : `Dictate anything today to keep it going. Your best is ${days(stats.bestStreak)}.`
              : 'Dictate once today and the flame lights.'}
          </p>
          {lit && (
            <p className="font-pixel text-px-1 text-ink-muted">
              {FLAME_NAME[flameTier(stats.streak)]}
              {(() => {
                const next = nextFlame(stats.streak);
                return next ? `. ${FLAME_NAME[next.tier]} at ${next.at} days.` : '. The hottest flame there is.';
              })()}
            </p>
          )}
        </div>
      </div>
      <div className="grid gap-3 @sm:grid-cols-3">
        <Stat value={compactCount(stats.totalTokens)} label="tokens dictated" />
        <Stat value={formatDollars(saved)} label="saved" />
        <Stat value={compactCount(stats.totalWords)} label={`words, ${minutes.toLocaleString()} ${minutes === 1 ? 'minute' : 'minutes'} spoken`} />
      </div>
      <p className="text-[12px] leading-5 text-ink-muted">{SAVINGS_BASIS} Tokens are estimated at about four characters each.</p>
      <Calendar days={stats.days} />
    </div>
  );
}
