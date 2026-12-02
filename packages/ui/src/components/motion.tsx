/*
 * Motion helpers from docs/design/motion.md (C1, C2, C5), for the app and the
 * site alike:
 *
 *   FRAME_MS          the interface clock: one frame is 50 ms
 *   motionAllowed     the OS does not ask for reduced motion and the motion switch is on
 *   useDitherFade     appear and leave through 25, 50, 75 percent dithers, one frame each
 *   DitherVeil        the dithered backdrop: 25 percent ink in light, 75 percent deep paper in dark
 *   outlineFrames     1 px ink outlines, one per frame, newest three kept (the zoom effect)
 *   zoomRects         the in-between rectangles for an open, maximize or close
 *   dropIn, riseIn    the 2-frame drop (-4, -2, 0 px) and the 4-frame rise (8, 6, 4, 2, 0 px)
 *
 * Everything returns at once when motion is not allowed, so callers get the
 * finished state with no extra code. Motion is driven from JavaScript (timers
 * and stepped Web Animations) rather than shared CSS keyframes: it needs no
 * stylesheet edits, cannot cross-fade masks in WebKit, and reads the motion
 * switch live. The only CSS this module adds is the veil's two theme tokens
 * and the motion-switch rule, injected once into <head>.
 */
import { useInsertionEffect, useLayoutEffect, useRef, useState, type CSSProperties, type MouseEventHandler, type RefObject } from 'react';
import { cn } from './cn';
import { DITHER_25, DITHER_50, DITHER_75, maskStyle } from './pixel';
import { motionAllowed, useMotionAllowed } from './hooks';

export { motionAllowed, useMotionAllowed };

/** One interface frame. Every interface duration is a whole number of these. */
export const FRAME_MS = 50;

/* ------------------------------------------------------------- stylesheet */

const CSS = [
  // The veil: 25 percent ink on light paper; in dark, a deep 75 percent veil of sunken paper.
  `:root{--px-veil-color:var(--ink);--px-veil-mask:${DITHER_25}}`,
  `@media (prefers-color-scheme: dark){:root:not([data-theme="light"]){--px-veil-color:var(--paper-sunken);--px-veil-mask:${DITHER_75}}}`,
  `:root[data-theme="dark"]{--px-veil-color:var(--paper-sunken);--px-veil-mask:${DITHER_75}}`,
  // The motion switch (C5): data-motion="off" on <html> behaves exactly like reduced motion.
  ':root[data-motion="off"] *,:root[data-motion="off"] *::before,:root[data-motion="off"] *::after{animation-duration:0.001ms!important;animation-iteration-count:1!important;transition-duration:0.001ms!important}',
].join('\n');

/** Adds the veil tokens and the motion-switch rule to <head>, once. Safe to call anywhere. */
export function ensureMotionStyles(): void {
  if (typeof document === 'undefined') return;
  let el = document.getElementById('flowship-motion');
  if (!el) {
    el = document.createElement('style');
    el.id = 'flowship-motion';
    document.head.append(el);
  }
  if (el.textContent !== CSS) el.textContent = CSS;
}

ensureMotionStyles();

/* ------------------------------------------------------------------- veil */

export interface DitherVeilProps {
  /** Makes the veil clickable (restore a maximized window, close a menu). Otherwise it ignores the pointer. */
  onClick?: MouseEventHandler<HTMLDivElement>;
  className?: string;
  style?: CSSProperties;
}

/**
 * The dithered backdrop behind dialogs and maximized windows. Decorative and
 * hidden from assistive tech: nothing under it is needed while it shows. It
 * appears at once (C4 recipe 4).
 */
export function DitherVeil({ onClick, className, style }: DitherVeilProps) {
  useInsertionEffect(ensureMotionStyles, []);
  return (
    <div
      aria-hidden
      onClick={onClick}
      className={cn('fixed inset-0', onClick ? 'pointer-events-auto' : 'pointer-events-none', className)}
      style={{ backgroundColor: 'var(--px-veil-color, var(--ink))', ...maskStyle(`var(--px-veil-mask, ${DITHER_25})`, '2px 2px'), ...style }}
    />
  );
}

/* ----------------------------------------------------------- dither fade */

export type DitherLevel = 25 | 50 | 75;

const DITHER: Record<DitherLevel, string> = { 25: DITHER_25, 50: DITHER_50, 75: DITHER_75 };

/** Mask style that shows an element at one dither level. */
export function ditherStyle(level: DitherLevel): CSSProperties {
  return maskStyle(DITHER[level], '2px 2px');
}

export interface DitherFadeOptions {
  /** Levels shown on the way in, one frame each, before the element is solid. Default 25, 50, 75 (solid at 150 ms). */
  inLevels?: readonly DitherLevel[];
  /** Levels shown on the way out, one frame each, before it unmounts. Default 50, 25 (gone at 100 ms). Empty leaves at once. */
  outLevels?: readonly DitherLevel[];
}

/**
 * Appear and leave through a dither (C2 px-dither-in and px-dither-out).
 * Render the element while `mounted`, with `style` spread onto it. Under
 * reduced motion or with the motion switch off it appears and leaves at once.
 */
export function useDitherFade(visible: boolean, { inLevels = [25, 50, 75], outLevels = [50, 25] }: DitherFadeOptions = {}): { mounted: boolean; style: CSSProperties } {
  const allowed = useMotionAllowed();
  const [mounted, setMounted] = useState(visible);
  const [level, setLevel] = useState<DitherLevel | null>(null);
  const levels = useRef({ inLevels, outLevels });
  levels.current = { inLevels, outLevels };
  const seen = useRef(visible);

  // Layout effect, so the first visible frame already carries the first level.
  useLayoutEffect(() => {
    // Nothing to leave if it has never been shown.
    if (!visible && !seen.current) return;
    seen.current = true;
    const steps = visible ? levels.current.inLevels : levels.current.outLevels;
    if (visible) setMounted(true);
    if (!allowed || steps.length === 0) {
      setLevel(null);
      if (!visible) setMounted(false);
      return;
    }
    let i = 0;
    setLevel(steps[0] ?? null);
    const id = window.setInterval(() => {
      i += 1;
      if (i < steps.length) {
        setLevel(steps[i] ?? null);
        return;
      }
      window.clearInterval(id);
      setLevel(null);
      if (!visible) setMounted(false);
    }, FRAME_MS);
    return () => window.clearInterval(id);
  }, [visible, allowed]);

  return { mounted: mounted || visible, style: level ? ditherStyle(level) : {} };
}

/* --------------------------------------------------------- outline frames */

type RectSource = Element | DOMRect | RefObject<Element | null> | null | undefined;

/** The viewport rectangle of an element, a ref to one, or a rectangle. */
export function rectOf(source: RectSource): DOMRect | null {
  if (!source) return null;
  if (source instanceof DOMRect) return source;
  const el = source instanceof Element ? source : source.current;
  return el && el.isConnected ? el.getBoundingClientRect() : null;
}

/**
 * Shows each rectangle as a 1 px ink outline, one per frame, keeping the
 * newest `trail + 1`. Resolves when the last frame has shown. Resolves at once,
 * drawing nothing, when motion is not allowed.
 */
export function outlineFrames(rects: readonly DOMRect[], { trail = 2, frameMs = FRAME_MS }: { trail?: number; frameMs?: number } = {}): Promise<void> {
  if (!motionAllowed() || rects.length === 0 || typeof document === 'undefined') return Promise.resolve();
  const layer = document.createElement('div');
  layer.setAttribute('aria-hidden', 'true');
  layer.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:1100';
  document.body.append(layer);
  return new Promise((resolve) => {
    let i = 0;
    const tick = () => {
      if (i === rects.length) {
        layer.remove();
        resolve();
        return;
      }
      const r = rects[i++] as DOMRect;
      const box = document.createElement('div');
      box.style.cssText =
        `position:absolute;left:${Math.round(r.left)}px;top:${Math.round(r.top)}px;` +
        `width:${Math.round(r.width)}px;height:${Math.round(r.height)}px;box-shadow:inset 0 0 0 1px var(--ink)`;
      layer.append(box);
      while (layer.childElementCount > trail + 1) layer.firstElementChild?.remove();
      window.setTimeout(tick, frameMs);
    };
    tick();
  });
}

/** `steps` rectangles between `from` and `to` (20, 40, 60, 80 percent of the way for 4). */
export function zoomRects(from: DOMRect, to: DOMRect, steps = 4): DOMRect[] {
  const at = (t: number) =>
    new DOMRect(from.left + (to.left - from.left) * t, from.top + (to.top - from.top) * t, from.width + (to.width - from.width) * t, from.height + (to.height - from.height) * t);
  return Array.from({ length: steps }, (_, k) => at((k + 1) / (steps + 1)));
}

/* -------------------------------------------------------------- entrances */

/** The 2-frame drop: -4, -2, then 0 px over 100 ms (C2 px-drop-in). Uses transform, so it composes with `translate`. */
export function dropIn(el: Element | null): Animation | null {
  if (!el || !motionAllowed()) return null;
  return el.animate([{ transform: 'translateY(-4px)' }, { transform: 'translateY(0)' }], { duration: FRAME_MS * 2, easing: 'steps(2, jump-end)' });
}

/** The 4-frame rise: 8, 6, 4, 2, then 0 px over 200 ms (C2 px-rise-in). */
export function riseIn(el: Element | null): Animation | null {
  if (!el || !motionAllowed()) return null;
  return el.animate([{ transform: 'translateY(8px)' }, { transform: 'translateY(0)' }], { duration: FRAME_MS * 4, easing: 'steps(4, jump-end)' });
}
