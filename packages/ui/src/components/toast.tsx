/*
 * ToastStack and useToasts: short notices that stack in a corner.
 *
 * Adapted from "Notification Stack" by emiralbayrak038 on 21st.dev
 * (https://21st.dev/@emiralbayrak038/components/notification-stack). Kept: the
 * newest-first stack that shows three cards collapsed and spreads out on
 * hover or keyboard focus, a pinned Expand or Collapse toggle (aria-pressed),
 * Clear all, a dismiss button per card named after its title, swipe to
 * dismiss with a distance or speed threshold and a snap back otherwise,
 * relative times that refresh every 15 seconds, a cap on how many are kept,
 * the empty state, and a polite live region. Changed for FlowShip: no
 * framer-motion or lucide; cards move on stepped transitions and the swipe
 * snaps to 4 px; collapsed cards narrow by whole pixels instead of scaling,
 * so edges stay crisp; success, error and info become info, success and
 * warning, told apart by pixel icons, with warning on mark (never red);
 * rounded cards, soft shadows and the dotted radial-gradient backdrop become
 * stepped frames on a hard shadow over a plain well; cards can carry one
 * action (Undo, Open); useToasts adds timers that pause while the stack is
 * hovered or focused.
 *
 * Motion (docs/design/motion.md, recipe 12): a new front card rises 8 px in
 * four 2 px steps; cards behind shift in four steps, 8 px apart; removal is
 * instant and the gap closes in four steps; nothing moves while idle. With
 * reduced motion or the motion switch off, cards appear and leave at once.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { cn } from './cn';
import { PixelIcon, type IconName } from '../icons/PixelIcon';
import { Button } from './button';
import { FrameLayer } from './pixel';
import { useMotionAllowed } from './hooks';
import { riseIn } from './motion';

export type ToastKind = 'info' | 'success' | 'warning';

export interface ToastItem {
  id: string;
  kind?: ToastKind;
  title: string;
  message?: string;
  createdAt: number;
  action?: { label: string; onAction: () => void };
}

const TOAST_H = 64;
const GAP = 8;
const STACK = 8;
const SHOWN_COLLAPSED = 3;

const ICON: Record<ToastKind, IconName> = { info: 'info', success: 'check', warning: 'warning' };

function timeAgo(ts: number, now: number) {
  const s = Math.max(0, Math.round((now - ts) / 1000));
  if (s < 45) return 'now';
  const m = Math.round(s / 60);
  if (m < 60) return `${m}m`;
  return `${Math.round(m / 60)}h`;
}

function Toast({
  item,
  index,
  expanded,
  now,
  fresh,
  onDismiss,
}: {
  item: ToastItem;
  index: number;
  expanded: boolean;
  now: number;
  /** Arrived after the stack first rendered: rises in. */
  fresh: boolean;
  onDismiss: (id: string) => void;
}) {
  const kind = item.kind ?? 'info';
  const allowed = useMotionAllowed();
  const card = useRef<HTMLDivElement | null>(null);

  // A new front card rises 8 px in four 2 px steps (motion.md recipe 12). Nothing moves after that.
  useLayoutEffect(() => {
    if (!fresh) return;
    const rise = riseIn(card.current);
    return () => rise?.cancel();
    // Only on arrival.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [dx, setDx] = useState(0);
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ x: number; t: number } | null>(null);
  const leaving = useRef(false);

  const visible = expanded || index < SHOWN_COLLAPSED;
  const y = expanded ? index * (TOAST_H + GAP) : index * STACK;
  const inset = expanded ? 0 : index * 4;

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || (event.target as HTMLElement).closest('button')) return;
    drag.current = { x: event.clientX, t: performance.now() };
    setDragging(true);
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    setDx(Math.round((event.clientX - drag.current.x) / 4) * 4);
  };
  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    drag.current = null;
    setDragging(false);
    if (!start) return;
    const raw = event.clientX - start.x;
    const speed = Math.abs(raw) / Math.max(1, performance.now() - start.t);
    if (Math.abs(raw) > 90 || speed > 0.6) {
      leaving.current = true;
      if (!allowed) {
        onDismiss(item.id);
        return;
      }
      setDx((raw >= 0 ? 1 : -1) * 480);
      window.setTimeout(() => onDismiss(item.id), 160);
    } else setDx(0);
  };

  return (
    <li
      className="absolute top-0 list-none transition-[translate,left,right] duration-200 ease-[steps(4,end)]"
      style={{ zIndex: 50 - index, translate: `0 ${y}px`, left: inset, right: inset, pointerEvents: visible ? 'auto' : 'none' }}
    >
      <div
        ref={card}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onKeyDown={(event) => {
          // Escape, Delete or Backspace while focus is inside a card dismisses it.
          if (event.key === 'Escape' || event.key === 'Delete' || event.key === 'Backspace') {
            event.preventDefault();
            event.stopPropagation();
            onDismiss(item.id);
          }
        }}
        className={cn('relative isolate flex cursor-grab touch-pan-y items-center gap-3 px-3 select-none active:cursor-grabbing', !visible && 'invisible')}
        style={{ height: TOAST_H, translate: `${dx}px 0`, transition: dragging ? 'none' : 'translate 160ms steps(4, end)' }}
      >
        <FrameLayer lg shadow={index === 0 || expanded} />
        <div className={cn('flex min-w-0 flex-1 items-center gap-3', !expanded && index > 0 && 'opacity-0')}>
          <span
            className={cn(
              'relative isolate grid size-6 shrink-0 place-items-center',
              kind === 'warning' ? 'text-on-mark' : 'text-ink',
            )}
          >
            <FrameLayer className={kind === 'warning' ? '[--frame-fill:var(--mark)]' : '[--frame-fill:var(--paper-sunken)]'} />
            <PixelIcon name={ICON[kind]} />
          </span>
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <div className="flex items-baseline justify-between gap-2">
              <p className="truncate font-pixel text-px-1 text-ink">{item.title}</p>
              <span className="shrink-0 font-pixel text-px-1 text-ink-faint">{timeAgo(item.createdAt, now)}</span>
            </div>
            {item.message && <p className="truncate text-[13px] leading-5 text-ink-muted">{item.message}</p>}
          </div>
          {item.action && (
            <Button size="sm" onClick={item.action.onAction}>
              {item.action.label}
            </Button>
          )}
          <Button size="icon-sm" variant="ghost" aria-label={`Dismiss ${item.title}`} onClick={() => onDismiss(item.id)}>
            <PixelIcon name="close" />
          </Button>
        </div>
      </div>
    </li>
  );
}

export interface ToastStackProps {
  items: readonly ToastItem[];
  onDismiss: (id: string) => void;
  onClearAll?: () => void;
  /** Called with true while the stack is hovered or focused, so timers can pause. */
  onHoldChange?: (held: boolean) => void;
  title?: string;
  /** Show the title row with Expand and Clear all. */
  header?: boolean;
  /** Start expanded (pinned). */
  defaultExpanded?: boolean;
  /** Reference time, for stable screenshots. */
  now?: number;
  className?: string;
}

export function ToastStack({ items, onDismiss, onClearAll, onHoldChange, title = 'Notifications', header = true, defaultExpanded = false, now: nowProp, className }: ToastStackProps) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [pinned, setPinned] = useState(defaultExpanded);
  const [clock, setClock] = useState(() => Date.now());
  const now = nowProp ?? clock;

  // Rest when idle: the relative times only tick while there are cards and the page is visible.
  const hasItems = items.length > 0;
  useEffect(() => {
    if (nowProp !== undefined || !hasItems) return;
    setClock(Date.now());
    const id = window.setInterval(() => {
      if (!document.hidden) setClock(Date.now());
    }, 15_000);
    return () => window.clearInterval(id);
  }, [nowProp, hasItems]);

  // Cards present at first render are not new; anything after that rises in.
  const seen = useRef<Set<string> | null>(null);
  if (seen.current === null) seen.current = new Set(items.map((t) => t.id));
  const known = seen.current;
  useEffect(() => {
    for (const t of items) known.add(t.id);
  }, [items, known]);

  const held = hovered || focused;
  useEffect(() => onHoldChange?.(held), [held, onHoldChange]);

  const expanded = (held || pinned) && items.length > 1;
  const n = items.length;
  const height = n === 0 ? TOAST_H : expanded ? n * TOAST_H + (n - 1) * GAP : TOAST_H + (Math.min(n, SHOWN_COLLAPSED) - 1) * STACK;

  return (
    <div className={cn('flex w-full max-w-sm flex-col gap-3', className)}>
      {header && (
        <div className="flex items-center justify-between gap-2">
          <p className="font-pixel text-px-1 text-ink">
            {title} <span className="text-ink-faint">({n})</span>
          </p>
          <span className="flex items-center gap-1">
            <Button size="sm" variant="ghost" aria-pressed={pinned} disabled={n < 2} onClick={() => setPinned((p) => !p)}>
              {pinned ? 'Collapse' : 'Expand'}
            </Button>
            {onClearAll && (
              <Button size="sm" variant="ghost" disabled={n === 0} onClick={onClearAll}>
                Clear all
              </Button>
            )}
          </span>
        </div>
      )}
      <section
        aria-label={title}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onFocus={() => setFocused(true)}
        onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFocused(false);
        }}
        className="relative"
      >
        <ol aria-live="polite" aria-relevant="additions" className="relative transition-[height] duration-200 ease-[steps(4,end)]" style={{ height: height + 2 }}>
          {items.map((item, i) => (
            <Toast key={item.id} item={item} index={i} expanded={expanded} now={now} fresh={!known.has(item.id)} onDismiss={onDismiss} />
          ))}
        </ol>
        {n === 0 && (
          <div className="absolute inset-0 isolate flex flex-col items-center justify-center gap-1 text-center">
            <FrameLayer lg className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
            <p className="font-pixel text-px-1 text-ink">All caught up</p>
            <p className="text-[13px] leading-5 text-ink-muted">New notices stack here.</p>
          </div>
        )}
      </section>
      {n > 1 && !expanded && <p className="text-[13px] leading-5 text-ink-faint">Hover to spread them out. Swipe one sideways to dismiss it.</p>}
    </div>
  );
}

/* ------------------------------------------------------------------- hook */

export interface UseToastsOptions {
  /** How many to keep. */
  max?: number;
  /** Auto-dismiss after this many ms. 0 keeps them until dismissed. */
  duration?: number;
}

export function useToasts({ max = 5, duration = 0 }: UseToastsOptions = {}) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const seq = useRef(0);
  const timers = useRef(new Map<string, number>());
  const held = useRef(false);

  const dismiss = useCallback((id: string) => {
    const timer = timers.current.get(id);
    if (timer) window.clearTimeout(timer);
    timers.current.delete(id);
    setItems((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const arm = useCallback(
    (id: string) => {
      if (duration <= 0 || held.current) return;
      timers.current.set(id, window.setTimeout(() => dismiss(id), duration));
    },
    [duration, dismiss],
  );

  const push = useCallback(
    (toast: Omit<ToastItem, 'id' | 'createdAt'> & { id?: string }) => {
      seq.current += 1;
      const id = toast.id ?? `toast-${seq.current}`;
      setItems((prev) => [{ ...toast, id, createdAt: Date.now() }, ...prev.filter((t) => t.id !== id)].slice(0, max));
      arm(id);
      return id;
    },
    [max, arm],
  );

  const clear = useCallback(() => {
    for (const timer of timers.current.values()) window.clearTimeout(timer);
    timers.current.clear();
    setItems([]);
  }, []);

  const itemsRef = useRef(items);
  itemsRef.current = items;
  const hold = useCallback(
    (next: boolean) => {
      held.current = next;
      if (next) {
        for (const timer of timers.current.values()) window.clearTimeout(timer);
        timers.current.clear();
      } else for (const t of itemsRef.current) arm(t.id);
    },
    [arm],
  );

  useEffect(() => {
    const map = timers.current;
    return () => {
      for (const timer of map.values()) window.clearTimeout(timer);
    };
  }, []);

  return { items, push, dismiss, clear, hold };
}

export default ToastStack;
