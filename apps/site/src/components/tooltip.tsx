/*
 * Tooltip for icon-only controls (docs/design/motion.md, recipe 11).
 *
 * Shows after 400 ms of hover, at once if another tooltip closed less than
 * 800 ms ago, and at once on keyboard focus. Hoverable: it stays while the
 * pointer moves onto it and hides 100 ms after the pointer leaves both. Hides
 * at once on Esc, blur, press, or scroll. A stepped frame with a three-step
 * notch, 8 px from the target, above it unless that would run under the
 * sticky navigation. Appears through one frame of 50 percent dither (none
 * without motion). role="tooltip", referenced by the target's
 * aria-describedby. Rendered in a portal so a window frame's clip-path can
 * never cut it off.
 *
 * Two opt-ins for markers that sit inside another control (the mode tabs'
 * where-it-runs markers): `showOnHostFocus` opens it when the control around
 * it takes keyboard focus, and `tap` lets a touch or pen press toggle it,
 * since touch has no hover; a press anywhere else closes it.
 */
import { cloneElement, useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactElement } from 'react';
import { createPortal } from 'react-dom';
import { motionAllowed } from '@site/lib/motion';
import { cn } from '@ui/lib/utils';

let lastClosedAt = -Infinity;

/** o = ink outline, f = paper-raised fill: the notch, pointing down. */
const NOTCH = ['offfffo', '.offfo.', '..ofo..', '...o...'];

function Notch({ flip }: { flip: boolean }) {
  const rows = flip ? [...NOTCH].reverse() : NOTCH;
  return (
    <svg width={7} height={4} viewBox="0 0 7 4" shapeRendering="crispEdges" aria-hidden="true" className="block">
      {rows.flatMap((row, y) =>
        [...row].map((c, x) =>
          c === '.' ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={c === 'o' ? 'var(--ink)' : 'var(--paper-raised)'} />,
        ),
      )}
    </svg>
  );
}

interface Place {
  left: number;
  top: number;
  below: boolean;
  notch: number;
}

export function Tooltip({
  label,
  children,
  className,
  style,
  tap = false,
  showOnHostFocus = false,
}: {
  label: string;
  children: ReactElement<{ 'aria-describedby'?: string }>;
  className?: string;
  style?: CSSProperties;
  /** A touch or pen press toggles the tooltip instead of only hiding it. */
  tap?: boolean;
  /** Also show while the focusable element around the trigger has keyboard focus. */
  showOnHostFocus?: boolean;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState<Place | null>(null);
  const wrap = useRef<HTMLSpanElement>(null);
  const tip = useRef<HTMLSpanElement>(null);
  const timers = useRef<{ show?: number; hide?: number }>({});

  const clear = () => {
    window.clearTimeout(timers.current.show);
    window.clearTimeout(timers.current.hide);
  };
  const show = (now = false) => {
    clear();
    if (now || performance.now() - lastClosedAt < 800) setOpen(true);
    else timers.current.show = window.setTimeout(() => setOpen(true), 400);
  };
  const hide = (now = false) => {
    clear();
    const close = () =>
      setOpen((o) => {
        if (o) lastClosedAt = performance.now();
        return false;
      });
    if (now) close();
    else timers.current.hide = window.setTimeout(close, 100);
  };

  useEffect(() => clear, []);

  // The control around the trigger: keyboard focus on it shows the tooltip, leaving it hides it.
  useEffect(() => {
    if (!showOnHostFocus) return;
    const host = wrap.current?.parentElement?.closest<HTMLElement>('button, a[href], [tabindex]');
    if (!host) return;
    const onFocus = () => {
      if (host.matches(':focus-visible')) show(true);
    };
    const onBlur = () => hide(true);
    host.addEventListener('focus', onFocus);
    host.addEventListener('blur', onBlur);
    return () => {
      host.removeEventListener('focus', onFocus);
      host.removeEventListener('blur', onBlur);
    };
    // show and hide only read refs and setters
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [showOnHostFocus]);

  // Opened by a tap: a press anywhere else closes it.
  useEffect(() => {
    if (!open || !tap) return;
    const onDown = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!wrap.current?.contains(t) && !tip.current?.contains(t)) hide(true);
    };
    document.addEventListener('pointerdown', onDown, true);
    return () => document.removeEventListener('pointerdown', onDown, true);
    // hide only reads refs and setters
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, tap]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') hide(true);
    };
    const onScroll = () => hide(true);
    document.addEventListener('keydown', onKey);
    window.addEventListener('scroll', onScroll, { passive: true, capture: true });
    return () => {
      document.removeEventListener('keydown', onKey);
      window.removeEventListener('scroll', onScroll, { capture: true });
    };
    // hide only reads refs and setters
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // Whole-pixel placement, measured before paint.
  useLayoutEffect(() => {
    if (!open) {
      setPlace(null);
      return;
    }
    const w = wrap.current;
    const t = tip.current;
    if (!w || !t) return;
    const r = w.getBoundingClientRect();
    const tw = t.offsetWidth;
    const th = t.offsetHeight;
    const center = r.left + r.width / 2;
    const left = Math.round(Math.min(Math.max(8, center - tw / 2), window.innerWidth - 8 - tw));
    const below = r.top - th - 8 < 72;
    const top = Math.round(below ? r.bottom + 8 : r.top - th - 8);
    setPlace({ left, top, below, notch: Math.round(Math.min(Math.max(4, center - left - 3), tw - 11)) });
  }, [open]);

  const child = cloneElement(children, { 'aria-describedby': id });
  const animate = open && place && motionAllowed();

  return (
    <span
      ref={wrap}
      className={cn('inline-flex', className)}
      style={style}
      onPointerEnter={(e) => e.pointerType === 'mouse' && show()}
      onPointerLeave={(e) => e.pointerType === 'mouse' && hide()}
      onPointerDown={(e) => {
        if (tap && e.pointerType !== 'mouse') {
          if (open) hide(true);
          else show(true);
        } else hide(true);
      }}
      onFocus={(e) => {
        if ((e.target as HTMLElement).matches(':focus-visible')) show(true);
      }}
      onBlur={() => hide(true)}
    >
      {child}
      {createPortal(
        <span
          ref={tip}
          role="tooltip"
          id={id}
          hidden={!open}
          onPointerEnter={() => clear()}
          onPointerLeave={() => hide()}
          className={cn('fixed z-[100]', animate && 'site-tip-in')}
          style={place ? { left: place.left, top: place.top } : { left: 0, top: 0, visibility: 'hidden' }}
        >
          <span className="px-frame label-px block whitespace-nowrap px-2 py-1 text-ink">{label}</span>
          {place && (
            <span className="absolute" style={{ left: place.notch, [place.below ? 'top' : 'bottom']: -3 }}>
              <Notch flip={place.below} />
            </span>
          )}
        </span>,
        document.body,
      )}
    </span>
  );
}
