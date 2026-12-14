import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type NotchScreen } from '@/bridge/areas/ghost';
import type { AgentPlan } from '@/bridge/types';
import { overlayParts } from '@/components/ghost-indicator';
import { overlayScreen, overlaySurface } from '@/components/agent-overlay';
import { demoFeed, voiceLevel } from '@/routes/notch';
import { NotchController, type NotchPorts } from './controller';
import { emptyFeed, reduce, signalsOf, workLine, workSentence, type FeedEvent, type NotchFeed } from './feed';
import { BUBBLE_TOP, EDGE, IDLE_LIP, OPEN_WIDTH, WING, clipFor, holds, layoutFor, springEasing, unionFrame, variantOf } from './geometry';
import { CLOSE_DELAY_MS, HoverMachine, OPEN_DELAY_MS, activityOf } from './machine';
import { NotchView, statusWord } from './notch-view';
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

  it('is the camera housing itself when idle', () => {
    const idle = layoutFor(MBP, { activity: 'idle', open: false });
    expect(idle.shape).toMatchObject({ width: 185, height: 32, top: 0 });
    expect(idle.frame).toEqual({ x: 663.5, y: 0, width: 185, height: 32 });
    // A 16-inch Mac gets its own notch, not the 14-inch one.
    const sixteen = layoutFor(MBP16, { activity: 'idle', open: false });
    expect(sixteen.shape).toMatchObject({ width: 180, height: 37.5 });
    expect(sixteen.frame.x).toBe(774);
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
    expect(open.frame.x).toBe(756 - OPEN_WIDTH / 2);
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
          expect(l.frame.width).toBe(l.shape.width);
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

  it('clips with rounded lower corners on the notch and every corner in the box', () => {
    const l = layoutFor(MBP, { activity: 'listening', open: false });
    expect(clipFor({ width: 480, height: 228 }, l.shape, 'notch')).toBe(`inset(0px ${(480 - l.shape.width) / 2}px ${228 - 32}px ${(480 - l.shape.width) / 2}px round 0 0 10px 10px)`);
    const b = layoutFor(PLAIN, { activity: 'listening', open: false });
    expect(clipFor({ width: b.shape.width, height: b.shape.height }, b.shape, 'bubble')).toBe('inset(0px 0px 0px 0px round 14px)');
  });

  it('springs: starts at 0, overshoots a little, ends at 1', () => {
    const values = springEasing(0.72).replace(/^linear\(|\)$/g, '').split(', ').map(Number);
    expect(values[0]).toBe(0);
    expect(values[values.length - 1]).toBe(1);
    const peak = Math.max(...values);
    expect(peak).toBeGreaterThan(1);
    expect(peak).toBeLessThan(1.08);
    expect(Math.max(...springEasing(0.92).replace(/^linear\(|\)$/g, '').split(', ').map(Number))).toBeLessThan(1.01);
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
      expect(src).not.toMatch(/—/);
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
        box={{ width: layout.frame.width, height: layout.frame.height - layout.shape.top }}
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
