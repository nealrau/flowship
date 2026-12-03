/*
 * Site motion: the Motion switch, and the small stepped helpers from
 * docs/design/motion.md (C1, C2, C5). Everything here moves on the 50 ms
 * interface frame in whole CSS pixels, and does nothing when motion is not
 * allowed (the OS asks for reduced motion and the visitor has not turned
 * motion on, or the visitor switched it off).
 *
 * outlineFrames, zoomRects, and the typewriter follow the spec's reference
 * code; they could move to packages/ui once the shared versions land there.
 */
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';

/* ------------------------------------------------------------ the switch */

const KEY = 'flowship-motion';
const REDUCED = '(prefers-reduced-motion: reduce)';

type Pref = 'on' | 'off' | null;

function readPref(): Pref {
  try {
    const v = window.localStorage.getItem(KEY);
    return v === 'on' || v === 'off' ? v : null;
  } catch {
    return null;
  }
}

let pref: Pref = typeof window === 'undefined' ? null : readPref();
const listeners = new Set<() => void>();
let query: MediaQueryList | null = null;

const osReduced = () => typeof window !== 'undefined' && window.matchMedia(REDUCED).matches;

/**
 * Live check, read at the moment something wants to move. With no choice
 * made, motion follows the OS (reduced motion starts paused); an explicit
 * choice on the page wins.
 */
export function motionAllowed(): boolean {
  if (typeof window === 'undefined') return false;
  return pref ? pref === 'on' : !osReduced();
}

const emit = () => listeners.forEach((l) => l());

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!query && typeof window !== 'undefined') {
    query = window.matchMedia(REDUCED);
    query.addEventListener('change', emit);
  }
  return () => {
    listeners.delete(listener);
  };
}

export function setMotion(on: boolean): void {
  pref = on ? 'on' : 'off';
  try {
    window.localStorage.setItem(KEY, pref);
  } catch {
    /* storage can be unavailable; the switch still works for this page */
  }
  emit();
}

/** True while motion is allowed; re-renders when the switch or the OS setting changes. */
export function useMotion(): boolean {
  return useSyncExternalStore(subscribe, motionAllowed, () => false);
}

/** The visitor's own choice on this page, or null while motion follows the OS. */
export function motionChoice(): 'on' | 'off' | null {
  return pref;
}

/** The visitor's own choice as a hook; re-renders when they flip the Motion switch. */
export function useMotionChoice(): 'on' | 'off' | null {
  return useSyncExternalStore(subscribe, motionChoice, () => null);
}

/**
 * Mirrors the switch onto <html data-motion> while the site is mounted: "off"
 * whenever motion is not allowed, so CSS treats it exactly like reduced
 * motion; "on" when the visitor turned motion on themselves, which the art
 * package reads as overriding the OS setting; no attribute otherwise. Removed
 * on unmount, so other surfaces sharing the document are not affected.
 */
export function useMotionAttribute(): void {
  const allowed = useMotion();
  const choice = useSyncExternalStore(subscribe, motionChoice, () => null);
  useEffect(() => {
    const root = document.documentElement;
    if (!allowed) root.setAttribute('data-motion', 'off');
    else if (choice === 'on') root.setAttribute('data-motion', 'on');
    else root.removeAttribute('data-motion');
    return () => root.removeAttribute('data-motion');
  }, [allowed, choice]);
}

/* ------------------------------------------------------- outline frames */

/** One rectangle in viewport coordinates. */
export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

export const boxOf = (el: Element): Box => {
  const r = el.getBoundingClientRect();
  return { left: r.left, top: r.top, width: r.width, height: r.height };
};

/**
 * Shows each box as a 1 px ink outline, one per 50 ms frame, keeping the newest
 * `trail + 1`. Resolves when the last frame has shown. Does nothing (and
 * resolves at once) when motion is not allowed.
 */
export function outlineFrames(boxes: Box[], { trail = 2, frameMs = 50 } = {}): Promise<void> {
  if (!motionAllowed() || boxes.length === 0) return Promise.resolve();
  const layer = document.createElement('div');
  layer.setAttribute('aria-hidden', 'true');
  layer.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:1000';
  document.body.append(layer);
  return new Promise((resolve) => {
    let i = 0;
    const tick = () => {
      if (i === boxes.length) {
        layer.remove();
        resolve();
        return;
      }
      const b = boxes[i++] as Box;
      const el = document.createElement('div');
      el.style.cssText =
        `position:absolute;left:${Math.round(b.left)}px;top:${Math.round(b.top)}px;` +
        `width:${Math.round(b.width)}px;height:${Math.round(b.height)}px;box-shadow:inset 0 0 0 1px var(--ink)`;
      layer.append(el);
      while (layer.childElementCount > trail + 1) layer.firstElementChild?.remove();
      window.setTimeout(tick, frameMs);
    };
    tick();
  });
}

/** Boxes between `from` and `to` at 1/(steps+1) .. steps/(steps+1) of the way (20, 40, 60, 80 percent for 4). */
export function zoomRects(from: Box, to: Box, steps = 4): Box[] {
  const at = (t: number): Box => ({
    left: from.left + (to.left - from.left) * t,
    top: from.top + (to.top - from.top) * t,
    width: from.width + (to.width - from.width) * t,
    height: from.height + (to.height - from.height) * t,
  });
  return Array.from({ length: steps }, (_, k) => at((k + 1) / (steps + 1)));
}

/* ------------------------------------------------------------- typing */

/** Punctuation holds a beat, like speech: 300 ms after . ! ? and 150 ms after , ; : */
function beatAfter(c: string | undefined): number {
  if (!c) return 0;
  if (/[.!?]/.test(c)) return 300;
  if (/[,;:]/.test(c)) return 150;
  return 0;
}

export interface Segment {
  text: string;
  /** Characters per second: 50 for terminal and code, 30 for conversation. */
  cps: number;
}

export interface Typewriter {
  /** Index of the segment being typed (segments.length when all are done). */
  index: number;
  /** Characters shown in the current segment. */
  count: number;
  done: boolean;
  /** Completes everything at once (click to skip, reduced motion). */
  finish: () => void;
}

/**
 * Types segments one after another while `run` is true, pausing (not
 * resetting) while it is false. Without motion, everything is shown at once.
 */
export function useTypewriter(segments: Segment[], run: boolean): Typewriter {
  const allowed = useMotion();
  const [pos, setPos] = useState({ index: 0, count: 0 });
  const segs = useRef(segments);
  segs.current = segments;
  const total = segments.length;
  const done = !allowed || pos.index >= total;

  // Switching motion off finishes the text for good; switching it back on does not retype it.
  useEffect(() => {
    if (!allowed) setPos({ index: total, count: 0 });
  }, [allowed, total]);

  useEffect(() => {
    if (done || !run) return;
    const seg = segs.current[pos.index];
    if (!seg) return;
    const prev = pos.count > 0 ? seg.text[pos.count - 1] : undefined;
    const delay = 1000 / seg.cps + beatAfter(prev);
    const t = window.setTimeout(() => {
      setPos((p) => {
        const s = segs.current[p.index];
        if (!s) return p;
        return p.count + 1 >= s.text.length ? { index: p.index + 1, count: 0 } : { index: p.index, count: p.count + 1 };
      });
    }, delay);
    return () => window.clearTimeout(t);
  }, [done, run, pos]);

  const finish = () => setPos({ index: total, count: 0 });
  return done ? { index: total, count: 0, done: true, finish } : { index: pos.index, count: pos.count, done: false, finish };
}

/**
 * True once the element has been at least `threshold` visible while the tab
 * is visible, and false again while it is out of view, so typing can start at
 * 40 percent visibility and rest off screen.
 */
export function useInView<T extends Element>(threshold = 0.4): [(node: T | null) => void, boolean] {
  const [node, setNode] = useState<T | null>(null);
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    if (!node) return;
    let inView = false;
    const update = () => setVisible(inView && !document.hidden);
    const io = new IntersectionObserver(
      (entries) => {
        const e = entries[entries.length - 1];
        inView = Boolean(e && e.isIntersecting && e.intersectionRatio >= threshold - 0.001);
        update();
      },
      { threshold: [0, threshold] },
    );
    io.observe(node);
    document.addEventListener('visibilitychange', update);
    return () => {
      io.disconnect();
      document.removeEventListener('visibilitychange', update);
    };
  }, [node, threshold]);
  return [setNode, visible];
}

/** sessionStorage, quietly: a failure means "not remembered", never an error. */
export const session = {
  get(key: string): string | null {
    try {
      return window.sessionStorage.getItem(key);
    } catch {
      return null;
    }
  },
  set(key: string, value: string): void {
    try {
      window.sessionStorage.setItem(key, value);
    } catch {
      /* not remembered beyond this page view */
    }
  },
};
