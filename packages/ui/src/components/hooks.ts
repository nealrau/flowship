/*
 * Small hooks shared by the restyled components. No dependencies.
 */
import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type Ref, type RefObject } from 'react';

const REDUCED = '(prefers-reduced-motion: reduce)';

function subscribeReduced(callback: () => void) {
  if (typeof window === 'undefined' || !window.matchMedia) return () => {};
  const query = window.matchMedia(REDUCED);
  query.addEventListener('change', callback);
  return () => query.removeEventListener('change', callback);
}

/** True while the OS asks for reduced motion. */
export function useReducedMotion(): boolean {
  return useSyncExternalStore(
    subscribeReduced,
    () => typeof window !== 'undefined' && window.matchMedia?.(REDUCED).matches === true,
    () => false,
  );
}

/**
 * Whether motion may play right now: the OS does not ask for reduced motion
 * and the page's motion switch is not off (`<html data-motion="off">`,
 * docs/design/motion.md C5). Read live, so a change applies without a reload.
 */
export function motionAllowed(): boolean {
  if (typeof window === 'undefined') return false;
  if (window.matchMedia?.(REDUCED).matches) return false;
  return document.documentElement.getAttribute('data-motion') !== 'off';
}

function subscribeMotion(callback: () => void) {
  if (typeof window === 'undefined') return () => {};
  const query = window.matchMedia?.(REDUCED);
  query?.addEventListener('change', callback);
  const observer = new MutationObserver(callback);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-motion'] });
  return () => {
    query?.removeEventListener('change', callback);
    observer.disconnect();
  };
}

/** motionAllowed() as a hook that re-renders when the OS setting or the motion switch changes. */
export function useMotionAllowed(): boolean {
  return useSyncExternalStore(subscribeMotion, motionAllowed, () => false);
}

/** Controlled when `value` is set, uncontrolled otherwise, the way native inputs behave. */
export function useControllableState<T>({
  value,
  defaultValue,
  onChange,
}: {
  value?: T;
  defaultValue: T;
  onChange?: (value: T) => void;
}): [T, (next: T | ((previous: T) => T)) => void] {
  const [inner, setInner] = useState(defaultValue);
  const controlled = value !== undefined;
  const current = controlled ? (value as T) : inner;
  const latest = useRef({ current, controlled, onChange });
  latest.current = { current, controlled, onChange };

  const set = useCallback((next: T | ((previous: T) => T)) => {
    const { current: previous, controlled: isControlled, onChange: notify } = latest.current;
    const resolved = typeof next === 'function' ? (next as (previous: T) => T)(previous) : next;
    if (Object.is(resolved, previous)) return;
    if (!isControlled) setInner(resolved);
    latest.current = { ...latest.current, current: resolved };
    notify?.(resolved);
  }, []);

  return [current, set];
}

/**
 * A frame counter that advances `fps` times a second while `active`. Used for
 * stepped animations that must stop under reduced motion (the caller passes
 * `active = false`) and that should not run in hidden tabs.
 */
export function useStepClock(fps: number, active: boolean): number {
  const [frame, setFrame] = useState(0);
  useEffect(() => {
    if (!active) return;
    const id = window.setInterval(() => {
      if (!document.hidden) setFrame((f) => (f + 1) % 1_000_000);
    }, 1000 / Math.max(1, fps));
    return () => window.clearInterval(id);
  }, [fps, active]);
  return frame;
}

/** The element's content width in whole CSS pixels, kept current with a ResizeObserver. */
export function useElementWidth<T extends HTMLElement>(): [(node: T | null) => void, number] {
  const [node, setNode] = useState<T | null>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    if (!node) return;
    const read = () => setWidth(Math.floor(node.clientWidth));
    read();
    const observer = new ResizeObserver(read);
    observer.observe(node);
    return () => observer.disconnect();
  }, [node]);
  return [setNode, width];
}

/** Elements that can take keyboard focus, in DOM order. */
export function focusableIn(root: HTMLElement | null): HTMLElement[] {
  if (!root) return [];
  const selector = [
    'a[href]',
    'button:not([disabled])',
    'input:not([disabled]):not([type="hidden"])',
    'select:not([disabled])',
    'textarea:not([disabled])',
    '[tabindex]:not([tabindex="-1"])',
    '[contenteditable="true"]',
  ].join(',');
  return Array.from(root.querySelectorAll<HTMLElement>(selector)).filter(
    (el) => !el.hasAttribute('inert') && el.getAttribute('aria-hidden') !== 'true' && el.getClientRects().length > 0,
  );
}

/** Merge several refs into one callback ref. */
export function mergeRefs<T>(...refs: (Ref<T> | undefined)[]): (node: T | null) => void {
  return (node) => {
    for (const ref of refs) {
      if (typeof ref === 'function') ref(node);
      else if (ref) (ref as RefObject<T | null>).current = node;
    }
  };
}
