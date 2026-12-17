/*
 * Flow's pointer companion, drawn on the agent overlay (a transparent window
 * over the main display that lets every click through and never takes the
 * keyboard): Flow's ghost mark a little below and to the right of the
 * person's pointer, never under the point that clicks, with a small bubble
 * for Flow's short lines. It flies to a place Flow points at, rests there
 * with a label, and flies back.
 *
 * It shows what the notch shows (src-tauri companion.rs takes the notch
 * page's word), so the two never disagree. The pointer's moves come from the
 * app while it shows; nothing watches the pointer while it is hidden.
 * Movement is transform only.
 */
import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { bridge } from '@/bridge';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { flowActions } from '@ui/icons/flow-actions';
import { useStepAction } from '../flow-action';
import { FadeBox } from '../fade';
import { RichText } from '../rich-text';

/** The mark sits this far right of and below the pointer's tip, in points. */
export const COMPANION_OFFSET = { x: 14, y: 18 } as const;
/** A flight to a place Flow points at, and back. */
export const FLIGHT_MS = 360;
/** How long the mark rests at the place, with its label. */
export const POINT_REST_MS = 1600;
/** How long a line said with `say` stays before it fades. */
export const SAY_MS = 4000;
/** The mark's size. */
const MARK = 22;

export interface Origin {
  /** The overlay window's top-left, in points from the main display's top-left. */
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Where to draw a screen point on this overlay: the point less the overlay's
 * own origin. Everything is in points (AppKit's global space), so a display
 * at another scale needs no conversion; a point on a display this overlay
 * does not cover is not drawn (null).
 */
export function onOverlay(p: { x: number; y: number }, origin: Origin): { x: number; y: number } | null {
  const x = p.x - origin.x;
  const y = p.y - origin.y;
  return x >= 0 && y >= 0 && x <= origin.width && y <= origin.height ? { x, y } : null;
}

/** Where the mark goes: the middle of what Flow points at, or beside the pointer. Kept fully on the overlay. */
export function markAt(pointer: { x: number; y: number } | null, pointing: { x: number; y: number; width: number; height: number } | null, origin: Origin): { x: number; y: number } | null {
  const target = pointing ? onOverlay({ x: pointing.x + pointing.width / 2, y: pointing.y + pointing.height / 2 }, origin) : null;
  if (target) return { x: Math.round(target.x - MARK / 2), y: Math.round(target.y - MARK / 2) };
  const here = pointer ? onOverlay(pointer, origin) : null;
  if (!here) return null;
  return { x: Math.round(Math.min(here.x + COMPANION_OFFSET.x, origin.width - MARK)), y: Math.round(Math.min(here.y + COMPANION_OFFSET.y, origin.height - MARK)) };
}

function overlayOrigin(): Origin {
  return { x: window.screenX, y: window.screenY, width: window.innerWidth, height: window.innerHeight };
}

export function Companion({ hidden, reduced }: { hidden: boolean; reduced: boolean }) {
  const [shown, setShown] = useState(false);
  const [line, setLine] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [pointer, setPointer] = useState<{ x: number; y: number } | null>(null);
  const [pointing, setPointing] = useState<{ x: number; y: number; width: number; height: number; label: string } | null>(null);
  const [flying, setFlying] = useState(false);
  // What Flow is doing in the background (Ghost mode): its action's icon goes in the bubble beside the working line.
  const step = useStepAction();

  useEffect(() => {
    const offs = [
      bridge.on('companion', (v) => {
        setShown(v.shown);
        setLine(v.line ?? null);
        if (!v.shown) {
          setPointing(null);
          setSaid(null);
        }
      }),
      bridge.on('companion-pointer', (p) => setPointer(p)),
      bridge.on('companion-point', (p) => {
        setShown(true);
        setFlying(true);
        setPointing(p);
      }),
      bridge.on('companion-say', ({ text }) => {
        setShown(true);
        setSaid(text);
      }),
    ];
    // A page that has just loaded (or loaded again) starts from what shows now.
    void bridge.ghost
      .companionNow()
      .then((v) => {
        if (v) {
          setShown(v.shown);
          setLine(v.line ?? null);
        }
      })
      .catch(() => undefined);
    return () => offs.forEach((off) => off());
  }, []);

  // A point rests, then the mark flies back to the pointer.
  useEffect(() => {
    if (!pointing) return;
    const back = window.setTimeout(() => setPointing(null), FLIGHT_MS + POINT_REST_MS);
    return () => window.clearTimeout(back);
  }, [pointing]);
  useEffect(() => {
    if (!flying || pointing) return;
    const done = window.setTimeout(() => setFlying(false), FLIGHT_MS);
    return () => window.clearTimeout(done);
  }, [flying, pointing]);
  // A said line fades by itself.
  useEffect(() => {
    if (!said) return;
    const id = window.setTimeout(() => setSaid(null), SAY_MS);
    return () => window.clearTimeout(id);
  }, [said]);

  // Agent-mode fade (Step 4): the mark stays on the overlay at opacity 0 when it is off, where it last was, so
  // its entrance starts on a painted layer; it comes in last, after the ring and the notch, and goes first.
  const at = shown && !hidden ? markAt(pointer, pointing, overlayOrigin()) : null;
  const on = at !== null;
  const bubble = pointing?.label || said || line;
  const icon = bubble && bubble === line && !pointing && !said && step.kind ? flowActions[step.kind].icon : null;
  const last = useRef<{ at: { x: number; y: number }; bubble: string | null; pointing: boolean; icon: IconName | null }>({ at: { x: -64, y: -64 }, bubble: null, pointing: false, icon: null });
  // The first frame back on: the mark jumps to the pointer (it is still see-through) instead of gliding from where it went off.
  const wasOn = useRef(false);
  const jump = on && !wasOn.current;
  useEffect(() => {
    wasOn.current = on;
  }, [on]);
  if (at) last.current = { at, bubble, pointing: Boolean(pointing), icon };
  const shownNow = on ? { at, bubble, pointing: Boolean(pointing), icon } : last.current;
  return (
    <FadeBox part="companion" on={on} reduced={reduced} keep>
      <CompanionMark at={shownNow.at} bubble={shownNow.bubble} icon={shownNow.icon} pointing={shownNow.pointing} flying={flying} reduced={reduced || jump || !on} />
    </FadeBox>
  );
}

/** The mark and its bubble at a place on the overlay (also drawn by the preview route). */
export function CompanionMark({
  at,
  bubble,
  icon = null,
  pointing,
  flying,
  reduced,
  fixed = true,
}: {
  at: { x: number; y: number };
  bubble: string | null;
  /** The icon of what Flow is doing, beside the bubble's line (flow-actions.ts). */
  icon?: IconName | null;
  pointing: boolean;
  flying: boolean;
  reduced: boolean;
  fixed?: boolean;
}) {
  // Following the pointer: a short glide that smooths the moves. A flight: eased, a little longer.
  const transition = reduced ? 'none' : flying ? `transform ${FLIGHT_MS}ms cubic-bezier(0.22, 0.8, 0.24, 1)` : 'transform 90ms linear';
  const style: CSSProperties = { transform: `translate3d(${at.x}px, ${at.y}px, 0)`, transition };
  return (
    <div aria-hidden className={cn('pointer-events-none fixed top-0 left-0', !fixed && '!absolute')} style={style} data-companion={pointing ? 'pointing' : 'beside'}>
      <span className="relative flex items-center justify-center rounded-[6px] border border-white/40 bg-black text-white" style={{ width: MARK, height: MARK }} data-companion-mark>
        <PixelIcon name="mode-ghost" size={16} />
      </span>
      {bubble && (
        <div className={cn('absolute top-0 isolate max-w-[260px] px-2 py-1 text-[13px] leading-5 text-ink')} style={{ left: MARK + 6 }} data-companion-bubble>
          <FrameLayer shadow className="[--frame-fill:var(--paper)]" />
          <p className={cn('w-max max-w-[244px]', icon ? 'flex items-start gap-1.5' : 'line-clamp-2')}>
            {icon && <PixelIcon name={icon} className="mt-0.5 shrink-0 text-moss" data-companion-action={icon} />}
            {icon ? (
              <span className="line-clamp-2 min-w-0">
                <RichText key={bubble} text={bubble} inline reveal />
              </span>
            ) : (
              <RichText key={bubble} text={bubble} inline reveal />
            )}
          </p>
        </div>
      )}
    </div>
  );
}
