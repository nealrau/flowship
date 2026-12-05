/*
 * The dictation popup's pixel in and pixel out.
 *
 * Enter (150 ms, three 50 ms frames): the popup rises 6, 4, 2, then 0 px into
 * its resting place while a block mask resolves it, coarse to fine: one block
 * in four at 8 px, one in two at 4 px, three in four at 2 px, then solid.
 * Leave (100 ms, two frames): one in two at 4 px, one in four at 8 px, while it
 * sinks 2 then 4 px; then it is gone and the app hides the window
 * (bubble.rs LEAVE_MS, 120 ms after the leave starts).
 *
 * Decoration only. The popup is mounted, live and laid out at its resting size
 * from its first frame; only transform, opacity and mask change, on the
 * popup's own layer, so nothing is laid out again and nothing waits for it.
 * The window itself never moves or resizes: only the content inside it.
 *
 * Reduced motion has one switch: useMotionAllowed() (the system setting, and
 * <html data-motion="off"> that the device profile sets, docs/design/motion.md
 * C5). Without motion there are no animation classes: it appears and
 * disappears at once.
 */
import { useInsertionEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { FRAME_MS, useMotionAllowed } from '@ui/components/motion';
import { DITHER_25, DITHER_50, DITHER_75 } from '@ui/components/pixel';
import { cn } from '@ui/lib/utils';

/** Frames of the enter: 25 percent at 8 px blocks, 50 at 4 px, 75 at 2 px. */
export const POPUP_ENTER_FRAMES = 3;
/** Frames of the leave: 50 percent at 4 px blocks, 25 at 8 px. */
export const POPUP_LEAVE_FRAMES = 2;
/** The enter: at most 180 ms. */
export const POPUP_ENTER_MS = POPUP_ENTER_FRAMES * FRAME_MS;
/** The leave: at most 120 ms. */
export const POPUP_LEAVE_MS = POPUP_LEAVE_FRAMES * FRAME_MS;
/**
 * When the app hides the window after the popup starts to leave (`LEAVE_MS` in
 * bubble.rs): after the last leave frame has painted, never later than 120 ms.
 */
export const POPUP_WINDOW_HIDE_MS = 120;
/** How far below its resting place the popup starts, in whole CSS pixels. */
export const POPUP_RISE_PX = 6;

export type PopupPhase = 'hidden' | 'enter' | 'shown' | 'leave';
export type PopupEvent = 'show' | 'hide' | 'done';

/** The only two animation classes. Resting and hidden phases carry none. */
export const POPUP_CLASS = { enter: 'popup-pixel-in', leave: 'popup-pixel-out' } as const;

export function popupClass(phase: PopupPhase): string | undefined {
  if (phase === 'enter') return POPUP_CLASS.enter;
  if (phase === 'leave') return POPUP_CLASS.leave;
  return undefined;
}

/**
 * The phase machine. `motion` false: show and hide land on the resting phase
 * at once. A show during a leave cancels the leave and shows the popup whole.
 */
export function nextPopupPhase(phase: PopupPhase, event: PopupEvent, motion: boolean): PopupPhase {
  if (event === 'show') {
    if (!motion) return 'shown';
    return phase === 'hidden' ? 'enter' : phase === 'enter' ? 'enter' : 'shown';
  }
  if (event === 'hide') {
    if (!motion) return 'hidden';
    return phase === 'hidden' ? 'hidden' : 'leave';
  }
  if (phase === 'enter') return 'shown';
  if (phase === 'leave') return 'hidden';
  return phase;
}

export interface PopupMotion {
  readonly phase: PopupPhase;
  show(): void;
  hide(): void;
  /** Motion allowed or not; turning it off lands an animation on its resting phase at once. */
  setMotion(motion: boolean): void;
  dispose(): void;
}

/** The phase machine with its one timer: enter rests after POPUP_ENTER_MS, leave is gone after POPUP_LEAVE_MS. */
export function createPopupMotion({ motion, initial = 'hidden', onChange }: { motion: boolean; initial?: PopupPhase; onChange?: (phase: PopupPhase) => void }): PopupMotion {
  let phase: PopupPhase = initial;
  let allowed = motion;
  let timer: ReturnType<typeof setTimeout> | null = null;

  const clear = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };
  /** Starts the one timer when the phase is an animation. */
  const arm = () => {
    if (phase !== 'enter' && phase !== 'leave') return;
    timer = setTimeout(
      () => {
        timer = null;
        set(nextPopupPhase(phase, 'done', allowed));
      },
      phase === 'enter' ? POPUP_ENTER_MS : POPUP_LEAVE_MS,
    );
  };
  const set = (next: PopupPhase) => {
    if (next === phase) return;
    clear();
    phase = next;
    onChange?.(phase);
    arm();
  };
  if (!allowed && (phase === 'enter' || phase === 'leave')) {
    phase = nextPopupPhase(phase, 'done', false);
    onChange?.(phase);
  }
  arm();

  return {
    get phase() {
      return phase;
    },
    show: () => set(nextPopupPhase(phase, 'show', allowed)),
    hide: () => set(nextPopupPhase(phase, 'hide', allowed)),
    setMotion(next: boolean) {
      allowed = next;
      if (!allowed && (phase === 'enter' || phase === 'leave')) set(nextPopupPhase(phase, 'done', false));
    },
    dispose: clear,
  };
}

/**
 * The popup's phase for `visible`. Mount it where the popup is mounted; the
 * first render already has the right phase, so the first frame is never empty.
 * `reduced` can only turn motion off (the gallery's reduced-motion specimen);
 * otherwise useMotionAllowed() decides.
 */
export function usePopupMotion(visible: boolean, { reduced = false }: { reduced?: boolean } = {}): PopupPhase {
  const allowed = useMotionAllowed() && !reduced;
  const [phase, setPhase] = useState<PopupPhase>(() => (visible ? (allowed ? 'enter' : 'shown') : 'hidden'));
  const machine = useRef<PopupMotion | null>(null);
  // What a machine made again (a remount in development) starts from.
  const latest = useRef({ allowed, phase });
  latest.current = { allowed, phase };

  // Layout effects, in this order, so a show or a hide lands before the next
  // paint: the first frame of a new popup already carries its phase.
  useLayoutEffect(() => {
    const m = createPopupMotion({ motion: latest.current.allowed, initial: latest.current.phase, onChange: setPhase });
    machine.current = m;
    return () => {
      m.dispose();
      machine.current = null;
    };
  }, []);

  useLayoutEffect(() => {
    machine.current?.setMotion(allowed);
  }, [allowed]);

  useLayoutEffect(() => {
    if (visible) machine.current?.show();
    else machine.current?.hide();
  }, [visible]);

  return phase;
}

/** Block sizes of the reveal, coarse to fine, in CSS px. */
export const POPUP_BLOCKS = [8, 4, 2] as const;
/** Offsets of the rise and the sink, in CSS px. */
export const POPUP_RISES = [POPUP_RISE_PX, 4, 2] as const;

/**
 * A length in CSS px snapped to whole device pixels (never under one), so
 * blocks and steps stay even at 125 or 150 percent scaling. At 100 and 200
 * percent every length here is already whole and stays as it is.
 */
export function snapToDevice(css: number, dpr: number): number {
  const ratio = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  const device = Math.max(1, Math.round(css * ratio));
  return Number((device / ratio).toFixed(4));
}

/**
 * The CSS variables the keyframes read, for this device pixel ratio: the mask
 * size for each block size (a tile is two blocks, so a whole number of device
 * pixels too) and each offset.
 */
export function popupLengths(dpr: number): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const b of POPUP_BLOCKS) vars[`--popup-mask-${b}`] = `${Number((snapToDevice(b, dpr) * 2).toFixed(4))}px`;
  for (const r of POPUP_RISES) vars[`--popup-rise-${r}`] = `${snapToDevice(r, dpr)}px`;
  return vars;
}

const blocks = (px: (typeof POPUP_BLOCKS)[number]) => {
  const size = `var(--popup-mask-${px},${px * 2}px)`;
  return `-webkit-mask-size:${size} ${size};mask-size:${size} ${size}`;
};
const dither = (image: string) => `-webkit-mask-image:${image};mask-image:${image}`;
const rise = (px: (typeof POPUP_RISES)[number] | 0) => `transform:translateY(${px === 0 ? '0px' : `var(--popup-rise-${px},${px}px)`})`;

/**
 * The stylesheet. Each keyframe holds for one frame (steps(1,jump-end)), which
 * also keeps WebKit from cross-fading the masks. The dither tiles are 2 by 2,
 * so a mask size of 2n px draws blocks of n px aligned to the popup's edge.
 * The lengths are CSS variables set on the layer (`popupLengths`), snapped to
 * whole device pixels, with the 100 percent values as the fallback.
 */
export const POPUP_MOTION_CSS = [
  `@keyframes ${POPUP_CLASS.enter}{` +
    `0%{${rise(POPUP_RISE_PX)};${dither(DITHER_25)};${blocks(8)}}` +
    `33.333%{${rise(4)};${dither(DITHER_50)};${blocks(4)}}` +
    `66.667%{${rise(2)};${dither(DITHER_75)};${blocks(2)}}` +
    `100%{${rise(0)};-webkit-mask-image:none;mask-image:none}}`,
  `@keyframes ${POPUP_CLASS.leave}{` +
    `0%{${rise(2)};${dither(DITHER_50)};${blocks(4)}}` +
    `50%{${rise(4)};${dither(DITHER_25)};${blocks(8)}}` +
    `100%{${rise(4)};opacity:0;-webkit-mask-image:none;mask-image:none}}`,
  `.${POPUP_CLASS.enter}{animation:${POPUP_CLASS.enter} ${POPUP_ENTER_MS}ms steps(1,jump-end) both}`,
  `.${POPUP_CLASS.leave}{animation:${POPUP_CLASS.leave} ${POPUP_LEAVE_MS}ms steps(1,jump-end) forwards}`,
  `@media (prefers-reduced-motion: reduce){.${POPUP_CLASS.enter},.${POPUP_CLASS.leave}{animation:none}}`,
  `:root[data-motion="off"] .${POPUP_CLASS.enter},:root[data-motion="off"] .${POPUP_CLASS.leave}{animation:none}`,
].join('\n');

/** Adds the stylesheet to <head>, once. */
export function ensurePopupMotionStyles(): void {
  if (typeof document === 'undefined') return;
  let el = document.getElementById('flowship-popup-motion');
  if (!el) {
    el = document.createElement('style');
    el.id = 'flowship-popup-motion';
    document.head.append(el);
  }
  if (el.textContent !== POPUP_MOTION_CSS) el.textContent = POPUP_MOTION_CSS;
}

/**
 * The popup's own layer. The padding (taken back by the negative margin, so
 * the layout is the same as without it) lets the mask cover the bubble's tail
 * and its hard shadow, which sit just outside its box; 8 px keeps the blocks
 * aligned with the bubble's edge.
 */
export function PopupLayer({ phase, children }: { phase: PopupPhase; children: ReactNode }) {
  useInsertionEffect(ensurePopupMotionStyles, []);
  // The device pixel ratio, read once when the popup mounts.
  const [lengths] = useState(() => popupLengths(typeof window === 'undefined' ? 1 : window.devicePixelRatio));
  if (phase === 'hidden') return null;
  const leaving = phase === 'leave';
  return (
    <div
      className={cn('-m-2 flex p-2', leaving && 'pointer-events-none', popupClass(phase))}
      aria-hidden={leaving || undefined}
      inert={leaving || undefined}
      style={lengths as CSSProperties}
    >
      {children}
    </div>
  );
}
