/*
 * Small building blocks shared by the main window's screens: headings with
 * their supporting text after them, framed panels, settings rows, a radio
 * card group, key combinations, and quiet notes. Everything sits on the
 * pixel components in packages/ui and uses tokens only.
 */
import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { cn } from '@ui/components/cn';
import { Button } from '@ui/components/button';
import { Keycap } from '@ui/components/keycap';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import type { KeySpec } from './format';

/* ------------------------------------------------------------ focus */

/**
 * Moves focus once the next render has committed, for example back to the
 * button that opened a form after the form unmounts. Runs in an effect, so it
 * never races React or waits on animation frames.
 */
export function useFocusAfterRender(): (target: () => HTMLElement | null | undefined) => void {
  const pending = useRef<(() => HTMLElement | null | undefined) | null>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const get = pending.current;
    if (!get) return;
    pending.current = null;
    get()?.focus({ preventScroll: false });
  }, [tick]);
  return useCallback((target) => {
    pending.current = target;
    setTick((t) => t + 1);
  }, []);
}

/* ------------------------------------------------------------ layout */

/**
 * The column every page sits in: comfortable line lengths, wider for lists
 * with a detail pane. Pages are sized to fit the window at its default size
 * (980 x 660) without scrolling; smaller windows and larger text scroll.
 */
export function Screen({ children, wide = false, className }: { children: ReactNode; wide?: boolean; className?: string }) {
  return <div className={cn('mx-auto w-full px-8 pt-1 pb-6', wide ? 'max-w-[1080px]' : 'max-w-[720px]', className)}>{children}</div>;
}

/* ------------------------------------------------------------ headings */

export interface ScreenHeaderProps {
  title: ReactNode;
  /** Right after the title: where the page runs (RunsWhere). */
  marker?: ReactNode;
  /** Supporting text, shown after the heading. */
  children?: ReactNode;
  /** Buttons on the heading row. */
  actions?: ReactNode;
  className?: string;
}

/** The screen's h1 in Inkstep Display 40, with its supporting text after it. */
export function ScreenHeader({ title, marker, children, actions, className }: ScreenHeaderProps) {
  return (
    <header className={cn('flex flex-col gap-2 pb-5', className)}>
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <div className="min-w-0">
          <h1 tabIndex={-1} className="inline font-display text-disp-2 text-ink">
            {title}
          </h1>
          {marker && <span className="ml-2 inline-block align-middle">{marker}</span>}
        </div>
        {actions && <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {children && <div className="flex max-w-[62ch] flex-col gap-2 text-[15px] leading-6 text-ink-muted">{children}</div>}
    </header>
  );
}

export interface SectionProps {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  id?: string;
  /** Id for the heading, so the section and outside controls can point at it. */
  headingId?: string;
  className?: string;
  children?: ReactNode;
}

/** A titled part of a screen: h2 in Inkstep Display 20, then its description. */
export function Section({ title, description, actions, id, headingId, className, children }: SectionProps) {
  const auto = useId();
  const hid = headingId ?? `${auto}h`;
  return (
    <section id={id} aria-labelledby={hid} className={cn('flex flex-col gap-4', className)}>
      <div className="flex flex-wrap items-end justify-between gap-x-4 gap-y-2">
        <div className="flex min-w-0 max-w-[62ch] flex-col gap-2">
          <h2 id={hid} tabIndex={-1} className="font-display text-disp-1 text-ink">
            {title}
          </h2>
          {description && <div className="text-[14px] leading-6 text-ink-muted">{description}</div>}
        </div>
        {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
      </div>
      {children}
    </section>
  );
}

/* ------------------------------------------------------------ surfaces */

export interface PanelProps {
  children: ReactNode;
  /** raised: a card. sunken: a well. quiet: a card with a hairline frame. */
  tone?: 'raised' | 'sunken' | 'quiet';
  className?: string;
}

/** A framed surface with two-step corners. The frame is a layer, so focus rings inside are never clipped. */
export function Panel({ children, tone = 'raised', className }: PanelProps) {
  return (
    <div className={cn('relative isolate', className)}>
      <FrameLayer
        lg
        className={cn(tone === 'sunken' && '[--frame-fill:var(--paper-sunken)]', tone === 'quiet' && '[--frame-color:var(--rule)] [--frame-fill:var(--paper-raised)]')}
      />
      {children}
    </div>
  );
}

/** The dotted pixel rule between rows. */
export function Rule({ className }: { className?: string }) {
  return <div aria-hidden className={cn('px-rule', className)} />;
}

/* ------------------------------------------------------------ text */

/** A button that reads as a link inside running text. */
export function LinkButton({ children, onClick, className }: { children: ReactNode; onClick: () => void; className?: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn('cursor-pointer text-left text-ink underline decoration-1 underline-offset-4 hover:decoration-2', className)}
    >
      {children}
    </button>
  );
}

/** A highlighted warning line: the warning glyph plus text on mark. Never red. */
export function MarkNote({ children, className, icon = 'warning' }: { children: ReactNode; className?: string; icon?: IconName }) {
  return (
    <p className={cn('flex items-start gap-2 text-[13px] leading-5 text-ink', className)}>
      <PixelIcon name={icon} className="mt-[2px] shrink-0" />
      <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{children}</span>
    </p>
  );
}

/** A quiet note with an icon. */
export function Note({ children, icon = 'info', className }: { children: ReactNode; icon?: IconName; className?: string }) {
  return (
    <p className={cn('flex items-start gap-2 text-[13px] leading-5 text-ink-muted', className)}>
      <PixelIcon name={icon} className="mt-[2px] shrink-0 text-ink-muted" />
      <span className="min-w-0">{children}</span>
    </p>
  );
}

/* ------------------------------------------------------------ keys */

/** A key or a combination of keys as pixel keycaps, with spoken names. */
export function Keys({ keys, size = 'md', className }: { keys: readonly KeySpec[]; size?: 'sm' | 'md'; className?: string }) {
  return (
    <kbd className={cn('inline-flex shrink-0 items-center gap-1 font-normal', className)}>
      {keys.map((k, i) => (
        <span key={`${k.glyph}-${i}`} className="inline-flex items-center gap-1">
          {i > 0 && <span className="sr-only"> plus </span>}
          <Keycap size={size}>
            <span aria-hidden>{k.glyph}</span>
            <span className="sr-only">{k.name}</span>
          </Keycap>
        </span>
      ))}
    </kbd>
  );
}

/* ------------------------------------------------------------ settings rows */

export interface RowIds {
  controlId: string;
  labelId: string;
  descriptionId: string | undefined;
}

export interface SettingRowProps {
  label: ReactNode;
  description?: ReactNode;
  /** Rendered with the ids that wire the control to its label and description. */
  children: (ids: RowIds) => ReactNode;
  /** Use a plain span for the label when the control is not labelable (sliders, groups). */
  labelAs?: 'label' | 'span';
  /** Put the control under the text instead of beside it. */
  stacked?: boolean;
  /** More content under the row (notes, progress). */
  footer?: ReactNode;
  disabled?: boolean;
  className?: string;
}

/** A setting: its name and a plain description on the left, the control on the right. */
export function SettingRow({ label, description, children, labelAs = 'label', stacked = false, footer, disabled, className }: SettingRowProps) {
  const base = useId();
  const ids: RowIds = { controlId: `${base}c`, labelId: `${base}l`, descriptionId: description ? `${base}d` : undefined };
  const labelClass = cn('font-pixel text-px-1', disabled ? 'text-ink-faint' : 'text-ink');
  return (
    <div className={cn('flex flex-col gap-3 py-3', className)}>
      <div className={cn('flex gap-x-6 gap-y-3', stacked ? 'flex-col' : 'flex-wrap items-start justify-between')}>
        <div className="flex min-w-[12rem] flex-1 flex-col gap-1.5">
          {labelAs === 'label' ? (
            <label id={ids.labelId} htmlFor={ids.controlId} className={cn(labelClass, !disabled && 'cursor-pointer')}>
              {label}
            </label>
          ) : (
            <span id={ids.labelId} className={labelClass}>
              {label}
            </span>
          )}
          {description && (
            <div id={ids.descriptionId} className="max-w-[56ch] text-[13px] leading-5 text-ink-muted">
              {description}
            </div>
          )}
        </div>
        <div className={cn('flex min-w-0 items-center', stacked ? 'w-full' : 'shrink-0')}>{children(ids)}</div>
      </div>
      {footer}
    </div>
  );
}

/* ------------------------------------------------------------ radio cards */

export interface RadioCardOption<V extends string> {
  value: V;
  label: ReactNode;
  description?: ReactNode;
  disabled?: boolean;
}

export interface RadioCardsProps<V extends string> {
  options: readonly RadioCardOption<V>[];
  value: V | undefined;
  onValueChange: (value: V) => void;
  'aria-labelledby'?: string;
  'aria-label'?: string;
  'aria-describedby'?: string;
  className?: string;
}

/**
 * A radio group whose options carry a sentence each. Arrow keys move and
 * select (the WAI-ARIA radio group pattern); only the chosen option is in the
 * tab order.
 */
export function RadioCards<V extends string>({ options, value, onValueChange, className, ...aria }: RadioCardsProps<V>) {
  const refs = useRef(new Map<V, HTMLButtonElement>());
  const enabled = options.filter((o) => !o.disabled);
  const tabStop = enabled.some((o) => o.value === value) ? value : enabled[0]?.value;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const keys = ['ArrowDown', 'ArrowRight', 'ArrowUp', 'ArrowLeft', 'Home', 'End'];
    if (!keys.includes(event.key) || enabled.length === 0) return;
    event.preventDefault();
    const index = Math.max(0, enabled.findIndex((o) => o.value === value));
    let next: RadioCardOption<V> | undefined;
    if (event.key === 'Home') next = enabled[0];
    else if (event.key === 'End') next = enabled[enabled.length - 1];
    else {
      const dir = event.key === 'ArrowDown' || event.key === 'ArrowRight' ? 1 : -1;
      next = enabled[(index + dir + enabled.length) % enabled.length];
    }
    if (!next) return;
    onValueChange(next.value);
    refs.current.get(next.value)?.focus();
  };

  return (
    <div role="radiogroup" onKeyDown={onKeyDown} className={cn('flex flex-col gap-2', className)} {...aria}>
      {options.map((option) => {
        const checked = option.value === value;
        return (
          <button
            key={option.value}
            ref={(node) => {
              if (node) refs.current.set(option.value, node);
              else refs.current.delete(option.value);
            }}
            type="button"
            role="radio"
            aria-checked={checked}
            disabled={option.disabled}
            tabIndex={option.value === tabStop ? 0 : -1}
            onClick={() => onValueChange(option.value)}
            className="group/radio relative isolate flex w-full cursor-pointer items-start gap-3 px-3 py-3 text-left disabled:cursor-not-allowed"
          >
            <FrameLayer
              className={cn(
                checked
                  ? '[--frame-fill:var(--paper-raised)]'
                  : '[--frame-color:var(--rule)] [--frame-fill:transparent] group-hover/radio:[--frame-fill:var(--paper-raised)] group-disabled/radio:[--frame-fill:transparent]',
              )}
            />
            <span aria-hidden className="relative isolate mt-[2px] grid size-3 shrink-0 place-items-center">
              <FrameLayer className={cn('[--frame-fill:var(--paper-sunken)]', option.disabled && '[--frame-color:var(--ink-faint)]')} />
              {checked && <span className="block size-1.5 bg-ink" />}
            </span>
            <span className="flex min-w-0 flex-col gap-1">
              <span className={cn('font-pixel text-px-1', option.disabled ? 'text-ink-faint' : 'text-ink')}>{option.label}</span>
              {option.description && <span className="text-[13px] leading-5 text-ink-muted">{option.description}</span>}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------ actions */

/** Copies text and says so for a moment. */
export function CopyButton({ onCopy, label = 'Copy', size = 'sm', variant = 'secondary', ariaLabel }: { onCopy: () => Promise<void> | void; label?: string; size?: 'sm' | 'md'; variant?: 'secondary' | 'ghost'; ariaLabel?: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(t);
  }, [copied]);
  return (
    <>
      <Button
        size={size}
        variant={variant}
        aria-label={ariaLabel}
        icon={<PixelIcon name={copied ? 'check' : 'copy'} />}
        onClick={async () => {
          await onCopy();
          setCopied(true);
        }}
      >
        {copied ? 'Copied' : label}
      </Button>
      <span aria-live="polite" className="sr-only">
        {copied ? 'Copied to the clipboard' : ''}
      </span>
    </>
  );
}

/** Writes text to the clipboard in the browser preview. Native builds copy through the bridge. */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    /* Clipboard access can be refused; the bridge copy still ran. */
  }
}

/* ------------------------------------------------------------ numbers */

/** A number in Inkstep Mono 32 with its label after it. */
export function Stat({ value, label, className }: { value: ReactNode; label: ReactNode; className?: string }) {
  return (
    <div className={cn('relative isolate flex min-w-0 flex-col gap-2 px-4 py-3', className)}>
      <FrameLayer lg className="[--frame-color:var(--rule)]" />
      <span className="font-pixel text-px-2 text-ink tabular-nums">{value}</span>
      <span className="text-[13px] leading-5 text-ink-muted">{label}</span>
    </div>
  );
}
