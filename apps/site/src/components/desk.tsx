/*
 * Desk and Window: pixel windows with desktop manners (docs/design/motion.md,
 * recipes 1 to 4).
 *
 * - Chrome: a stepped two-step frame, a 24 px title bar with a title cell,
 *   stripes and a hard shadow while focused, and shade, maximize, and close
 *   controls with tooltips.
 * - Focus and stacking: pressing anywhere in a window, or moving focus into
 *   it, raises it in the same frame. The focused window carries the shadow
 *   and stripes; the others go quiet (title ink-muted, controls ink-faint).
 *   A desk holds at most three windows.
 * - Open and close: closing is instant and leaves a launcher icon in the
 *   window's place, which takes focus; three reverse outlines run toward it
 *   after the window is already gone. Reopening from the launcher draws four
 *   outlines from the icon to the window, then shows and focuses it.
 * - Shade: the minus control or a double-click on the title rolls the body up
 *   to the title bar in four steps (200 ms); the body is inert while shaded.
 * - Maximize: a dithered veil, four outlines to the maximized box, then the
 *   window, fixed, at most 1,280 px wide, inset 48 px (16 px on phones). Esc,
 *   the veil, or the same control restores it at once. Focus is trapped and
 *   the page does not scroll while maximized.
 * - Drag (wide screens): the title bar is the handle, with a 4 px threshold,
 *   whole-pixel moves, at least 48 px of the bar kept on the desk, Esc to put
 *   it back. The title is focusable: arrow keys move 8 px, Shift + arrow 32 px.
 * Without motion, outlines and the shade steps are skipped; states are kept.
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
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type Ref,
} from 'react';
import type { IconName } from '@ui/icons/icons';
import { focusableIn } from '@ui/components/hooks';
import { cn } from '@ui/lib/utils';
import { Icon } from '@site/components/icon';
import { Tooltip } from '@site/components/tooltip';
import { useSound } from '@site/lib/sound';
import { useMedia } from '@site/lib/media';
import { boxOf, motionAllowed, outlineFrames, zoomRects, type Box } from '@site/lib/motion';

/* ------------------------------------------------------------------ desk */

interface DeskApi {
  /** Wide screens: windows sit at their own positions and can be dragged. */
  free: boolean;
  width: number;
  height: number;
  order: string[];
  focusedId: string | null;
  raise: (id: string) => void;
  register: (id: string) => () => void;
  reportBottom: (id: string, bottom: number) => void;
}

const DeskContext = createContext<DeskApi | null>(null);

export function Desk({ children, className, label }: { children: ReactNode; className?: string; label: string }) {
  const free = useMedia('(min-width: 1024px)');
  const [order, setOrder] = useState<string[]>([]);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [width, setWidth] = useState(0);
  const [height, setHeight] = useState(0);
  const bottoms = useRef(new Map<string, number>());
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => setWidth(Math.floor(el.clientWidth));
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const raise = useCallback((id: string) => {
    setOrder((o) => (o[o.length - 1] === id ? o : [...o.filter((x) => x !== id), id]));
    setFocusedId(id);
  }, []);

  const register = useCallback((id: string) => {
    setOrder((o) => (o.includes(id) ? o : [...o, id]));
    // The last window to mount starts in front, focused.
    setFocusedId(id);
    return () => {
      setOrder((o) => o.filter((x) => x !== id));
      bottoms.current.delete(id);
    };
  }, []);

  const reportBottom = useCallback((id: string, bottom: number) => {
    bottoms.current.set(id, bottom);
    const h = Math.max(0, ...bottoms.current.values());
    setHeight((prev) => (prev === h ? prev : h));
  }, []);

  const api = useMemo(
    () => ({ free, width, height, order, focusedId, raise, register, reportBottom }),
    [free, width, height, order, focusedId, raise, register, reportBottom],
  );

  return (
    <DeskContext.Provider value={api}>
      <div
        ref={ref}
        role="group"
        aria-label={label}
        className={cn(free ? 'relative' : 'grid justify-items-start gap-8', className)}
        style={free ? { height: Math.max(height, 120) } : undefined}
      >
        {children}
      </div>
    </DeskContext.Provider>
  );
}

/* ------------------------------------------------------------- controls */

const CONTROL = 'site-wctl grid h-6 w-6 place-items-center border-l border-ink hover:bg-paper-sunken active:bg-rule focus-visible:outline-offset-[-4px]';

function Control({
  label,
  tip,
  icon,
  onClick,
  focused,
  expanded,
  ref,
}: {
  label: string;
  /** Short tooltip text; the full label is the accessible name. */
  tip: string;
  icon: IconName;
  onClick: () => void;
  focused: boolean;
  expanded?: boolean;
  ref?: Ref<HTMLButtonElement>;
}) {
  return (
    <Tooltip label={tip}>
      <button
        ref={ref}
        type="button"
        aria-label={label}
        aria-expanded={expanded}
        onClick={onClick}
        className={cn(CONTROL, focused ? 'text-ink' : 'text-ink-faint')}
      >
        <Icon name={icon} />
      </button>
    </Tooltip>
  );
}

/* --------------------------------------------------------------- window */

export interface WindowProps {
  id: string;
  title: string;
  /** Position on a wide desk: x from the left edge, or 'right' to sit against the right edge. */
  at: { x: number | 'right'; y: number; w: number };
  /** Icon for the launcher a closed window leaves behind. */
  launcherIcon?: IconName;
  draggable?: boolean;
  bodyClassName?: string;
  children: ReactNode;
}

const MAX_W = 1280;

function maximizedBox(): Box {
  const inset = window.innerWidth < 768 ? 16 : 48;
  const width = Math.min(window.innerWidth - inset * 2, MAX_W);
  return { left: Math.round((window.innerWidth - width) / 2), top: inset, width, height: window.innerHeight - inset * 2 };
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export function Window({ id, title, at, launcherIcon = 'app-window', draggable = true, bodyClassName, children }: WindowProps) {
  const desk = useContext(DeskContext);
  if (!desk) throw new Error('Window must be inside a Desk');
  const { free, width: deskW, height: deskH, order, focusedId, raise, register, reportBottom } = desk;
  const { play } = useSound();
  const titleId = useId();
  const hintId = useId();
  const rootRef = useRef<HTMLDivElement>(null);
  const titleRef = useRef<HTMLDivElement>(null);
  const launcherRef = useRef<HTMLButtonElement>(null);
  const maxCtlRef = useRef<HTMLButtonElement>(null);

  const [open, setOpen] = useState(true);
  const [shaded, setShaded] = useState(false);
  const [shadeAnim, setShadeAnim] = useState<'out' | 'in' | null>(null);
  const [maximized, setMaximized] = useState(false);
  const [veil, setVeil] = useState(false);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  const [placeholder, setPlaceholder] = useState(0);
  const lastBox = useRef<Box | null>(null);
  const focusLauncher = useRef(false);
  const drag = useRef<{ pointerId: number; sx: number; sy: number; ox: number; oy: number; moved: boolean } | null>(null);

  useEffect(() => register(id), [id, register]);

  const focused = focusedId === id;
  const z = 10 + Math.max(0, order.indexOf(id));
  const anchorX = at.x === 'right' ? Math.max(0, deskW - at.w) : at.x;
  const bounds = useCallback(
    (x: number, y: number) => ({
      x: clamp(Math.round(x), 48 - at.w, Math.max(48 - at.w, deskW - 48)),
      y: clamp(Math.round(y), 0, Math.max(0, deskH - 24)),
    }),
    [at.w, deskW, deskH],
  );
  const place = pos ? bounds(pos.x, pos.y) : { x: anchorX, y: at.y };
  const canDrag = free && draggable && !maximized;

  // Report how far down this window reaches, so the desk reserves the space (not while shaded, closed, or maximized).
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el || !free || !open || shaded || maximized) return;
    const report = () => reportBottom(id, at.y + el.offsetHeight);
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, [free, open, shaded, maximized, id, at.y, reportBottom]);

  /* ---- close and reopen ---- */

  const close = () => {
    const el = rootRef.current;
    if (el) lastBox.current = boxOf(el);
    focusLauncher.current = true;
    setOpen(false);
  };

  useEffect(() => {
    if (open || !focusLauncher.current) return;
    focusLauncher.current = false;
    const launcher = launcherRef.current;
    if (!launcher) return;
    launcher.focus();
    // Three reverse outlines from the window toward its launcher, after the window is gone.
    if (lastBox.current) void outlineFrames(zoomRects(lastBox.current, boxOf(launcher), 3));
  }, [open]);

  const reopen = async () => {
    const launcher = launcherRef.current;
    play('open');
    if (launcher && lastBox.current) await outlineFrames(zoomRects(boxOf(launcher), lastBox.current));
    setOpen(true);
    raise(id);
    window.setTimeout(() => (titleRef.current ?? rootRef.current)?.focus(), 0);
  };

  /* ---- shade ---- */

  const shadeTimer = useRef<number | undefined>(undefined);
  const toggleShade = () => {
    window.clearTimeout(shadeTimer.current);
    const next = !shaded;
    setShaded(next);
    if (!motionAllowed()) {
      setShadeAnim(null);
      return;
    }
    setShadeAnim(next ? 'out' : 'in');
    // The four steps take 200 ms; if animationend never arrives (a throttled tab), settle anyway.
    shadeTimer.current = window.setTimeout(() => setShadeAnim(null), 260);
  };
  useEffect(() => () => window.clearTimeout(shadeTimer.current), []);

  /* ---- maximize ---- */

  const restore = useCallback(() => {
    setMaximized(false);
    setVeil(false);
    setPlaceholder(0);
    maxCtlRef.current?.focus();
  }, []);

  const maximize = async () => {
    if (maximized) {
      restore();
      return;
    }
    const el = rootRef.current;
    if (!el) return;
    const from = boxOf(el);
    if (!free) setPlaceholder(Math.round(from.height));
    setVeil(true);
    await outlineFrames(zoomRects(from, maximizedBox()));
    setMaximized(true);
    raise(id);
    maxCtlRef.current?.focus();
  };

  // While maximized: Esc restores, Tab stays inside, focus that escapes comes back, the page does not scroll.
  useEffect(() => {
    if (!maximized) return;
    const root = rootRef.current;
    const html = document.documentElement;
    const previous = html.style.overflow;
    html.style.overflow = 'hidden';
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        restore();
      } else if (e.key === 'Tab' && root) {
        const items = focusableIn(root);
        if (items.length === 0) return;
        const first = items[0] as HTMLElement;
        const last = items[items.length - 1] as HTMLElement;
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          last.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    const onFocusIn = (e: FocusEvent) => {
      if (root && !root.contains(e.target as Node)) maxCtlRef.current?.focus();
    };
    document.addEventListener('keydown', onKey);
    document.addEventListener('focusin', onFocusIn);
    return () => {
      html.style.overflow = previous;
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('focusin', onFocusIn);
    };
  }, [maximized, restore]);

  /* ---- drag ---- */

  const endDrag = () => {
    drag.current = null;
    document.documentElement.style.removeProperty('cursor');
  };

  const onBarPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!canDrag || e.button !== 0 || (e.target as HTMLElement).closest('button')) return;
    raise(id);
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      /* the pointer is already gone */
    }
    drag.current = { pointerId: e.pointerId, sx: e.clientX, sy: e.clientY, ox: place.x, oy: place.y, moved: false };
  };

  const onBarPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.pointerId !== e.pointerId) return;
    const dx = e.clientX - d.sx;
    const dy = e.clientY - d.sy;
    if (!d.moved) {
      if (Math.abs(dx) < 4 && Math.abs(dy) < 4) return;
      d.moved = true;
      document.documentElement.style.cursor = 'grabbing';
    }
    setPos(bounds(d.ox + dx, d.oy + dy));
  };

  // Moves build on the latest position, so quick repeated keys all count.
  const nudge = (dx: number, dy: number) =>
    setPos((p) => {
      const from = p ?? { x: anchorX, y: at.y };
      return bounds(from.x + dx, from.y + dy);
    });

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      const d = drag.current;
      if (e.key === 'Escape' && d) {
        setPos({ x: d.ox, y: d.oy });
        endDrag();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);

  const onTitleKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (!canDrag) return;
    const step = e.shiftKey ? 32 : 8;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
    const m = moves[e.key];
    if (!m) return;
    e.preventDefault();
    nudge(m[0], m[1]);
  };

  /* ---- render ---- */

  if (!open) {
    return (
      <button
        ref={launcherRef}
        type="button"
        onClick={() => void reopen()}
        className={cn(
          'site-launcher grid w-24 justify-items-center gap-1 p-1 text-center text-ink',
          free ? 'absolute' : 'relative',
        )}
        style={free ? { left: place.x, top: place.y, zIndex: z } : undefined}
      >
        <span className="px-frame px-well grid size-12 place-items-center">
          <Icon name={launcherIcon} size={32} />
        </span>
        <span className="label-px break-all bg-paper px-1 leading-5">{title}</span>
        <span className="sr-only">, closed. Open it again.</span>
      </button>
    );
  }

  const mb = maximized ? maximizedBox() : null;
  const style: CSSProperties = mb
    ? { position: 'fixed', left: mb.left, top: mb.top, width: mb.width, maxHeight: mb.height, zIndex: 61, overflowY: 'auto' }
    : free
      ? { position: 'absolute', left: place.x, top: place.y, width: at.w, zIndex: z }
      : { position: 'relative', width: '100%', maxWidth: at.w };

  return (
    <>
      {placeholder > 0 && <div aria-hidden="true" style={{ height: placeholder, width: '100%', maxWidth: at.w }} />}
      {veil && <div aria-hidden="true" className="site-veil" onClick={restore} />}
      <div
        ref={rootRef}
        role={maximized ? 'dialog' : 'group'}
        aria-modal={maximized ? true : undefined}
        aria-labelledby={titleId}
        tabIndex={-1}
        data-focused={focused || undefined}
        onPointerDownCapture={() => raise(id)}
        onFocusCapture={() => raise(id)}
        className="site-window outline-none"
        style={style}
      >
        <div className={cn(focused && 'px-shadow')}>
          <div className="px-frame-lg">
            <div
              className={cn('flex h-6 items-stretch border-b border-ink', canDrag && 'cursor-grab touch-none')}
              onPointerDown={onBarPointerDown}
              onPointerMove={onBarPointerMove}
              onPointerUp={endDrag}
              onPointerCancel={endDrag}
              onDoubleClick={(e) => {
                if (!(e.target as HTMLElement).closest('button')) toggleShade();
              }}
            >
              <div
                ref={titleRef}
                id={titleId}
                tabIndex={canDrag ? 0 : -1}
                aria-describedby={canDrag ? hintId : undefined}
                onKeyDown={onTitleKey}
                className={cn(
                  'label-px flex items-center whitespace-nowrap border-r border-ink px-2 focus-visible:outline-offset-[-4px]',
                  focused ? 'text-ink' : 'text-ink-muted',
                )}
              >
                {title}
              </div>
              <div aria-hidden="true" className={cn('min-w-0 flex-1', focused && 'site-stripes')} />
              <div className="flex">
                <Control
                  label={shaded ? `Expand ${title}` : `Collapse ${title}`}
                  tip={shaded ? 'Expand' : 'Collapse'}
                  icon="minus"
                  expanded={!shaded}
                  onClick={toggleShade}
                  focused={focused}
                />
                <Control
                  ref={maxCtlRef}
                  label={maximized ? `Restore ${title}` : `Maximize ${title}`}
                  tip={maximized ? 'Restore' : 'Maximize'}
                  icon="app-window"
                  onClick={() => void maximize()}
                  focused={focused}
                />
                <Control label={`Close ${title}`} tip="Close" icon="close" onClick={close} focused={focused} />
              </div>
            </div>
            <div
              className={cn(
                'site-window-body',
                bodyClassName,
                shadeAnim === 'out' && 'site-shade-out',
                shadeAnim === 'in' && 'site-shade-in',
              )}
              hidden={shaded && shadeAnim !== 'out'}
              inert={shaded}
              onAnimationEnd={(e) => {
                if (e.target === e.currentTarget) setShadeAnim(null);
              }}
            >
              {children}
            </div>
          </div>
        </div>
        {canDrag && (
          <span id={hintId} hidden>
            Arrow keys move this window, Shift and an arrow key move it further. Double-click the title bar to collapse it.
          </span>
        )}
      </div>
    </>
  );
}
