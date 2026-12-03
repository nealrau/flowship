/*
 * WifiTickDown: the Wi-Fi pixel icon losing its arcs one at a time, then the
 * crossed-out offline icon, on a loop. It says "this keeps working with the
 * network off" without words; the caller gives screen readers the sentence.
 *
 * Frames come from the shared icon set (packages/ui icons `wifi` and
 * `offline`), with the outer and middle arcs cleared row by row, so the
 * animation always matches the icons. Frame changes are whole-frame swaps, not
 * movement, so they continue under reduced motion; the site's Motion switch,
 * turned off, rests on the offline frame. It waits while off screen or in a
 * hidden tab.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import { icons } from '@ui/icons/icons';
import { gridPath } from '@ui/icons/paths';
import { useMotionChoice } from '@site/lib/motion';
import { cn } from '@ui/lib/utils';

/** Rows of the 16 x 16 `wifi` grid that hold each arc, outermost first. */
const OUTER_ARC = [3, 4, 5];
const MIDDLE_ARC = [7, 8, 9];

const clear = (grid: readonly string[], rows: number[]) => grid.map((row, i) => (rows.includes(i) ? '.'.repeat(row.length) : row));

/** Each frame and how long it stays, in ms. */
const TIMING = [1000, 450, 450, 1800] as const;

function onScreen(el: Element | null): boolean {
  if (!el || document.hidden) return false;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.bottom > 0 && r.top < window.innerHeight;
}

export function WifiTickDown({ size = 48, className }: { size?: 32 | 48; className?: string }) {
  const frames = useMemo(() => {
    const wifi = icons.wifi;
    return [wifi, clear(wifi, OUTER_ARC), clear(wifi, [...OUTER_ARC, ...MIDDLE_ARC]), icons.offline].map((g) => gridPath(g, '1'));
  }, []);
  const stopped = useMotionChoice() === 'off';
  const ref = useRef<SVGSVGElement>(null);
  const [frame, setFrame] = useState(0);
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (stopped) return;
    const timer = window.setTimeout(() => {
      if (onScreen(ref.current)) setFrame((f) => (f + 1) % frames.length);
      else setTick((t) => t + 1);
    }, TIMING[frame] ?? 600);
    return () => window.clearTimeout(timer);
  }, [stopped, frame, tick, frames.length]);

  const shown = stopped ? frames.length - 1 : frame;
  return (
    <svg
      ref={ref}
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 16 16"
      width={size}
      height={size}
      shapeRendering="crispEdges"
      aria-hidden="true"
      className={cn('inline-block shrink-0 align-middle text-ink', className)}
    >
      <path d={frames[shown]} fill="currentColor" />
    </svg>
  );
}
