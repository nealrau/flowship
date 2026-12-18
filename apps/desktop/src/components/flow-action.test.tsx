// Flow's action animations (components/flow-action.tsx, packages/ui/src/icons/cursor-actions.ts and
// flow-actions.ts): every kind has frames, a hotspot and an icon; the overlay shows the right look on the
// way and on arrival; the notch and companion show the step's icon; and nothing keeps animating on its own.
//   pnpm --filter @flowship/desktop exec vitest run flow-action
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { icons } from '@ui/icons/icons';
import { FLOW_ACTION_LOOP_MS, FLOW_ACTION_ONE_SHOT_MS, flowActionSpriteMs, flowActionSpriteNames, flowActionSprites } from '@ui/icons/cursor-actions';
import { FLOW_ACTION_KINDS, flowActionKind, flowActions } from '@ui/icons/flow-actions';
import { FlowActionSprite } from '@ui/icons/FlowCursor';
import { SAMPLE_NOTCH_SCREEN } from '@/bridge/areas/ghost';
import type { AgentTaskEvent } from '@/bridge/types';
import { cursorLook } from './agent-overlay';
import { comboOf, playFrames, stepActionOf, stillFrame } from './flow-action';
import { CompanionMark } from './notch/companion';
import { emptyFeed, reduce, type FeedEvent, type NotchFeed } from './notch/feed';
import { layoutFor } from './notch/geometry';
import { NotchView } from './notch/notch-view';
import overlaySource from './agent-overlay.tsx?raw';
import actionSource from './flow-action.tsx?raw';

afterEach(() => {
  vi.useRealTimers();
});

describe('every action kind', () => {
  it('has frames, a hotspot on the grid, a still on the way, and an icon', () => {
    // The kinds the native side sends (src-tauri agent/types.rs ActionKind), plus done and failed from task events.
    for (const kind of ['click', 'double-click', 'right-click', 'type', 'keys', 'choose', 'drag', 'scroll-up', 'scroll-down', 'scroll-left', 'scroll-right', 'hover', 'read', 'think', 'zoom', 'search', 'web-read', 'hear', 'draw', 'wait', 'paused', 'done', 'failed']) {
      expect(FLOW_ACTION_KINDS).toContain(kind);
    }
    for (const kind of FLOW_ACTION_KINDS) {
      const action = flowActions[kind];
      const sprite = flowActionSprites[action.sprite];
      expect(sprite.frames.length, kind).toBeGreaterThan(0);
      for (const grid of sprite.frames) {
        expect(grid).toHaveLength(24);
        for (const row of grid) expect(row).toMatch(/^[.kwmy]{24}$/);
      }
      expect(sprite.hotspot.x, kind).toBeGreaterThanOrEqual(0);
      expect(sprite.hotspot.x, kind).toBeLessThan(24);
      expect(sprite.hotspot.y, kind).toBeGreaterThanOrEqual(0);
      expect(sprite.hotspot.y, kind).toBeLessThan(24);
      expect(icons[action.icon], `${kind} icon ${action.icon}`).toBeDefined();
      expect(flowActionSprites[action.glide.sprite].frames[action.glide.frame], `${kind} glide`).toBeDefined();
      expect(action.word.length, kind).toBeGreaterThan(0);
    }
  });

  it('keeps one-shots short and loops capped', () => {
    for (const name of flowActionSpriteNames) {
      const s = flowActionSprites[name];
      if (!s.loop) expect(flowActionSpriteMs(name), name).toBeLessThanOrEqual(FLOW_ACTION_ONE_SHOT_MS);
      else expect(flowActionSpriteMs(name), name).toBeLessThanOrEqual(FLOW_ACTION_LOOP_MS);
    }
  });

  it('draws each sprite frame as path data only, so a frame swap never re-lays out', () => {
    const html = renderToStaticMarkup(<FlowActionSprite sprite="type" frame={1} scale={2} />);
    expect(html).toContain('width="48"');
    expect(html).toContain('data-flow-action="type"');
    expect(html).not.toMatch(/<(div|span|rect)/);
  });

  it('reads only kinds it knows from the bridge', () => {
    expect(flowActionKind('double-click')).toBe('double-click');
    expect(flowActionKind('teleport')).toBeNull();
    expect(flowActionKind(undefined)).toBeNull();
  });
});

describe('nothing animates while idle', () => {
  it('ends every play on its own, and a still starts no timer', () => {
    vi.useFakeTimers();
    for (const name of flowActionSpriteNames) {
      const frames: number[] = [];
      playFrames(name, false, (f) => frames.push(f));
      vi.advanceTimersByTime(FLOW_ACTION_LOOP_MS + 1000);
      expect(vi.getTimerCount(), `${name} still has a timer`).toBe(0);
      // It rests on its still: a loop's first frame, a one-shot's last.
      expect(frames.at(-1), name).toBe(stillFrame(name));
      const still: number[] = [];
      playFrames(name, true, (f) => still.push(f));
      expect(vi.getTimerCount(), `${name} still started a timer`).toBe(0);
      expect(still).toEqual([stillFrame(name)]);
    }
  });

  it('stops at once when the action changes', () => {
    vi.useFakeTimers();
    const stop = playFrames('wait', false, () => {});
    expect(vi.getTimerCount()).toBe(1);
    stop();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('never uses a frame loop for the action animations', () => {
    expect(actionSource).not.toMatch(/requestAnimationFrame/);
    // The overlay's only frame loops are the cursor's two glides (to a target, and home into the notch after a task),
    // each started once and continued while t < 1, so they run only while the cursor moves.
    expect(overlaySource.match(/requestAnimationFrame\(/g)).toHaveLength(4);
    expect(overlaySource.match(/if \(t < 1\) frame = requestAnimationFrame\(step\)/g)).toHaveLength(2);
  });
});

describe("the overlay's cursor", () => {
  it('hints the action on the way and plays it on arrival', () => {
    expect(cursorLook({ action: 'click', kind: 'type' }, false, null)).toEqual({ sprite: 'type-hint', still: 0 });
    expect(cursorLook({ action: 'click', kind: 'type' }, true, null)).toEqual({ sprite: 'type', still: null });
    expect(cursorLook({ action: 'click', kind: 'keys' }, true, null)).toEqual({ sprite: 'keys', still: null });
    expect(cursorLook({ action: 'point', kind: 'scroll-up' }, true, null)).toEqual({ sprite: 'scroll-up', still: null });
  });

  it('reaches, holds and lets go for a drag', () => {
    expect(cursorLook({ action: 'point', kind: 'drag' }, false, null).sprite).toBe('drag-reach');
    expect(cursorLook({ action: 'click', kind: 'drag' }, false, null)).toEqual({ sprite: 'drag-hold', still: 0 });
    expect(cursorLook({ action: 'click', kind: 'drag' }, true, null)).toEqual({ sprite: 'drag-drop', still: null });
  });

  it('falls back to the plain cursor action for an event without a kind', () => {
    expect(cursorLook({ action: 'click' }, true, null)).toEqual({ sprite: 'click', still: null });
    expect(cursorLook({ action: 'point' }, true, null)).toEqual({ sprite: 'hover', still: null });
    expect(cursorLook({ action: 'think' }, true, null)).toEqual({ sprite: null, still: null });
    expect(cursorLook({ action: 'move' }, true, null)).toEqual({ sprite: null, still: null });
  });

  it('shows a step done in place while it waits, and thinks otherwise', () => {
    expect(cursorLook(undefined, false, 'search')).toEqual({ sprite: 'search', still: null });
    expect(cursorLook(undefined, false, 'wait')).toEqual({ sprite: 'wait', still: null });
    expect(cursorLook(undefined, false, 'click')).toEqual({ sprite: null, still: null });
    expect(cursorLook(undefined, false, null)).toEqual({ sprite: null, still: null });
  });

  it("reads a shortcut's keys from its label", () => {
    expect(comboOf('Pressing cmd+s')).toEqual(['cmd', 's']);
    expect(comboOf('Pressing cmd+shift+z')).toEqual(['cmd', 'shift', 'z']);
    expect(comboOf('Typing into "Name"')).toEqual([]);
  });
});

describe('what Flow is doing now, from task events', () => {
  const step = (status: 'running' | 'done' | 'failed', action?: string): AgentTaskEvent => ({ kind: 'step', planId: 'p1', id: 't1', title: 'Searching the web', status, ...(action ? { action: action as never } : {}) });
  it('follows the running step, a failure, and the end', () => {
    const none = { planId: null, kind: null };
    expect(stepActionOf(none, step('running', 'search'))).toEqual({ planId: 'p1', kind: 'search', title: 'Searching the web' });
    expect(stepActionOf({ planId: 'p1', kind: 'search' }, step('done'))).toEqual({ planId: 'p1', kind: null });
    expect(stepActionOf({ planId: 'p1', kind: 'search' }, step('failed'))?.kind).toBe('failed');
    expect(stepActionOf(none, { kind: 'done', planId: 'p1', ok: true, text: 'Done.' })?.kind).toBe('done');
    expect(stepActionOf(none, { kind: 'say', planId: 'p1', text: 'Hi' })).toBeNull();
  });
});

describe('the notch and the companion', () => {
  const working: NotchFeed = { ...emptyFeed, work: { active: true, mode: 'watch', since: 1, planId: 'p1' } };
  const run = (events: FeedEvent[]) => events.reduce(reduce, working);
  const task = (e: AgentTaskEvent): FeedEvent => ({ type: 'task', event: e, at: 2 }) as FeedEvent;

  function card(feed: NotchFeed): string {
    const layout = layoutFor(SAMPLE_NOTCH_SCREEN, { activity: 'working', open: false });
    return renderToStaticMarkup(
      <NotchView
        layout={layout}
        box={{ width: layout.frame.width, height: layout.frame.height }}
        still
        compact={layout}
        panel={layoutFor(SAMPLE_NOTCH_SCREEN, { activity: 'working', open: true })}
        feed={feed}
        activity="working"
        open={false}
        micLevel={() => 0}
        voiceLevel={() => 0}
        hearLevel={() => 0}
        onStop={() => {}}
        onUseNow={() => {}}
        onQuiet={() => {}}
        onSettings={() => {}}
        display="card"
        field={{ mode: 'note', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
      />,
    );
  }

  it("shows the step's icon beside Flow's step line, and drops it when Flow says something else", () => {
    const typing = run([
      { type: 'plan', plan: { id: 'p1', request: 'Fill in the form', summary: '', steps: [], model: 'm', createdAt: '' } } as unknown as FeedEvent,
      task({ kind: 'step', planId: 'p1', id: 't1', title: 'Typing into "Name"', status: 'running', action: 'type' }),
    ]);
    const html = card(typing);
    expect(html).toContain('data-notch-action="type"');
    expect(html).toContain('data-pixel-icon="text-cursor"');
    const said = reduce(typing, task({ kind: 'say', planId: 'p1', text: 'Almost there.' }));
    expect(card(said)).not.toContain('data-notch-action');
  });

  it("puts the same icon in the companion's bubble", () => {
    const html = renderToStaticMarkup(<CompanionMark at={{ x: 0, y: 0 }} bubble="Searching the web" icon={flowActions.search.icon} pointing={false} flying={false} reduced />);
    expect(html).toContain('data-companion-action="act-web-search"');
    expect(renderToStaticMarkup(<CompanionMark at={{ x: 0, y: 0 }} bubble="Hello" pointing={false} flying={false} reduced />)).not.toContain('data-companion-action');
  });
});
