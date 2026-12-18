/*
 * Switch: an on/off control for settings rows.
 *
 * Adapted from "Switch" by halaska-studio on 21st.dev
 * (https://21st.dev/@halaska-studio/components/switch). Kept: a native button
 * with role="switch" and aria-checked, the wrapping <label> so the text toggles
 * it too, aria-label for label-less rows, onChange-style callback, and the
 * SpringToggle press feedback where the thumb widens while held. Changed for
 * FlowShip: a square track on a stepped .px-frame and a square thumb; the
 * thumb travels in four 4 px steps (steps() timing, no spring curve, no drop
 * shadow); on inverts the track to ink, so state reads from position and fill,
 * not hue; controlled or uncontrolled; a description line wired with
 * aria-describedby; disabled and focus states; a hidden input for forms; the
 * Halaska theme context and palette helpers removed in favor of tokens.
 */
import { forwardRef, useId, type ButtonHTMLAttributes, type ReactNode } from 'react';
import { cn } from './cn';
import { FrameLayer } from './pixel';
import { useControllableState } from './hooks';

export interface SwitchProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'onChange' | 'value' | 'defaultValue' | 'children'> {
  checked?: boolean;
  defaultChecked?: boolean;
  onCheckedChange?: (checked: boolean) => void;
  /** Visible label. Without it, pass aria-label. */
  label?: ReactNode;
  /** A quieter line under the label. */
  description?: ReactNode;
  size?: 'sm' | 'md';
  /** Form field name; the value submits only while on. */
  name?: string;
  value?: string;
  /** Pins focus or press for the gallery and screenshots. */
  demoState?: 'focus' | 'pressed';
}

// Whole class strings, so Tailwind's scanner sees every one.
const GEOMETRY = {
  md: {
    track: 'h-5 w-9',
    thumb: 'top-1 left-1 size-3',
    on: 'translate-x-4',
    pressed: 'w-4',
    onPressed: 'translate-x-3',
    livePressed: 'group-active/sw:w-4',
    liveOnPressed: 'group-active/sw:translate-x-3',
  },
  sm: {
    track: 'h-4 w-7',
    thumb: 'top-1 left-1 size-2',
    on: 'translate-x-3',
    pressed: 'w-3',
    onPressed: 'translate-x-2',
    livePressed: 'group-active/sw:w-3',
    liveOnPressed: 'group-active/sw:translate-x-2',
  },
} as const;

export const Switch = forwardRef<HTMLButtonElement, SwitchProps>(function Switch(
  { checked: checkedProp, defaultChecked = false, onCheckedChange, label, description, size = 'md', name, value = 'on', demoState, disabled, className, onClick, ...props },
  ref,
) {
  const [checked, setChecked] = useControllableState({ value: checkedProp, defaultValue: defaultChecked, onChange: onCheckedChange });
  const descriptionId = useId();
  const g = GEOMETRY[size];
  const pressed = demoState === 'pressed';

  const control = (
    <button
      ref={ref}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-describedby={description ? descriptionId : undefined}
      disabled={disabled}
      data-state={checked ? 'on' : 'off'}
      onClick={(event) => {
        onClick?.(event);
        if (!event.defaultPrevented) setChecked(!checked);
      }}
      className={cn(
        'group/sw relative isolate shrink-0 cursor-pointer disabled:cursor-not-allowed',
        g.track,
        demoState === 'focus' && 'outline-2 outline-offset-2 outline-ink outline-solid',
        className,
      )}
      {...props}
    >
      <FrameLayer
        className={cn(
          checked ? '[--frame-fill:var(--ink)]' : '[--frame-fill:var(--paper-sunken)]',
          'group-disabled/sw:[--frame-color:var(--ink-faint)]',
          checked && 'group-disabled/sw:[--frame-fill:var(--ink-faint)]',
        )}
      />
      <span
        aria-hidden
        className={cn(
          'absolute block transition-[translate,width] duration-200 ease-[steps(4,end)]',
          g.thumb,
          checked ? cn('bg-paper', g.on) : 'bg-ink group-disabled/sw:bg-ink-faint',
          g.livePressed,
          checked && g.liveOnPressed,
          pressed && g.pressed,
          pressed && checked && g.onPressed,
        )}
      />
    </button>
  );

  const hidden = name && checked ? <input type="hidden" name={name} value={value} /> : null;
  if (!label) {
    return (
      <>
        {control}
        {hidden}
      </>
    );
  }
  return (
    <label className={cn('flex w-full items-start justify-between gap-6', disabled ? 'cursor-not-allowed' : 'cursor-pointer')}>
      <span className="flex min-w-0 flex-col gap-1">
        <span className={cn('font-pixel text-px-1', disabled ? 'text-ink-faint' : 'text-ink')}>{label}</span>
        {description && (
          <span id={descriptionId} className="max-w-[56ch] text-[13px] leading-5 text-ink-muted">
            {description}
          </span>
        )}
      </span>
      {control}
      {hidden}
    </label>
  );
});

export default Switch;
