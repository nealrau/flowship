import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import {
  ENTER,
  ENTER_TOTAL,
  EXIT,
  EXIT_TOTAL,
  REDUCED_ENTER,
  REDUCED_EXIT,
  STAGGER,
  easeOut,
  entranceOpacity,
  exitOpacity,
  frameReport,
  keyframesOf,
  medianInterval,
  retarget,
  valueAt,
  type FadePart,
  type Tween,
} from './agent-fade';
import { FadeBox, FadeDriver, onFadeStart } from './fade';
import fadeSource from './fade.tsx?raw';
import timingSource from './agent-fade.ts?raw';
import testSource from './fade-test.ts?raw';
import overlaySource from './agent-overlay.tsx?raw';
import companionSource from './notch/companion.tsx?raw';
import viewSource from './notch/notch-view.tsx?raw';
import routeSource from '../routes/notch.tsx?raw';
import previewSource from '../routes/fade-preview.tsx?raw';

const ALL: FadePart[] = ['ring', 'notch', 'companion', 'cursor'];

describe('the Agent-mode entrance', () => {
  it('staggers the ring, then the notch, then the companion', () => {
    const delays = STAGGER.map((p) => ENTER[p].delay);
    expect(STAGGER).toEqual(['ring', 'notch', 'companion']);
    expect(delays).toEqual([...delays].sort((a, b) => a - b));
    expect(new Set(delays).size).toBe(3);
    // Each starts before the one before it is fully in: one movement, not three.
    for (let i = 1; i < STAGGER.length; i++) expect(ENTER[STAGGER[i]!].delay).toBeLessThan(ENTER[STAGGER[i - 1]!].delay + ENTER[STAGGER[i - 1]!].duration);
  });

  it('takes 350 to 500 ms in all, each element 180 to 260 ms', () => {
    expect(ENTER_TOTAL).toBe(420);
    expect(ENTER_TOTAL).toBeGreaterThanOrEqual(350);
    expect(ENTER_TOTAL).toBeLessThanOrEqual(500);
    for (const p of ALL) {
      expect(ENTER[p].duration).toBeGreaterThanOrEqual(180);
      expect(ENTER[p].duration).toBeLessThanOrEqual(260);
    }
  });

  it('gives each element its opacity at sample times', () => {
    const at = (p: FadePart, t: number) => Math.round(entranceOpacity(p, t) * 1000) / 1000;
    expect([at('ring', 0), at('notch', 0), at('companion', 0)]).toEqual([0, 0, 0]);
    // The ring is under way while the others still wait.
    expect(at('ring', 100)).toBeCloseTo(easeOut(100 / 240), 3);
    expect(at('notch', 100)).toBe(0);
    expect(at('companion', 100)).toBe(0);
    expect(at('ring', 210)).toBeGreaterThan(at('notch', 210));
    expect(at('notch', 210)).toBeGreaterThan(at('companion', 210));
    expect(at('companion', 200)).toBe(0);
    expect(at('companion', 310)).toBeCloseTo(easeOut(110 / 220), 3);
    expect([at('ring', 240), at('notch', 320), at('companion', 420)]).toEqual([1, 1, 1]);
    expect([at('ring', ENTER_TOTAL), at('notch', ENTER_TOTAL), at('companion', ENTER_TOTAL)]).toEqual([1, 1, 1]);
  });

  it('only ever rises on the way in and falls on the way out', () => {
    for (const p of ALL) {
      let before = -1;
      for (let t = 0; t <= ENTER_TOTAL + 20; t += 1) {
        const v = entranceOpacity(p, t);
        expect(v).toBeGreaterThanOrEqual(before);
        expect(v).toBeGreaterThanOrEqual(0);
        expect(v).toBeLessThanOrEqual(1);
        before = v;
      }
      before = 2;
      for (let t = 0; t <= EXIT_TOTAL + 20; t += 1) {
        const v = exitOpacity(p, t);
        expect(v).toBeLessThanOrEqual(before);
        before = v;
      }
    }
  });

  it('leaves quicker, the other way round', () => {
    expect(EXIT_TOTAL).toBe(220);
    expect(EXIT_TOTAL).toBeLessThan(ENTER_TOTAL);
    expect(EXIT.companion.delay).toBeLessThan(EXIT.notch.delay);
    expect(EXIT.notch.delay).toBeLessThan(EXIT.ring.delay);
    for (const p of ALL) expect(EXIT[p].duration).toBeLessThan(ENTER[p].duration);
    expect(exitOpacity('companion', 150)).toBe(0);
    expect(exitOpacity('ring', 59)).toBe(1);
  });
});

/** Samples one element through a list of toggles: [time, on]. */
function sample(part: FadePart, toggles: [number, boolean][], until: number, reduced = false): number[] {
  let tween: Tween | null = null;
  let next = 0;
  const out: number[] = [];
  for (let t = 0; t <= until; t++) {
    while (next < toggles.length && toggles[next]![0] === t) {
      tween = retarget(tween, t, toggles[next]![1], part, reduced);
      next++;
    }
    out.push(tween ? valueAt(tween, t) : 0);
  }
  return out;
}

const steepest = (values: number[]) => Math.max(...values.slice(1).map((v, i) => Math.abs(v - values[i]!)));

describe('interrupting the fade', () => {
  it('reverses from the opacity on screen when Agent mode ends mid-entrance', () => {
    const v = sample('ring', [[0, true], [100, false]], 400);
    const atTurn = v[100]!;
    expect(atTurn).toBeGreaterThan(0.3);
    expect(atTurn).toBeLessThan(1);
    // No jump at the turn: the next millisecond is next to it, and it starts down at once (no stagger wait).
    expect(Math.abs(v[101]! - atTurn)).toBeLessThan(0.03);
    expect(v[102]!).toBeLessThan(atTurn);
    // Scaled to the distance left: gone within the exit's own duration.
    expect(v[100 + EXIT.ring.duration]!).toBe(0);
  });

  it('continues from there when Agent mode starts again mid-exit', () => {
    const v = sample('notch', [[0, true], [400, false], [480, true]], 900);
    expect(v[400]).toBe(1);
    const atTurn = v[480]!;
    expect(atTurn).toBeGreaterThan(0);
    expect(atTurn).toBeLessThan(1);
    expect(Math.abs(v[481]! - atTurn)).toBeLessThan(0.03);
    expect(v[482]!).toBeGreaterThan(atTurn);
    expect(v[900]).toBe(1);
  });

  it('leaves an element that is still waiting for its turn where it is', () => {
    // Agent mode starts and ends before the companion's turn: it never shows, no flash.
    const v = sample('companion', [[0, true], [120, false]], 600);
    expect(Math.max(...v)).toBe(0);
    // And the other way: off and on again while the ring still waits to leave.
    const back = sample('ring', [[0, true], [300, false], [330, true]], 700);
    expect(Math.min(...back.slice(240))).toBe(1);
  });

  it('never flashes or stacks under quick repeated toggles', () => {
    for (const part of ALL) {
      const toggles: [number, boolean][] = [];
      let on = false;
      // A toggle every 7 to 61 ms, 60 times.
      for (let t = 0, k = 0; k < 60; k++) {
        t += 7 + ((k * 37) % 55);
        on = !on;
        toggles.push([t, on]);
      }
      const end = toggles[toggles.length - 1]![0] + 600;
      const v = sample(part, toggles, end);
      // The fastest a fade may move is the ease-out's start over the shortest duration: anything faster is a jump.
      const shortest = Math.min(ENTER[part].duration, EXIT[part].duration);
      expect(steepest(v)).toBeLessThanOrEqual(3 / shortest + 1e-9);
      expect(Math.min(...v)).toBeGreaterThanOrEqual(0);
      expect(Math.max(...v)).toBeLessThanOrEqual(1);
      expect(v[v.length - 1]).toBe(on ? 1 : 0);
    }
  });
});

describe('Reduce Motion', () => {
  it('is a short plain cross-fade, every element at once, no stagger', () => {
    for (const p of ALL) {
      expect(entranceOpacity(p, 0, true)).toBe(0);
      expect(entranceOpacity(p, 60, true)).toBeCloseTo(0.5, 5);
      expect(entranceOpacity(p, REDUCED_ENTER.duration, true)).toBe(1);
      expect(exitOpacity(p, 50, true)).toBeCloseTo(0.5, 5);
      expect(exitOpacity(p, REDUCED_EXIT.duration, true)).toBe(0);
    }
    expect(REDUCED_ENTER.delay).toBe(0);
    expect(REDUCED_EXIT.delay).toBe(0);
    expect(REDUCED_ENTER.duration).toBeLessThan(ENTER_TOTAL);
  });

  it('moves nothing: the fade is opacity only, in both kinds', () => {
    for (const source of [fadeSource, timingSource]) {
      const code = source.replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, '');
      expect(code).not.toMatch(/transform|translate|scale\(/);
    }
  });
});

describe('the compositor plays the same curve', () => {
  it('samples keyframes from the tween, the wait included', () => {
    const t: Tween = { from: 0, to: 1, start: 0, delay: 100, duration: 220, linear: false };
    const frames = keyframesOf(t);
    expect(frames[0]).toEqual({ offset: 0, opacity: 0 });
    expect(frames[1]).toEqual({ offset: 100 / 320, opacity: 0 });
    expect(frames[frames.length - 1]).toEqual({ offset: 1, opacity: 1 });
    for (const f of frames) expect(f.opacity).toBeCloseTo(valueAt(t, f.offset * 320), 3);
    for (let i = 1; i < frames.length; i++) expect(frames[i]!.offset).toBeGreaterThan(frames[i - 1]!.offset);
  });

  it('plays a tween on the element on its own clock, and starts again from the screen when turned', () => {
    const played: { frames: { opacity: number }[]; options: KeyframeAnimationOptions; anim: { startTime: number | null; cancelled: boolean } }[] = [];
    const el = {
      style: { opacity: '' },
      animate(frames: { opacity: number }[], options: KeyframeAnimationOptions) {
        const anim = { startTime: null as number | null, cancelled: false, onfinish: null as null | (() => void), cancel() { anim.cancelled = true; } };
        played.push({ frames, options, anim });
        return anim;
      },
    };
    const heard: boolean[] = [];
    const off = onFadeStart(({ on }) => heard.push(on));
    const d = new FadeDriver('notch');
    d.attach(el as unknown as HTMLElement);
    expect(d.set(false, false, 0)).toBe(false);
    expect(el.style.opacity).toBe('0');
    expect(d.set(true, false, 1000)).toBe(true);
    expect(el.style.opacity).toBe('1');
    expect(played[0]!.anim.startTime).toBe(1000);
    expect(played[0]!.options).toMatchObject({ duration: ENTER.notch.delay + ENTER.notch.duration, easing: 'linear', fill: 'none' });
    // Turned mid-fade: the old animation is cancelled, the new one starts where the screen is.
    const mid = d.value(1000 + ENTER.notch.delay + 110);
    expect(d.set(false, false, 1000 + ENTER.notch.delay + 110)).toBe(true);
    expect(played[0]!.anim.cancelled).toBe(true);
    expect(played[1]!.frames[0]!.opacity).toBeCloseTo(mid, 3);
    expect(el.style.opacity).toBe('0');
    expect(heard).toEqual([true, false]);
    off();
  });
});

describe('Agent mode does not wait on the animation', () => {
  it('puts the content on the page in the same render it turns on', () => {
    const html = renderToStaticMarkup(
      <FadeBox part="notch" on reduced={false}>
        <span data-x>Listening</span>
      </FadeBox>,
    );
    expect(html).toContain('data-fade-on="true"');
    expect(html).toContain('Listening');
  });

  it('has no timer, promise or wait in the fade, and the fade gates nothing', () => {
    for (const source of [fadeSource, timingSource]) {
      const code = source.replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, '');
      expect(code).not.toMatch(/setTimeout|setInterval|await |new Promise|\.then\(/);
    }
    // What the notch shows, and what it tells the companion, come from the feed, never from the fade.
    const companionEffect = routeSource.split('const companion = companionOf(')[1]!.split('useEffect(')[0]!;
    expect(companionEffect).not.toMatch(/fade/i);
    expect(routeSource).not.toMatch(/useFade\(|FadeBox/);
  });

  it('measures frames only in the test', () => {
    expect(testSource).toContain('if (state.active) measure(');
  });
});

describe('the real overlay and the preview share the timing', () => {
  it('fades the ring, the cursor, the companion and the notch content with the shared driver', () => {
    expect(overlaySource).toContain("useFade('ring', ringOn, reduced)");
    expect(overlaySource).toContain('<FadeBox part="cursor"');
    expect(companionSource).toContain('<FadeBox part="companion"');
    expect(viewSource).toContain("useFade('notch', shown,");
    // The old fixed transition on the wings is gone.
    expect(viewSource).not.toContain('opacity ${shown ? 180 : 90}ms');
    expect(previewSource).toContain('entranceOpacity(');
    expect(previewSource).not.toMatch(/easeOut\s*=|function easeOut/);
  });
});

describe('frame timing', () => {
  it('counts a frame longer than 1.5 intervals as dropped', () => {
    const stamps = [0, 16.7, 33.4, 50.1, 83.5, 100.2];
    const r = frameReport(stamps, 16.7);
    expect(r.frames).toBe(5);
    expect(r.worstMs).toBe(33.4);
    expect(r.dropped).toBe(1);
    expect(r.durationMs).toBe(100.2);
    expect(medianInterval([0, 8.3, 16.7, 25, 33.3])).toBeCloseTo(8.3, 1);
    expect(frameReport([0, 8.3, 16.6, 24.9], 8.3).dropped).toBe(0);
  });
});
