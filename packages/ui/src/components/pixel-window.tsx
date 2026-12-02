/*
 * PixelWindow and PixelWindowStack: FlowShip's desktop-style window, for the
 * app and the site.
 *
 * New for FlowShip, after the retro windows measured on vega.io
 * (docs/design/motion.md A4 and recipes 1 to 4); no code from vega. Anatomy: a
 * .px-frame-lg on paper-raised; a 24 px title bar with the title in Inkstep
 * Mono, a rule after it, 1 px stripes every 2 px while focused, and 24 px
 * controls (shade, maximize, close) from the shared icon set; the body is never
 * dimmed. Focused windows carry the hard shadow, the stripes and an ink title;
 * unfocused ones go quiet (no shadow, no stripes, muted title, faint
 * controls). A press or focus anywhere in a window raises it.
 *
 * Behavior: shade collapses the body to the title bar in four clip steps
 * (75, 50, 25, 0 percent) and back, from the control or a double-click on the
 * title. Drag (opt-in) starts after 4 px of travel, moves in whole pixels, keeps
 * 48 px of the title bar inside the container and the bar below its top, and
 * snaps back on Escape; the title is focusable and the arrow keys move the
 * window 8 px (Shift: 32 px). Maximize (opt-in) shows the dithered veil, draws
 * four outlines from the window toward the maximized box, then shows the window
 * fixed (inset 16 or 48 px, at most 1,280 px wide) with a placeholder holding
 * its old space; focus is trapped and the page does not scroll; Escape, a click
 * on the veil or the same control restores it at once. Opened with `openFrom`,
 * outlines travel from the source and focus moves in at 200 ms; with `pop` it
 * drops in without taking focus. Closing is the parent removing it, at once,
 * and focus goes back to the opener. Reduced motion or the motion switch off:
 * the same states, with no outlines, drops or clip steps.
 *
 * Note: a fixed (maximized) window is positioned against the viewport only if
 * no ancestor has a transform or filter.
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type HTMLAttributes,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from 'react';
import { PixelIcon } from '../icons/PixelIcon';
import { cn } from './cn';
import { FrameLayer, STRIPES, maskStyle } from './pixel';
import { focusableIn, motionAllowed, useControllableState } from './hooks';
import { DitherVeil, FRAME_MS, dropIn, outlineFrames, rectOf, zoomRects } from './motion';
import { useFocusTrap, useScrollLock } from './dialog';

/** Title bar height, from the spec's --px-titlebar. */
const TITLEBAR = 24;
/** What stays visible when shaded: the 1 px frame edge plus the bar. */
const SHADED_H = TITLEBAR + 2;
const STRIPE_STYLE = maskStyle(STRIPES, '1px 2px');

const even = (n: number) => Math.round(n / 2) * 2;

/* ------------------------------------------------------------------ stack */

interface StackValue {
  focused: string | null;
  order: readonly string[];
  raise: (id: string) => void;
  register: (id: string) => () => void;
}

const StackContext = createContext<StackValue | null>(null);

export interface PixelWindowStackProps {
  children: ReactNode;
  /** When set, the stack renders a positioned container with these classes; dragged windows stay inside it. */
  className?: string;
}

/**
 * Keeps windows in z-order by how recently each was focused, and marks one as
 * focused: the last one raised, or the front one before any is.
 */
export function PixelWindowStack({ children, className }: PixelWindowStackProps) {
  const [order, setOrder] = useState<string[]>([]);
  const [focused, setFocused] = useState<string | null>(null);
  const raise = useCallback((id: string) => {
    setOrder((o) => (o[o.length - 1] === id ? o : [...o.filter((x) => x !== id), id]));
    setFocused(id);
  }, []);
  const register = useCallback((id: string) => {
    setOrder((o) => (o.includes(id) ? o : [...o, id]));
    return () => {
      setOrder((o) => o.filter((x) => x !== id));
      setFocused((f) => (f === id ? null : f));
    };
  }, []);
  const value = useMemo(() => ({ focused: focused ?? order[order.length - 1] ?? null, order, raise, register }), [focused, order, raise, register]);
  return <StackContext.Provider value={value}>{className ? <div className={cn('relative', className)}>{children}</div> : children}</StackContext.Provider>;
}

/* ----------------------------------------------------------------- window */

export interface WindowPosition {
  x: number;
  y: number;
}

export interface PixelWindowProps extends Omit<HTMLAttributes<HTMLDivElement>, 'title' | 'children' | 'role'> {
  /** The title bar label. Real windows use plain names; decorative ones short lowercase file names. */
  title: string;
  children?: ReactNode;
  /** dialog for windows the person opens; group for decorative compositions. */
  role?: 'dialog' | 'group';
  /** Controlled focus look. Otherwise the stack decides, or the window tracks presses and focus itself. */
  focused?: boolean;
  /** Focus look before any interaction, for a window outside a stack. Default true. */
  defaultFocused?: boolean;
  /** Shows the close control; Escape inside the window calls it too. Remove the window to close it. */
  onClose?: () => void;
  /** Shows the shade control and enables double-click to shade. Default true. */
  shadeable?: boolean;
  shaded?: boolean;
  defaultShaded?: boolean;
  onShadedChange?: (shaded: boolean) => void;
  /** Shows the maximize control. */
  maximizable?: boolean;
  onMaximizedChange?: (maximized: boolean) => void;
  /** Drag by the title bar and move with the arrow keys. Positions the window absolutely in its container. */
  draggable?: boolean;
  position?: WindowPosition;
  defaultPosition?: WindowPosition;
  onPositionChange?: (position: WindowPosition) => void;
  /** CSS pixels, rounded to even numbers so centers land on whole pixels. */
  width?: number;
  height?: number;
  /** What the person used to open it: outlines travel from it, then focus moves in. */
  openFrom?: Element | DOMRect | RefObject<Element | null> | null;
  /** Opened by the system: drops in over two frames and does not take focus. */
  pop?: boolean;
  bodyClassName?: string;
}

function maximizedRect(): DOMRect {
  const inset = window.innerWidth < 768 ? 16 : 48;
  const width = even(Math.min(window.innerWidth - inset * 2, 1280));
  const height = even(window.innerHeight - inset * 2);
  return new DOMRect(Math.round((window.innerWidth - width) / 2), inset, width, height);
}

export function PixelWindow({
  title,
  children,
  role = 'group',
  focused: focusedProp,
  defaultFocused = true,
  onClose,
  shadeable = true,
  shaded: shadedProp,
  defaultShaded = false,
  onShadedChange,
  maximizable = false,
  onMaximizedChange,
  draggable = false,
  position,
  defaultPosition,
  onPositionChange,
  width,
  height,
  openFrom,
  pop = false,
  bodyClassName,
  className,
  style,
  onPointerDownCapture,
  onFocusCapture,
  onKeyDown,
  ...props
}: PixelWindowProps) {
  const id = useId();
  const titleId = `${id}title`;
  const hintId = `${id}hint`;
  const rootRef = useRef<HTMLDivElement | null>(null);
  const stack = useContext(StackContext);
  const register = stack?.register;

  /* focus and stacking */
  const [localFocus, setLocalFocus] = useState(defaultFocused);
  useEffect(() => register?.(id), [register, id]);
  const focused = focusedProp ?? (stack ? stack.focused === id : localFocus);
  const raise = () => {
    if (stack) stack.raise(id);
    else setLocalFocus(true);
  };
  // A window outside a stack goes quiet when the person presses or focuses elsewhere.
  useEffect(() => {
    if (stack || focusedProp !== undefined || !localFocus) return;
    const away = (event: Event) => {
      if (rootRef.current && event.target instanceof Node && !rootRef.current.contains(event.target)) setLocalFocus(false);
    };
    document.addEventListener('pointerdown', away, true);
    document.addEventListener('focusin', away);
    return () => {
      document.removeEventListener('pointerdown', away, true);
      document.removeEventListener('focusin', away);
    };
  }, [stack, focusedProp, localFocus]);
  const zIndex = stack ? 10 + Math.max(0, stack.order.indexOf(id)) : undefined;

  /* open and close */
  const opener = useRef(openFrom);
  opener.current = openFrom;
  const [revealed, setRevealed] = useState(true);
  const focusOnReveal = useRef(false);
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const from = rectOf(openFrom);
    let alive = true;
    if (from) {
      raise();
      focusOnReveal.current = true;
      if (motionAllowed()) {
        setRevealed(false);
        void outlineFrames(zoomRects(from, el.getBoundingClientRect())).then(() => {
          if (alive) setRevealed(true);
        });
      } else (focusableIn(el)[0] ?? el).focus({ preventScroll: true });
    } else if (pop) dropIn(el);
    return () => {
      alive = false;
    };
    // Runs once, when the window opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!revealed || !focusOnReveal.current || !el) return;
    focusOnReveal.current = false;
    (focusableIn(el)[0] ?? el).focus({ preventScroll: true });
  }, [revealed]);
  // Closing removes the window at once; focus goes back to whatever opened it.
  useLayoutEffect(
    () => () => {
      const el = rootRef.current;
      const source = opener.current;
      const back = source instanceof HTMLElement ? source : source && 'current' in source && source.current instanceof HTMLElement ? source.current : null;
      if (el && back?.isConnected && el.contains(document.activeElement)) back.focus({ preventScroll: true });
    },
    [],
  );

  /* shade */
  const [shaded, setShaded] = useControllableState({ value: shadedProp, defaultValue: defaultShaded, onChange: onShadedChange });
  const shadeAnimation = useRef<Animation | null>(null);
  const expanding = useRef(false);
  const toggleShade = () => {
    if (!shadeable) return;
    const el = rootRef.current;
    if (!el || !motionAllowed()) {
      setShaded(!shaded);
      return;
    }
    if (shaded) {
      expanding.current = true;
      setShaded(false);
      return;
    }
    shadeAnimation.current?.cancel();
    const animation = el.animate(
      [{ clipPath: 'inset(-4px -4px 0px -4px)' }, { clipPath: `inset(-4px -4px ${Math.max(0, el.offsetHeight - SHADED_H)}px -4px)` }],
      { duration: FRAME_MS * 4, easing: 'steps(4, jump-start)', fill: 'forwards' },
    );
    shadeAnimation.current = animation;
    // Commit on the animation's end, or after its 200 ms anyway (hidden tabs do not run animations).
    let done = false;
    const land = () => {
      if (done) return;
      done = true;
      setShaded(true);
    };
    animation.onfinish = land;
    window.setTimeout(land, FRAME_MS * 4 + FRAME_MS);
  };
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (shaded) {
      // The collapse has landed: drop the clip in the same frame the body hides.
      shadeAnimation.current?.cancel();
      shadeAnimation.current = null;
      return;
    }
    if (expanding.current && el) {
      expanding.current = false;
      shadeAnimation.current = el.animate(
        [{ clipPath: `inset(-4px -4px ${Math.max(0, el.offsetHeight - SHADED_H)}px -4px)` }, { clipPath: 'inset(-4px -4px 0px -4px)' }],
        { duration: FRAME_MS * 4, easing: 'steps(4, jump-start)' },
      );
    }
  }, [shaded]);

  /* maximize */
  const [maxState, setMaxState] = useState<'off' | 'opening' | 'on'>('off');
  const [placeholder, setPlaceholder] = useState<{ w: number; h: number } | null>(null);
  const [, setViewport] = useState(0);
  const maxControl = useRef<HTMLButtonElement | null>(null);
  const maximized = maxState !== 'off';
  const maximize = () => {
    const el = rootRef.current;
    if (!el || maximized) return;
    const from = el.getBoundingClientRect();
    setPlaceholder({ w: Math.round(from.width), h: Math.round(from.height) });
    setMaxState('opening');
    onMaximizedChange?.(true);
    void outlineFrames(zoomRects(from, maximizedRect())).then(() => setMaxState((s) => (s === 'opening' ? 'on' : s)));
  };
  const restore = () => {
    if (!maximized) return;
    setMaxState('off');
    onMaximizedChange?.(false);
  };
  useEffect(() => {
    if (maxState !== 'on') return;
    // Focus stays on the control the person used.
    if (!rootRef.current?.contains(document.activeElement)) maxControl.current?.focus({ preventScroll: true });
    const onResize = () => setViewport((n) => n + 1);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, [maxState]);
  useScrollLock(maximized);
  useFocusTrap(rootRef, maxState === 'on');

  /* drag and keyboard move */
  const [pos, setPos] = useControllableState<WindowPosition>({ value: position, defaultValue: defaultPosition ?? { x: 0, y: 0 }, onChange: onPositionChange });
  const positioned = draggable || position !== undefined || defaultPosition !== undefined;
  const drag = useRef<{ x: number; y: number; from: WindowPosition; moved: boolean; escape: (event: globalThis.KeyboardEvent) => void } | null>(null);
  const within = (p: WindowPosition): WindowPosition => {
    const el = rootRef.current;
    const parent = el?.offsetParent instanceof HTMLElement ? el.offsetParent : null;
    const cw = parent ? parent.clientWidth : window.innerWidth;
    const ch = parent ? parent.clientHeight : window.innerHeight;
    const w = el?.offsetWidth ?? 0;
    return { x: Math.round(Math.min(Math.max(p.x, 48 - w), cw - 48)), y: Math.round(Math.min(Math.max(p.y, 0), ch - TITLEBAR)) };
  };
  const endDrag = () => {
    const d = drag.current;
    if (!d) return;
    document.removeEventListener('keydown', d.escape, true);
    document.documentElement.style.cursor = '';
    drag.current = null;
  };
  useEffect(() => endDrag, []);
  const onBarPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (!draggable || maximized || event.button !== 0 || (event.target as Element).closest('button')) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const from = pos;
    const escape = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      setPos(from);
      endDrag();
    };
    drag.current = { x: event.clientX, y: event.clientY, from, moved: false, escape };
    document.addEventListener('keydown', escape, true);
  };
  const onBarPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    const dx = event.clientX - d.x;
    const dy = event.clientY - d.y;
    if (!d.moved) {
      // A 4 px threshold, so a click on the title never nudges the window.
      if (Math.hypot(dx, dy) < 4) return;
      d.moved = true;
      document.documentElement.style.cursor = 'grabbing';
    }
    setPos(within({ x: d.from.x + dx, y: d.from.y + dy }));
  };
  const onBarPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    endDrag();
  };
  const onTitleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!draggable || maximized) return;
    const step = event.shiftKey ? 32 : 8;
    const delta: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
    const d = delta[event.key];
    if (!d) return;
    event.preventDefault();
    setPos(within({ x: pos.x + d[0], y: pos.y + d[1] }));
  };

  /* layout */
  const maxRect = maxState === 'on' ? maximizedRect() : null;
  const rootStyle: CSSProperties = { ...style };
  if (maxRect) Object.assign(rootStyle, { position: 'fixed', left: maxRect.left, top: maxRect.top, width: maxRect.width, height: maxRect.height, zIndex: 1001 });
  else {
    if (positioned) Object.assign(rootStyle, { position: 'absolute', left: pos.x, top: pos.y });
    if (width !== undefined) rootStyle.width = even(width);
    if (height !== undefined && !shaded) rootStyle.height = even(height);
    if (zIndex !== undefined) rootStyle.zIndex = zIndex;
  }
  if (!revealed) rootStyle.visibility = 'hidden';

  const control = 'grid w-6 shrink-0 cursor-pointer place-items-center border-l border-ink hover:bg-paper-sunken active:bg-rule focus-visible:-outline-offset-2';
  const iconTone = focused ? 'text-ink' : 'text-ink-faint';

  return (
    <>
      {maxState === 'on' && placeholder && !positioned && <div aria-hidden className="shrink-0" style={{ width: placeholder.w, height: placeholder.h }} />}
      {maximized && <DitherVeil onClick={restore} className="z-[1000]" />}
      <div
        ref={rootRef}
        role={role}
        aria-labelledby={titleId}
        aria-modal={role === 'dialog' ? maxState === 'on' : undefined}
        tabIndex={-1}
        data-focused={focused || undefined}
        data-shaded={shaded || undefined}
        data-maximized={maxState === 'on' || undefined}
        onPointerDownCapture={(event) => {
          onPointerDownCapture?.(event);
          raise();
        }}
        onFocusCapture={(event) => {
          onFocusCapture?.(event);
          raise();
        }}
        onKeyDown={(event) => {
          onKeyDown?.(event);
          if (event.key !== 'Escape' || event.defaultPrevented) return;
          if (maximized) {
            event.preventDefault();
            event.stopPropagation();
            restore();
          } else if (onClose) {
            event.preventDefault();
            event.stopPropagation();
            onClose();
          }
        }}
        className={cn('relative isolate flex min-w-0 flex-col p-px text-ink', className)}
        style={rootStyle}
        {...props}
      >
        <FrameLayer lg shadow={focused} />
        <div
          className={cn('flex shrink-0 items-stretch', !shaded && 'border-b border-ink')}
          style={{ height: TITLEBAR, touchAction: draggable ? 'none' : undefined }}
          onPointerDown={onBarPointerDown}
          onPointerMove={onBarPointerMove}
          onPointerUp={onBarPointerUp}
          onPointerCancel={onBarPointerUp}
          onDoubleClick={(event) => {
            if ((event.target as Element).closest('button')) return;
            toggleShade();
          }}
        >
          <div
            id={titleId}
            tabIndex={draggable ? 0 : undefined}
            aria-describedby={draggable ? hintId : undefined}
            onKeyDown={onTitleKeyDown}
            className={cn(
              'flex min-w-0 shrink items-center border-r border-ink px-2 font-pixel text-px-1 whitespace-nowrap select-none focus-visible:-outline-offset-2',
              focused ? 'text-ink' : 'text-ink-muted',
              draggable && maxState === 'off' && 'cursor-grab',
            )}
          >
            <span className="truncate">{title}</span>
          </div>
          <span
            aria-hidden
            className={cn('mx-1 my-auto h-3 min-w-2 flex-1', focused && 'bg-ink-muted', draggable && maxState === 'off' && 'cursor-grab')}
            style={focused ? STRIPE_STYLE : undefined}
          />
          {shadeable && (
            <button type="button" aria-label={`${shaded ? 'Expand' : 'Collapse'} ${title}`} aria-expanded={!shaded} onClick={toggleShade} className={cn(control, iconTone)}>
              <PixelIcon name="minus" />
            </button>
          )}
          {maximizable && (
            <button ref={maxControl} type="button" aria-label={`${maximized ? 'Restore' : 'Maximize'} ${title}`} aria-pressed={maximized} onClick={maximized ? restore : maximize} className={cn(control, iconTone)}>
              <PixelIcon name="app-window" />
            </button>
          )}
          {onClose && (
            <button type="button" aria-label={`Close ${title}`} onClick={onClose} className={cn(control, iconTone)}>
              <PixelIcon name="close" />
            </button>
          )}
        </div>
        <div hidden={shaded} inert={shaded} className={cn('min-h-0 flex-1 overflow-auto p-3 text-[14px] leading-5', bodyClassName)}>
          {children}
        </div>
        {draggable && (
          <span id={hintId} className="sr-only">
            Arrow keys move the window. Hold Shift to move it farther.
          </span>
        )}
      </div>
    </>
  );
}

export default PixelWindow;
