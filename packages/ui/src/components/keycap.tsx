/*
 * Keycap and Shortcut: keyboard keys drawn as small pixel keys.
 *
 * Patterned on shadcn/ui's Kbd and KbdGroup (https://ui.shadcn.com/docs/components/kbd):
 * a <kbd> per key, a <kbd> around a combination. Changed for FlowShip: a
 * stepped .px-frame with a 2 px bottom lip for depth, Inkstep Mono at 16 px,
 * a `pressed` state that drops the lip (the Fn practice meter uses it), named
 * keys mapped to their Mac symbols with a spoken name for screen readers.
 */
import type { HTMLAttributes, ReactNode } from 'react';
import { cn } from './cn';

const KEYS: Record<string, { glyph: string; name: string }> = {
  cmd: { glyph: '⌘', name: 'Command' },
  command: { glyph: '⌘', name: 'Command' },
  meta: { glyph: '⌘', name: 'Command' },
  opt: { glyph: '⌥', name: 'Option' },
  option: { glyph: '⌥', name: 'Option' },
  alt: { glyph: '⌥', name: 'Option' },
  shift: { glyph: '⇧', name: 'Shift' },
  ctrl: { glyph: '⌃', name: 'Control' },
  control: { glyph: '⌃', name: 'Control' },
  enter: { glyph: '↵', name: 'Return' },
  return: { glyph: '↵', name: 'Return' },
  esc: { glyph: 'esc', name: 'Escape' },
  escape: { glyph: 'esc', name: 'Escape' },
  fn: { glyph: 'fn', name: 'Function' },
  tab: { glyph: '⇥', name: 'Tab' },
  delete: { glyph: '⌫', name: 'Delete' },
  backspace: { glyph: '⌫', name: 'Delete' },
  space: { glyph: 'space', name: 'Space' },
  up: { glyph: '↑', name: 'Up arrow' },
  down: { glyph: '↓', name: 'Down arrow' },
  left: { glyph: '←', name: 'Left arrow' },
  right: { glyph: '→', name: 'Right arrow' },
  capslock: { glyph: '⇪', name: 'Caps Lock' },
};

/** The symbol and spoken name for a key name such as "cmd" or "k". */
export function describeKey(key: string): { glyph: string; name: string } {
  const known = KEYS[key.toLowerCase()];
  if (known) return known;
  return { glyph: key.length === 1 ? key.toUpperCase() : key, name: key.length === 1 ? key.toUpperCase() : key };
}

export interface KeycapProps extends Omit<HTMLAttributes<HTMLElement>, 'children'> {
  /** A key name: "cmd", "option", "fn", "esc", "k". Mapped to its symbol and spoken name. */
  k?: string;
  /** Custom content instead of `k`. */
  children?: ReactNode;
  /** Held down: the lip drops and the cap sinks one pixel. */
  pressed?: boolean;
  size?: 'sm' | 'md';
}

export function Keycap({ k, children, pressed = false, size = 'md', className, ...props }: KeycapProps) {
  const key = k ? describeKey(k) : null;
  return (
    <kbd
      data-pressed={pressed || undefined}
      className={cn(
        'relative isolate inline-flex shrink-0 items-center justify-center font-pixel text-px-1 text-ink',
        size === 'sm' ? 'h-5 min-w-5 px-1 pb-[2px]' : 'h-6 min-w-6 px-1.5 pb-[2px]',
        pressed && 'translate-y-px pb-px',
        className,
      )}
      {...props}
    >
      <span
        aria-hidden
        className={cn(
          'px-frame pointer-events-none absolute inset-0 -z-10',
          pressed
            ? '[--frame-fill:var(--paper-sunken)]'
            : 'before:[box-shadow:inset_0_0_0_1px_var(--frame-color),inset_0_-2px_0_var(--frame-color)]',
        )}
      />
      {key ? (
        <>
          <span aria-hidden>{key.glyph}</span>
          <span className="sr-only">{key.name}</span>
        </>
      ) : (
        children
      )}
    </kbd>
  );
}

export interface ShortcutProps extends Omit<HTMLAttributes<HTMLElement>, 'children'> {
  /** Key names in order, for example ["cmd", "shift", "k"]. */
  keys: readonly string[];
  size?: 'sm' | 'md';
  /** Keys currently held, by index, for live practice meters. */
  pressed?: readonly boolean[];
}

/** A key combination: one <kbd> around a <kbd> per key, as HTML specifies. */
export function Shortcut({ keys, size = 'md', pressed, className, ...props }: ShortcutProps) {
  return (
    <kbd className={cn('inline-flex items-center gap-1 font-normal', className)} {...props}>
      {keys.map((key, i) => (
        <Keycap key={`${key}-${i}`} k={key} size={size} pressed={pressed?.[i]} />
      ))}
    </kbd>
  );
}

export default Keycap;
