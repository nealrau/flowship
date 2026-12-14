/*
 * The fade test on a page (`flowship --fade-test N`, src-tauri fade_test.rs):
 * the app tells each overlay page to enter and leave Agent mode N times; the
 * page puts its real elements on (the overlay: the ring; the notch: its
 * listening wings, which bring the companion), and times every frame of each
 * fade with requestAnimationFrame. It starts no task and opens no microphone.
 *
 * A measurement starts with the first fade that starts on the page, follows
 * any that start during it, and ends with the first frame after the last one
 * is over. Its report goes back to the app, which writes the table.
 */
import { useSyncExternalStore } from 'react';
import { bridge } from '@/bridge';
import type { FadeTestPhase } from '@/bridge/areas/ghost';
import { frameReport, medianInterval } from './agent-fade';
import { onFadeStart } from './fade';

interface TestState {
  /** A test is running on this page. */
  active: boolean;
  /** Agent mode is on in the test right now. */
  on: boolean;
  run: number;
}

let state: TestState = { active: false, on: false, run: 0 };
const listeners = new Set<() => void>();
const set = (next: Partial<TestState>) => {
  state = { ...state, ...next };
  listeners.forEach((l) => l());
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

/** The test's word on Agent mode for this page: null when no test runs. */
export function useFadeTest(): TestState {
  return useSyncExternalStore(subscribe, () => state, () => state);
}

/** Frame timestamps for `count` frames. */
function frames(count: number): Promise<number[]> {
  return new Promise((done) => {
    const stamps: number[] = [];
    const step = (at: number) => {
      stamps.push(at);
      if (stamps.length >= count) done(stamps);
      else requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
}

let interval = 1000 / 60;
let measuring: { until: number; on: boolean; run: number } | null = null;
/** The last frame's time while a test runs: a fade's first interval starts there, so the work of starting it is counted. */
let lastFrame = 0;
function tick(at: number) {
  lastFrame = at;
  if (state.active) requestAnimationFrame(tick);
}

function measure(on: boolean, end: number, window: string) {
  if (measuring) {
    measuring.until = Math.max(measuring.until, end);
    return;
  }
  const m = { until: end, on, run: state.run };
  measuring = m;
  const stamps: number[] = performance.now() - lastFrame < interval * 2 ? [lastFrame] : [];
  const step = (at: number) => {
    stamps.push(at);
    if (at < m.until) {
      requestAnimationFrame(step);
      return;
    }
    measuring = null;
    const report = frameReport(stamps, interval);
    void bridge.ghost.fadeTestReport({ window, run: m.run, dir: m.on ? 'enter' : 'exit', ...report }).catch(() => undefined);
  };
  requestAnimationFrame(step);
}

let started = false;
/** Listens for the app's fade test on this page (`window`: overlay or notch). */
export function listenFadeTest(window: 'overlay' | 'notch'): void {
  if (started) return;
  started = true;
  onFadeStart(({ on, end }) => {
    if (state.active) measure(on, end, window);
  });
  bridge.on('fade-test', (phase: FadeTestPhase) => {
    switch (phase.phase) {
      case 'begin':
        // The page's own frame interval at rest, before the first run. A frame loop runs while the test does.
        void frames(41).then((stamps) => {
          interval = medianInterval(stamps);
          void bridge.ghost.fadeTestReport({ window, run: -1, dir: 'rest', durationMs: 0, frames: stamps.length - 1, intervalMs: Math.round(interval * 10) / 10, worstMs: 0, dropped: 0 }).catch(() => undefined);
        });
        if (!state.active) requestAnimationFrame(tick);
        set({ active: true, on: false, run: 0 });
        break;
      case 'enter':
        set({ active: true, on: true, run: phase.run ?? state.run });
        break;
      case 'exit':
        set({ active: true, on: false, run: phase.run ?? state.run });
        break;
      case 'end':
        set({ active: false, on: false });
        break;
    }
  });
}
