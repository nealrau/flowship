import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { FRAME_MS } from '@ui/components/motion';
import { SpeechBubble } from './speech-bubble';
import {
  POPUP_BLOCKS,
  POPUP_CLASS,
  POPUP_RISES,
  POPUP_ENTER_FRAMES,
  POPUP_ENTER_MS,
  POPUP_LEAVE_FRAMES,
  POPUP_LEAVE_MS,
  POPUP_MOTION_CSS,
  POPUP_RISE_PX,
  POPUP_WINDOW_HIDE_MS,
  PopupLayer,
  createPopupMotion,
  nextPopupPhase,
  popupClass,
  popupLengths,
  snapToDevice,
  type PopupPhase,
} from './popup-motion';
import { bubbleOnScreen, nextHeld } from '@/routes/bubble';
import type { BubbleSnapshot } from '@/bridge/types';
import bubbleRs from '../../src-tauri/src/bubble.rs?raw';

const PHASES: PopupPhase[] = ['hidden', 'enter', 'shown', 'leave'];
const ANIMATION_CLASSES = Object.values(POPUP_CLASS);

function textOf(html: string): string {
  return html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim();
}

describe('the popup motion has named, short durations', () => {
  it('enters in at most 180 ms and leaves in at most 120 ms', () => {
    expect(POPUP_ENTER_MS).toBeLessThanOrEqual(180);
    expect(POPUP_LEAVE_MS).toBeLessThanOrEqual(120);
    expect(POPUP_LEAVE_MS).toBeLessThan(POPUP_ENTER_MS);
  });

  it('runs on the interface clock: whole 50 ms frames', () => {
    expect(POPUP_ENTER_MS).toBe(POPUP_ENTER_FRAMES * FRAME_MS);
    expect(POPUP_LEAVE_MS).toBe(POPUP_LEAVE_FRAMES * FRAME_MS);
  });

  it('hides the window no later than 120 ms after the popup starts to leave, and not before the leave has played', () => {
    expect(POPUP_WINDOW_HIDE_MS).toBeLessThanOrEqual(120);
    expect(POPUP_WINDOW_HIDE_MS).toBeGreaterThanOrEqual(POPUP_LEAVE_MS);
  });

  it('matches the delay the app waits before it hides the bubble window', () => {
    const match = /pub const LEAVE_MS: u64 = (\d+);/.exec(bubbleRs);
    expect(match, 'bubble.rs declares LEAVE_MS').not.toBeNull();
    expect(Number(match?.[1])).toBe(POPUP_WINDOW_HIDE_MS);
  });

  it('moves a few whole pixels', () => {
    expect(Number.isInteger(POPUP_RISE_PX)).toBe(true);
    expect(POPUP_RISE_PX).toBeGreaterThan(0);
    expect(POPUP_RISE_PX).toBeLessThanOrEqual(8);
  });
});

describe('the popup phase machine', () => {
  it('shows with the pixel in, then rests', () => {
    expect(nextPopupPhase('hidden', 'show', true)).toBe('enter');
    expect(nextPopupPhase('enter', 'done', true)).toBe('shown');
    expect(nextPopupPhase('enter', 'show', true)).toBe('enter');
    expect(nextPopupPhase('shown', 'show', true)).toBe('shown');
  });

  it('hides with the pixel out, then is gone', () => {
    expect(nextPopupPhase('shown', 'hide', true)).toBe('leave');
    expect(nextPopupPhase('enter', 'hide', true)).toBe('leave');
    expect(nextPopupPhase('leave', 'done', true)).toBe('hidden');
    expect(nextPopupPhase('hidden', 'hide', true)).toBe('hidden');
  });

  it('a new show during a leave cancels the leave and shows the popup at once', () => {
    expect(nextPopupPhase('leave', 'show', true)).toBe('shown');
  });

  it('with reduced motion it appears and disappears at once', () => {
    for (const phase of PHASES) {
      expect(nextPopupPhase(phase, 'show', false)).toBe('shown');
      expect(nextPopupPhase(phase, 'hide', false)).toBe('hidden');
    }
  });

  it('a late "done" never changes a resting phase', () => {
    expect(nextPopupPhase('shown', 'done', true)).toBe('shown');
    expect(nextPopupPhase('hidden', 'done', true)).toBe('hidden');
  });

  it('only enter and leave carry an animation class', () => {
    expect(popupClass('enter')).toBe(POPUP_CLASS.enter);
    expect(popupClass('leave')).toBe(POPUP_CLASS.leave);
    expect(popupClass('shown')).toBeUndefined();
    expect(popupClass('hidden')).toBeUndefined();
  });
});

describe('the popup motion timer', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('rests after the enter time and is gone after the leave time', () => {
    const seen: PopupPhase[] = [];
    const motion = createPopupMotion({ motion: true, onChange: (p) => seen.push(p) });
    motion.show();
    expect(motion.phase).toBe('enter');
    vi.advanceTimersByTime(POPUP_ENTER_MS - 1);
    expect(motion.phase).toBe('enter');
    vi.advanceTimersByTime(1);
    expect(motion.phase).toBe('shown');
    motion.hide();
    expect(motion.phase).toBe('leave');
    vi.advanceTimersByTime(POPUP_LEAVE_MS);
    expect(motion.phase).toBe('hidden');
    expect(seen).toEqual(['enter', 'shown', 'leave', 'hidden']);
    motion.dispose();
  });

  it('a new show during the leave cancels it: the popup shows at once and stays', () => {
    const motion = createPopupMotion({ motion: true });
    motion.show();
    vi.advanceTimersByTime(POPUP_ENTER_MS);
    motion.hide();
    vi.advanceTimersByTime(FRAME_MS);
    expect(motion.phase).toBe('leave');
    motion.show();
    expect(motion.phase).toBe('shown');
    vi.advanceTimersByTime(POPUP_LEAVE_MS * 4);
    expect(motion.phase).toBe('shown');
    motion.dispose();
  });

  it('a hide during the enter leaves from where it is, within the leave time', () => {
    const motion = createPopupMotion({ motion: true });
    motion.show();
    vi.advanceTimersByTime(FRAME_MS);
    motion.hide();
    expect(motion.phase).toBe('leave');
    vi.advanceTimersByTime(POPUP_LEAVE_MS);
    expect(motion.phase).toBe('hidden');
    motion.dispose();
  });

  it('with reduced motion it never animates and starts no timer', () => {
    const seen: PopupPhase[] = [];
    const motion = createPopupMotion({ motion: false, onChange: (p) => seen.push(p) });
    motion.show();
    expect(motion.phase).toBe('shown');
    motion.hide();
    expect(motion.phase).toBe('hidden');
    expect(vi.getTimerCount()).toBe(0);
    expect(seen).toEqual(['shown', 'hidden']);
    motion.dispose();
  });

  it('a machine made again mid-animation finishes that animation on time', () => {
    for (const [initial, after, ms] of [
      ['enter', 'shown', POPUP_ENTER_MS],
      ['leave', 'hidden', POPUP_LEAVE_MS],
    ] as const) {
      const motion = createPopupMotion({ motion: true, initial });
      expect(motion.phase).toBe(initial);
      vi.advanceTimersByTime(ms);
      expect(motion.phase).toBe(after);
      motion.dispose();
    }
    const still = createPopupMotion({ motion: false, initial: 'leave' });
    expect(still.phase).toBe('hidden');
    still.dispose();
  });

  it('turning motion off mid-animation lands on the resting phase at once', () => {
    const motion = createPopupMotion({ motion: true });
    motion.show();
    motion.setMotion(false);
    expect(motion.phase).toBe('shown');
    motion.setMotion(true);
    motion.hide();
    expect(motion.phase).toBe('leave');
    motion.setMotion(false);
    expect(motion.phase).toBe('hidden');
    expect(vi.getTimerCount()).toBe(0);
    motion.dispose();
  });
});

describe('the popup layer', () => {
  const listening: BubbleSnapshot = { state: 'listening', elapsedMs: 0, partial: '' };
  const download: BubbleSnapshot = {
    state: 'error',
    message: 'Sounder is not downloaded yet.',
    action: { kind: 'download', label: 'Download', modelId: 'parakeet-tdt-0.6b-v2' },
  };

  it('renders no animation class at rest or with reduced motion', () => {
    for (const phase of ['shown', 'hidden'] as const) {
      const html = renderToStaticMarkup(
        <PopupLayer phase={phase}>
          <SpeechBubble snapshot={listening} />
        </PopupLayer>,
      );
      for (const name of ANIMATION_CLASSES) expect(html).not.toContain(name);
    }
  });

  it('puts the content in the document, readable and in its resting layout, from the first frame of the enter', () => {
    const html = renderToStaticMarkup(
      <PopupLayer phase="enter">
        <SpeechBubble snapshot={download} />
      </PopupLayer>,
    );
    expect(html).toContain(POPUP_CLASS.enter);
    expect(textOf(html)).toContain('Sounder is not downloaded yet.');
    expect(html).toContain('role="status"');
    expect(html).not.toMatch(/aria-hidden="true"[^>]*class="[^"]*popup-pixel/);
    expect(html).not.toMatch(/display:\s*none|visibility:\s*hidden/);
    // Same markup inside the layer as at rest: nothing is laid out differently while it plays.
    const rest = renderToStaticMarkup(
      <PopupLayer phase="shown">
        <SpeechBubble snapshot={download} />
      </PopupLayer>,
    );
    expect(html.replace(` ${POPUP_CLASS.enter}`, '')).toBe(rest);
  });

  it('takes no clicks and is hidden from assistive tech while it leaves', () => {
    const html = renderToStaticMarkup(
      <PopupLayer phase="leave">
        <SpeechBubble snapshot={download} />
      </PopupLayer>,
    );
    expect(html).toContain(POPUP_CLASS.leave);
    expect(html).toContain('aria-hidden="true"');
    expect(html).toContain('inert');
    expect(html).toContain('pointer-events-none');
  });

  it('renders nothing once hidden', () => {
    const html = renderToStaticMarkup(
      <PopupLayer phase="hidden">
        <SpeechBubble snapshot={listening} />
      </PopupLayer>,
    );
    expect(html).toBe('');
  });
});

describe('the bubble keeps the last words on screen while it leaves', () => {
  const words: BubbleSnapshot = { state: 'inserted', message: 'Inserted' };
  const hidden: BubbleSnapshot = { state: 'hidden' };

  it('shows the last visible snapshot during the leave and nothing after', () => {
    expect(bubbleOnScreen('leave', hidden, words)).toEqual(words);
    expect(bubbleOnScreen('hidden', hidden, words)).toEqual(hidden);
    expect(bubbleOnScreen('shown', words, words)).toEqual(words);
  });

  it('a new snapshot always wins over the held one', () => {
    const listening: BubbleSnapshot = { state: 'listening', elapsedMs: 0 };
    expect(bubbleOnScreen('shown', listening, words)).toEqual(listening);
    expect(bubbleOnScreen('enter', listening, words)).toEqual(listening);
  });

  it('forgets the held words once the popup is gone', () => {
    const copied: BubbleSnapshot = { state: 'copied', message: 'the text that went to the clipboard' };
    let held: BubbleSnapshot = hidden;
    held = nextHeld(held, { snapshot: copied });
    expect(held).toEqual(copied);
    // The hide: the live snapshot is hidden, the held one stays for the leave.
    held = nextHeld(held, { snapshot: hidden });
    held = nextHeld(held, { phase: 'leave' });
    expect(held).toEqual(copied);
    // The leave has ended: nothing of it stays in the page.
    held = nextHeld(held, { phase: 'hidden' });
    expect(held).toEqual(hidden);
    expect(JSON.stringify(held)).not.toContain('clipboard');
  });

  it('a show during the leave keeps the new snapshot', () => {
    let held = nextHeld(hidden, { snapshot: words });
    held = nextHeld(held, { phase: 'leave' });
    const listening: BubbleSnapshot = { state: 'listening', elapsedMs: 0 };
    held = nextHeld(held, { snapshot: listening });
    held = nextHeld(held, { phase: 'shown' });
    expect(held).toEqual(listening);
  });
});

describe('the popup snaps its lengths to whole device pixels', () => {
  const RATIOS = [1, 1.25, 1.5, 1.75, 2, 2.5, 3];

  it('rounds a length to whole device pixels, never under one', () => {
    expect(snapToDevice(2, 1)).toBe(2);
    expect(snapToDevice(2, 2)).toBe(2);
    expect(snapToDevice(2, 1.25)).toBe(2.4); // 2.5 device px rounds to 3
    expect(snapToDevice(6, 1.25)).toBe(6.4); // 7.5 rounds to 8
    expect(snapToDevice(4, 1.25)).toBe(4); // 5 is already whole
    expect(snapToDevice(2, 1.5)).toBe(2);
    expect(snapToDevice(0.2, 1)).toBe(1);
    expect(snapToDevice(4, 0)).toBe(4);
    expect(snapToDevice(4, Number.NaN)).toBe(4);
  });

  it('gives whole device pixels for every block, tile and offset on any common scale', () => {
    for (const dpr of RATIOS) {
      const vars = popupLengths(dpr);
      expect(Object.keys(vars).sort()).toEqual([...POPUP_BLOCKS.map((b) => `--popup-mask-${b}`), ...POPUP_RISES.map((r) => `--popup-rise-${r}`)].sort());
      for (const [name, value] of Object.entries(vars)) {
        const device = Number.parseFloat(value) * dpr;
        expect(Math.abs(device - Math.round(device)), `${name} at ${dpr}`).toBeLessThan(0.01);
        expect(device, `${name} at ${dpr}`).toBeGreaterThanOrEqual(1);
      }
      // A tile is two whole blocks, so the dither cells are even.
      for (const b of POPUP_BLOCKS) expect(Number.parseFloat(vars[`--popup-mask-${b}`] ?? '')).toBeCloseTo(snapToDevice(b, dpr) * 2, 4);
    }
  });

  it('keeps the 100 and 200 percent lengths exactly as drawn', () => {
    for (const dpr of [1, 2]) {
      expect(popupLengths(dpr)).toEqual({ '--popup-mask-8': '16px', '--popup-mask-4': '8px', '--popup-mask-2': '4px', '--popup-rise-6': '6px', '--popup-rise-4': '4px', '--popup-rise-2': '2px' });
    }
  });
});

describe('every popup state looks the same as before once the animation has ended', () => {
  const STATES: { name: string; snapshot: BubbleSnapshot }[] = [
    { name: 'listening', snapshot: { state: 'listening', elapsedMs: 4200, partial: '' } },
    { name: 'hands-free', snapshot: { state: 'handsfree', elapsedMs: 4200, partial: '' } },
    { name: 'working', snapshot: { state: 'processing' } },
    { name: 'the words', snapshot: { state: 'copied', message: 'can we move the sync to four' } },
    { name: 'an error', snapshot: { state: 'error', message: 'Microphone is busy in another app.' } },
    { name: 'not downloaded yet', snapshot: { state: 'error', message: 'Sounder is not downloaded yet.', action: { kind: 'download', label: 'Download', modelId: 'parakeet-tdt-0.6b-v2' } } },
    { name: 'heard request with Stop', snapshot: { state: 'error', message: 'Flow heard: "book the usual table". It starts in a few seconds.', action: { kind: 'stop-heard', label: 'Stop' } } },
    { name: 'the final Inserted', snapshot: { state: 'inserted', message: 'Inserted' } },
  ];
  const WRAPPER = /^<div class="-m-2 flex p-2" style="[^"]*">([\s\S]*)<\/div>$/;

  for (const { name, snapshot } of STATES) {
    it(`${name}: the popup's own markup is unchanged inside the layer`, () => {
      const alone = renderToStaticMarkup(<SpeechBubble snapshot={snapshot} />);
      const layered = renderToStaticMarkup(
        <PopupLayer phase="shown">
          <SpeechBubble snapshot={snapshot} />
        </PopupLayer>,
      );
      const inner = WRAPPER.exec(layered);
      expect(inner, layered.slice(0, 120)).not.toBeNull();
      expect(inner?.[1]).toBe(alone);
      expect(alone.length).toBeGreaterThan(0);
    });
  }

  it('the wrapper adds only its pixel padding, taken back by the same negative margin, and the length variables', () => {
    const layered = renderToStaticMarkup(
      <PopupLayer phase="shown">
        <SpeechBubble snapshot={{ state: 'processing' }} />
      </PopupLayer>,
    );
    const open = /^<div [^>]*>/.exec(layered)?.[0] ?? '';
    expect(open).toContain('class="-m-2 flex p-2"');
    const style = /style="([^"]*)"/.exec(open)?.[1] ?? '';
    for (const declaration of style.split(';').filter(Boolean)) expect(declaration).toMatch(/^--popup-(mask|rise)-\d+:/);
  });
});

describe('the popup stylesheet', () => {
  const css = POPUP_MOTION_CSS;
  const declarations = [...css.matchAll(/@keyframes[^{]+\{((?:[^{}]*\{[^{}]*\})*)[^{}]*\}/g)].flatMap((m) =>
    [...(m[1] ?? '').matchAll(/\{([^{}]*)\}/g)].flatMap((b) =>
      (b[1] ?? '')
        .split(';')
        .map((d) => d.split(':')[0]?.trim())
        .filter((p): p is string => Boolean(p)),
    ),
  );

  it('has a keyframe set for the enter and for the leave', () => {
    expect(css).toContain(`@keyframes ${POPUP_CLASS.enter}`);
    expect(css).toContain(`@keyframes ${POPUP_CLASS.leave}`);
    expect(css).toContain(`.${POPUP_CLASS.enter}{`);
    expect(css).toContain(`.${POPUP_CLASS.leave}{`);
    expect(declarations.length).toBeGreaterThan(0);
  });

  it('animates only transform, opacity, clip-path or mask', () => {
    for (const property of declarations) {
      expect(property, property).toMatch(/^(transform|opacity|clip-path|(-webkit-)?mask(-image|-size|-position|-repeat)?)$/);
    }
  });

  it('is stepped, with the named durations', () => {
    expect(css).toContain('steps(1,jump-end)');
    expect(css).toContain(`${POPUP_ENTER_MS}ms`);
    expect(css).toContain(`${POPUP_LEAVE_MS}ms`);
    expect(css).not.toMatch(/\b(ease|ease-in|ease-out|ease-in-out|linear)\b|cubic-bezier/);
  });

  it('moves only whole pixels: every offset is 0 or a snapped variable over a whole-pixel fallback', () => {
    const moves = [...css.matchAll(/translateY\(((?:var\([^)]*\))|[^)]*)\)/g)].map((m) => m[1] ?? '');
    expect(moves.length).toBeGreaterThan(0);
    for (const move of moves) expect(move).toMatch(/^(0px|var\(--popup-rise-(\d+),\2px\))$/);
    expect(moves).toContain(`var(--popup-rise-${POPUP_RISE_PX},${POPUP_RISE_PX}px)`);
  });

  it('draws even blocks: every mask size is a snapped variable over an even whole-pixel fallback', () => {
    const sizes = [...css.matchAll(/(?<!-webkit-)mask-size:([^;}]*)/g)].map((m) => m[1] ?? '');
    expect(sizes.length).toBeGreaterThan(0);
    for (const size of sizes) {
      const match = /^var\(--popup-mask-(\d+),(\d+)px\) var\(--popup-mask-\1,\2px\)$/.exec(size);
      expect(match, size).not.toBeNull();
      expect(Number(match?.[2])).toBe(Number(match?.[1]) * 2);
    }
  });

  it('uses none of the banned styles', () => {
    expect(css).not.toMatch(/blur|drop-shadow|box-shadow|gradient|glow|filter|cubic-bezier|scale\(|rotate/);
    expect(css).not.toMatch(/\b(width|height|top|left|right|bottom|margin|padding)\s*:/);
  });

  it('pairs every mask with its WebKit prefix', () => {
    const plain = (css.match(/(?<!-webkit-)mask-image:/g) ?? []).length;
    const prefixed = (css.match(/-webkit-mask-image:/g) ?? []).length;
    expect(plain).toBe(prefixed);
  });

  it('has no animation when the system asks for reduced motion or the motion switch is off', () => {
    expect(css).toContain('@media (prefers-reduced-motion: reduce)');
    expect(css).toContain(':root[data-motion="off"]');
  });
});
