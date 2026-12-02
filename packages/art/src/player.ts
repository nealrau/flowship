/**
 * Steps an animation at a fixed fps with requestAnimationFrame. Playback
 * pauses while the target is off screen or the tab is hidden and resumes
 * where it left off. When motion is not allowed (see motion.ts: the page's
 * html[data-motion="off"], or prefers-reduced-motion without a data-motion
 * "on" override; both watched for changes), it shows the still frame and
 * stops. Browser only.
 */
import { motionAllowed, watchMotion } from './motion.ts';

export interface PlayerOptions {
  /** Element whose visibility gates playback. */
  readonly target: Element;
  readonly frames: number;
  readonly fps: number;
  /** Frame shown when not animating. */
  readonly still: number;
  /** False shows the still frame only. */
  readonly animate: boolean;
  readonly paint: (frame: number) => void;
  readonly rootMargin?: string;
}

export interface Player {
  /** Paint the current frame again, for example after a palette change. */
  repaint(): void;
  stop(): void;
}

export function play(o: PlayerOptions): Player {
  let reduced = !motionAllowed();
  let onScreen = true;
  let tabHidden = document.visibilityState === 'hidden';
  let frame = reduced || !o.animate ? o.still : 0;
  let raf = 0;
  let last = 0;
  let carry = 0;
  const step = 1000 / o.fps;

  const tick = (now: number): void => {
    raf = 0;
    if (reduced || !onScreen || tabHidden) return;
    if (last !== 0) carry += Math.min(now - last, 250);
    last = now;
    let advanced = false;
    while (carry >= step) {
      carry -= step;
      frame = (frame + 1) % o.frames;
      advanced = true;
    }
    if (advanced) o.paint(frame);
    raf = window.requestAnimationFrame(tick);
  };
  const sync = (): void => {
    const run = o.animate && !reduced && onScreen && !tabHidden;
    if (run && raf === 0) {
      last = 0;
      carry = 0;
      raf = window.requestAnimationFrame(tick);
    } else if (!run && raf !== 0) {
      window.cancelAnimationFrame(raf);
      raf = 0;
    }
  };
  const onMotion = (): void => {
    const was = reduced;
    reduced = !motionAllowed();
    if (reduced && !was) {
      frame = o.still;
      o.paint(frame);
    }
    sync();
  };
  const onVisibility = (): void => {
    tabHidden = document.visibilityState === 'hidden';
    sync();
  };

  const intersect = new IntersectionObserver(
    (entries) => {
      const entry = entries[entries.length - 1];
      if (!entry) return;
      onScreen = entry.isIntersecting;
      sync();
    },
    { rootMargin: o.rootMargin ?? '64px' },
  );
  intersect.observe(o.target);
  const unwatchMotion = watchMotion(onMotion);
  document.addEventListener('visibilitychange', onVisibility);

  o.paint(frame);
  sync();

  return {
    repaint: () => o.paint(frame),
    stop: () => {
      if (raf !== 0) window.cancelAnimationFrame(raf);
      raf = 0;
      intersect.disconnect();
      unwatchMotion();
      document.removeEventListener('visibilitychange', onVisibility);
    },
  };
}
