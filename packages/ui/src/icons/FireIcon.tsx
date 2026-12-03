/**
 * FireIcon: the dictation streak's flame, an original pixel drawing. While the
 * streak is lit it loops four frames at about 8 frames a second with a little
 * irregular timing, so the flicker feels alive without flashing. It rests on its
 * first frame under reduced motion, while the page's motion is off
 * (html[data-motion="off"]), and in a hidden tab. A broken streak shows the
 * smoking ember (`fire-out`).
 *
 * The flame grows with the streak (user request: "more flamey and redder, then
 * purple, then blue, then rainbow over 100 days"):
 *
 *   1 to 6 days     spark    `fire-1..4`, ember orange with a yellow core
 *   7 to 29 days    blaze    `blaze-1..4` (taller, wider, with sparks), red
 *   30 to 59 days   violet   blaze frames, purple with a lilac core
 *   60 to 99 days   blue     blaze frames, blue with an ice core, a little faster
 *   100 days on     rainbow  blaze frames, each row its own hue, the hues climbing
 *                            through the flame as it flickers
 */
import type React from 'react';
import { useEffect, useId, useState } from 'react';
import { PixelIcon } from './PixelIcon';
import { icons, type IconName } from './icons';
import { snapPixelIconSize } from './PixelIcon';

export type FlameTier = 'out' | 'spark' | 'blaze' | 'violet' | 'blue' | 'rainbow';

/** The flame for a streak of `days`. */
export function flameTier(days: number, lit = days > 0): FlameTier {
  if (!lit || days <= 0) return 'out';
  if (days >= 100) return 'rainbow';
  if (days >= 60) return 'blue';
  if (days >= 30) return 'violet';
  if (days >= 7) return 'blaze';
  return 'spark';
}

/** The streak length where the next flame starts, and what it is called; none past rainbow. */
export function nextFlame(days: number): { at: number; tier: FlameTier } | null {
  for (const [at, tier] of [
    [7, 'blaze'],
    [30, 'violet'],
    [60, 'blue'],
    [100, 'rainbow'],
  ] as const) {
    if (days < at) return { at, tier };
  }
  return null;
}

/** A plain word for each flame, for captions. */
export const FLAME_NAME: Record<FlameTier, string> = {
  out: 'Out',
  spark: 'Spark',
  blaze: 'Blaze',
  violet: 'Violet flame',
  blue: 'Blue flame',
  rainbow: 'Rainbow flame',
};

const SPARK: readonly IconName[] = ['fire-1', 'fire-2', 'fire-3', 'fire-4'];
const BLAZE: readonly IconName[] = ['blaze-1', 'blaze-2', 'blaze-3', 'blaze-4'];

const TONES: Record<Exclude<FlameTier, 'rainbow'>, string> = {
  out: 'text-ink-faint [--pixel-icon-2:var(--ember)]',
  spark: 'text-ember [--pixel-icon-2:var(--mark)]',
  blaze: 'text-[var(--flame-blaze)] [--pixel-icon-2:var(--flame-blaze-core)]',
  violet: 'text-[var(--flame-violet)] [--pixel-icon-2:var(--flame-violet-core)]',
  blue: 'text-[var(--flame-blue)] [--pixel-icon-2:var(--flame-blue-core)]',
};

/** Hotter flames flicker a little faster. */
const FRAME_MS: Record<FlameTier, number> = { out: 0, spark: 125, blaze: 110, violet: 105, blue: 95, rainbow: 95 };

function still(): boolean {
  if (typeof window === 'undefined' || document.hidden) return true;
  return document.documentElement.getAttribute('data-motion') === 'off' || window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

export interface FireIconProps {
  /** 16 or 32 px; any whole multiple of 16 stays crisp. */
  size?: number;
  /** False shows the smoking ember of a broken streak. */
  lit?: boolean;
  /** The streak's length in days, which picks the flame. Without it the flame is a spark. */
  days?: number;
  /** An accessible name; without it the flame is decorative. */
  title?: string;
  className?: string;
}

/** Each row of the rainbow flame takes the next hue; the core is a paler shade of its row. */
function RainbowFlame({ name, frame, size, title, className }: { name: IconName; frame: number; size: number; title?: string; className?: string }) {
  const titleId = useId();
  const grid = icons[name];
  const px = snapPixelIconSize(size);
  const labelled = typeof title === 'string' && title.length > 0;
  const rects: React.ReactElement[] = [];
  grid.forEach((row, y) => {
    const hue = (y * 24 + frame * 30) % 360;
    [...row].forEach((cell, x) => {
      if (cell === '.') return;
      const fill = cell === '2' ? `hsl(${hue} 95% 78%)` : `hsl(${hue} 85% 55%)`;
      rects.push(<rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={fill} />);
    });
  });
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 16 16"
      width={px}
      height={px}
      shapeRendering="crispEdges"
      className={className}
      data-pixel-icon={name}
      {...(labelled ? { role: 'img', 'aria-labelledby': titleId } : { 'aria-hidden': true })}
    >
      {labelled ? <title id={titleId}>{title}</title> : null}
      {rects}
    </svg>
  );
}

export function FireIcon({ size = 16, lit = true, days, title, className }: FireIconProps) {
  const tier = days === undefined ? (lit ? 'spark' : 'out') : flameTier(days, lit);
  const [frame, setFrame] = useState(0);

  useEffect(() => {
    if (tier === 'out') return;
    let timer = 0;
    const ms = FRAME_MS[tier];
    const tick = () => {
      if (!still()) setFrame((f) => (f + 1) % 12);
      timer = window.setTimeout(tick, ms + Math.round(Math.random() * 45));
    };
    timer = window.setTimeout(tick, ms);
    return () => window.clearTimeout(timer);
  }, [tier]);

  if (tier === 'out') {
    return <PixelIcon name="fire-out" size={size} title={title} className={className ? `${TONES.out} ${className}` : TONES.out} />;
  }
  const frames = tier === 'spark' ? SPARK : BLAZE;
  const name: IconName = frames[frame % frames.length] ?? frames[0] ?? 'fire-1';
  if (tier === 'rainbow') return <RainbowFlame name={name} frame={frame} size={size} title={title} className={className} />;
  const tones = TONES[tier];
  return <PixelIcon name={name} size={size} title={title} className={className ? `${tones} ${className}` : tones} />;
}
