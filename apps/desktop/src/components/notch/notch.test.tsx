import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type ApprovalCard, type NotchScreen } from '@/bridge/areas/ghost';
import type { AgentPlan } from '@/bridge/types';
import { overlayParts } from '@/components/ghost-indicator';
import { overlayScreen, overlaySurface } from '@/components/agent-overlay';
import { demoFeed, voiceLevel } from '@/routes/notch';
import { NotchController, type NotchPorts } from './controller';
import { CLICK_AWAY_STEPS, onShape, runClickAwayCheck } from './click-away-check';
import { ANSWERED_MS, answeredAt, noticeAt, cardLine, emptyFeed, hintAt, pausedLine, reduce, signalsOf, workLine, workSentence, type FeedEvent, type NotchFeed } from './feed';
import { BUBBLE_TOP, EDGE, IDLE_INSET, IDLE_LIP, MODE_WING, OPEN_WIDTH, RADII, SLACK, WING, centreOf, holds, inside, layoutFor, outlineOf, outlinePath, outlinePolygon, surfaceFrame, variantOf, type NotchLayout, type Outline } from './geometry';
import { GROW, SHRINK, ShapeMotion, WATCHDOG_MS, outlineAt, type MotionClock, type MotionReport } from './motion';
import { CLOSE_DELAY_MS, HoverMachine, OPEN_DELAY_MS, RESULT_MS, SETTLE_MS, activityOf, displayOf, resultShows } from './machine';
import { NotchView, statusWord } from './notch-view';
import { COMPANION_OFFSET, FLIGHT_MS, markAt, onOverlay } from './companion';
import { companionActivity, companionOf } from './feed';
import companionSource from './companion.tsx?raw';
import overlaySource from '../agent-overlay.tsx?raw';
import controllerSource from './controller.ts?raw';
import viewSource from './notch-view.tsx?raw';
import { RichText } from '../rich-text';
import { CALL_HINT, CALL_HINT_USES, MODE_FADE_MS, ModeBadge, VOICE_KINDS, callHintFor, tintClass, voiceVisual, waveStyle } from '../voice-mode';
import { SpeechBubble } from '../speech-bubble';
import { takeCallHint } from '@/routes/bubble';
import routeSource from '../../routes/notch.tsx?raw';
import bridgeSource from '../../bridge/areas/ghost.ts?raw';
import notchRustSource from '../../../src-tauri/src/notch.rs?raw';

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
    // 150 to 200 ms since the owner's log (13:40): the panel opened for a pointer that was on the notch about 200 ms on its way past.
    expect(OPEN_DELAY_MS).toBeGreaterThanOrEqual(150);
    expect(OPEN_DELAY_MS).toBeLessThanOrEqual(200);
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

describe('a click away closes the panel, whatever holds it', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  /** The app's side, recorded: what the page asked for and why. `answer` holds the field's request until the test lets it go. */
  const app = (answer?: Promise<boolean>) => {
    const calls: string[] = [];
    const p: NotchPorts = {
      typing: (on, why) => {
        calls.push(on ? 'typing:true' : `typing:false:${why ?? ''}`);
        return on && answer ? answer : Promise.resolve(true);
      },
      noteBegin: () => {
        calls.push('noteBegin');
        return answer ?? Promise.resolve(true);
      },
      noteEnd: async (why) => {
        calls.push(`noteEnd:${why ?? ''}`);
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
  const opened = (p: NotchPorts) => {
    const c = new NotchController(p, () => {});
    c.pointer(true);
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    expect(c.hover.open).toBe(true);
    return c;
  };
  const later = () => {
    let resolve: (ok: boolean) => void = () => {};
    const promise = new Promise<boolean>((r) => (resolve = r));
    return { promise, resolve };
  };

  it('does not open for a pointer brushing past, as the log at 13:40 shows (on the notch about 190 ms)', () => {
    const seen: boolean[] = [];
    const m = new HoverMachine((open) => seen.push(open));
    m.enter();
    vi.advanceTimersByTime(140);
    m.leave();
    vi.advanceTimersByTime(1000);
    expect(seen).toEqual([]);
  });

  it('typing held, the pointer gone, then the app says the person clicked away: it closes at once and the keyboard goes back', async () => {
    const { p, calls } = app();
    const c = opened(p);
    await c.fieldDown(idle);
    c.pointer(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS * 10);
    expect(c.hover.open).toBe(true);
    c.dismiss();
    expect(c.hover.open).toBe(false);
    await vi.runAllTimersAsync();
    expect(c.field).toBe('none');
    expect(calls).toEqual(['typing:true', 'typing:false:closed']);
  });

  it('a field request still pending when the panel is dismissed holds nothing and gives the keyboard back', async () => {
    const pending = later();
    const { p, calls } = app(pending.promise);
    const c = opened(p);
    const down = c.fieldDown(idle);
    c.pointer(false);
    c.dismiss();
    pending.resolve(true);
    expect(await down).toBe(false);
    expect(c.field).toBe('none');
    vi.advanceTimersByTime(CLOSE_DELAY_MS * 10);
    expect(c.hover.open).toBe(false);
    await vi.runAllTimersAsync();
    expect(calls).toEqual(['typing:true', 'typing:false:closed']);
    // Tell Flow the same way: Flow is let go at once.
    const note = later();
    const n = app(note.promise);
    const d = opened(n.p);
    const asked = d.fieldDown(working);
    d.dismiss();
    note.resolve(true);
    expect(await asked).toBe(false);
    expect(d.field).toBe('none');
    expect(n.calls).toEqual(['noteBegin', 'noteEnd:closed']);
  });

  it('a field request that lands after the panel closed by itself holds nothing either', async () => {
    const pending = later();
    const { p, calls } = app(pending.promise);
    const c = opened(p);
    const down = c.fieldDown(idle);
    c.hover.close();
    pending.resolve(true);
    expect(await down).toBe(false);
    expect(c.field).toBe('none');
    expect(calls).toEqual(['typing:true', 'typing:false:closed']);
  });

  it('the panel losing the keyboard ends typing; with the pointer gone it then closes as usual', async () => {
    const { p, calls } = app();
    const c = opened(p);
    await c.fieldDown(idle);
    c.pointer(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS * 4);
    expect(c.hover.open).toBe(true);
    c.released();
    expect(c.field).toBe('none');
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(c.hover.open).toBe(false);
    // The app already gave the keyboard back: the page asks for nothing more.
    await vi.runAllTimersAsync();
    expect(calls).toEqual(['typing:true']);
  });

  it('Esc in the field gives the keyboard back and closes the panel at once, the pointer on it or not', async () => {
    const { p, calls } = app();
    const c = opened(p);
    await c.fieldDown(idle);
    c.escape();
    expect(c.hover.open).toBe(false);
    expect(c.field).toBe('none');
    await vi.runAllTimersAsync();
    expect(calls).toEqual(['typing:true', 'typing:false:Esc']);
    const n = app();
    const d = opened(n.p);
    await d.fieldDown(working);
    d.escape();
    await vi.runAllTimersAsync();
    expect(n.calls).toEqual(['noteBegin', 'noteEnd:Esc']);
  });

  it('keeps an unsent draft through a click away, and clears it once sent', async () => {
    const { p } = app();
    const c = opened(p);
    await c.fieldDown(idle);
    c.setDraft('Put my screenshots in a folder');
    c.dismiss();
    await vi.runAllTimersAsync();
    expect(c.draft).toBe('Put my screenshots in a folder');
    c.pointer(false);
    c.pointer(true);
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    await c.fieldDown(idle);
    expect(c.draft).toBe('Put my screenshots in a folder');
    await c.send(c.draft, idle);
    expect(c.draft).toBe('');
    // A send that fails keeps the words.
    c.setDraft('hello');
    await expect(c.send(c.draft, { own: false, client: true, planId: null })).rejects.toThrow();
    expect(c.draft).toBe('hello');
  });

  it('after a click away a new hover opens the panel as usual', async () => {
    const { p } = app();
    const c = opened(p);
    await c.fieldDown(idle);
    c.dismiss();
    await vi.runAllTimersAsync();
    // The app says the pointer is off (it sends that with the dismissal), then on again.
    c.pointer(false);
    c.pointer(true);
    vi.advanceTimersByTime(OPEN_DELAY_MS);
    expect(c.hover.open).toBe(true);
    c.pointer(false);
    vi.advanceTimersByTime(CLOSE_DELAY_MS);
    expect(c.hover.open).toBe(false);
  });

  it('tells the app why the keyboard goes back', async () => {
    const { p, calls } = app();
    const c = opened(p);
    await c.fieldDown(idle);
    await c.send('open Safari', idle);
    expect(calls).toEqual(['typing:true', 'typing:false:sent', 'ask:open Safari']);
    const n = app();
    const d = opened(n.p);
    await d.fieldDown(working);
    await d.send('skip problem 3', working);
    expect(n.calls).toEqual(['noteBegin', 'note:p1:skip problem 3', 'noteEnd:sent']);
  });

  it('the page hears the app: a click away, the keyboard lost, Esc; and it says when the panel is open', () => {
    expect(routeSource).toMatch(/bridge\.on\('notch-dismiss'/);
    expect(routeSource).toMatch(/bridge\.on\('notch-release', \(\) => \{\s*controller\.released\(\);/);
    expect(routeSource).toMatch(/bridge\.ghost\.notchOpen\(open\)/);
    expect(routeSource).toMatch(/if \(e\.key === 'Escape'\) \{[^}]*controller\.escape\(\);/);
    expect(routeSource).toMatch(/onDraft: \(text\) => setDraftShown\(controller\.setDraft\(text\)\)/);
    expect(bridgeSource).toMatch(/notchOpen: \(open\) => call\('notch_open', \{ open \}\)/);
    expect(bridgeSource).toMatch(/notchTyping: \(on, why\) => call\('notch_typing', \{ on, why \}\)/);
    expect(bridgeSource).toMatch(/'notch-release': string;/);
  });

  it('runs the preview\'s click-away check, and every step passes', async () => {
    const steps = await runClickAwayCheck((ms) => vi.advanceTimersByTimeAsync(ms));
    expect(steps.map((s) => s.id)).toEqual(CLICK_AWAY_STEPS.map((s) => s.id));
    for (const s of steps) expect(s.ok, s.label).toBe(true);
  });

  it('decides on and off the shape with the app\'s own numbers (notch.rs on_shape)', () => {
    const region = { x: 516, y: 0, width: 480, height: 228, radius: 28 };
    for (const [x, y] of [[756, 100], [756, 2], [530, 10], [990, 200], [540, 210]] as const) expect(onShape(region, x, y)).toBe(true);
    for (const [x, y] of [[496, 100], [517, 227], [995, 227], [756, 267.5], [514, 5], [300, 500]] as const) expect(onShape(region, x, y)).toBe(false);
  });
});

describe('the notch geometry, from the screen', () => {
  it('uses the notch on a Mac that has one, and the box elsewhere', () => {
    expect(variantOf(MBP)).toBe('notch');
    expect(variantOf(PLAIN)).toBe('bubble');
    expect(variantOf(MBP, true)).toBe('bubble');
    expect(variantOf({ ...MBP, notch: { x: 0, width: 0, height: 0 } })).toBe('bubble');
  });

  it('sits inside the camera housing when idle, with no ears, so nothing of it shows at rest', () => {
    const idle = layoutFor(MBP, { activity: 'idle', open: false });
    expect(idle.shape).toMatchObject({ width: 185 - IDLE_INSET * 2, height: 32 - IDLE_INSET, top: 0, ear: 0, radius: RADII.notch.idle.lower });
    // Centred on the notch.
    expect(idle.frame.x + idle.frame.width / 2).toBe(756);
    // A 16-inch Mac gets its own notch, not the 14-inch one.
    const sixteen = layoutFor(MBP16, { activity: 'idle', open: false });
    expect(sixteen.shape).toMatchObject({ width: 180 - IDLE_INSET * 2, height: 37.5 - IDLE_INSET });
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

  it("measures each shape's bounds: the shape and its ears, from the screen's top", () => {
    for (const screen of [MBP, PLAIN, MBP16])
      for (const activity of ['idle', 'listening', 'speaking', 'working'] as const)
        for (const open of [false, true]) {
          const l = layoutFor(screen, { activity, open });
          expect(l.frame.width).toBe(l.shape.width + l.shape.ear * 2);
          expect(l.frame.height).toBe(l.shape.top + l.shape.height);
        }
  });

  it('one window holds every shape, made once per screen: the same numbers as the app (notch.rs surface_frame)', () => {
    expect(surfaceFrame(MBP)).toEqual({ x: 494, y: 0, width: 524, height: 268 });
    expect(surfaceFrame(PLAIN)).toEqual({ x: 508, y: 0, width: 496, height: 236 });
    expect(surfaceFrame(MBP16)).toEqual({ x: 602, y: 0, width: 524, height: 273.5 });
    expect(notchRustSource).toContain('assert_eq!(surface_frame(&SAMPLE), Rect { x: 494.0, y: 0.0, width: 524.0, height: 268.0 });');
    expect(notchRustSource).toContain('assert_eq!(surface_frame(&SAMPLE_PLAIN), Rect { x: 508.0, y: 0.0, width: 496.0, height: 236.0 });');
    expect(notchRustSource).toContain('assert_eq!(surface_frame(&MBP16), Rect { x: 602.0, y: 0.0, width: 524.0, height: 273.5 });');
    for (const screen of [MBP, PLAIN, MBP16]) {
      const win = surfaceFrame(screen);
      expect(win.x + win.width / 2).toBe(centreOf(screen));
      // Every state, either variant, open or closed, with room for the spring's overshoot.
      for (const bubble of [false, true])
        for (const activity of ['idle', 'listening', 'speaking', 'working'] as const)
          for (const open of [false, true]) {
            const l = layoutFor(screen, { activity, open, bubble });
            expect(holds(win, { ...l.frame, x: l.frame.x - SLACK, width: l.frame.width + SLACK * 2, height: l.frame.height + SLACK })).toBe(true);
          }
    }
  });

  it('chooses corners in the ranges the owner gave: ears about 6 closed and 12 to 19 open, lower corners 10 to 14 closed and 24 to 32 open; none at rest on a notch', () => {
    for (const kind of ['wings', 'working'] as const) expect(RADII.notch[kind].ear).toBe(6);
    // At rest the shape is inside the housing: an ear there would be the sliver beside it.
    expect(RADII.notch.idle.ear).toBe(0);
    for (const kind of ['idle', 'wings', 'working'] as const) {
      expect(RADII.notch[kind].lower).toBeGreaterThanOrEqual(10);
      expect(RADII.notch[kind].lower).toBeLessThanOrEqual(14);
    }
    expect(RADII.notch.open.ear).toBeGreaterThanOrEqual(12);
    expect(RADII.notch.open.ear).toBeLessThanOrEqual(19);
    expect(RADII.notch.open.lower).toBeGreaterThanOrEqual(24);
    expect(RADII.notch.open.lower).toBeLessThanOrEqual(32);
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
      if (l.variant === 'notch' && l.shape.ear > 0) {
        // The top runs flush along the screen's edge, ears included...
        expect(drawnAt(l, l.shape.ear / 2, 0.2)).toBe(true);
        expect(drawnAt(l, width - l.shape.ear / 2, 0.2)).toBe(true);
        // ...and curves outward into it: under each ear, beside the body, nothing is drawn.
        expect(drawnAt(l, left - 0.5, l.shape.ear - 0.5)).toBe(false);
        expect(drawnAt(l, right + 0.5, l.shape.ear - 0.5)).toBe(false);
      } else if (l.variant === 'bubble') {
        // The box is rounded at the top too.
        expect(drawnAt(l, left + 0.6, l.shape.top + 0.6)).toBe(false);
        expect(drawnAt(l, right - 0.6, l.shape.top + 0.6)).toBe(false);
      }
    }
  });

  it('lies inside the camera housing when idle, its rounded corners included, so no sliver shows beside it', () => {
    for (const screen of [MBP, MBP16]) {
      const l = layoutFor(screen, { activity: 'idle', open: false });
      const n = screen.notch!;
      const x0 = n.x - l.frame.x;
      // The housing: a rectangle with lower corners of about 8 points.
      const hr = 8;
      const inHousing = (x: number, y: number) => {
        if (x < x0 - 0.01 || x > x0 + n.width + 0.01 || y < -0.01 || y > n.height + 0.01) return false;
        const dx = Math.max(0, Math.max(x0 + hr - x, x - (x0 + n.width - hr)));
        const dy = Math.max(0, y - (n.height - hr));
        return dx === 0 || dy === 0 || Math.hypot(dx, dy) <= hr + 0.01;
      };
      for (const [x, y] of outlinePolygon(l.frame.width, outlineOf(l.shape), l.variant, 48)) expect(inHousing(x, y)).toBe(true);
      // And it fills the housing's middle, so growing out of it starts from the housing itself.
      expect(drawnAt(l, x0 + n.width / 2, n.height / 2)).toBe(true);
      expect(drawnAt(l, x0 + 1, 1)).toBe(true);
    }
  });

  it('never goes square while it grows, shrinks or turns back: size and corners move together on one spring', () => {
    const pairs: [NotchLayout, NotchLayout][] = [
      [layoutFor(MBP, { activity: 'idle', open: false }), layoutFor(MBP, { activity: 'idle', open: true })],
      [layoutFor(MBP, { activity: 'working', open: false }), layoutFor(MBP, { activity: 'listening', open: false })],
      [layoutFor(PLAIN, { activity: 'idle', open: false }), layoutFor(PLAIN, { activity: 'idle', open: true })],
    ];
    for (const [a, b] of pairs) {
      const box = surfaceFrame(MBP).width;
      for (const [from, to] of [
        [a, b],
        [b, a],
      ] as const)
        for (let t = 0; t <= 700; t += 20) {
          const o = outlineAt(outlineOf(from.shape), outlineOf(to.shape), t);
          expect(o.radius).toBeGreaterThan(0);
          const poly = outlinePolygon(box, o, a.variant);
          const left = (box - o.width) / 2;
          const bottom = o.top + o.height;
          if (o.radius >= 2) {
            expect(inside(poly, left + 0.6, bottom - 0.6)).toBe(false);
            expect(inside(poly, left + o.width - 0.6, bottom - 0.6)).toBe(false);
          }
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
        still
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

  it('shows Flow words as they stream, in one entry that grows in place and stops streaming at the end', () => {
    const typing = run([
      { type: 'working', work: { active: true, mode: 'watch', since: 1, planId: 'p1' } },
      { type: 'task', event: { kind: 'typing', planId: 'p1', text: 'Your screen shows' } },
      { type: 'task', event: { kind: 'typing', planId: 'p1', text: 'Your screen shows Safari with' } },
    ]);
    const flow = typing.chat.filter((e) => e.kind === 'flow');
    expect(flow.map((e) => [e.text, e.kind === 'flow' && e.streaming])).toEqual([['Your screen shows Safari with', true]]);
    const said = run([
      { type: 'working', work: { active: true, mode: 'watch', since: 1, planId: 'p1' } },
      { type: 'task', event: { kind: 'typing', planId: 'p1', text: 'Your screen shows' } },
      { type: 'task', event: { kind: 'say', planId: 'p1', text: 'Your screen shows Safari with two tabs.' } },
      { type: 'task', event: { kind: 'typing', planId: 'p1', text: 'Opening' } },
      { type: 'task', event: { kind: 'done', planId: 'p1', ok: true, text: 'Done.' } },
    ]);
    expect(said.chat.map((e) => [e.kind, e.text, e.kind === 'flow' ? Boolean(e.streaming) : null])).toEqual([
      ['flow', 'Your screen shows Safari with two tabs.', false],
      ['flow', 'Opening', false],
      ['done', 'Done.', null],
    ]);
    expect(said.chat[0]!.key).toBe(typing.chat.find((e) => e.kind === 'flow')!.key);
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
        still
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

  it("shows the writing dot after Flow's line only while it streams", () => {
    // RichText draws the dot while `streaming` is set, and not once the line is whole.
    expect(renderToStaticMarkup(<RichText text="Your screen shows **Safari**" streaming />)).toContain('data-writing-dot');
    expect(renderToStaticMarkup(<RichText text="Your screen shows Safari." />)).not.toContain('data-writing-dot');
    // The notch's Flow line passes the entry's own flag through, so the dot follows the stream.
    expect(viewSource).toMatch(/<RichText text=\{e\.text\} streaming=\{Boolean\(e\.streaming\)\}/);
  });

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
    // Listening: the voice's mode in the left wing (the plain mic used to stand there), its meter in the right.
    const listening = view('listening', false, { ...emptyFeed, bubble: 'listening' });
    expect(listening).toContain('data-voice-kind="dictation"');
    expect(listening).toContain('data-pixel-icon="dictate"');
    expect(listening).toContain('Microphone level');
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

  it('puts the Kill Switch right next to Stop, under the band, never beside or under the camera', () => {
    const work = { ...emptyFeed, work: { active: true, mode: 'watch' as const, since: 1, planId: 'p1' }, app: { app: 'Safari' } };
    const html = view('working', true, work);
    const controls = html.slice(html.indexOf('data-notch-controls'), html.indexOf('</div>', html.indexOf('data-notch-controls')));
    expect(controls).toContain('Stop Flow');
    expect(controls).toContain('data-kill-switch="notch"');
    expect(controls).toContain('data-pixel-icon="skull"');
    expect(controls.indexOf('Stop Flow')).toBeLessThan(controls.indexOf('data-kill-switch'));
    // The band beside the camera (185 pt on a 14-inch MacBook Pro) holds neither: they are in the body, under it.
    const panel = layoutFor(MBP, { activity: 'working', open: true });
    const side = (panel.shape.width - panel.gap) / 2;
    expect(side).toBeLessThan(59 + 92 + 6 + 12);
    expect(html.indexOf('data-notch-controls')).toBeGreaterThan(html.indexOf('data-notch-status'));
    // The pair (about 59 and 92 px) and a short status still fit across the panel's body.
    expect(panel.shape.width - 32).toBeGreaterThanOrEqual(59 + 92 + 6 + 120);
  });

  it('shows the goal and the work style on the card and in the panel', () => {
    const feed: NotchFeed = {
      ...emptyFeed,
      work: { active: true, mode: 'watch', since: 1, planId: 'p1' },
      tasks: [{ planId: 'p1', title: 'Do my deltamath', status: 'running', done: 0, total: 0 }],
      goals: { p1: { outcome: 'Answer all 12 problems', doneWhen: ['12 of 12 answered', 'each shows Correct'], style: ['Deliberate pace'], met: [true, false] } },
    };
    const card = view('working', false, feed);
    expect(card).toContain('Answer all 12 problems');
    expect(card).toContain('1 of 2 checks \u00b7 Deliberate pace');
    expect(view('working', true, feed)).toContain('Goal: Answer all 12 problems');
  });

  it('offers Continue and Discard after the Kill Switch, at the next launch', () => {
    const feed: NotchFeed = { ...emptyFeed, continuation: { line: 'Flow was stopped with the Kill Switch while: Answer all 12 problems', goal: 'Answer all 12 problems', request: 'do my deltamath', at: 1, killed: true } };
    const layout = layoutFor(MBP, { activity: 'working', open: false });
    const card = renderToStaticMarkup(
      <NotchView
        layout={layout}
        box={{ width: layout.frame.width, height: layout.frame.height }}
        still
        compact={layout}
        panel={layoutFor(MBP, { activity: 'idle', open: true })}
        feed={feed}
        activity="idle"
        open={false}
        micLevel={() => 0}
        voiceLevel={() => 0}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        onSettings={() => {}}
        display="card"
        field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
    expect(card).toContain('Flow was stopped with the Kill Switch while: Answer all 12 problems');
    expect(card).toContain('Killed');
    const open = view('idle', true, feed);
    expect(open).toContain('data-notch-continuation');
    expect(open).toContain('Continue');
    expect(open).toContain('Discard');
    expect(displayOf('idle', false, feed.continuation !== null)).toBe('card');
  });
});

describe('the app\'s own line', () => {
  const notice = { text: 'Something is still running. The Kill Switch ends it.', action: 'kill' as const, until: 10 };

  it('shows for its moment, also while Flow is idle, and then goes', () => {
    const feed = reduce(emptyFeed, { type: 'notice', notice: { text: 'Stopped everything.', ms: 3000 }, at: 1000 });
    expect(noticeAt(feed, 3999)?.text).toBe('Stopped everything.');
    expect(noticeAt(feed, 4000)).toBeNull();
    expect(noticeAt(reduce(feed, { type: 'notice', notice: null }), 1001)).toBeNull();
    expect(displayOf('idle', false, noticeAt(feed, 1001) !== null)).toBe('card');
  });

  it('offers the Kill Switch, or System Settings, in the open panel', () => {
    const layout = layoutFor(MBP, { activity: 'idle', open: true });
    const draw = (n: NotchFeed['notice']) =>
      renderToStaticMarkup(
        <NotchView
          layout={layout}
          box={{ width: layout.frame.width, height: layout.frame.height }}
          still
          compact={layoutFor(MBP, { activity: 'working', open: false })}
          panel={layout}
          feed={emptyFeed}
          activity="idle"
          open
          micLevel={() => 0}
          voiceLevel={() => 0}
          onStop={() => {}}
          onUseNow={() => {}}
          onQuiet={() => {}}
          onSettings={() => {}}
          notice={n}
          display="open"
          field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
        />,
      );
    expect(draw(notice)).toContain('data-kill-switch="notch"');
    const pane = draw({ text: 'Flow lost Screen Recording.', action: 'pane', pane: 'screenRecording', until: 10 });
    expect(pane).toContain('Open System Settings');
    expect(pane).not.toContain('data-kill-switch');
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

  it('shows while Flow listens, works or speaks, and leaves with the task while the notch keeps the result', () => {
    expect(companionOf('idle', emptyFeed)).toEqual({ shown: false, line: null });
    expect(companionOf('listening', emptyFeed)).toEqual({ shown: true, line: null });
    expect(companionOf('working', emptyFeed).shown).toBe(true);
    expect(companionOf('speaking', { ...emptyFeed, speaking: true, spoken: 'Opening Safari.' })).toEqual({ shown: true, line: 'Opening Safari.' });
    // A task's end is at once for the companion (the notch holds its shape for SETTLE_MS, then shows the result card).
    expect(companionActivity('idle', 'working')).toBe('idle');
    // A quick hand-over keeps it: you stop talking, Flow answers.
    expect(companionActivity('idle', 'listening')).toBe('listening');
    expect(companionActivity('speaking', 'speaking')).toBe('speaking');
    // The result card is the notch's alone: the companion is not up for it.
    const result = { planId: 'p1', title: 'Find creators', text: 'Found 12 creators.', ok: true, at: 0 };
    expect(displayOf('idle', false, true)).toBe('card');
    expect(companionOf('idle', { ...emptyFeed, result }).shown).toBe(false);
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

/** A clock the tests drive: frames come only when `frames` is called, timers fire as time passes. */
class FakeClock implements MotionClock {
  t = 0;
  private next = 1;
  private pending = new Map<number, (at: number) => void>();
  private timers = new Map<number, { at: number; fn: () => void }>();
  now = () => this.t;
  frame = (fn: (at: number) => void) => {
    const id = this.next++;
    this.pending.set(id, fn);
    return id;
  };
  cancelFrame = (id: number) => void this.pending.delete(id);
  later = (fn: () => void, ms: number) => {
    const id = this.next++;
    this.timers.set(id, { at: this.t + ms, fn });
    return id;
  };
  cancelLater = (id: unknown) => void this.timers.delete(id as number);
  /** Frames waiting now (a second loop would show as more than one). */
  get waiting() {
    return this.pending.size;
  }
  /** Moves time on by `ms`, firing timers that fall due, then delivers one frame. */
  tick(ms: number) {
    this.advance(ms);
    const due = [...this.pending.values()];
    this.pending.clear();
    for (const fn of due) fn(this.t);
  }
  advance(ms: number) {
    const end = this.t + ms;
    for (;;) {
      const first = [...this.timers.entries()].sort((a, b) => a[1].at - b[1].at)[0];
      if (!first || first[1].at > end) break;
      this.timers.delete(first[0]);
      this.t = first[1].at;
      first[1].fn();
    }
    this.t = end;
  }
}

describe("the shape's motion: one spring, turned from where it is, never two at once", () => {
  const closed = outlineOf(layoutFor(MBP, { activity: 'idle', open: false }).shape);
  const open = outlineOf(layoutFor(MBP, { activity: 'idle', open: true }).shape);
  const wings = outlineOf(layoutFor(MBP, { activity: 'listening', open: false }).shape);

  const rig = () => {
    const clock = new FakeClock();
    const drawn: Outline[] = [];
    const reports: MotionReport[] = [];
    const motion = new ShapeMotion(closed, (o) => drawn.push({ ...o }), (r) => reports.push(r), clock);
    return { clock, drawn, reports, motion };
  };
  /** The largest change in width between two drawn frames. */
  const largestStep = (drawn: Outline[]) => Math.max(...drawn.slice(1).map((o, i) => Math.abs(o.width - drawn[i]!.width)));
  /** The spring's own fastest frame on a full grow at 60 frames a second: a frame faster than that would be a jump. */
  const fullGrowStep = () => {
    const full = rig();
    full.motion.to(open, 'open');
    for (let i = 0; i < 60 && full.motion.moving; i++) full.clock.tick(1000 / 60);
    return largestStep(full.drawn);
  };

  it('grows to the target and stops: one report, every frame counted, nothing left running', () => {
    const { clock, drawn, reports, motion } = rig();
    motion.to(open, 'open');
    for (let i = 0; i < 60 && motion.moving; i++) clock.tick(1000 / 60);
    expect(motion.moving).toBe(false);
    expect(clock.waiting).toBe(0);
    expect(drawn.at(-1)).toEqual(open);
    expect(reports).toHaveLength(1);
    expect(reports[0]).toMatchObject({ to: 'open', retargets: 0, heldBack: false });
    expect(reports[0]!.frames).toBe(drawn.length);
    expect(reports[0]!.longestMs).toBeCloseTo(1000 / 60, 1);
    // A soft spring: settled in about half a second, with a small overshoot.
    expect(reports[0]!.ms).toBeGreaterThan(300);
    expect(reports[0]!.ms).toBeLessThan(650);
    expect(Math.max(...drawn.map((o) => o.width))).toBeGreaterThan(open.width);
    expect(Math.max(...drawn.map((o) => o.width))).toBeLessThan(open.width + (open.width - closed.width) * 0.08);
  });

  it('turns back from where it is when the pointer leaves mid-way: no jump, no restart, one loop', () => {
    const { clock, drawn, reports, motion } = rig();
    motion.to(open, 'open');
    for (let i = 0; i < 7; i++) clock.tick(1000 / 60);
    const before = drawn.at(-1)!;
    const speed = before.width - drawn.at(-2)!.width;
    expect(speed).toBeGreaterThan(0);
    motion.to(closed, 'idle');
    expect(clock.waiting).toBe(1);
    clock.tick(1000 / 60);
    const after = drawn.at(-1)!;
    // The first frame after the turn carries on from the drawn outline, still moving outward a little (its speed is kept).
    expect(Math.abs(after.width - before.width)).toBeLessThanOrEqual(Math.abs(speed) * 1.2);
    expect(after.width).toBeGreaterThanOrEqual(before.width - 0.5);
    for (let i = 0; i < 80 && motion.moving; i++) clock.tick(1000 / 60);
    expect(drawn.at(-1)).toEqual(closed);
    expect(reports).toHaveLength(1);
    expect(reports[0]).toMatchObject({ to: 'idle', retargets: 1 });
    expect(motion.maxInFlight).toBe(1);
    expect(largestStep(drawn)).toBeLessThanOrEqual(fullGrowStep() * 1.05);
  });

  it('takes 12 hover toggles 120 ms apart as one movement, one loop at a time, ending where the last one asked', () => {
    const { clock, drawn, reports, motion } = rig();
    let maxWaiting = 0;
    for (let k = 0; k < 12; k++) {
      motion.to(k % 2 === 0 ? open : closed, k % 2 === 0 ? 'open' : 'idle');
      for (let f = 0; f < 120 / (1000 / 60); f++) {
        maxWaiting = Math.max(maxWaiting, clock.waiting);
        clock.tick(1000 / 60);
      }
    }
    for (let i = 0; i < 80 && motion.moving; i++) clock.tick(1000 / 60);
    expect(maxWaiting).toBe(1);
    expect(motion.maxInFlight).toBe(1);
    expect(motion.started).toBe(1);
    expect(motion.redirected).toBe(11);
    expect(reports).toHaveLength(1);
    expect(reports[0]!.retargets).toBe(11);
    expect(drawn.at(-1)).toEqual(closed);
    // Never a jump: no frame moves further than the spring's own fastest frame on a full grow.
    expect(largestStep(drawn)).toBeLessThanOrEqual(fullGrowStep() * 1.05);
  });

  it('is time-based: at 30 or 120 frames a second it is in the same place at the same time', () => {
    const at = (fps: number, ms: number) => {
      const { clock, drawn, motion } = rig();
      motion.to(wings, 'wings (listening)');
      while (clock.t + 1000 / fps <= ms + 0.001) clock.tick(1000 / fps);
      return drawn.at(-1)!;
    };
    for (const ms of [100, 200, 300]) expect(Math.abs(at(30, ms).width - at(120, ms).width)).toBeLessThan(1.5);
  });

  it('puts the shape at its target where frames are held back, and says so', () => {
    const { clock, drawn, reports, motion } = rig();
    motion.to(open, 'open');
    clock.advance(WATCHDOG_MS + 10);
    expect(motion.moving).toBe(false);
    expect(drawn.at(-1)).toEqual(open);
    expect(reports[0]).toMatchObject({ to: 'open', frames: 0, heldBack: true });
  });

  it('does nothing for the same target, and jumps without a report for a frozen frame', () => {
    const { clock, drawn, reports, motion } = rig();
    motion.to(closed, 'idle');
    expect(motion.moving).toBe(false);
    expect(clock.waiting).toBe(0);
    motion.jump(open);
    expect(drawn).toEqual([open]);
    expect(reports).toHaveLength(0);
  });

  it('grows soft and shrinks quick', () => {
    expect(GROW.zeta).toBeLessThan(SHRINK.zeta);
    const grow = Array.from({ length: 40 }, (_, i) => outlineAt(closed, open, i * 20).width);
    const shrink = Array.from({ length: 40 }, (_, i) => outlineAt(open, closed, i * 20).width);
    expect(Math.max(...grow)).toBeGreaterThan(open.width);
    expect(Math.min(...shrink)).toBeGreaterThan(closed.width - (open.width - closed.width) * 0.01);
  });
});

describe('the notch window never moves or changes size when what it shows changes', () => {
  it('has no way to: the page and the bridge cannot ask the app to place the window', () => {
    expect(routeSource).not.toMatch(/notchPlace|notch_place|setFrame|setSize|setPosition/);
    expect(bridgeSource).not.toMatch(/notchPlace|notch_place/);
    expect(notchRustSource.split('#[cfg(test)]')[0]).not.toMatch(/fn notch_place/);
  });

  it('draws every state in the one fixed window: the page passes surfaceFrame, made once per screen', () => {
    expect(routeSource).toContain('const frame = useMemo(() => surfaceFrame(screen), [screen]);');
    expect(routeSource).toContain('box={{ width: frame.width, height: frame.height }}');
    const win = surfaceFrame(MBP);
    const sizes = new Set<string>();
    for (const activity of ['idle', 'listening', 'speaking', 'working'] as const)
      for (const open of [false, true]) {
        const html = renderToStaticMarkup(
          <NotchView
            layout={layoutFor(MBP, { activity, open })}
            box={{ width: win.width, height: win.height }}
            compact={layoutFor(MBP, { activity: 'listening', open: false })}
            panel={layoutFor(MBP, { activity, open: true })}
            feed={emptyFeed}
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
        const svg = /<svg[^>]*data-notch-outline[^>]*>/.exec(html)![0];
        expect(svg).toContain(`width="${win.width}" height="${win.height}"`);
        sizes.add(svg);
      }
    expect(sizes.size).toBe(1);
    // The spring writes the path straight to the DOM; React never sets it again after mount.
    expect(viewSource).toContain('d={outline.initial}');
    expect(viewSource).not.toMatch(/requestAnimationFrame/);
  });

  it('cross-fades the panel with opacity only: its content is laid out at its own size, never scaled', () => {
    const panel = viewSource.slice(viewSource.indexOf('function Panel('), viewSource.indexOf('const TASK_WORD'));
    expect(panel).not.toMatch(/scale\(/);
    expect(panel).toMatch(/transition: reduced \? 'none' : open \? 'opacity 200ms linear 90ms' : 'opacity 90ms linear'/);
  });
});

describe('talking to Flow while it works (src-tauri converse.rs)', () => {
  const working: NotchFeed = { ...emptyFeed, work: { active: true, mode: 'watch', since: 1, planId: 'p1' }, label: 'Opening Safari' };
  const listening = { on: true, listening: true, muted: false };
  const draw = (feed: NotchFeed, open: boolean, extra: { now?: number; onResume?: () => void; onMute?: (m: boolean) => void } = {}) => {
    const layout = layoutFor(MBP, { activity: 'working', open });
    return renderToStaticMarkup(
      <NotchView
        layout={layout}
        box={{ width: layout.frame.width, height: layout.frame.height }}
        still
        compact={layoutFor(MBP, { activity: 'working', open: false })}
        panel={layoutFor(MBP, { activity: 'working', open: true })}
        feed={feed}
        activity="working"
        open={open}
        micLevel={() => 0}
        voiceLevel={() => 0}
        listenLevel={() => 0.5}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        onSettings={() => {}}
        display={open ? 'open' : 'card'}
        onResume={extra.onResume ?? (() => {})}
        onMute={extra.onMute ?? (() => {})}
        now={extra.now}
        field={{ mode: 'note', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
  };

  it('keeps the listening state, the pause and the hint in the feed', () => {
    let f = run([{ type: 'converse', state: { ...listening, heard: 'use the blue one' } }], working);
    expect(f.converse.heard).toBe('use the blue one');
    expect(cardLine(f, 0)).toBe('You: use the blue one');
    f = run([{ type: 'converse', state: { ...listening, paused: 'input' } }], f);
    expect(pausedLine(f)).toBe("Paused: you're using the Mac");
    expect(cardLine(f, 0)).toBe("Paused: you're using the Mac");
    f = run([{ type: 'hint', hint: { text: 'Press Esc again to stop', ms: 1000 }, at: 10_000 }], f);
    expect(hintAt(f, 10_500)).toBe('Press Esc again to stop');
    expect(cardLine(f, 10_500)).toBe('Press Esc again to stop');
    expect(hintAt(f, 11_000)).toBeNull();
    expect(cardLine(f, 11_000)).toBe("Paused: you're using the Mac");
    f = run([{ type: 'converse', state: { ...listening, paused: 'voice' } }], f);
    expect(pausedLine(f)).toContain('go on');
    // Not listening and not paused: the card shows Flow's own words.
    expect(cardLine({ ...working, converse: { on: false, listening: false, muted: false } }, 0)).toBeNull();
  });

  it('shows the microphone level on the card while Flow listens, and the pause in place of it', () => {
    const live = draw({ ...working, converse: listening }, false);
    expect(live).toContain('Flow is listening to you');
    const muted = draw({ ...working, converse: { ...listening, listening: false, muted: true } }, false);
    expect(muted).toContain('data-pixel-icon="mic-off"');
    const paused = draw({ ...working, converse: { ...listening, paused: 'input' } }, false);
    expect(paused).toContain("Paused: you&#x27;re using the Mac");
    expect(paused).toContain('data-pixel-icon="pause"');
    expect(paused).toContain('>Paused<');
  });

  it('offers Resume while paused and the mic toggle while listening, beside Stop', () => {
    const open = draw({ ...working, converse: { ...listening, paused: 'input' } }, true);
    expect(open).toContain('Resume');
    expect(open).toContain('Let Flow go on now');
    expect(open).toContain('Stop Flow listening');
    expect(open).toContain('aria-pressed="false"');
    expect(open).toContain('Stop Flow');
    expect(open).toContain('Press Esc twice to stop');
    const muted = draw({ ...working, converse: { ...listening, listening: false, muted: true } }, true);
    expect(muted).toContain('Let Flow hear you again');
    expect(muted).toContain('aria-pressed="true"');
    expect(muted).not.toContain('Let Flow go on now');
    // The hint replaces the Esc line for its moment.
    const hinted = draw({ ...working, converse: listening, hint: { text: 'Press Esc again to stop', until: 2_000 } }, true, { now: 1_000 });
    expect(hinted).toContain('Press Esc again to stop');
    // No listening during tasks: no toggle.
    expect(draw(working, true)).not.toContain('Stop Flow listening');
  });

  it('hears the app events for it on the notch page', () => {
    for (const event of ["'converse'", "'listen-level'", "'notch-hint'"]) expect(routeSource).toContain(`bridge.on(${event}`);
  });
});

describe('the notch while a question waits for the person', () => {
  const ask = (over: Partial<ApprovalCard> = {}): ApprovalCard => ({
    id: 'q1',
    source: 'agent',
    title: 'Press "Send" in Mail',
    detail: 'Sending reaches other people.',
    scope: 'task:p1',
    choices: ['allow', 'deny', 'allowAll'],
    expiresAt: 0,
    keys: 'tab',
    ...over,
  });
  const draw = (feed: NotchFeed, open: boolean, extra: { answered?: { text: 'Allowed' | 'Denied'; title: string } | null; onAnswer?: () => void } = {}) => {
    const layout = layoutFor(MBP, { activity: 'working', open });
    return renderToStaticMarkup(
      <NotchView
        layout={layout}
        box={{ width: layout.frame.width, height: layout.frame.height }}
        still
        compact={layoutFor(MBP, { activity: 'working', open: false })}
        panel={layoutFor(MBP, { activity: 'working', open: true })}
        feed={feed}
        activity={activityOf(signalsOf(feed))}
        open={open}
        micLevel={() => 0}
        voiceLevel={() => 0}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        onSettings={() => {}}
        display={open ? 'open' : 'card'}
        answered={extra.answered}
        onAnswer={extra.onAnswer}
        field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
  };

  it('keeps the top card of the queue and how many wait, and brings the card up by itself', () => {
    const waiting = run([{ type: 'approvals', cards: [ask(), ask({ id: 'q2', keys: undefined })] }]);
    expect(waiting.question?.id).toBe('q1');
    expect(waiting.waiting).toBe(2);
    expect(activityOf(signalsOf(waiting))).toBe('working');
    expect(statusWord('working', waiting)).toBe('Waiting');
    const done = run([{ type: 'approvals', cards: [] }], waiting);
    expect(done.question).toBeNull();
    expect(activityOf(signalsOf(done))).toBe('idle');
  });

  it('shows the title with "Tab to allow · Esc to deny" in key caps, or "Click to allow" for a payment', () => {
    const card = draw(run([{ type: 'approvals', cards: [ask()] }]), false);
    expect(card).toContain('Press &quot;Send&quot; in Mail');
    expect(card).toContain('aria-label="Tab to allow · Esc to deny"');
    expect(card).toContain('data-key-hint="tab"');
    expect(card).toContain('<kbd');
    expect(card).toContain('>Waiting<');
    expect(card).toContain('data-pixel-icon="shield"');
    const buy = draw(run([{ type: 'approvals', cards: [ask({ title: 'Press "Buy now"', keys: 'click', choices: ['allow', 'deny'] })] }]), false);
    expect(buy).toContain('aria-label="Click to allow · Esc to deny"');
    // Keyboard answers turned off: no keys on the card, only where to answer.
    const off = draw(run([{ type: 'approvals', cards: [ask({ keys: undefined })] }]), false);
    expect(off).not.toContain('data-key-hint');
    expect(off).toContain('Waiting for your OK at the top right');
    // Smart parsing says what each key does in its own words.
    const intent = draw(run([{ type: 'approvals', cards: [ask({ source: 'intent', title: 'Ask Flow to do this?', choices: ['allow', 'deny'] })] }]), false);
    expect(intent).toContain('aria-label="Tab to ask Flow · Esc to type it"');
  });

  it('offers Allow and Deny in the open panel, marked with their keys', () => {
    const open = draw(run([{ type: 'approvals', cards: [ask(), ask({ id: 'q2' })] }]), true, { onAnswer: () => {} });
    expect(open).toContain('data-notch-question-row="q1"');
    expect(open).toContain('aria-label="Allow: Press &quot;Send&quot; in Mail"');
    expect(open).toContain('aria-keyshortcuts="Tab"');
    expect(open).toContain('aria-label="Deny: Press &quot;Send&quot; in Mail"');
    expect(open).toContain('aria-keyshortcuts="Escape"');
    expect(open).toContain('1 more');
  });

  it('says "Allowed" or "Denied" for a moment after an answer', () => {
    const answered = run([{ type: 'answered', answered: { answer: 'denied', title: 'Press "Send" in Mail' }, at: 1_000 }]);
    expect(answeredAt(answered, 1_000)).toEqual({ text: 'Denied', title: 'Press "Send" in Mail' });
    expect(answeredAt(answered, 1_000 + ANSWERED_MS)).toBeNull();
    const card = draw(answered, false, { answered: { text: 'Denied', title: 'Press "Send" in Mail' } });
    expect(card).toContain('data-notch-answered="Denied"');
    expect(card).toContain('>Denied<');
    expect(card).toContain('Flow will not do it.');
    const allowed = draw(emptyFeed, false, { answered: { text: 'Allowed', title: 'Open Safari' } });
    expect(allowed).toContain('>Allowed<');
    expect(allowed).toContain('data-pixel-icon="check"');
    // The answer's own moment never plays the result's tap (src-tauri notch.rs trace_haptic reads "(result").
    expect(routeSource).toContain("` (${answered.text.toLowerCase()})`");
  });

  it('hears the queue and the answers on the notch page', () => {
    for (const event of ["'approvals'", "'approval-answered'"]) expect(routeSource).toContain(`bridge.on(${event}`);
  });
});

describe('the mode of the voice, unmistakable', () => {
  it('maps each kind to its own icon, label and tint, with dictation as the default', () => {
    expect(voiceVisual('dictation')).toEqual({ kind: 'dictation', icon: 'dictate', label: 'Dictating', tint: 'ink' });
    expect(voiceVisual('flow')).toEqual({ kind: 'flow', icon: 'agent', label: 'Flow', tint: 'mark' });
    expect(voiceVisual('editing')).toEqual({ kind: 'editing', icon: 'voice-edit', label: 'Editing', tint: 'ink' });
    expect(voiceVisual(undefined).kind).toBe('dictation');
    expect(new Set(VOICE_KINDS.map((k) => voiceVisual(k).icon)).size).toBe(3);
    expect(tintClass('mark', true)).toBe('text-mark');
    expect(tintClass('ink', true)).toBe('text-white');
    expect(waveStyle('flow')).toMatchObject({ color: 'var(--mark)' });
    expect(waveStyle('dictation')).toBeUndefined();
    expect(waveStyle('editing')).toBeUndefined();
  });

  it('cross-fades the badge when Hey Flow turns a dictation into a request, and switches at once with Reduce Motion', () => {
    const flow = renderToStaticMarkup(<ModeBadge kind="flow" onBlack />);
    expect(flow).toContain('aria-label="Flow"');
    expect(flow).toMatch(/opacity:1[^"]*" data-voice-layer="flow"/);
    expect(flow).toMatch(/opacity:0[^"]*" data-voice-layer="dictation"/);
    expect(flow).toContain(`opacity ${MODE_FADE_MS}ms linear`);
    expect(flow).toContain('text-mark');
    expect(renderToStaticMarkup(<ModeBadge kind="flow" reduced />)).not.toContain('ms linear');
    // The feed follows the kind the app sends with each bubble update.
    const said = run([{ type: 'bubble', state: 'listening' }, { type: 'bubble', state: 'listening', kind: 'flow' }]);
    expect(said.voice).toBe('flow');
    expect(run([{ type: 'bubble', state: 'command', kind: 'editing' }]).voice).toBe('editing');
    expect(routeSource).toContain("dispatch({ type: 'bubble', state: s.state, kind: s.kind })");
  });

  it('gives the listening wings room for the icon and the longest label, clear of the camera on the 14-inch MacBook Pro', () => {
    // "Dictating" is 49.5 pt in the 11 px pixel font (measured in the preview); the icon is 16, the gap 4.
    expect(MODE_WING).toBeGreaterThanOrEqual(16 + 4 + 49.5 + 6);
    const l = layoutFor(MBP, { activity: 'listening', open: false });
    expect(l.shape.width).toBe(MBP.notch!.width + MODE_WING * 2);
    // Speaking keeps the small wings; the open panel stays the widest shape, so the window does not change.
    expect(layoutFor(MBP, { activity: 'speaking', open: false }).shape.width).toBe(MBP.notch!.width + WING * 2);
    expect(l.frame.width).toBeLessThan(layoutFor(MBP, { activity: 'idle', open: true }).frame.width);
    expect(notchRustSource).toContain('const MODE_WING: f64 = 80.0;');
    expect(notchRustSource).toContain('1 => (gap + MODE_WING * 2.0, band),');
    const html = view('listening', { ...emptyFeed, bubble: 'listening', voice: 'flow' });
    expect(html).toContain(`width:${MODE_WING}px`);
    expect(html).toContain('data-voice-wave="flow"');
  });

  it('says how to call each in the open panel, in key caps', () => {
    expect(CALL_HINT).toBe('Hold fn to dictate · fn + Control for Flow');
    const open = view('idle', emptyFeed, true);
    expect(open).toContain(`aria-label="${CALL_HINT}"`);
    expect(open).toContain('<kbd');
  });

  it('shows the call hint in the popup on the first five recordings only, then never', () => {
    const store = new Map<string, string>();
    const local = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
    const shown = Array.from({ length: 8 }, () => takeCallHint(local));
    expect(shown).toEqual([true, true, true, true, true, false, false, false]);
    expect(CALL_HINT_USES).toBe(5);
    expect(callHintFor(-1)).toBe(false);
    expect(takeCallHint(undefined)).toBe(false);
    const popup = renderToStaticMarkup(<SpeechBubble snapshot={{ state: 'listening', kind: 'flow' }} callHint />);
    expect(popup).toContain(`aria-label="${CALL_HINT}"`);
    expect(popup).toContain('data-voice-kind="flow"');
    expect(renderToStaticMarkup(<SpeechBubble snapshot={{ state: 'listening' }} />)).not.toContain('data-call-hint');
    expect(renderToStaticMarkup(<SpeechBubble snapshot={{ state: 'command', kind: 'editing' }} />)).toContain('aria-label="Editing"');
  });

  function view(activity: 'idle' | 'listening', feed: NotchFeed, open = false) {
    const layout = layoutFor(MBP, { activity, open });
    return renderToStaticMarkup(
      <NotchView
        layout={layout}
        box={{ width: layout.frame.width, height: layout.frame.height }}
        still
        compact={layoutFor(MBP, { activity: 'listening', open: false })}
        panel={layoutFor(MBP, { activity, open: true })}
        feed={feed}
        activity={activity}
        open={open}
        micLevel={() => 0}
        voiceLevel={() => 0}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        onSettings={() => {}}
        display={open ? 'open' : activity === 'idle' ? 'idle' : 'wings'}
        field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
  }
});
