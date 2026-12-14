import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type NotchScreen } from '@/bridge/areas/ghost';
import type { AgentPlan } from '@/bridge/types';
import { overlayParts } from '@/components/ghost-indicator';
import { overlayScreen, overlaySurface } from '@/components/agent-overlay';
import { demoFeed, voiceLevel } from '@/routes/notch';
import { NotchController, type NotchPorts } from './controller';
import { emptyFeed, reduce, signalsOf, workLine, workSentence, type FeedEvent, type NotchFeed } from './feed';
import { BUBBLE_TOP, EDGE, IDLE_GROW, IDLE_LIP, OPEN_WIDTH, RADII, WING, holds, inside, layoutFor, mixOutline, outlineOf, outlinePath, outlinePolygon, springAt, unionFrame, variantOf, type NotchLayout } from './geometry';
import { CLOSE_DELAY_MS, HoverMachine, OPEN_DELAY_MS, RESULT_MS, SETTLE_MS, activityOf, displayOf, resultShows } from './machine';
import { NotchView, statusWord } from './notch-view';
import { COMPANION_OFFSET, FLIGHT_MS, markAt, onOverlay } from './companion';
import { companionOf } from './feed';
import companionSource from './companion.tsx?raw';
import overlaySource from '../agent-overlay.tsx?raw';
import controllerSource from './controller.ts?raw';
import viewSource from './notch-view.tsx?raw';
import routeSource from '../../routes/notch.tsx?raw';

const MBP = SAMPLE_NOTCH_SCREEN;
const PLAIN = SAMPLE_PLAIN_SCREEN;
/** A 16-inch MacBook Pro: 1728 by 1117, a wider and taller notch. */
const MBP16: NotchScreen = { x: 0, y: 0, width: 1728, height: 1117, notch: { x: 774, width: 180, height: 37.5 }, menuBar: 37.5 };

const run = (events: FeedEvent[], from: NotchFeed = emptyFeed) => events.reduce(reduce, from);

describe('the notch state', () => {
  it('is idle with nothing going on', () => {
    expect(activityOf(signalsOf(emptyFeed))).toBe('idle');
  });

  it('listens while the person dictates or talks to Flow, writing included', () => {
    for (const state of ['listening', 'handsfree', 'command', 'processing'] as const) expect(activityOf({ bubble: state, speaking: false, working: false })).toBe('listening');
    for (const state of ['hidden', 'inserted', 'copied', 'cancelled', 'error'] as const) expect(activityOf({ bubble: state, speaking: false, working: false })).toBe('idle');
  });

  it('speaks while Flow talks, and works while Flow works', () => {
    expect(activityOf({ bubble: 'hidden', speaking: true, working: false })).toBe('speaking');
    expect(activityOf({ bubble: 'hidden', speaking: false, working: true })).toBe('working');
  });

  it('puts the person first, then Flow talking, then work', () => {
    expect(activityOf({ bubble: 'listening', speaking: true, working: true })).toBe('listening');
    expect(activityOf({ bubble: 'hidden', speaking: true, working: true })).toBe('speaking');
  });

  it('reads each state from the app events', () => {
    const listening = run([{ type: 'bubble', state: 'listening' }]);
    expect(activityOf(signalsOf(listening))).toBe('listening');
    const speaking = run([{ type: 'speech', speech: { id: 'p1', text: 'Done.', state: 'speaking', voiceId: 'v' } }]);
    expect(activityOf(signalsOf(speaking))).toBe('speaking');
    expect(activityOf(signalsOf(run([{ type: 'speech', speech: { id: 'p1', text: 'Done.', state: 'speaking', voiceId: 'v' } }, { type: 'speech', speech: { id: 'p1', text: 'Done.', state: 'done', voiceId: 'v' } }])))).toBe('idle');
    const working = run([{ type: 'working', work: { active: true, mode: 'watch', since: 1, planId: 'p1' } }]);
    expect(activityOf(signalsOf(working))).toBe('working');
    expect(activityOf(signalsOf(run([{ type: 'working', work: { active: false, mode: 'watch', since: 0, planId: 'p1' } }], working)))).toBe('idle');
    // Another agent driving Flow, and Ghost mode waiting for an app, are work too.
    expect(activityOf(signalsOf(run([{ type: 'visual', visual: { active: true, mode: 'ghost', client: 'Claude Code', label: 'Pressing Export' } }])))).toBe('working');
    expect(activityOf(signalsOf(run([{ type: 'wait', wait: { active: true, app: 'Safari' } }])))).toBe('working');
  });
});

describe('the panel on hover', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('opens a moment after the pointer arrives, not as it passes', () => {
    const seen: boolean[] = [];
    const m = new HoverMachine((open) => seen.push(open));
    m.enter();
    vi.advanceTimersByTime(OPEN_DELAY_MS - 10);
    expect(m.open).toBe(false);
    m.leave();
    vi.advanceTimersByTime(1000);
    expect(seen).toEqual([]);
    m.enter();
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    expect(m.open).toBe(true);
    expect(seen).toEqual([true]);
  });

  it('closes after a short delay when the pointer leaves, and stays when it comes back in time', () => {
    const m = new HoverMachine(() => {});
    m.enter();
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    m.leave();
    vi.advanceTimersByTime(CLOSE_DELAY_MS - 50);
    expect(m.open).toBe(true);
    m.enter();
    vi.advanceTimersByTime(5000);
    expect(m.open).toBe(true);
    m.leave();
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(m.open).toBe(false);
  });

  it('stays open while the person types, whatever the pointer does, and closes after', () => {
    const m = new HoverMachine(() => {});
    m.enter();
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    m.setTyping(true);
    m.leave();
    vi.advanceTimersByTime(10_000);
    expect(m.open).toBe(true);
    m.setTyping(false);
    expect(m.open).toBe(true);
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(m.open).toBe(false);
  });

  it('holds open while pinned (the demo, a warning), and closes when let go', () => {
    const m = new HoverMachine(() => {});
    m.setPinned(true);
    expect(m.open).toBe(true);
    m.enter();
    m.leave();
    vi.advanceTimersByTime(10_000);
    expect(m.open).toBe(true);
    m.setPinned(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(m.open).toBe(false);
  });
});

describe('the notch by itself: quiet at rest, a card while Flow works, the result, then quiet again', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  const plan = (over: Partial<AgentPlan> = {}): AgentPlan => ({ id: 'p1', request: 'find creators who post about pixel art', summary: '', steps: [{ id: 's1', title: 'Find them', tool: 'screen.task', risk: 'read', needsApproval: false, status: 'pending' }], model: 'm', createdAt: '', ...over });
  const shown = (f: NotchFeed, open: boolean, now: number) => displayOf(activityOf(signalsOf(f)), open, resultShows(f.result, now) && !signalsOf(f).working);

  it('is nothing but the notch at rest', () => {
    expect(displayOf('idle', false, false)).toBe('idle');
  });

  it('opens the card by itself when a task starts, with no hover, and keeps it current in place', () => {
    let f = run([{ type: 'wake', plan: plan(), at: 1000 }, { type: 'working', work: { active: true, mode: 'watch', since: 1000, planId: 'p1' }, at: 1000 }]);
    expect(shown(f, false, 1000)).toBe('card');
    expect(f.tasks[0]).toMatchObject({ title: 'Find creators who post about pixel art', status: 'running' });
    f = run([{ type: 'task', event: { kind: 'say', planId: 'p1', text: 'Looking through the search results.' }, at: 1200 }], f);
    expect(f.tasks[0]?.words).toBe('Looking through the search results.');
    expect(f.tasks).toHaveLength(1);
  });

  it('shows the result when the task ends, then goes quiet after RESULT_MS', () => {
    let f = run([{ type: 'wake', plan: plan(), at: 0 }, { type: 'working', work: { active: true, mode: 'watch', since: 0, planId: 'p1' }, at: 0 }]);
    f = run([{ type: 'task', event: { kind: 'done', planId: 'p1', ok: true, text: 'Found 12 creators.' }, at: 5000 }, { type: 'working', work: { active: false, mode: 'watch', since: 0, planId: 'p1' }, at: 5000 }], f);
    expect(f.result).toMatchObject({ text: 'Found 12 creators.', ok: true, at: 5000 });
    expect(f.tasks[0]?.status).toBe('done');
    expect(shown(f, false, 5000)).toBe('card');
    expect(shown(f, false, 5000 + RESULT_MS - 1)).toBe('card');
    expect(shown(f, false, 5000 + RESULT_MS)).toBe('idle');
    // Stopped without a word from the task: it says so, then goes quiet the same way.
    let g = run([{ type: 'wake', plan: plan({ id: 'p2' }), at: 0 }, { type: 'working', work: { active: true, mode: 'watch', since: 0, planId: 'p2' }, at: 0 }]);
    g = run([{ type: 'working', work: { active: false, mode: 'watch', since: 0, planId: 'p2' }, at: 100 }], g);
    expect(g.result).toMatchObject({ text: 'Stopped.', ok: false });
    expect(shown(g, false, 100 + RESULT_MS)).toBe('idle');
    // A new task takes the place of an old result at once.
    g = run([{ type: 'wake', plan: plan({ id: 'p3' }), at: 200 }], g);
    expect(g.result).toBeNull();
  });

  it('opens the full panel on hover during a task and returns to the card when the pointer leaves, not stuck open', () => {
    const f = run([{ type: 'working', work: { active: true, mode: 'watch', since: 0, planId: 'p1' }, at: 0 }]);
    const m = new HoverMachine(() => {});
    expect(shown(f, m.open, 0)).toBe('card');
    m.enter();
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    expect(shown(f, m.open, 0)).toBe('open');
    m.leave();
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(shown(f, m.open, 0)).toBe('card');
  });

  it('does not open for a pointer passing along the menu bar (the dwell), and does not open and close in a loop', () => {
    const seen: boolean[] = [];
    const m = new HoverMachine((open) => seen.push(open));
    // Passing: on the shape for less than the dwell, several times.
    for (let i = 0; i < 5; i++) {
      m.enter();
      vi.advanceTimersByTime(OPEN_DELAY_MS / 3);
      m.leave();
      vi.advanceTimersByTime(20);
    }
    vi.advanceTimersByTime(2000);
    expect(seen).toEqual([]);
    // The panel grows under a still pointer: the app keeps reporting 'on' (the open shape holds the pointer), never a loop.
    m.enter();
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    for (let i = 0; i < 10; i++) m.enter();
    vi.advanceTimersByTime(5000);
    m.leave();
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    // Slow hover in and out five times: exactly one open and one close each.
    for (let i = 0; i < 5; i++) {
      m.enter();
      vi.advanceTimersByTime(OPEN_DELAY_MS + 200);
      m.leave();
      vi.advanceTimersByTime(CLOSE_DELAY_MS + 200);
    }
    expect(seen).toEqual(Array.from({ length: 6 }, () => [true, false]).flat());
  });

  it('holds the shape a moment when talking hands over, and names its timings', () => {
    expect(RESULT_MS).toBe(4000);
    expect(SETTLE_MS).toBe(700);
    expect(CLOSE_DELAY_MS).toBeGreaterThanOrEqual(300);
    expect(CLOSE_DELAY_MS).toBeLessThanOrEqual(500);
    expect(OPEN_DELAY_MS).toBeGreaterThanOrEqual(80);
    expect(OPEN_DELAY_MS).toBeLessThanOrEqual(120);
  });
});

describe('hovering never takes the keyboard', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  const ports = () => {
    const calls: string[] = [];
    const p: NotchPorts = {
      typing: async (on) => {
        calls.push(`typing:${on}`);
        return true;
      },
      noteBegin: async () => {
        calls.push('noteBegin');
        return true;
      },
      noteEnd: async () => {
        calls.push('noteEnd');
      },
      ask: async (text) => {
        calls.push(`ask:${text}`);
      },
      note: async (planId, text) => {
        calls.push(`note:${planId}:${text}`);
        return planId ?? '';
      },
    };
    return { p, calls };
  };
  const idle = { own: false, client: false, planId: null };
  const working = { own: true, client: false, planId: 'p1' };

  it('opens and closes on the pointer alone and calls nothing', () => {
    const { p, calls } = ports();
    const c = new NotchController(p, () => {});
    for (let i = 0; i < 5; i++) {
      c.pointer(true);
      vi.advanceTimersByTime(OPEN_DELAY_MS);
      expect(c.hover.open).toBe(true);
      c.pointer(false);
      vi.advanceTimersByTime(CLOSE_DELAY_MS);
      expect(c.hover.open).toBe(false);
    }
    expect(calls).toEqual([]);
  });

  it('asks for the keyboard only when the person clicks into the field, and gives it back', async () => {
    const { p, calls } = ports();
    const c = new NotchController(p, () => {});
    c.pointer(true);
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    expect(await c.fieldDown(idle)).toBe(true);
    expect(calls).toEqual(['typing:true']);
    expect(c.field).toBe('ask');
    // A second click in the field asks nothing more.
    await c.fieldDown(idle);
    expect(calls).toEqual(['typing:true']);
    await c.fieldDone();
    expect(calls).toEqual(['typing:true', 'typing:false']);
    expect(c.field).toBe('none');
  });

  it('is Tell Flow while Flow works: the note is sent, then the keyboard goes back', async () => {
    const { p, calls } = ports();
    const c = new NotchController(p, () => {});
    await c.fieldDown(working);
    expect(await c.send('  skip problem 3 ', working)).toBe('note');
    expect(calls).toEqual(['noteBegin', 'note:p1:skip problem 3', 'noteEnd']);
  });

  it('gives the keyboard back before a request runs, so Flow types into the right app', async () => {
    const { p, calls } = ports();
    const c = new NotchController(p, () => {});
    await c.fieldDown(idle);
    await c.send('open Safari', idle);
    expect(calls).toEqual(['typing:true', 'typing:false', 'ask:open Safari']);
  });

  it('gives the keyboard back when the panel closes under the field', async () => {
    const { p, calls } = ports();
    const c = new NotchController(p, () => {});
    await c.fieldDown(idle);
    c.hover.close();
    await vi.runAllTimersAsync();
    expect(calls).toEqual(['typing:true', 'typing:false']);
  });

  it('takes nothing while another agent drives Flow, and sends nothing empty', async () => {
    const { p, calls } = ports();
    const c = new NotchController(p, () => {});
    expect(await c.fieldDown({ own: false, client: true, planId: null })).toBe(false);
    await expect(c.send('   ', idle)).rejects.toThrow();
    await expect(c.send('hello', { own: false, client: true, planId: null })).rejects.toThrow();
    expect(calls).toEqual([]);
  });

  it('closes after each way out: off the shape, Esc in the field, a click elsewhere, another app or Space or a lock', async () => {
    const { p, calls } = ports();
    const opened = () => {
      const c = new NotchController(p, () => {});
      c.pointer(true);
      vi.advanceTimersByTime(OPEN_DELAY_MS);
      expect(c.hover.open).toBe(true);
      return c;
    };
    // Off the shape (any direction: the app reads the position, so a fast or upward exit is the same report).
    let c = opened();
    c.pointer(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(c.hover.open).toBe(false);
    // Typing keeps it open with the pointer away; Esc (or a click elsewhere: the field's blur) gives the keyboard back and it closes.
    c = opened();
    await c.fieldDown(idle);
    c.pointer(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS * 4);
    expect(c.hover.open).toBe(true);
    await c.fieldDone();
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(c.hover.open).toBe(false);
    // Another app, another Space, the screen asleep or locked: at once, typing or not, and the keyboard goes back.
    c = opened();
    await c.fieldDown(idle);
    calls.length = 0;
    c.dismiss();
    expect(c.hover.open).toBe(false);
    await vi.runAllTimersAsync();
    expect(calls).toEqual(['typing:false']);
    expect(c.field).toBe('none');
    // A state change in between (Flow starts speaking, a re-render) does not cancel the close: only the pointer, the field or a pin can.
    c = opened();
    c.pointer(false);
    c.hover.setPinned(false);
    c.hover.setTyping(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(c.hover.open).toBe(false);
  });

  it('opens and closes on the app\'s word about the pointer, never on page pointer events', () => {
    // Natively, the only way in is the notch-hover event, decided from the pointer's position (src-tauri notch.rs hover_step).
    expect(routeSource).toMatch(/bridge\.on\('notch-hover', \(inside\) => controller\.pointer\(inside\)\)/);
    expect(routeSource).toMatch(/if \(isNative\) return <div className="fixed inset-0 overflow-hidden">\{view\}<\/div>;/);
    expect(viewSource).not.toMatch(/onPointer(Enter|Leave|Over|Out)|onMouse(Enter|Leave|Over|Out)/);
    expect(routeSource.match(/controller\.pointer\(/g)).toHaveLength(2);
  });

  it('asks for the keyboard in one place only', () => {
    // Only fieldDown asks; the pointer and the panel's opening never do (also checked by scripts/check-no-focus-steal.mjs).
    expect(controllerSource.match(/this\.ports\.typing\(true\)/g)).toHaveLength(1);
    expect(controllerSource.match(/this\.ports\.noteBegin\(\)/g)).toHaveLength(1);
    const pointer = controllerSource.slice(controllerSource.indexOf('  pointer('), controllerSource.indexOf('  fieldDown('));
    expect(pointer).not.toMatch(/ports\./);
    // The page asks for it from the field's pointer-down only, and never uses the window API.
    expect(routeSource).not.toMatch(/@tauri-apps\/api\/(window|webviewWindow)/);
    expect(routeSource.match(/controller\.fieldDown\(/g)).toHaveLength(1);
    expect(viewSource).toMatch(/onPointerDown=\{onDown\}/);
  });
});

describe('the notch geometry, from the screen', () => {
  it('uses the notch on a Mac that has one, and the box elsewhere', () => {
    expect(variantOf(MBP)).toBe('notch');
    expect(variantOf(PLAIN)).toBe('bubble');
    expect(variantOf(MBP, true)).toBe('bubble');
    expect(variantOf({ ...MBP, notch: { x: 0, width: 0, height: 0 } })).toBe('bubble');
  });

  it('covers the camera housing when idle, a point larger, with its ears into the top edge', () => {
    const idle = layoutFor(MBP, { activity: 'idle', open: false });
    expect(idle.shape).toMatchObject({ width: 185 + IDLE_GROW * 2, height: 32 + IDLE_GROW, top: 0, ear: RADII.notch.idle.ear, radius: RADII.notch.idle.lower });
    // The window holds the shape and its two ears, centred on the notch.
    expect(idle.frame.width).toBe(idle.shape.width + idle.shape.ear * 2);
    expect(idle.frame.x + idle.frame.width / 2).toBe(756);
    // A 16-inch Mac gets its own notch, not the 14-inch one.
    const sixteen = layoutFor(MBP16, { activity: 'idle', open: false });
    expect(sixteen.shape).toMatchObject({ width: 180 + IDLE_GROW * 2, height: 37.5 + IDLE_GROW });
    expect(sixteen.frame.x + sixteen.frame.width / 2).toBe(864);
  });

  it('grows wings beside the camera, centred on it, and a line under it while working', () => {
    for (const screen of [MBP, MBP16]) {
      const notch = screen.notch!;
      for (const activity of ['listening', 'speaking', 'working'] as const) {
        const l = layoutFor(screen, { activity, open: false });
        expect(l.frame.x + l.frame.width / 2).toBeCloseTo(notch.x + notch.width / 2, 5);
        expect(l.shape.width).toBeGreaterThanOrEqual(notch.width + WING * 2);
        expect(l.frame.x).toBeLessThanOrEqual(notch.x - WING + 0.01);
        expect(l.band).toBe(notch.height);
      }
      expect(layoutFor(screen, { activity: 'listening', open: false }).shape.height).toBe(notch.height);
      expect(layoutFor(screen, { activity: 'working', open: false }).shape.height).toBeGreaterThan(notch.height);
    }
  });

  it('opens a panel under and around the camera that stays on the screen', () => {
    const open = layoutFor(MBP, { activity: 'idle', open: true });
    expect(open.shape.width).toBe(OPEN_WIDTH);
    expect(open.frame.x).toBe(756 - (OPEN_WIDTH + open.shape.ear * 2) / 2);
    expect(open.frame.x).toBeGreaterThanOrEqual(0);
    expect(open.frame.x + open.frame.width).toBeLessThanOrEqual(MBP.width);
    // A narrow screen keeps an edge.
    const narrow = layoutFor({ ...PLAIN, width: 400 }, { activity: 'idle', open: true });
    expect(narrow.shape.width).toBe(400 - EDGE * 2);
    expect(narrow.frame.x).toBe(EDGE);
  });

  it('draws the box at the top centre without a notch, and under the camera when asked for on a Mac with one', () => {
    const idle = layoutFor(PLAIN, { activity: 'idle', open: false });
    expect(idle.shape).toMatchObject({ width: IDLE_LIP.width, height: IDLE_LIP.height, top: BUBBLE_TOP });
    expect(idle.frame.x + idle.frame.width / 2).toBe(PLAIN.width / 2);
    expect(idle.frame.height).toBe(BUBBLE_TOP + IDLE_LIP.height);
    const listening = layoutFor(PLAIN, { activity: 'listening', open: false });
    expect(listening.shape.radius).toBe(listening.shape.height / 2);
    const forced = layoutFor(MBP, { activity: 'working', open: false, bubble: true });
    expect(forced.variant).toBe('bubble');
    expect(forced.shape.top).toBe(32 + BUBBLE_TOP);
    expect(forced.frame.x + forced.frame.width / 2).toBe(MBP.width / 2);
  });

  it('keeps the window to the shape, so it takes clicks only where something is drawn', () => {
    for (const screen of [MBP, PLAIN, MBP16])
      for (const activity of ['idle', 'listening', 'speaking', 'working'] as const)
        for (const open of [false, true]) {
          const l = layoutFor(screen, { activity, open });
          expect(l.frame.width).toBe(l.shape.width + l.shape.ear * 2);
          expect(l.frame.height).toBe(l.shape.top + l.shape.height);
        }
  });

  it('holds both shapes in one window while one turns into the other', () => {
    const a = layoutFor(MBP, { activity: 'working', open: false }).frame;
    const b = layoutFor(MBP, { activity: 'idle', open: true }).frame;
    const u = unionFrame(MBP, a, b);
    expect(holds(u, a) && holds(u, b)).toBe(true);
    expect(holds(a, b)).toBe(false);
  });

  it('chooses corners in the ranges the owner gave: ears about 6 closed and 12 to 19 open, lower corners 10 to 14 closed and 24 to 32 open', () => {
    for (const kind of ['idle', 'wings', 'working'] as const) {
      expect(RADII.notch[kind].ear).toBe(6);
      expect(RADII.notch[kind].lower).toBeGreaterThanOrEqual(10);
      expect(RADII.notch[kind].lower).toBeLessThanOrEqual(14);
    }
    expect(RADII.notch.open.ear).toBeGreaterThanOrEqual(12);
    expect(RADII.notch.open.ear).toBeLessThanOrEqual(19);
    expect(RADII.notch.open.lower).toBeGreaterThanOrEqual(24);
    expect(RADII.notch.open.lower).toBeLessThanOrEqual(32);
  });
  it('springs: starts at 0, overshoots a little, ends at 1', () => {
    const grow = Array.from({ length: 41 }, (_, i) => springAt(i / 40, 0.72));
    expect(grow[0]).toBe(0);
    expect(grow[40]).toBe(1);
    expect(Math.max(...grow)).toBeGreaterThan(1);
    expect(Math.max(...grow)).toBeLessThan(1.08);
    expect(Math.max(...Array.from({ length: 41 }, (_, i) => springAt(i / 40, 0.92)))).toBeLessThan(1.01);
  });
});

/** Is the point inside the drawn outline of this layout (in window points)? */
function drawnAt(l: NotchLayout, x: number, y: number): boolean {
  return inside(outlinePolygon(l.frame.width, outlineOf(l.shape), l.variant), x, y);
}

describe('the notch outline: rounded, never square', () => {
  const cases = (screen: NotchScreen) =>
    (['idle', 'listening', 'speaking', 'working'] as const).flatMap((activity) => [false, true].map((open) => layoutFor(screen, { activity, open })));

  it('is one closed path of straight edges and curves', () => {
    for (const l of [...cases(MBP), ...cases(PLAIN)]) {
      const d = outlinePath(l.frame.width, outlineOf(l.shape), l.variant);
      expect(d.startsWith('M')).toBe(true);
      expect(d.endsWith('Z')).toBe(true);
      // Four curved corners in the box; two ears and two lower corners on the notch.
      expect(d.match(/C/g)).toHaveLength(4);
    }
  });

  it('leaves the corners of its window empty: no square corner is drawn, closed or open', () => {
    for (const l of [...cases(MBP), ...cases(PLAIN), ...cases(MBP16)]) {
      const { width, height } = l.frame;
      const bottom = l.shape.top + l.shape.height;
      const left = (width - l.shape.width) / 2;
      const right = left + l.shape.width;
      // The lower corners of the shape's own box are outside the outline.
      expect(drawnAt(l, left + 0.6, bottom - 0.6)).toBe(false);
      expect(drawnAt(l, right - 0.6, bottom - 0.6)).toBe(false);
      // So are the window's own lower corners.
      expect(drawnAt(l, 0.3, height - 0.3)).toBe(false);
      expect(drawnAt(l, width - 0.3, height - 0.3)).toBe(false);
      // And its middle is drawn.
      expect(drawnAt(l, width / 2, l.shape.top + l.shape.height / 2)).toBe(true);
      if (l.variant === 'notch') {
        // The top runs flush along the screen's edge, ears included...
        expect(drawnAt(l, l.shape.ear / 2, 0.2)).toBe(true);
        expect(drawnAt(l, width - l.shape.ear / 2, 0.2)).toBe(true);
        // ...and curves outward into it: under each ear, beside the body, nothing is drawn.
        expect(drawnAt(l, left - 0.5, l.shape.ear - 0.5)).toBe(false);
        expect(drawnAt(l, right + 0.5, l.shape.ear - 0.5)).toBe(false);
      } else {
        // The box is rounded at the top too.
        expect(drawnAt(l, left + 0.6, l.shape.top + 0.6)).toBe(false);
        expect(drawnAt(l, right - 0.6, l.shape.top + 0.6)).toBe(false);
      }
    }
  });

  it('covers the whole camera housing when idle, its own rounded corners included', () => {
    for (const screen of [MBP, MBP16]) {
      const l = layoutFor(screen, { activity: 'idle', open: false });
      const n = screen.notch!;
      const x0 = n.x - l.frame.x;
      // The housing itself: a rectangle with lower corners of about 8 points.
      const hr = 8;
      for (let x = x0 + 0.25; x < x0 + n.width; x += 0.5)
        for (let y = 0.25; y < n.height; y += 0.5) {
          const dx = Math.max(0, Math.max(x0 + hr - x, x - (x0 + n.width - hr)));
          const dy = Math.max(0, y - (n.height - hr));
          if (dx > 0 && dy > 0 && Math.hypot(dx, dy) > hr) continue;
          expect(drawnAt(l, x, y)).toBe(true);
        }
    }
  });

  it('never goes square while it grows and shrinks: size and corners move together', () => {
    const pairs: [NotchLayout, NotchLayout][] = [
      [layoutFor(MBP, { activity: 'idle', open: false }), layoutFor(MBP, { activity: 'idle', open: true })],
      [layoutFor(MBP, { activity: 'working', open: false }), layoutFor(MBP, { activity: 'listening', open: false })],
      [layoutFor(PLAIN, { activity: 'idle', open: false }), layoutFor(PLAIN, { activity: 'idle', open: true })],
    ];
    for (const [a, b] of pairs) {
      const box = Math.max(a.frame.width, b.frame.width);
      for (const damping of [0.72, 0.92])
        for (let t = 0; t <= 1; t += 0.05) {
          const o = mixOutline(outlineOf(a.shape), outlineOf(b.shape), springAt(t, damping));
          expect(o.radius).toBeGreaterThan(0);
          const poly = outlinePolygon(box, o, a.variant);
          const left = (box - o.width) / 2;
          const bottom = o.top + o.height;
          expect(inside(poly, left + 0.6, bottom - 0.6)).toBe(false);
          expect(inside(poly, left + o.width - 0.6, bottom - 0.6)).toBe(false);
          expect(inside(poly, box / 2, o.top + o.height / 2)).toBe(true);
        }
    }
  });

  it('draws the shape as that path and clips everything else to it: no box behind it', () => {
    const l = layoutFor(MBP, { activity: 'working', open: false });
    const html = renderToStaticMarkup(
      <NotchView
        layout={l}
        box={{ width: l.frame.width, height: l.frame.height }}
        motion="none"
        compact={l}
        panel={layoutFor(MBP, { activity: 'working', open: true })}
        feed={{ ...emptyFeed, work: { active: true, mode: 'watch', since: 1, planId: 'p1' }, label: 'Opening Safari' }}
        activity="working"
        display="card"
        onSettings={() => {}}
        open={false}
        micLevel={() => 0}
        voiceLevel={() => 0}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
    const d = outlinePath(l.frame.width, outlineOf(l.shape), 'notch');
    expect(html).toContain(`d="${d}"`);
    expect(html).toContain(`clip-path:path(&#x27;${d}&#x27;)`);
    // No element is filled black but the path: nothing square sits behind the shape.
    expect(html).not.toMatch(/background(-color)?:\s*(#000|black|rgb\(0, 0, 0\))/);
    expect(html).not.toMatch(/class="[^"]*\bbg-black\b/);
    expect(viewSource).not.toMatch(/inset\(/);
  });
});

describe('the chat', () => {
  const plan = (over: Partial<AgentPlan>): AgentPlan => ({ id: 'p1', request: 'Tidy my screenshots', summary: '', steps: [], model: 'm', createdAt: '', ...over });

  it('shows a typed request once, then what Flow says and each new thing it says', () => {
    let f = run([{ type: 'asked', text: 'tidy my screenshots', note: false }]);
    f = run([{ type: 'wake', plan: plan({ reply: "I'll make a Screenshots folder." }) }], f);
    f = run([{ type: 'plan', plan: plan({ reply: "I'll make a Screenshots folder." }) }], f);
    f = run([{ type: 'plan', plan: plan({ reply: 'All done.' }) }], f);
    expect(f.chat.map((e) => [e.kind, e.text])).toEqual([
      ['you', 'tidy my screenshots'],
      ['flow', "I'll make a Screenshots folder."],
      ['flow', 'All done.'],
    ]);
  });

  it('shows a request said aloud as the person line', () => {
    const f = run([{ type: 'wake', plan: plan({ request: 'Play some Christmas music' }) }]);
    expect(f.chat).toEqual([{ kind: 'you', key: 'you-p1', text: 'Play some Christmas music' }]);
  });

  it('follows a screen task: what Flow says, each step in place, a question, the end', () => {
    const f = run([
      { type: 'working', work: { active: true, mode: 'watch', since: 1, planId: 'p1' } },
      { type: 'task', event: { kind: 'say', planId: 'p1', text: 'I found the tab.' } },
      { type: 'task', event: { kind: 'step', planId: 'p1', id: 's1', title: 'Pressing Submit', status: 'running' } },
      { type: 'task', event: { kind: 'step', planId: 'p1', id: 's1', title: 'Pressing Submit', status: 'done' } },
      { type: 'task', event: { kind: 'ask', planId: 'p1', requestId: 'r1', title: 'Press Send in Mail', reason: 'Sending reaches people.' } },
      { type: 'asked', text: 'skip it', note: true },
      { type: 'task', event: { kind: 'note', planId: 'p1', text: 'skip it' } },
      { type: 'task', event: { kind: 'done', planId: 'p1', ok: true, text: 'Done.' } },
    ]);
    expect(f.chat.map((e) => e.kind)).toEqual(['flow', 'step', 'ask', 'you', 'done']);
    expect(f.chat[1]).toMatchObject({ status: 'done' });
    expect(f.chat[2]?.text).toBe('Waiting for your OK: Press Send in Mail');
  });

  it("leaves other agents' questions to the approval queue", () => {
    const f = run([{ type: 'wake', plan: plan({}) }, { type: 'plan', plan: plan({ id: 'mcp-1', reply: 'Claude Code wants this.' }) }]);
    expect(f.chat.some((e) => e.text.includes('Claude Code'))).toBe(false);
  });

  it('keeps the latest lines only', () => {
    const f = run(Array.from({ length: 80 }, (_, i) => ({ type: 'task' as const, event: { kind: 'say' as const, planId: 'p1', text: `line ${i}` } })));
    expect(f.chat).toHaveLength(40);
    expect(f.chat[39]?.text).toBe('line 79');
  });
});

describe('the words on the notch', () => {
  it('says what Flow is doing in a short line and a sentence', () => {
    const watch = run([
      { type: 'working', work: { active: true, mode: 'watch', since: 1, planId: 'p1' } },
      { type: 'visual', visual: { active: true, mode: 'watch', label: 'Opening Safari' } },
      { type: 'visual', visual: { active: false, mode: 'watch' } },
    ]);
    // The label lasts between actions.
    expect(workLine(watch)).toBe('Opening Safari');
    expect(workSentence(watch)).toBe('Flow is working: Opening Safari.');
    const ghost = run([
      { type: 'working', work: { active: true, mode: 'ghost', since: 1, planId: 'p1' } },
      { type: 'visual', visual: { active: true, mode: 'ghost', app: 'Mail', appId: 'com.apple.mail' } },
    ]);
    expect(workSentence(ghost)).toBe('Flow is working in Mail');
    const waiting = run([{ type: 'wait', wait: { active: true, app: 'Safari', appId: 'com.apple.Safari' } }], ghost);
    expect(workLine(waiting)).toBe('Waiting for you to leave Safari');
    expect(workSentence(waiting)).toBe('Flow waits for you to leave Safari');
    const client = run([{ type: 'visual', visual: { active: true, mode: 'ghost', client: 'Claude Code', label: 'Claude Code is using Flow: Pressing Export' } }]);
    expect(workLine(client)).toBe('Claude Code: Pressing Export');
    expect(workSentence(client)).toBe('Claude Code is using Flow: Pressing Export.');
    const ended = run([{ type: 'working', work: { active: false, mode: 'ghost', since: 0, planId: 'p1' } }], waiting);
    expect(ended.wait.active).toBe(false);
    expect(ended.label).toBeUndefined();
  });

  it('names each state in the open panel', () => {
    expect(statusWord('idle', emptyFeed)).toBe('Ready');
    expect(statusWord('listening', { ...emptyFeed, bubble: 'processing' })).toBe('Writing');
    expect(statusWord('working', { ...emptyFeed, wait: { active: true } })).toBe('Waiting');
  });

  it('has no em dashes and no emoji', () => {
    for (const src of [viewSource, routeSource, controllerSource]) {
      expect(src.includes(String.fromCharCode(0x2014))).toBe(false);
      expect(src).not.toMatch(/[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}]/u);
    }
  });
});

describe('the notch view', () => {
  const view = (activity: 'idle' | 'listening' | 'speaking' | 'working', open: boolean, feed: NotchFeed, screen = MBP) => {
    const layout = layoutFor(screen, { activity, open });
    return renderToStaticMarkup(
      <NotchView
        layout={layout}
        box={{ width: layout.frame.width, height: layout.frame.height }}
        motion="none"
        compact={layoutFor(screen, { activity: activity === 'idle' ? 'listening' : activity, open: false })}
        panel={layoutFor(screen, { activity, open: true })}
        feed={feed}
        activity={activity}
        open={open}
        micLevel={() => 0}
        voiceLevel={() => 0}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        onSettings={() => {}}
        display={open ? 'open' : activity === 'idle' ? 'idle' : activity === 'working' ? 'card' : 'wings'}
        field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
  };

  it('shows nothing but the shape when idle, and runs nothing that ticks', () => {
    const html = view('idle', false, emptyFeed);
    expect(html).toContain('data-notch-activity="idle"');
    // The closed wings are empty; the panel is there for its fade but hidden.
    const compact = html.slice(html.indexOf('data-notch-compact'), html.indexOf('data-notch-panel'));
    expect(compact).not.toContain('<svg');
    expect(html).not.toContain('<canvas');
    expect(html).toMatch(/aria-hidden="true"[^>]*data-notch-panel/);
  });

  it('shows the microphone, the voice, and the work in the closed notch', () => {
    expect(view('listening', false, { ...emptyFeed, bubble: 'listening' })).toContain('data-pixel-icon="mic"');
    expect(view('speaking', false, { ...emptyFeed, speaking: true })).toContain('data-pixel-icon="sound-on"');
    const working = view('working', false, { ...emptyFeed, work: { active: true, mode: 'watch', since: 1, planId: 'p1' }, label: 'Opening Safari', app: { app: 'Safari', appId: 'com.apple.Safari' } });
    expect(working).toContain('Opening Safari');
    expect(working).toContain('data-pixel-icon="app-safari"');
  });

  it('offers Stop, Use it now, the warning and the field in the open panel', () => {
    const html = view('working', true, { ...emptyFeed, work: { active: true, mode: 'ghost', since: 1, planId: 'p1', rogue: true }, app: { app: 'Mail' }, wait: { active: true, app: 'Safari', planId: 'p1' } });
    expect(html).toContain('Stop Flow');
    expect(html).toContain('Use it now');
    expect(html).toContain('Ask Flow');
    expect(view('idle', true, emptyFeed)).toContain('Return sends');
  });
});

describe('the overlay and the notch', () => {
  it('draws neither the banner nor the indicator where the notch shows them', () => {
    expect(overlaySurface('/overlay?surface=notch')).toBe('notch');
    expect(overlaySurface('/overlay')).toBeNull();
    expect(overlayScreen('/overlay?surface=notch')).toBeNull();
    for (const mode of ['watch', 'ghost'] as const) {
      const parts = overlayParts(mode, 'notch');
      expect(parts.banner || parts.indicator).toBe(false);
      // Everything else is as before: the ring and the cursor in Watch mode, nothing in Ghost mode.
      expect({ ...parts, banner: overlayParts(mode).banner, indicator: overlayParts(mode).indicator }).toEqual(overlayParts(mode));
    }
  });
});

describe('the demo and the voice level', () => {
  it('puts each state on the notch without starting anything', () => {
    expect(activityOf(signalsOf(demoFeed(emptyFeed, 'listening')))).toBe('listening');
    expect(activityOf(signalsOf(demoFeed(emptyFeed, 'speaking')))).toBe('speaking');
    expect(activityOf(signalsOf(demoFeed(emptyFeed, 'working')))).toBe('working');
    const busy = run([{ type: 'working', work: { active: true, mode: 'watch', since: 1, planId: 'p1' } }]);
    expect(activityOf(signalsOf(demoFeed(busy, 'idle')))).toBe('idle');
    expect(demoFeed(emptyFeed, 'open')).toBe(emptyFeed);
  });

  it("follows the voice's own level when it sends one, else each spoken word", () => {
    expect(voiceLevel(1000, { voice: 0.9, voiceAt: 900, word: 0 })).toBe(0.9);
    const atWord = voiceLevel(1000, { voice: 0, voiceAt: 0, word: 1000 });
    const later = voiceLevel(1500, { voice: 0, voiceAt: 0, word: 1000 });
    expect(atWord).toBeGreaterThan(later);
    expect(later).toBeGreaterThan(0);
  });
});

describe('the pointer companion', () => {
  // The main display (the overlay covers it) and a second one to its right at another scale: AppKit's points either way.
  const MAIN = { x: 0, y: 0, width: 1512, height: 982 };

  it('shows when the notch shows something, with the same line, and goes quiet with it', () => {
    const result = { planId: 'p1', title: 'Find creators', text: 'Found 12 creators.', ok: true, at: 0 };
    expect(companionOf('idle', emptyFeed, null)).toEqual({ shown: false, line: null });
    expect(companionOf('listening', emptyFeed, null)).toEqual({ shown: true, line: null });
    expect(companionOf('working', emptyFeed, null).shown).toBe(true);
    expect(companionOf('speaking', { ...emptyFeed, speaking: true, spoken: 'Opening Safari.' }, null)).toEqual({ shown: true, line: 'Opening Safari.' });
    // The result shows as the notch card and the companion's bubble, then both go quiet.
    expect(companionOf('idle', emptyFeed, result)).toEqual({ shown: true, line: 'Found 12 creators.' });
    // The same reading as the notch's own: any display but idle, or a result, shows it.
    for (const activity of ['idle', 'listening', 'speaking', 'working'] as const) {
      for (const r of [null, result]) expect(companionOf(activity, emptyFeed, r).shown).toBe(displayOf(activity, false, r !== null) !== 'idle');
    }
  });

  it('sits beside the pointer, down and right, never under the point that clicks', () => {
    const at = markAt({ x: 700, y: 400 }, null, MAIN)!;
    expect(at).toEqual({ x: 700 + COMPANION_OFFSET.x, y: 400 + COMPANION_OFFSET.y });
    expect(at.x > 700 && at.y > 400).toBe(true);
    // Kept on the display at its edges.
    const corner = markAt({ x: 1510, y: 980 }, null, MAIN)!;
    expect(corner.x + 22).toBeLessThanOrEqual(1512);
    expect(corner.y + 22).toBeLessThanOrEqual(982);
  });

  it('flies to the middle of what Flow points at, in points, on any scale, and draws nothing for a display it does not cover', () => {
    expect(markAt({ x: 10, y: 10 }, { x: 600, y: 300, width: 100, height: 40 }, MAIN)).toEqual({ x: 639, y: 309 });
    // A second display at another scale, to the right: points there are past this overlay's width, so not drawn here.
    expect(onOverlay({ x: 1600, y: 200 }, MAIN)).toBeNull();
    expect(markAt({ x: 1600, y: 200 }, null, MAIN)).toBeNull();
    // An overlay whose window starts elsewhere (a main display arranged right of another): its own origin is taken off.
    const right = { x: 1920, y: -100, width: 1512, height: 982 };
    expect(onOverlay({ x: 1920 + 30, y: -100 + 40 }, right)).toEqual({ x: 30, y: 40 });
    expect(onOverlay({ x: 100, y: 100 }, right)).toBeNull();
    // A point that cannot be drawn here falls back to the pointer.
    expect(markAt({ x: 100, y: 100 }, { x: 3000, y: 100, width: 10, height: 10 }, MAIN)).toEqual({ x: 114, y: 118 });
    expect(FLIGHT_MS).toBeGreaterThanOrEqual(250);
    expect(FLIGHT_MS).toBeLessThanOrEqual(450);
  });

  it('never takes a click, the keyboard or the cursor, and moves by transform only', () => {
    expect(companionSource).toMatch(/pointer-events-none fixed top-0 left-0/);
    expect(companionSource).toMatch(/translate3d\(/);
    expect(companionSource).not.toMatch(/\b(left|top):\s*at\./);
    expect(companionSource).not.toMatch(/@tauri-apps\/api\/(window|webviewWindow)|focus\(/);
    // It is drawn on the overlay, which is made click-through and never focusable (agent/overlay.rs, checked by check-no-focus-steal).
    expect(overlaySource).toMatch(/<Companion hidden=/);
  });
});
