/*
 * The Agent-mode fade on the page (Step 4): drives one element's opacity from
 * the shared timing (agent-fade.ts) with the Web Animations API, which the
 * page hands to the compositor. Only opacity changes, on a layer that is
 * already laid out and painted: nothing here lays out, resizes, shows or
 * hides a window, or waits on a timer. The element stays on the page while
 * it fades out (its last content held), and `keep` leaves it on the page at
 * opacity 0 after, so the next entrance starts on a painted layer.
 *
 * The fade test (`flowship --fade-test N`, fade-test.ts) hears every fade that
 * starts here and times its frames.
 */
import { useCallback, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { endOf, keyframesOf, retarget, settled, valueAt, type FadePart, type Tween } from './agent-fade';

type FadeStart = (fade: { part: FadePart; on: boolean; end: number }) => void;
const starts = new Set<FadeStart>();

/** Hears every fade that starts on this page (the fade test). */
export function onFadeStart(listener: FadeStart): () => void {
  starts.add(listener);
  return () => starts.delete(listener);
}

/** One element's fade: its tween, and the animation playing it. */
export class FadeDriver {
  tween: Tween | null = null;
  private el: HTMLElement | null = null;
  private anim: Animation | null = null;
  /** The fade ended (or was replaced by none): the element is at rest. */
  onIdle: () => void = () => {};

  constructor(readonly part: FadePart) {}

  /** The element the opacity goes on. A new element picks up the fade where it is. */
  attach(el: HTMLElement | null): void {
    if (el === this.el) return;
    this.anim?.cancel();
    this.anim = null;
    this.el = el;
    if (el && this.tween) this.play(performance.now());
  }

  /** Turns the element on or off now. True while it moves. */
  set(on: boolean, reduced: boolean, now = performance.now()): boolean {
    const next = retarget(this.tween, now, on, this.part, reduced);
    this.tween = next;
    const playing = this.play(now);
    if (!settled(next, now)) starts.forEach((l) => l({ part: this.part, on, end: endOf(next) }));
    return playing;
  }

  /** The opacity on screen now. */
  value(now = performance.now()): number {
    return this.tween ? valueAt(this.tween, now) : 0;
  }

  /** Plays the tween on the element. True when an animation runs (false: at rest, or no element yet). */
  private play(now: number): boolean {
    const el = this.el;
    const t = this.tween;
    this.anim?.cancel();
    this.anim = null;
    if (!el || !t) return false;
    // The end state stays in the element's own style; the animation only runs on top of it.
    el.style.opacity = String(t.to);
    // Where the page has no Web Animations (tests), it is at the end state at once.
    if (settled(t, now) || typeof el.animate !== 'function') return false;
    const anim = el.animate(keyframesOf(t), { duration: t.delay + t.duration, easing: 'linear', fill: 'none' });
    // On the tween's own clock: the document timeline and performance.now share an origin.
    anim.startTime = t.start;
    anim.onfinish = () => {
      if (this.anim !== anim) return;
      this.anim = null;
      this.onIdle();
    };
    this.anim = anim;
    return true;
  }

  dispose(): void {
    this.anim?.cancel();
    this.anim = null;
  }
}

export interface Fade {
  /** Put on the element whose opacity fades. */
  ref: (el: HTMLElement | null) => void;
  /** On, or still fading out. */
  present: boolean;
  /** On and fully in: the entrance is over. */
  entered: boolean;
}

/**
 * Fades an element in while `on` and out after. The change applies in the
 * same commit it is seen (a layout effect), so the fade never waits on the
 * page and nothing waits on the fade.
 */
export function useFade(part: FadePart, on: boolean, reduced: boolean): Fade {
  const driver = useRef<FadeDriver | null>(null);
  if (!driver.current) driver.current = new FadeDriver(part);
  const [moving, setMoving] = useState(false);
  driver.current.onIdle = () => setMoving(false);
  useLayoutEffect(() => {
    setMoving(driver.current!.set(on, reduced));
  }, [on, reduced]);
  useLayoutEffect(() => () => driver.current?.dispose(), []);
  const ref = useCallback((el: HTMLElement | null) => driver.current?.attach(el), []);
  return { ref, present: on || moving, entered: on && !moving };
}

/**
 * A box that fades with `part`. Its children are held while it fades out, so
 * what was on screen goes with it. `keep`: it stays on the page at opacity 0
 * when off, painted and ready.
 */
export function FadeBox({ part, on, reduced, keep = false, className, style, children, onEntered }: { part: FadePart; on: boolean; reduced: boolean; keep?: boolean; className?: string; style?: CSSProperties; children: ReactNode; onEntered?: (entered: boolean) => void }) {
  const fade = useFade(part, on, reduced);
  const held = useRef<ReactNode>(children);
  if (on) held.current = children;
  const entered = fade.entered;
  useLayoutEffect(() => onEntered?.(entered), [entered, onEntered]);
  if (!fade.present && !keep) return null;
  return (
    <div ref={fade.ref} aria-hidden={!on || undefined} className={className} style={{ ...style, willChange: 'opacity' }} data-fade={part} data-fade-on={on ? 'true' : 'false'}>
      {on ? children : held.current}
    </div>
  );
}
