/*
 * useLiveTranscript itself, with the same small hook runtime as popup-motion-hook.test.ts:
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
    useCallback: <T,>(f: T) => f,
  };
});


import type { BubbleSnapshot } from '@/bridge/types';
import type { PopupPhase } from './popup-motion';
import { TX_CLASS, TranscriptBox, useLiveTranscript } from './transcript-box';

const ANIMATION: string[] = [TX_CLASS.enter, TX_CLASS.leave, TX_CLASS.step];

/** Mounts useLiveTranscript and the real TranscriptBox, called as a function to read its classes. */
function mountBox() {
  const props: { snapshot: BubbleSnapshot; phase: PopupPhase } = { snapshot: { state: 'hidden' }, phase: 'hidden' };
  let clock = 10_000;
  const now = () => clock;
  const view = runtime.mount(() => {
    const live = useLiveTranscript(props.snapshot, props.phase, { clock: now });
    const element = TranscriptBox({ transcript: live.transcript, now: live.now }) as unknown;
    return { live, markup: JSON.stringify(element, (_k, v) => (typeof v === 'function' ? undefined : v)) };
  });
  return {
    view,
    set(snapshot: BubbleSnapshot, phase: PopupPhase) {
      props.snapshot = snapshot;
      props.phase = phase;
      view.rerender();
    },
    tick(ms: number) {
      clock += ms;
      vi.advanceTimersByTime(ms);
    },
  };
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

describe('useLiveTranscript', () => {
  for (const [name, turnOff] of [
    ['the system setting asks for reduced motion', () => (env.systemReduced = true)],
    ['the motion switch is off (the device profile)', () => (env.attrs['data-motion'] = 'off')],
  ] as const) {
    it(`${name}: words appear at once, a struck word goes at once after its moment, no animation class ever`, () => {
      turnOff();
      const box = mountBox();
      box.set({ state: 'listening', live: true, partial: 'send it to mark' }, 'shown');
      expect(box.view.current.live.transcript.motion).toBe(false);
      expect(box.view.current.live.transcript.words.every((w) => w.state === 'shown')).toBe(true);
      box.set({ state: 'listening', live: true, partial: 'send it to Marcus' }, 'shown');
      expect(box.view.current.live.transcript.words.some((w) => w.state === 'struck')).toBe(true);
      box.tick(1_000);
      expect(box.view.current.live.transcript.words.map((w) => w.text)).toEqual(['send', 'it', 'to', 'Marcus']);
      for (const r of box.view.results) for (const name of ANIMATION) expect(r.markup).not.toContain(`"${name}`);
      box.view.unmount();
    });
  }

  it('forgets every word when the popup is hidden', () => {
    const box = mountBox();
    box.set({ state: 'listening', live: true, partial: 'hook-canary-58 words' }, 'shown');
    expect(box.view.current.live.transcript.words.length).toBeGreaterThan(0);
    box.set({ state: 'hidden' }, 'hidden');
    expect(box.view.current.live.transcript.words).toHaveLength(0);
    expect(JSON.stringify(box.view.current)).not.toContain('hook-canary-58');
    box.view.unmount();
  });

  it('starts empty on a new recording', () => {
    const box = mountBox();
    box.set({ state: 'inserted', live: true, transcript: [{ kind: 'heard', text: 'old words' }] }, 'shown');
    expect(box.view.current.live.transcript.words.length).toBe(2);
    box.set({ state: 'listening', live: true, partial: '' }, 'shown');
    expect(box.view.current.live.transcript.words).toHaveLength(0);
    box.view.unmount();
  });
});
