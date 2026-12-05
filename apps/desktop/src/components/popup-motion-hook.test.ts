/*
 * usePopupMotion itself, driven with the system's reduced-motion setting and
 * with the motion switch (data-motion="off", which the device profile sets).
 * The tests run in Node without a DOM, so this file stands in a small hook
 * runtime for React's state, ref and effect hooks (layout effects run after
 * each render, before the next one, as in React) and a minimal window and
 * document for the motion switch to read. Everything else is the real code:
 * usePopupMotion, useMotionAllowed and PopupLayer.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const env = vi.hoisted(() => {
  const state = { systemReduced: false, attrs: {} as Record<string, string> };
  const g = globalThis as Record<string, unknown>;
  g.window = {
    devicePixelRatio: 1,
    matchMedia: (query: string) => ({ matches: query.includes('reduce') && state.systemReduced, addEventListener() {}, removeEventListener() {} }),
  };
  g.document = {
    documentElement: { getAttribute: (name: string) => state.attrs[name] ?? null },
    getElementById: () => null,
    createElement: () => ({ id: '', textContent: '' }),
    head: { append() {} },
  };
  g.MutationObserver = class {
    observe() {}
    disconnect() {}
  };
  return state;
});

const runtime = vi.hoisted(() => {
  type Slot = Record<string, unknown>;
  const r = { slots: [] as Slot[], i: 0, queue: [] as (() => void)[], rendering: false, dirty: false, rerender: null as null | (() => void) };
  const schedule = () => {
    if (r.rendering) r.dirty = true;
    else r.rerender?.();
  };
  const changed = (a?: unknown[], b?: unknown[]) => !a || !b || a.length !== b.length || a.some((x, k) => !Object.is(x, b[k]));
  function slot(make: () => Slot): Slot {
    const k = r.i++;
    if (!r.slots[k]) r.slots[k] = make();
    return r.slots[k] as Slot;
  }
  function useState<T>(init: T | (() => T)) {
    const s = slot(() => ({ value: typeof init === 'function' ? (init as () => T)() : init }));
    s.set ??= (next: T | ((p: T) => T)) => {
      const value = typeof next === 'function' ? (next as (p: T) => T)(s.value as T) : next;
      if (Object.is(value, s.value)) return;
      s.value = value;
      schedule();
    };
    return [s.value as T, s.set];
  }
  function useRef<T>(init: T) {
    return slot(() => ({ current: init }));
  }
  function useEffectLike(fn: () => void | (() => void), deps?: unknown[]) {
    const k = r.i++;
    const prev = r.slots[k];
    if (prev && !changed(prev.deps as unknown[] | undefined, deps)) return;
    const s: Slot = { deps, cleanup: prev?.cleanup };
    r.slots[k] = s;
    r.queue.push(() => {
      (s.cleanup as (() => void) | undefined)?.();
      const cleanup = fn();
      s.cleanup = typeof cleanup === 'function' ? cleanup : undefined;
    });
  }
  function useSyncExternalStore<T>(subscribe: (cb: () => void) => () => void, get: () => T) {
    slot(() => ({ unsubscribe: subscribe(schedule) }));
    return get();
  }
  function mount<T>(render: () => T) {
    const results: T[] = [];
    const run = () => {
      r.rendering = true;
      do {
        r.dirty = false;
        r.i = 0;
        results.push(render());
        while (r.queue.length) r.queue.shift()?.();
      } while (r.dirty);
      r.rendering = false;
    };
    r.rerender = run;
    run();
    return {
      results,
      rerender: run,
      get current() {
        return results[results.length - 1] as T;
      },
      unmount() {
        for (const s of r.slots) (s?.cleanup as (() => void) | undefined)?.();
      },
    };
  }
  function reset() {
    r.slots = [];
    r.i = 0;
    r.queue = [];
    r.dirty = false;
    r.rendering = false;
    r.rerender = null;
  }
  return { useState, useRef, useEffectLike, useSyncExternalStore, mount, reset };
});

vi.mock('react', async (importOriginal) => {
  const actual = await importOriginal<typeof import('react')>();
  return {
    ...actual,
    useState: runtime.useState,
    useRef: runtime.useRef,
    useLayoutEffect: runtime.useEffectLike,
    useEffect: runtime.useEffectLike,
    useInsertionEffect: () => undefined,
    useSyncExternalStore: runtime.useSyncExternalStore,
  };
});

import { POPUP_CLASS, POPUP_ENTER_MS, POPUP_LEAVE_MS, PopupLayer, usePopupMotion, type PopupPhase } from './popup-motion';

const ANIMATION_CLASSES: string[] = Object.values(POPUP_CLASS);

/** Mounts usePopupMotion with the real PopupLayer around a line of text. */
function mountPopup() {
  const props = { visible: false };
  const view = runtime.mount(() => {
    const phase: PopupPhase = usePopupMotion(props.visible);
    const element = PopupLayer({ phase, children: 'Listening' }) as { props: { className?: string } } | null;
    return { phase, className: element?.props.className ?? null };
  });
  return {
    view,
    set(visible: boolean) {
      props.visible = visible;
      view.rerender();
    },
  };
}

function expectNoMotion(results: { phase: PopupPhase; className: string | null }[]) {
  for (const r of results) {
    expect(['hidden', 'shown']).toContain(r.phase);
    for (const name of ANIMATION_CLASSES) expect(r.className ?? '').not.toContain(name);
  }
}

beforeEach(() => {
  vi.useFakeTimers();
  runtime.reset();
  env.systemReduced = false;
  env.attrs = {};
});

afterEach(() => {
  vi.useRealTimers();
});

describe('usePopupMotion with motion allowed (the harness plays the animation)', () => {
  it('enters, rests, leaves and is gone on the named times', () => {
    const popup = mountPopup();
    expect(popup.view.current.phase).toBe('hidden');
    popup.set(true);
    expect(popup.view.current.phase).toBe('enter');
    expect(popup.view.current.className).toContain(POPUP_CLASS.enter);
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(POPUP_ENTER_MS);
    expect(popup.view.current.phase).toBe('shown');
    popup.set(false);
    expect(popup.view.current.className).toContain(POPUP_CLASS.leave);
    vi.advanceTimersByTime(POPUP_LEAVE_MS);
    expect(popup.view.current.phase).toBe('hidden');
    popup.view.unmount();
  });
});

describe('usePopupMotion with reduced motion', () => {
  for (const [name, turnOff] of [
    ['the system setting asks for reduced motion', () => (env.systemReduced = true)],
    ['the motion switch is off (data-motion="off", the device profile)', () => (env.attrs['data-motion'] = 'off')],
  ] as const) {
    it(`${name}: a show is shown at once, a hide is hidden at once, no class, no timer`, () => {
      turnOff();
      const popup = mountPopup();
      popup.set(true);
      expect(popup.view.current.phase).toBe('shown');
      expect(vi.getTimerCount()).toBe(0);
      popup.set(false);
      expect(popup.view.current.phase).toBe('hidden');
      expect(popup.view.current.className).toBeNull();
      expect(vi.getTimerCount()).toBe(0);
      popup.set(true);
      popup.set(false);
      popup.set(true);
      expect(popup.view.current.phase).toBe('shown');
      expect(vi.getTimerCount()).toBe(0);
      expectNoMotion(popup.view.results);
      popup.view.unmount();
    });
  }
});
