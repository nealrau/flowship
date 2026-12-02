/*
 * SegmentedControl and ModeSwitcher: a small set of mutually exclusive
 * options, and FlowShip's Scribe / Agent / Code switcher built on it.
 *
 * Adapted from "Segmented Control" by halaska-studio on 21st.dev
 * (https://21st.dev/@halaska-studio/components/segmented-control), from the
 * Halaska UI kit (MIT). Kept: the sliding indicator measured from the selected
 * option's box and re-measured on resize, roving tabindex (only the selected
 * option is in the tab order), arrow keys that wrap, Home and End, and
 * selection that follows focus. Changed for FlowShip: radiogroup becomes a
 * choice between tabs (tablist, tab, aria-selected, aria-controls) and radio;
 * disabled options are skipped by the keyboard; the frosted, blurred, rounded
 * track becomes a stepped paper-sunken frame; the indicator is a raised
 * paper tile with an ink frame and a hard shadow that moves in four steps
 * instead of an emphasized ease; labels are Inkstep Mono; options can carry a
 * mark; the theme and accent contexts are removed in favor of tokens.
 */
import { useEffect, useId, useLayoutEffect, useRef, useState, type HTMLAttributes, type KeyboardEvent, type ReactNode, type Ref } from 'react';
import { cn } from './cn';
import { FrameLayer, MODE_LABEL, ModeMark, type FlowMode } from './pixel';
import { useControllableState } from './hooks';

export interface SegmentOption<V extends string = string> {
  value: V;
  label: ReactNode;
  /** A small glyph before the label. */
  mark?: ReactNode;
  disabled?: boolean;
  /** Tabs: the id of the panel this tab shows. */
  controls?: string;
  /** Tabs: an id for the tab, so its panel can point back with aria-labelledby. */
  id?: string;
}

export interface SegmentedControlProps<V extends string = string> extends Omit<HTMLAttributes<HTMLDivElement>, 'onChange' | 'defaultValue' | 'children'> {
  options: readonly SegmentOption<V>[];
  value?: V;
  defaultValue?: V;
  onValueChange?: (value: V) => void;
  /** Tabs switch views; radio picks a setting. Default tabs. */
  kind?: 'tabs' | 'radio';
  size?: 'sm' | 'md';
  disabled?: boolean;
  ref?: Ref<HTMLDivElement>;
}

export function SegmentedControl<V extends string = string>({
  options,
  value: valueProp,
  defaultValue,
  onValueChange,
  kind = 'tabs',
  size = 'md',
  disabled = false,
  className,
  ref,
  ...props
}: SegmentedControlProps<V>) {
  const firstEnabled = options.find((o) => !o.disabled)?.value;
  const [value, setValue] = useControllableState<V | undefined>({
    value: valueProp,
    defaultValue: defaultValue ?? firstEnabled,
    onChange: (next) => {
      if (next !== undefined) onValueChange?.(next);
    },
  });
  const baseId = useId();
  const containerRef = useRef<HTMLDivElement | null>(null);
  const buttons = useRef(new Map<V, HTMLButtonElement>());
  const [indicator, setIndicator] = useState<{ left: number; width: number } | null>(null);
  const [animate, setAnimate] = useState(false);

  useLayoutEffect(() => {
    const measure = () => {
      const button = value === undefined ? undefined : buttons.current.get(value);
      setIndicator(button ? { left: button.offsetLeft, width: button.offsetWidth } : null);
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (containerRef.current) observer.observe(containerRef.current);
    return () => observer.disconnect();
  }, [value, options]);

  // Slide only after the first placement, so the tile does not fly in from the edge.
  useEffect(() => {
    if (!indicator || animate) return;
    const id = requestAnimationFrame(() => setAnimate(true));
    return () => cancelAnimationFrame(id);
  }, [indicator, animate]);

  const enabled = disabled ? [] : options.filter((o) => !o.disabled);
  const tabStop = enabled.some((o) => o.value === value) ? value : enabled[0]?.value;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key) || enabled.length === 0) return;
    const index = Math.max(0, enabled.findIndex((o) => o.value === value));
    let next: SegmentOption<V> | undefined;
    if (event.key === 'Home') next = enabled[0];
    else if (event.key === 'End') next = enabled[enabled.length - 1];
    else {
      const dir = event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? -1 : 1;
      next = enabled[(index + dir + enabled.length) % enabled.length];
    }
    if (!next) return;
    event.preventDefault();
    setValue(next.value);
    buttons.current.get(next.value)?.focus();
  };

  const tabs = kind === 'tabs';
  return (
    <div
      ref={(node) => {
        containerRef.current = node;
        if (typeof ref === 'function') ref(node);
        else if (ref) ref.current = node;
      }}
      role={tabs ? 'tablist' : 'radiogroup'}
      aria-orientation={tabs ? 'horizontal' : undefined}
      aria-disabled={disabled || undefined}
      onKeyDown={onKeyDown}
      className={cn('relative isolate inline-flex items-stretch p-[3px]', className)}
      {...props}
    >
      <FrameLayer className="[--frame-fill:var(--paper-sunken)]" />
      {indicator && (
        <span
          aria-hidden
          className={cn('absolute isolate top-[3px] bottom-[3px] block', animate && 'transition-[left,width] duration-200 ease-[steps(4,end)]')}
          style={{ left: indicator.left, width: indicator.width }}
        >
          <FrameLayer shadow className={disabled ? '[--frame-color:var(--ink-faint)]' : undefined} />
        </span>
      )}
      {options.map((option) => {
        const selected = option.value === value;
        const off = disabled || option.disabled;
        return (
          <button
            key={option.value}
            ref={(node) => {
              if (node) buttons.current.set(option.value, node);
              else buttons.current.delete(option.value);
            }}
            type="button"
            id={option.id ?? `${baseId}-${option.value}`}
            role={tabs ? 'tab' : 'radio'}
            aria-selected={tabs ? selected : undefined}
            aria-checked={tabs ? undefined : selected}
            aria-controls={tabs ? option.controls : undefined}
            tabIndex={option.value === tabStop ? 0 : -1}
            disabled={off}
            onClick={() => setValue(option.value)}
            className={cn(
              'relative inline-flex cursor-pointer items-center justify-center gap-2 whitespace-nowrap font-pixel text-px-1',
              size === 'sm' ? 'h-6 px-2' : 'h-7 px-3',
              selected ? 'text-ink' : 'text-ink-muted hover:text-ink',
              off && 'cursor-not-allowed text-ink-faint hover:text-ink-faint',
            )}
          >
            {option.mark}
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------ mode switch */

/** Tab and panel ids for one mode, so a view can label itself with its tab. */
export function modeTabIds(prefix: string, mode: FlowMode): { tab: string; panel: string } {
  return { tab: `${prefix}-tab-${mode}`, panel: `${prefix}-panel-${mode}` };
}

export interface ModeSwitcherProps extends Omit<SegmentedControlProps<FlowMode>, 'options' | 'kind'> {
  modes?: readonly FlowMode[];
  /** When set, tabs get ids from modeTabIds(idPrefix, mode) and point at their panels. */
  idPrefix?: string;
  /** Modes that cannot be chosen right now (a missing model, for example). */
  disabledModes?: readonly FlowMode[];
}

/** Scribe, Agent, Code: each tab carries its orb's shape in its pigment. */
export function ModeSwitcher({ modes = ['scribe', 'agent', 'code'], idPrefix, disabledModes, 'aria-label': ariaLabel = 'Mode', ...props }: ModeSwitcherProps) {
  return (
    <SegmentedControl<FlowMode>
      kind="tabs"
      aria-label={ariaLabel}
      options={modes.map((mode) => ({
        value: mode,
        label: MODE_LABEL[mode],
        mark: <ModeMark mode={mode} className={disabledModes?.includes(mode) ? 'text-ink-faint' : undefined} />,
        disabled: disabledModes?.includes(mode),
        id: idPrefix ? modeTabIds(idPrefix, mode).tab : undefined,
        controls: idPrefix ? modeTabIds(idPrefix, mode).panel : undefined,
      }))}
      {...props}
    />
  );
}

export default SegmentedControl;
