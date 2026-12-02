/*
 * Tooltip: a short label for icon-only controls and truncated text. Never for
 * essential instructions.
 *
 * New for FlowShip (docs/design/motion.md, recipe 11; vega.io has no custom
 * tooltips). Shows after 400 ms of hover, or at once when another tooltip
 * closed less than 800 ms ago or the target gets keyboard focus. Hoverable: it
 * stays while the pointer moves onto it and hides 100 ms after the pointer
 * leaves both. Escape, blur, a press and scrolling hide it at once (WCAG
 * 1.4.13: hoverable, dismissible, persistent). It appears in two frames, a
 * 50 percent dither then solid; under reduced motion or with the motion
 * switch off it appears and hides at once. A stepped frame, Inkstep Mono at
 * 16 px, 24 px tall, with a 3-step pixel notch toward the target, 8 px away;
 * prefers the top and flips near the edge. role="tooltip", referenced by the
 * target's aria-describedby.
 */
import {
  cloneElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
  type Ref,
} from 'react';
import { createPortal } from 'react-dom';
import { cn } from './cn';
import { FrameLayer } from './pixel';
import { mergeRefs } from './hooks';
import { useDitherFade } from './motion';

const SHOW_DELAY = 400;
const SKIP_WINDOW = 800;
const HIDE_GRACE = 100;
const GAP = 8;
const EDGE = 4;

// Shared by every tooltip on the page: the second one in a row skips the wait.
let lastClosedAt = Number.NEGATIVE_INFINITY;
let openCount = 0;

/** The notch: o is the ink outline, f the fill. Row 0 overlaps the box's border and opens it. */
const NOTCH = ['offfffo', '.offfo.', '..ofo..', '...o...'];

function Notch({ x, below }: { x: number; below: boolean }) {
  const rows = below ? [...NOTCH].reverse() : NOTCH;
  return (
    <svg
      aria-hidden
      width={7}
      height={4}
      viewBox="0 0 7 4"
      shapeRendering="crispEdges"
      className="absolute block"
      style={below ? { left: x, bottom: 'calc(100% - 1px)' } : { left: x, top: 'calc(100% - 1px)' }}
    >
      {rows.flatMap((row, y) =>
        [...row].map((c, cx) =>
          c === '.' ? null : <rect key={`${cx}-${y}`} x={cx} y={y} width={1} height={1} fill={c === 'o' ? 'var(--ink)' : 'var(--paper-raised)'} />,
        ),
      )}
    </svg>
  );
}

interface TargetProps {
  ref?: Ref<HTMLElement>;
  'aria-describedby'?: string;
  onPointerEnter?: (event: PointerEvent<HTMLElement>) => void;
  onPointerLeave?: (event: PointerEvent<HTMLElement>) => void;
  onPointerDown?: (event: PointerEvent<HTMLElement>) => void;
  onFocus?: (event: FocusEvent<HTMLElement>) => void;
  onBlur?: (event: FocusEvent<HTMLElement>) => void;
}

export interface TooltipProps {
  /** The label: a few words. */
  content: ReactNode;
  /** One element that can take focus, such as a Button. It receives aria-describedby and the pointer and focus handlers. */
  children: ReactElement<TargetProps>;
  /** Preferred side. Flips when there is no room. */
  side?: 'top' | 'bottom';
  disabled?: boolean;
  /** Pins the tooltip open (true) or shut (false), for the gallery and screenshots. */
  open?: boolean;
}

export function Tooltip({ content, children, side = 'top', disabled = false, open: pinned }: TooltipProps) {
  const id = useId();
  const target = useRef<HTMLElement | null>(null);
  const tip = useRef<HTMLDivElement | null>(null);
  const timers = useRef({ show: 0, hide: 0 });
  const [hovered, setOpen] = useState(false);
  const [portal, setPortal] = useState(false);
  const [place, setPlace] = useState<{ left: number; top: number; below: boolean; notch: number } | null>(null);
  const open = !disabled && (pinned ?? hovered);
  const { mounted, style } = useDitherFade(open, { inLevels: [50], outLevels: [] });

  useEffect(() => setPortal(true), []);

  const clearTimers = () => {
    window.clearTimeout(timers.current.show);
    window.clearTimeout(timers.current.hide);
  };
  const show = (now: boolean) => {
    clearTimers();
    if (now || openCount > 0 || performance.now() - lastClosedAt < SKIP_WINDOW) setOpen(true);
    else timers.current.show = window.setTimeout(() => setOpen(true), SHOW_DELAY);
  };
  const hide = (now: boolean) => {
    clearTimers();
    if (now) setOpen(false);
    else timers.current.hide = window.setTimeout(() => setOpen(false), HIDE_GRACE);
  };

  useEffect(() => () => clearTimers(), []);

  // Count open tooltips and remember when the last one closed. Pinned ones are not hovers and do not count.
  useEffect(() => {
    if (!open || pinned !== undefined) return;
    openCount += 1;
    return () => {
      openCount -= 1;
      lastClosedAt = performance.now();
    };
  }, [open, pinned]);


  // Place it above (or below) the target, 8 px away, on whole pixels, inside the viewport.
  const placeNow = useCallback(() => {
    const a = target.current?.getBoundingClientRect();
    const box = tip.current;
    if (!a || !box) return;
    const w = box.offsetWidth;
    const h = box.offsetHeight;
    let below = side === 'bottom';
    if (!below && a.top - GAP - h < EDGE) below = true;
    else if (below && a.bottom + GAP + h > window.innerHeight - EDGE && a.top - GAP - h >= EDGE) below = false;
    const center = a.left + a.width / 2;
    const left = Math.round(Math.min(Math.max(EDGE, center - w / 2), window.innerWidth - w - EDGE));
    const top = Math.round(below ? a.bottom + GAP : a.top - GAP - h);
    const notch = Math.round(Math.min(Math.max(4, center - left - 3), w - 11));
    setPlace({ left, top, below, notch });
  }, [side]);

  useLayoutEffect(() => {
    if (mounted) placeNow();
  }, [mounted, placeNow, content]);

  // Escape and scrolling dismiss at once; the first Escape only closes the tooltip.
  // A pinned tooltip instead follows its target when the page scrolls or resizes.
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || pinned !== undefined) return;
      event.preventDefault();
      event.stopPropagation();
      hide(true);
    };
    const onScroll = () => (pinned === undefined ? hide(true) : placeNow());
    document.addEventListener('keydown', onKey, true);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', placeNow);
    return () => {
      document.removeEventListener('keydown', onKey, true);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', placeNow);
    };
    // hide only touches refs and state setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, pinned, placeNow]);

  const props = children.props;
  const trigger = cloneElement(children, {
    ref: mergeRefs(props.ref, target),
    'aria-describedby': [props['aria-describedby'], id].filter(Boolean).join(' '),
    onPointerEnter: (event: PointerEvent<HTMLElement>) => {
      props.onPointerEnter?.(event);
      if (event.pointerType !== 'touch') show(false);
    },
    onPointerLeave: (event: PointerEvent<HTMLElement>) => {
      props.onPointerLeave?.(event);
      hide(false);
    },
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      props.onPointerDown?.(event);
      hide(true);
    },
    onFocus: (event: FocusEvent<HTMLElement>) => {
      props.onFocus?.(event);
      if (event.currentTarget.matches(':focus-visible')) show(true);
    },
    onBlur: (event: FocusEvent<HTMLElement>) => {
      props.onBlur?.(event);
      hide(true);
    },
  });

  return (
    <>
      {trigger}
      {portal &&
        createPortal(
          <div
            ref={tip}
            id={id}
            role="tooltip"
            hidden={!mounted}
            onPointerEnter={() => clearTimers()}
            onPointerLeave={() => {
              if (pinned === undefined) hide(false);
            }}
            className={cn('fixed z-[1200] isolate px-2 py-1 font-pixel text-px-1 whitespace-nowrap text-ink', !place && 'invisible')}
            style={{ left: place?.left ?? 0, top: place?.top ?? 0, ...style }}
          >
            <FrameLayer />
            {content}
            {place && <Notch x={place.notch} below={place.below} />}
          </div>,
          document.body,
        )}
    </>
  );
}

export default Tooltip;
