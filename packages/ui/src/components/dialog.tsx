/*
 * Dialog: a modal window with a focus trap, for the command palette and the
 * Agent and Code permission prompts.
 *
 * Behavior follows the WAI-ARIA dialog pattern and the open/close handling in
 * lumesec's px-command on 21st.dev (https://21st.dev/@lumesec/components/px-command):
 * focus moves in on open and returns on close (unless a command moved it on
 * purpose), Escape closes, a press that starts and ends on the backdrop
 * closes, and the page underneath does not scroll. Changed for FlowShip: a
 * reusable component instead of palette-only code; role dialog or alertdialog;
 * Tab and Shift+Tab cycle inside; focus that escapes is brought back; the dark
 * translucent backdrop becomes a 1-in-4 ink dither (no blur, no alpha); the
 * panel is a stepped .px-frame-lg on a hard shadow; the pop-in spring is a
 * two-step drop (none under reduced motion); an `inline` mode renders the
 * panel in place, without a backdrop or trap, for galleries and screenshots.
 */
import { useEffect, useLayoutEffect, useRef, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { cn } from './cn';
import { DITHER_25, FrameLayer, maskStyle } from './pixel';
import { focusableIn, useReducedMotion } from './hooks';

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
  /** Escape and backdrop presses close. Default true. */
  dismissible?: boolean;
  /** Centered, or near the top like a command palette. */
  placement?: 'center' | 'top';
  /** Render in place: no portal, backdrop, trap or scroll lock. */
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
  dismissible = true,
  placement = 'center',
  inline = false,
  className,
  ...aria
}: DialogProps) {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const pressOnBackdrop = useRef(false);
  const reduced = useReducedMotion();
  const modal = open && !inline;

  // Move focus in, lock scroll, keep focus inside; give it back on close.
  useLayoutEffect(() => {
    if (!modal) return;
    const panel = panelRef.current;
    const returnTo = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const target = initialFocus?.current ?? focusableIn(panel)[0] ?? panel;
    target?.focus({ preventScroll: true });
    const root = document.documentElement;
    const overflow = root.style.overflow;
    root.style.overflow = 'hidden';
    const onFocusIn = (event: FocusEvent) => {
      if (panel && event.target instanceof Node && !panel.contains(event.target)) (focusableIn(panel)[0] ?? panel).focus({ preventScroll: true });
    };
    document.addEventListener('focusin', onFocusIn);
    return () => {
      document.removeEventListener('focusin', onFocusIn);
      root.style.overflow = overflow;
      // A command that moved focus somewhere on purpose keeps it there.
      const now = document.activeElement;
      const lost = !now || now === document.body || (panel?.contains(now) ?? false) || !now.isConnected;
      if (lost && returnTo?.isConnected && returnTo !== document.body) returnTo.focus({ preventScroll: true });
    };
    // initialFocus is read once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [modal]);

  // Two-step drop on open.
  useEffect(() => {
    if (!modal || reduced || !panelRef.current) return;
    const animation = panelRef.current.animate([{ transform: 'translateY(-4px)' }, { transform: 'translateY(0)' }], { duration: 120, easing: 'steps(2, end)' });
    return () => animation.cancel();
  }, [modal, reduced]);

  if (!open) return null;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape' && dismissible && !event.defaultPrevented) {
      event.preventDefault();
      event.stopPropagation();
      onOpenChange(false);
      return;
    }
    if (event.key !== 'Tab' || inline) return;
    const items = focusableIn(panelRef.current);
    const first = items[0];
    const last = items[items.length - 1];
    if (!first || !last) {
      event.preventDefault();
      panelRef.current?.focus();
      return;
    }
    if (event.shiftKey && (document.activeElement === first || document.activeElement === panelRef.current)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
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
      <span aria-hidden className="pointer-events-none absolute inset-0 bg-ink" style={maskStyle(DITHER_25, '2px 2px')} />
      {panel}
    </div>,
    document.body,
  );
}

export default Dialog;
