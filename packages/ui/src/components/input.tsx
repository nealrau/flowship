/*
 * Field, Input, Textarea and Select: text entry and single choice.
 *
 * The pixel border idea comes from "8-bit Input" by theorcdev on 21st.dev
 * (https://21st.dev/@theorcdev/components/8bit-input, from 8bitcn.com): a
 * shadcn Input wrapped in a hard-edged frame whose corners are notched by
 * drawing the top/bottom and left/right borders as separate layers. Kept: a
 * wrapper that draws the frame while the native <input> stays a plain,
 * borderless, transparent field with every native prop passed through.
 * Changed for FlowShip: the 6 px borders become the 1 px stepped .px-frame on a
 * paper-sunken well; the retro font variant is dropped (entry text is the
 * system font; labels are Inkstep Mono); focus draws the theme's 2 px ink
 * outline around the whole well; errors use a mark underline plus a
 * highlighted message with a warning glyph, never red; a Field wires label,
 * hint and error to the control with ids. Textarea and Select are new in the
 * same style; Select is a select-only combobox (WAI-ARIA APG pattern) with
 * arrow keys, Home, End, Page Up and Down, type-ahead, Escape and Tab.
 */
import {
  createContext,
  forwardRef,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentPropsWithoutRef,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { FrameLayer } from './pixel';
import { mergeRefs, useControllableState } from './hooks';

/* ------------------------------------------------------------------ field */

interface FieldContextValue {
  id: string;
  labelId: string;
  describedBy?: string;
  invalid: boolean;
  disabled?: boolean;
}

const FieldContext = createContext<FieldContextValue | null>(null);

/** The surrounding Field's ids and state, if any. */
export function useField(): FieldContextValue | null {
  return useContext(FieldContext);
}

export interface FieldProps {
  label: ReactNode;
  hint?: ReactNode;
  /** An error message. Its presence marks the control invalid. */
  error?: ReactNode;
  required?: boolean;
  disabled?: boolean;
  /** Id for the control. Generated when omitted. */
  id?: string;
  className?: string;
  children: ReactNode;
}

export function Field({ label, hint, error, required, disabled, id: idProp, className, children }: FieldProps) {
  const auto = useId();
  const id = idProp ?? `${auto}control`;
  const labelId = `${auto}label`;
  const hintId = `${auto}hint`;
  const errorId = `${auto}error`;
  const describedBy = [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(' ') || undefined;
  return (
    <FieldContext.Provider value={{ id, labelId, describedBy, invalid: Boolean(error), disabled }}>
      <div className={cn('flex min-w-0 flex-col gap-2', className)}>
        <label id={labelId} htmlFor={id} className={cn('font-pixel text-px-1', disabled ? 'text-ink-faint' : 'text-ink')}>
          {label}
          {required && <span aria-hidden className="text-ink-muted"> *</span>}
        </label>
        {children}
        {hint && (
          <p id={hintId} className="text-[13px] leading-5 text-ink-muted">
            {hint}
          </p>
        )}
        {error && (
          <p id={errorId} className="flex items-start gap-2 text-[13px] leading-5 text-ink">
            <PixelIcon name="warning" className="mt-[2px]" />
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{error}</span>
          </p>
        )}
      </div>
    </FieldContext.Provider>
  );
}

/* ------------------------------------------------------------------- well */

// The frame paints on ::before (theme.css), so the underline must too.
const INVALID = 'before:[box-shadow:inset_0_0_0_1px_var(--frame-color),inset_0_-3px_0_var(--mark)]';
const FOCUS_RING = 'outline-2 outline-offset-2 outline-ink outline-solid';

function wellFrame({ invalid, disabled, readOnly }: { invalid?: boolean; disabled?: boolean; readOnly?: boolean }) {
  return cn(
    readOnly ? '[--frame-fill:var(--paper)] [--frame-color:var(--ink-faint)]' : '[--frame-fill:var(--paper-sunken)]',
    disabled && '[--frame-color:var(--ink-faint)]',
    invalid && INVALID,
  );
}

export interface InputProps extends ComponentPropsWithoutRef<'input'> {
  invalid?: boolean;
  /** A glyph or label inside the well, before the text. */
  leading?: ReactNode;
  /** Something inside the well, after the text: a Keycap, a clear button. */
  trailing?: ReactNode;
  wrapperClassName?: string;
  /** Pins the focus ring for the gallery and screenshots. */
  demoState?: 'focus';
}

export const Input = forwardRef<HTMLInputElement, InputProps>(function Input(
  { invalid, leading, trailing, wrapperClassName, demoState, className, id, disabled, readOnly, 'aria-describedby': describedBy, ...props },
  ref,
) {
  const field = useField();
  const isInvalid = invalid ?? field?.invalid ?? false;
  const isDisabled = disabled ?? field?.disabled;
  return (
    <span
      className={cn(
        'relative isolate flex h-8 w-full min-w-0 items-center gap-2 px-2',
        'has-[input:focus-visible]:outline-2 has-[input:focus-visible]:outline-offset-2 has-[input:focus-visible]:outline-ink has-[input:focus-visible]:outline-solid',
        demoState === 'focus' && FOCUS_RING,
        isDisabled && 'cursor-not-allowed',
        wrapperClassName,
      )}
    >
      <FrameLayer className={wellFrame({ invalid: isInvalid, disabled: isDisabled, readOnly })} />
      {leading && <span className={cn('flex shrink-0 items-center', isDisabled ? 'text-ink-faint' : 'text-ink-muted')}>{leading}</span>}
      <input
        ref={ref}
        id={id ?? field?.id}
        disabled={isDisabled}
        readOnly={readOnly}
        aria-invalid={isInvalid || undefined}
        aria-describedby={describedBy ?? field?.describedBy}
        className={cn(
          'h-full min-w-0 flex-1 bg-transparent text-[14px] leading-5 text-ink outline-none placeholder:text-ink-faint',
          'disabled:cursor-not-allowed disabled:text-ink-faint [&::-webkit-search-cancel-button]:hidden',
          className,
        )}
        {...props}
      />
      {trailing && <span className="flex shrink-0 items-center">{trailing}</span>}
    </span>
  );
});

/* --------------------------------------------------------------- textarea */

export interface TextareaProps extends ComponentPropsWithoutRef<'textarea'> {
  invalid?: boolean;
  /** Grow with the text, up to maxRows, instead of showing a resize grip. */
  autoGrow?: boolean;
  maxRows?: number;
  wrapperClassName?: string;
  demoState?: 'focus';
}

const LINE = 20;
const PAD_Y = 8;

export const Textarea = forwardRef<HTMLTextAreaElement, TextareaProps>(function Textarea(
  { invalid, autoGrow = false, maxRows = 10, rows = 3, wrapperClassName, demoState, className, id, disabled, readOnly, onInput, value, 'aria-describedby': describedBy, ...props },
  ref,
) {
  const field = useField();
  const isInvalid = invalid ?? field?.invalid ?? false;
  const isDisabled = disabled ?? field?.disabled;
  const inner = useRef<HTMLTextAreaElement | null>(null);

  const fit = useCallback(() => {
    const el = inner.current;
    if (!el || !autoGrow) return;
    const max = maxRows * LINE + PAD_Y * 2;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, max)}px`;
    el.style.overflowY = el.scrollHeight > max ? 'auto' : 'hidden';
  }, [autoGrow, maxRows]);

  useLayoutEffect(fit, [fit, value]);

  return (
    <span
      className={cn(
        'relative isolate flex w-full min-w-0',
        'has-[textarea:focus-visible]:outline-2 has-[textarea:focus-visible]:outline-offset-2 has-[textarea:focus-visible]:outline-ink has-[textarea:focus-visible]:outline-solid',
        demoState === 'focus' && FOCUS_RING,
        wrapperClassName,
      )}
    >
      <FrameLayer className={wellFrame({ invalid: isInvalid, disabled: isDisabled, readOnly })} />
      <textarea
        ref={mergeRefs(ref, inner)}
        id={id ?? field?.id}
        rows={rows}
        value={value}
        disabled={isDisabled}
        readOnly={readOnly}
        aria-invalid={isInvalid || undefined}
        aria-describedby={describedBy ?? field?.describedBy}
        onInput={(event) => {
          onInput?.(event);
          fit();
        }}
        className={cn(
          'block w-full resize-none bg-transparent px-2 py-2 text-[14px] leading-5 text-ink outline-none placeholder:text-ink-faint',
          'disabled:cursor-not-allowed disabled:text-ink-faint',
          className,
        )}
        {...props}
      />
    </span>
  );
});

/* ----------------------------------------------------------------- select */

export interface SelectOption<V extends string = string> {
  value: V;
  label: string;
  /** Quiet text at the end of the row, such as a size. */
  hint?: string;
  disabled?: boolean;
}

export interface SelectProps<V extends string = string> {
  options: readonly SelectOption<V>[];
  value?: V | null;
  defaultValue?: V | null;
  onValueChange?: (value: V) => void;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  placeholder?: string;
  disabled?: boolean;
  invalid?: boolean;
  /** Form field name for a hidden input. */
  name?: string;
  id?: string;
  'aria-label'?: string;
  'aria-labelledby'?: string;
  'aria-describedby'?: string;
  className?: string;
  demoState?: 'focus';
  ref?: Ref<HTMLButtonElement>;
}

export function Select<V extends string = string>({
  options,
  value: valueProp,
  defaultValue = null,
  onValueChange,
  open: openProp,
  defaultOpen = false,
  onOpenChange,
  placeholder = 'Choose one',
  disabled,
  invalid,
  name,
  id,
  'aria-label': ariaLabel,
  'aria-labelledby': ariaLabelledby,
  'aria-describedby': ariaDescribedby,
  className,
  demoState,
  ref,
}: SelectProps<V>) {
  const field = useField();
  const isInvalid = invalid ?? field?.invalid ?? false;
  const isDisabled = disabled ?? field?.disabled ?? false;
  const [value, setValue] = useControllableState<V | null>({
    value: valueProp,
    defaultValue,
    onChange: (next) => {
      if (next !== null) onValueChange?.(next);
    },
  });
  const [open, setOpen] = useControllableState({ value: openProp, defaultValue: defaultOpen, onChange: onOpenChange });
  const selectedIndex = options.findIndex((o) => o.value === value);
  const enabled = options.flatMap((o, i) => (o.disabled ? [] : [i]));
  const first = enabled[0] ?? -1;
  const last = enabled[enabled.length - 1] ?? -1;
  const start = selectedIndex >= 0 && !options[selectedIndex]?.disabled ? selectedIndex : first;
  const [active, setActive] = useState(start);
  const baseId = useId();
  const listId = `${baseId}list`;
  const optionId = (i: number) => `${baseId}opt${i}`;
  const rootRef = useRef<HTMLDivElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const optionRefs = useRef<(HTMLDivElement | null)[]>([]);
  const typeahead = useRef({ text: '', at: 0 });
  const labelledBy = ariaLabelledby ?? (ariaLabel ? undefined : field?.labelId);

  const openAt = (index: number) => {
    setActive(index);
    setOpen(true);
  };
  const choose = (index: number) => {
    const option = options[index];
    if (option && !option.disabled) setValue(option.value);
    setOpen(false);
  };
  const step = (from: number, dir: 1 | -1, count = 1) => {
    let at = from;
    for (let n = 0; n < count; n++) {
      let j = at + dir;
      while (j >= 0 && j < options.length && options[j]?.disabled) j += dir;
      if (j < 0 || j >= options.length) break;
      at = j;
    }
    return at < 0 ? first : at;
  };
  const byText = (key: string) => {
    const now = Date.now();
    const t = typeahead.current;
    t.text = now - t.at > 600 ? key : t.text + key;
    t.at = now;
    const query = t.text.toLowerCase();
    const from = open ? active : selectedIndex;
    for (let n = 1; n <= options.length; n++) {
      const i = (Math.max(from, 0) + (t.text.length === 1 ? n : n - 1)) % options.length;
      const option = options[i];
      if (option && !option.disabled && option.label.toLowerCase().startsWith(query)) return i;
    }
    return -1;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const { key, altKey, metaKey, ctrlKey } = event;
    const printable = key.length === 1 && key !== ' ' && !metaKey && !ctrlKey && !altKey;
    if (!open) {
      if (key === 'ArrowDown' || key === 'ArrowUp' || key === 'Enter' || key === ' ') openAt(start);
      else if (key === 'Home') openAt(first);
      else if (key === 'End') openAt(last);
      else if (printable) {
        const i = byText(key);
        if (i >= 0) openAt(i);
      } else return;
      event.preventDefault();
      return;
    }
    if (key === 'ArrowDown') setActive(step(active, 1));
    else if (key === 'ArrowUp') {
      if (altKey) choose(active);
      else setActive(step(active, -1));
    } else if (key === 'Home') setActive(first);
    else if (key === 'End') setActive(last);
    else if (key === 'PageDown') setActive(step(active, 1, 10));
    else if (key === 'PageUp') setActive(step(active, -1, 10));
    else if (key === 'Enter' || key === ' ') choose(active);
    else if (key === 'Escape') {
      event.stopPropagation();
      setOpen(false);
    } else if (key === 'Tab') {
      choose(active);
      return;
    } else if (printable) {
      const i = byText(key);
      if (i >= 0) setActive(i);
    } else return;
    event.preventDefault();
  };

  // A pointer press anywhere else closes the list.
  useEffect(() => {
    if (!open) return;
    const onDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('pointerdown', onDown);
    return () => document.removeEventListener('pointerdown', onDown);
  }, [open, setOpen]);

  // Keep the active option in view by scrolling the list only, never the page.
  useLayoutEffect(() => {
    const list = listRef.current;
    const option = optionRefs.current[active];
    if (!open || !list || !option) return;
    if (option.offsetTop < list.scrollTop) list.scrollTop = option.offsetTop - 4;
    else if (option.offsetTop + option.offsetHeight > list.scrollTop + list.clientHeight)
      list.scrollTop = option.offsetTop + option.offsetHeight - list.clientHeight + 4;
  }, [open, active]);

  const selected = options[selectedIndex];
  return (
    <div ref={rootRef} className={cn('relative w-full min-w-0', className)}>
      <button
        ref={ref}
        type="button"
        id={id ?? field?.id}
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={open && active >= 0 ? optionId(active) : undefined}
        aria-label={ariaLabel}
        aria-labelledby={labelledBy}
        aria-describedby={ariaDescribedby ?? field?.describedBy}
        aria-invalid={isInvalid || undefined}
        disabled={isDisabled}
        onKeyDown={onKeyDown}
        onClick={() => (open ? setOpen(false) : openAt(start))}
        onBlur={(event) => {
          if (open && !rootRef.current?.contains(event.relatedTarget as Node | null)) setOpen(false);
        }}
        className={cn(
          'group/sel relative isolate flex h-8 w-full cursor-pointer items-center gap-2 px-2 text-left text-[14px] leading-5 text-ink',
          'disabled:cursor-not-allowed disabled:text-ink-faint',
          demoState === 'focus' && FOCUS_RING,
        )}
      >
        <FrameLayer
          className={cn(
            !isDisabled && 'group-hover/sel:[--frame-fill:var(--paper-sunken)]',
            open && '[--frame-fill:var(--paper-sunken)]',
            isDisabled && '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]',
            isInvalid && INVALID,
          )}
        />
        <span className={cn('min-w-0 flex-1 truncate', !selected && 'text-ink-faint')}>{selected?.label ?? placeholder}</span>
        <PixelIcon name="chevron-down" className={open ? 'rotate-180' : undefined} />
      </button>

      {open && (
        <div className="absolute top-full left-0 z-50 isolate mt-1 min-w-full">
          <FrameLayer lg shadow />
          <div
            ref={listRef}
            id={listId}
            role="listbox"
            aria-label={ariaLabel}
            aria-labelledby={labelledBy}
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            className="relative max-h-60 overflow-auto p-1"
          >
            {options.map((option, i) => {
              const isActive = i === active;
              const isSelected = option.value === value;
              return (
                <div
                  key={option.value}
                  ref={(node) => {
                    optionRefs.current[i] = node;
                  }}
                  id={optionId(i)}
                  role="option"
                  aria-selected={isSelected}
                  aria-disabled={option.disabled || undefined}
                  onPointerMove={() => {
                    if (!option.disabled && active !== i) setActive(i);
                  }}
                  onClick={() => {
                    if (!option.disabled) choose(i);
                  }}
                  className={cn(
                    'flex h-8 cursor-pointer items-center gap-2 whitespace-nowrap px-2 text-[14px] leading-5',
                    isActive && !option.disabled ? 'bg-ink text-paper' : 'text-ink',
                    option.disabled && 'cursor-not-allowed text-ink-faint',
                  )}
                >
                  <span className="flex w-4 shrink-0">{isSelected && <PixelIcon name="check" />}</span>
                  <span className="min-w-0 flex-1 truncate">{option.label}</span>
                  {option.hint && <span className={cn('font-pixel text-px-1', isActive && !option.disabled ? 'text-paper' : 'text-ink-faint')}>{option.hint}</span>}
                </div>
              );
            })}
          </div>
        </div>
      )}
      {name && <input type="hidden" name={name} value={value ?? ''} />}
    </div>
  );
}

export default Input;
