/*
 * Dialog: a modal window with a focus trap, for the command palette, the
 * Agent and Code permission prompts, and confirmations.
 *
 * Behavior follows the WAI-ARIA dialog pattern and the open/close handling in
 * lumesec's px-command on 21st.dev (https://21st.dev/@lumesec/components/px-command):
 * focus moves in on open and returns on close (unless a command moved it on
 * purpose), Escape closes, a press that starts and ends on the backdrop
 * closes, and the page underneath does not scroll. Changed for FlowShip: a
 * reusable component instead of palette-only code; role dialog or alertdialog;
 * Tab and Shift+Tab cycle inside; focus that escapes is brought back; the
 * translucent scrim becomes the dithered veil (motion.tsx); the panel is a
 * stepped .px-frame-lg on a hard shadow; an `inline` mode renders the panel in
 * place for galleries and screenshots.
 *
 * Motion (docs/design/motion.md, recipe 2): when the dialog knows what opened
 * it (`origin`), four 1 px outlines travel from that element to the panel, one
 * per 50 ms frame, and the panel appears whole at 200 ms, then takes focus.
 * Without an origin it drops in over two frames (-4, -2, 0 px). Closing is
 * instant. With reduced motion or the motion switch off it simply appears.
 */
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { cn } from './cn';
import { FrameLayer } from './pixel';
import { DitherVeil, dropIn, outlineFrames, rectOf, zoomRects } from './motion';
import { focusableIn, motionAllowed } from './hooks';

/** Locks page scroll while `active`. */
export function useScrollLock(active: boolean): void {
  useLayoutEffect(() => {
    if (!active) return;
    const root = document.documentElement;
    const overflow = root.style.overflow;
    root.style.overflow = 'hidden';
    return () => {
      root.style.overflow = overflow;
    };
  }, [active]);
}

/**
 * Keeps keyboard focus inside `ref` while `active`: Tab and Shift+Tab cycle
 * through its focusable elements, and focus that lands outside is brought back.
 */
export function useFocusTrap(ref: RefObject<HTMLElement | null>, active: boolean): void {
  useEffect(() => {
    if (!active) return;
    const onFocusIn = (event: FocusEvent) => {
      const box = ref.current;
      if (box && event.target instanceof Node && !box.contains(event.target)) (focusableIn(box)[0] ?? box).focus({ preventScroll: true });
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      const box = ref.current;
      if (event.key !== 'Tab' || !box || event.defaultPrevented) return;
      const items = focusableIn(box);
      const first = items[0];
      const last = items[items.length - 1];
      if (!first || !last) {
        event.preventDefault();
        box.focus();
      } else if (event.shiftKey && (document.activeElement === first || document.activeElement === box)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [ref, active]);
}

export interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  children: ReactNode;
  /** alertdialog for prompts that need an answer. */
  role?: 'dialog' | 'alertdialog';
  'aria-label'?: string;
  'aria-labelledby'?: string;
  'aria-describedby'?: string;
  /** Receives focus on open. Defaults to the first focusable element, then the panel. */
  initialFocus?: RefObject<HTMLElement | null>;
  /**
   * What opened the dialog (a trigger element, a ref to one, or a rectangle).
   * When set, outlines travel from it to the panel before the panel shows.
   */
  origin?: Element | DOMRect | RefObject<Element | null> | null;
  /** Escape and backdrop presses close. Default true. */
  dismissible?: boolean;
  /** Centered, or near the top like a command palette. */
  placement?: 'center' | 'top';
  /** Render in place: no portal, veil, trap, scroll lock or motion. */
  inline?: boolean;
  /** Classes for the panel (width, padding). */
  className?: string;
}

export function Dialog({
  open,
  onOpenChange,
  children,
  role = 'dialog',
  initialFocus,
  origin,
  dismissible = true,
  placement = 'center',
  inline = false,
  className,
  ...aria
}: DialogProps) {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const pressOnBackdrop = useRef(false);
  const modal = open && !inline;
  const [revealed, setRevealed] = useState(false);

  // Open: remember where focus was, then outline from the origin or drop in. Close: give focus back.
  useLayoutEffect(() => {
    if (!modal) return;
    const panel = panelRef.current;
    const returnTo = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const from = rectOf(origin);
    let cancelled = false;
    if (from && panel && motionAllowed()) {
      setRevealed(false);
      void outlineFrames(zoomRects(from, panel.getBoundingClientRect())).then(() => {
        if (!cancelled) setRevealed(true);
      });
    } else {
      setRevealed(true);
      dropIn(panel);
    }
    return () => {
      cancelled = true;
      setRevealed(false);
      // A command that moved focus somewhere on purpose keeps it there.
      const now = document.activeElement;
      const lost = !now || now === document.body || (panel?.contains(now) ?? false) || !now.isConnected;
      if (lost && returnTo?.isConnected && returnTo !== document.body) returnTo.focus({ preventScroll: true });
    };
    // origin is read once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [modal]);

  // Focus moves in once the panel is showing.
  useLayoutEffect(() => {
    if (!modal || !revealed) return;
    const panel = panelRef.current;
    const target = initialFocus?.current ?? focusableIn(panel)[0] ?? panel;
    target?.focus({ preventScroll: true });
    // initialFocus is read once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [modal, revealed]);

  useScrollLock(modal);
  useFocusTrap(panelRef, modal && revealed);

  if (!open) return null;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape' && dismissible && !event.defaultPrevented) {
      event.preventDefault();
      event.stopPropagation();
      onOpenChange(false);
    }
  };

  const panel = (
    <div
      ref={panelRef}
      role={role}
      aria-modal={inline ? undefined : true}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      className={cn('relative isolate w-[min(480px,100%)] text-ink outline-none', className)}
      style={modal && !revealed ? { visibility: 'hidden' } : undefined}
      {...aria}
    >
      <FrameLayer lg shadow />
      {children}
    </div>
  );

  if (inline) return panel;

  return createPortal(
    <div
      className={cn('fixed inset-0 z-[1000] grid justify-items-center p-4', placement === 'top' ? 'items-start pt-[max(12vh,24px)]' : 'items-center')}
      onPointerDown={(event) => {
        pressOnBackdrop.current = event.target === event.currentTarget;
      }}
      onClick={(event) => {
        // Close on a click that started and ended on the backdrop, so a drag out of the panel does not close it.
        if (dismissible && pressOnBackdrop.current && event.target === event.currentTarget) onOpenChange(false);
        pressOnBackdrop.current = false;
      }}
    >
      <DitherVeil />
      {panel}
    </div>,
    document.body,
  );
}

export default Dialog;
