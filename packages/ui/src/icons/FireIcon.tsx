/**
 * FireIcon: the dictation streak's flame, an original pixel drawing (icons `fire-1` to
 * `fire-4`, and `fire-out`). While the streak is lit it loops the four frames at about
 * 8 frames a second with a little irregular timing, so the flicker feels alive without
 * flashing. It rests on its first frame under reduced motion, while the page's motion is
 * off (html[data-motion="off"]), and in a hidden tab. A broken streak shows the smoking ember.
 *
 * Tone 1 is the warm orange `ember` and tone 2 the yellow `mark` core; the ember goes
 * muted grey when the streak is out.
 */
import { useEffect, useState } from 'react';
import { PixelIcon } from './PixelIcon';
import type { IconName } from './icons';

const FRAMES: readonly IconName[] = ['fire-1', 'fire-2', 'fire-3', 'fire-4'];
const FRAME_MS = 125;

function still(): boolean {
  if (typeof window === 'undefined' || document.hidden) return true;
  return document.documentElement.getAttribute('data-motion') === 'off' || window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

export interface FireIconProps {
  /** 16 or 32 px; any whole multiple of 16 stays crisp. */
  size?: number;
  /** False shows the smoking ember of a broken streak. */
  lit?: boolean;
  /** An accessible name; without it the flame is decorative. */
  title?: string;
  className?: string;
}

export function FireIcon({ size = 16, lit = true, title, className }: FireIconProps) {
  const [frame, setFrame] = useState(0);

  useEffect(() => {
    if (!lit) return;
    let timer = 0;
    const tick = () => {
      if (!still()) setFrame((f) => (f + 1) % FRAMES.length);
      timer = window.setTimeout(tick, FRAME_MS + Math.round(Math.random() * 45));
    };
    timer = window.setTimeout(tick, FRAME_MS);
    return () => window.clearTimeout(timer);
  }, [lit]);

  const name: IconName = lit ? (FRAMES[frame] ?? 'fire-1') : 'fire-out';
  const tones = lit ? 'text-ember [--pixel-icon-2:var(--mark)]' : 'text-ink-faint [--pixel-icon-2:var(--ember)]';
  return <PixelIcon name={name} size={size} title={title} className={className ? `${tones} ${className}` : tones} />;
}
