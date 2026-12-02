/*
 * Small parts shared by the onboarding steps: framed cards, the "simulated"
 * note for the browser preview, problem lines, lesson ticks, and the keycaps
 * for whichever key the person holds to talk.
 */
import { useSyncExternalStore, type ReactNode } from 'react';
import type { PushKey } from '@/bridge/types';
import { Keycap } from '@ui/components/keycap';
import { FrameLayer, PixelGlyph } from '@ui/components/pixel';
import { cn } from '@ui/components/cn';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';

/** True while the media query matches. Server and first paint assume it does not. */
export function useMediaQuery(query: string): boolean {
  return useSyncExternalStore(
    (notify) => {
      const list = window.matchMedia(query);
      list.addEventListener('change', notify);
      return () => list.removeEventListener('change', notify);
    },
    () => window.matchMedia(query).matches,
    () => false,
  );
}

/** A framed panel on raised paper. `as="li"` for list rows. */
export function Card({
  children,
  className,
  as: Tag = 'div',
  quiet = false,
  lg = false,
  shadow = false,
}: {
  children: ReactNode;
  className?: string;
  as?: 'div' | 'li' | 'section';
  /** Sunken fill and a faint frame, for finished or secondary rows. */
  quiet?: boolean;
  lg?: boolean;
  shadow?: boolean;
}) {
  return (
    <Tag className={cn('relative isolate', className)}>
      <FrameLayer lg={lg} shadow={shadow} className={quiet ? '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]' : undefined} />
      {children}
    </Tag>
  );
}

/** A label in Inkstep Mono. */
export function Label({ children, className, id }: { children: ReactNode; className?: string; id?: string }) {
  return (
    <span id={id} className={cn('font-pixel text-px-1 text-ink', className)}>
      {children}
    </span>
  );
}

/** Browser preview only: says plainly what is pretend on this screen. */
export function SimulatedNote({ children, className }: { children: ReactNode; className?: string }) {
  const { native } = useOnboarding();
  if (native) return null;
  return (
    <p className={cn('flex items-start gap-2 text-[13px] leading-5 text-ink-muted', className)}>
      <PixelIcon name="info" className="mt-[2px] shrink-0 text-ink" />
      <span>
        <span className="font-semibold text-ink">Simulated in this preview.</span> {children}
      </span>
    </p>
  );
}

/** A problem worth reading: warning glyph plus a mark highlight. Never red. */
export function Problem({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <p role="alert" className={cn('flex items-start gap-2 text-[13px] leading-5 text-ink', className)}>
      <PixelIcon name="warning" className="mt-[2px] shrink-0" />
      <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{children}</span>
    </p>
  );
}

/** A line with a leading pixel icon. */
export function IconLine({ icon, children, className }: { icon: IconName; children: ReactNode; className?: string }) {
  return (
    <p className={cn('flex items-start gap-3 text-[14px] leading-5 text-ink', className)}>
      <PixelIcon name={icon} className="mt-[2px] shrink-0" />
      <span className="min-w-0">{children}</span>
    </p>
  );
}

/**
 * Done, not yet, or needs attention, told apart by shape like the Stepper's
 * markers: a solid ink box with a check, an empty sunken box, or a mark box with "!".
 */
export function Tick({ done, attention = false, label }: { done: boolean; attention?: boolean; label?: string }) {
  const warn = !done && attention;
  return (
    <span className={cn('relative isolate grid size-6 shrink-0 place-items-center', done ? 'text-paper' : warn ? 'text-on-mark' : 'text-ink-faint')}>
      <FrameLayer
        className={
          done ? '[--frame-fill:var(--ink)]' : warn ? '[--frame-fill:var(--mark)]' : '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]'
        }
      />
      {done && <PixelIcon name="check" />}
      {warn && <PixelGlyph name="bang" />}
      <span className="sr-only">{label ?? (done ? 'Done' : warn ? 'Needs attention' : 'Not tried yet')}</span>
    </span>
  );
}

/** A custom keycap with separate visible and spoken text. */
function NamedKey({ glyph, name, pressed, size }: { glyph: string; name: string; pressed?: boolean; size?: 'sm' | 'md' }) {
  return (
    <Keycap pressed={pressed} size={size}>
      <span aria-hidden>{glyph}</span>
      <span className="sr-only">{name}</span>
    </Keycap>
  );
}

/** The key (or keys) held to talk, drawn as keycaps. */
export function PushKeycaps({ pushKey, pressed = false, size = 'md' }: { pushKey: PushKey; pressed?: boolean; size?: 'sm' | 'md' }) {
  switch (pushKey) {
    case 'fn':
      return <Keycap k="fn" pressed={pressed} size={size} />;
    case 'right-option':
      return <NamedKey glyph={'right ⌥'} name="right Option" pressed={pressed} size={size} />;
    case 'right-command':
      return <NamedKey glyph={'right ⌘'} name="right Command" pressed={pressed} size={size} />;
    case 'f19':
      return <NamedKey glyph="F19" name="F19" pressed={pressed} size={size} />;
    case 'ctrl-win':
      return (
        <kbd className="inline-flex items-center gap-1 font-normal">
          <NamedKey glyph="Ctrl" name="Control" pressed={pressed} size={size} />
          <NamedKey glyph="Win" name="Windows key" pressed={pressed} size={size} />
        </kbd>
      );
  }
}

/** A plain-text keycap for keys Keycap does not name, such as the backquote stand-in. */
export function TextKeycap({ glyph, name, size = 'md' }: { glyph: string; name: string; size?: 'sm' | 'md' }) {
  return <NamedKey glyph={glyph} name={name} size={size} />;
}
