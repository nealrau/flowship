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
 * track becomes a stepped pixel frame; labels are Inkstep Mono; options can
 * carry a mark; the theme and accent contexts are removed in favor of tokens.
 *
 * Two looks. `indented` (the default): unselected segments sit flat on a
 * paper-raised track; the selected one is pressed in, a paper-sunken well with
 * a classic pressed bevel (2 px ink edge on top, 1 px ink on the left, 1 px
 * paper-raised on the bottom and right) and its label and mark nudged 1 px
 * down and right. Hovering a flat segment lifts it 1 px (an ink edge under
 * and right of it, the label up and left); pressing shows the indent on the
 * same frame. These are state changes, so they are instant and identical
 * under reduced motion; there is no travelling thumb. `raised`: the earlier
 * look, a raised paper tile on a hard shadow that slides in four steps over a
 * paper-sunken track.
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
  /** indented (default): the selected segment is pressed into a flat track. raised: a raised tile slides between segments. */
  appearance?: 'indented' | 'raised';
  /** Pins hover, press or focus on one option, for the gallery and screenshots. */
  demo?: { hover?: V; press?: V; focus?: V };
  /** Fill the parent's width: equal segments that share it and shrink to fit (labels shorten before anything overflows). */
  fill?: boolean;
  ref?: Ref<HTMLDivElement>;
}

// Whole class strings, so Tailwind's scanner sees every one.
const BEVEL = '[box-shadow:inset_1px_0_0_var(--ink),inset_0_2px_0_var(--ink),inset_-1px_-1px_0_var(--paper-raised)]';
const BEVEL_FAINT = '[box-shadow:inset_1px_0_0_var(--ink-faint),inset_0_2px_0_var(--ink-faint),inset_-1px_-1px_0_var(--paper-raised)]';
const PRESS = 'active:bg-paper-sunken active:[box-shadow:inset_1px_0_0_var(--ink),inset_0_2px_0_var(--ink),inset_-1px_-1px_0_var(--paper-raised)]';
const LIFT = 'hover:text-ink hover:[box-shadow:inset_-1px_-1px_0_var(--ink)]';
const LIFT_PINNED = 'text-ink [box-shadow:inset_-1px_-1px_0_var(--ink)]';
const NUDGE_IN = 'translate-x-px translate-y-px';
const NUDGE_OUT = '-translate-x-px -translate-y-px';
const NUDGE_LIVE = 'group-hover/seg:-translate-x-px group-hover/seg:-translate-y-px group-active/seg:translate-x-px group-active/seg:translate-y-px';

export function SegmentedControl<V extends string = string>({
  options,
  value: valueProp,
  defaultValue,
  onValueChange,
  kind = 'tabs',
  size = 'md',
  disabled = false,
  appearance = 'indented',
  demo,
  fill = false,
  className,
  ref,
  ...props
}: SegmentedControlProps<V>) {
  const raised = appearance === 'raised';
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
    if (!raised) return;
    const measure = () => {
      const button = value === undefined ? undefined : buttons.current.get(value);
      setIndicator(button ? { left: button.offsetLeft, width: button.offsetWidth } : null);
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (containerRef.current) observer.observe(containerRef.current);
    return () => observer.disconnect();
  }, [value, options, raised]);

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
      className={cn('relative isolate items-stretch p-[3px]', fill ? 'flex w-full min-w-0' : 'inline-flex', className)}
      {...props}
    >
      <FrameLayer className={raised ? '[--frame-fill:var(--paper-sunken)]' : disabled ? '[--frame-color:var(--ink-faint)]' : undefined} />
      {raised && indicator && (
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
        const pressed = !raised && !off && (selected || demo?.press === option.value);
        const lifted = !raised && !off && !selected && demo?.hover === option.value;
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
              'group/seg relative inline-flex cursor-pointer items-center justify-center whitespace-nowrap font-pixel text-px-1',
              fill && 'min-w-0 flex-1',
              fill ? (size === 'sm' ? 'h-7 px-1' : 'h-8 px-2') : size === 'sm' ? 'h-7 px-2' : 'h-8 px-4',
              selected ? 'text-ink' : 'text-ink-muted',
              raised && !selected && !off && 'hover:text-ink',
              // Indented: the selected segment is pressed in; flat ones lift on hover and press in at once.
              pressed && cn('bg-paper-sunken text-ink', BEVEL),
              !raised && selected && disabled && cn('bg-paper-sunken', BEVEL_FAINT),
              !raised && !selected && !off && cn(LIFT, PRESS),
              lifted && LIFT_PINNED,
              demo?.focus === option.value && 'outline-2 outline-offset-2 outline-ink outline-solid',
              off && 'cursor-not-allowed text-ink-faint',
            )}
          >
            <span
              className={cn(
                'inline-flex items-center',
                fill ? 'min-w-0 gap-1.5 overflow-hidden' : 'gap-2',
                !raised && (selected || pressed ? NUDGE_IN : lifted ? NUDGE_OUT : !off && NUDGE_LIVE),
              )}
            >
              {option.mark}
              {option.label}
            </span>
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
