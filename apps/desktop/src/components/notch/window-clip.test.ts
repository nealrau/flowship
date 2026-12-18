import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { IDLE_CLIP_MS, WHOLE_WAIT_MS, WindowClip } from './window-clip';
import routeSource from '../../routes/notch.tsx?raw';

/** The app's side, in memory: it shrinks the window when the page is idle and the pointer away. */
function app() {
  const calls: boolean[] = [];
  let pointerNear = false;
  let clipped = false;
  const changes: boolean[] = [];
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const clip = new WindowClip({
    idle: async (idle) => {
      calls.push(idle);
      clipped = idle && !pointerNear;
      return clipped;
    },
    set: (fn, ms) => {
      const id = setTimeout(() => {
        timers.delete(id);
        fn();
      }, ms);
      timers.add(id);
      return id;
    },
    clear: (id) => {
      clearTimeout(id as ReturnType<typeof setTimeout>);
      timers.delete(id as ReturnType<typeof setTimeout>);
    },
    changed: (whole) => changes.push(whole),
  });
  return { clip, calls, changes, timers, near: (n: boolean) => (pointerNear = n), isClipped: () => clipped };
}

describe('at idle the notch window shrinks to the camera housing, and is whole before anything else is drawn', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('says idle once the shape has settled, then schedules nothing at all while idle', async () => {
    const a = app();
    a.clip.want(true);
    expect(a.calls).toEqual([]);
    await vi.advanceTimersByTimeAsync(IDLE_CLIP_MS - 1);
    expect(a.calls).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(a.calls).toEqual([true]);
    expect(a.clip.whole).toBe(false);
    // Idle and shrunk: no timer, no frame, nothing that wakes the page.
    expect(a.clip.pending).toBe(0);
    expect(a.timers.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(a.calls).toEqual([true]);
  });

  it('keeps the idle shape until the window is whole, then draws the rest', async () => {
    const a = app();
    a.clip.want(true);
    await vi.advanceTimersByTimeAsync(IDLE_CLIP_MS);
    expect(a.clip.shows('card', 'idle')).toBe('idle');
    a.clip.want(false);
    expect(a.clip.shows('card', 'idle')).toBe('idle');
    await vi.advanceTimersByTimeAsync(0);
    expect(a.calls).toEqual([true, false]);
    expect(a.clip.whole).toBe(true);
    expect(a.clip.shows('card', 'idle')).toBe('card');
    expect(a.clip.pending).toBe(0);
  });

  it('draws anyway after a short wait if the app never answers', async () => {
    const timers = new Set<unknown>();
    const clip = new WindowClip({ idle: (idle) => (idle ? Promise.resolve(true) : new Promise(() => {})), set: (fn, ms) => { const id = setTimeout(fn, ms); timers.add(id); return id; }, clear: (id) => clearTimeout(id as ReturnType<typeof setTimeout>), changed: () => {} });
    clip.want(true);
    await vi.advanceTimersByTimeAsync(IDLE_CLIP_MS);
    expect(clip.whole).toBe(false);
    clip.want(false);
    await vi.advanceTimersByTimeAsync(WHOLE_WAIT_MS);
    expect(clip.whole).toBe(true);
  });

  it('leaving idle before it settled never shrinks the window', async () => {
    const a = app();
    a.clip.want(true);
    await vi.advanceTimersByTimeAsync(IDLE_CLIP_MS / 2);
    a.clip.want(false);
    await vi.advanceTimersByTimeAsync(IDLE_CLIP_MS * 2);
    expect(a.calls).toEqual([false]);
    expect(a.clip.whole).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('follows the app when the pointer comes near and goes, with no timer of its own', async () => {
    const a = app();
    a.clip.want(true);
    await vi.advanceTimersByTimeAsync(IDLE_CLIP_MS);
    a.clip.clipped(false);
    expect(a.clip.whole).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
    a.clip.clipped(true);
    expect(a.clip.whole).toBe(false);
    expect(a.changes).toEqual([false, true, false]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('is what the notch page uses for what it draws', () => {
    expect(routeSource).toContain("const display = useWholeWindow(displayOf(activity, open, result !== null || answered !== null || feed.continuation !== null || notice !== null));");
    expect(routeSource).toContain("bridge.on('notch-clip'");
  });
});
