/*
 * Slider: a single value on a track, for settings such as silence timeout or
 * microphone sensitivity.
 *
 * Adapted from "Slider" by originui on 21st.dev
 * (https://21st.dev/@originui/components/slider), itself an enhanced shadcn/ui
 * slider. Kept: the value bubble that appears only while dragging
 * (showTooltip), the value formatter (tooltipContent), controlled or
 * uncontrolled value with onValueChange, and the keyboard and ARIA behavior
 * its Radix primitive provides: role="slider" with aria-valuemin, max, now and
 * text, arrows by step, Page Up and Page Down by a big step, Home and End,
 * pointer capture while dragging, and onValueCommit on release. Changed for
 * FlowShip: Radix Slider and Radix Tooltip are replaced by our own pointer and
 * keyboard handling; the rounded track and circular thumb become a stepped
 * frame with an inset ink range and a square thumb with a grip, standing on a
 * hard shadow; positions are measured and rounded to whole pixels; the bubble
 * is a framed Inkstep Mono label; optional step ticks; one thumb only (the
 * multi-thumb range mode is not needed in FlowShip).
 */
import { forwardRef, useLayoutEffect, useRef, useState, type HTMLAttributes, type KeyboardEvent, type PointerEvent } from 'react';
import { cn } from './cn';
import { FrameLayer } from './pixel';
import { mergeRefs, useControllableState, useElementWidth } from './hooks';

const THUMB_W = 12;
const THUMB_H = 20;
const ROOT_H = 24;

export interface SliderProps extends Omit<HTMLAttributes<HTMLDivElement>, 'onChange' | 'defaultValue' | 'children'> {
  value?: number;
  defaultValue?: number;
  onValueChange?: (value: number) => void;
  /** Called once a drag or key press settles. */
  onValueCommit?: (value: number) => void;
  min?: number;
  max?: number;
  step?: number;
  /** Page Up and Page Down. Default 10 steps. */
  bigStep?: number;
  disabled?: boolean;
  /** When the value bubble shows. Default while dragging. */
  showValue?: 'never' | 'drag' | 'always';
  /** Text for the bubble and for aria-valuetext, such as "1.5 s". */
  formatValue?: (value: number) => string;
  /** Pixel ticks under the track at every step (up to 20 steps). */
  ticks?: boolean;
  /** Form field name for a hidden input. */
  name?: string;
  /** Pins focus or the dragging bubble for the gallery and screenshots. */
  demoState?: 'focus' | 'drag';
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export const Slider = forwardRef<HTMLDivElement, SliderProps>(function Slider(
  {
    value: valueProp,
    defaultValue,
    onValueChange,
    onValueCommit,
    min = 0,
    max = 100,
    step = 1,
    bigStep,
    disabled = false,
    showValue = 'drag',
    formatValue,
    ticks = false,
    name,
    demoState,
    className,
    'aria-label': ariaLabel,
    'aria-labelledby': ariaLabelledby,
    ...props
  },
  ref,
) {
  const [value, setValue] = useControllableState({ value: valueProp, defaultValue: defaultValue ?? min, onChange: onValueChange });
  const [measureTrack, width] = useElementWidth<HTMLSpanElement>();
  const trackEl = useRef<HTMLSpanElement | null>(null);
  const thumbEl = useRef<HTMLSpanElement | null>(null);
  const bubbleEl = useRef<HTMLSpanElement | null>(null);
  const [dragging, setDragging] = useState(false);
  const [bubbleW, setBubbleW] = useState(0);
  const latest = useRef(value);
  latest.current = value;

  const decimals = (String(step).split('.')[1] ?? '').length;
  const snap = (v: number) => Number(clamp(Math.round((v - min) / step) * step + min, min, max).toFixed(decimals));
  const travel = Math.max(0, width - THUMB_W);
  const ratio = max > min ? (clamp(value, min, max) - min) / (max - min) : 0;
  const thumbLeft = Math.round(ratio * travel);
  const text = formatValue ? formatValue(value) : String(value);
  const bubble = showValue === 'always' || (showValue === 'drag' && (dragging || demoState === 'drag'));

  useLayoutEffect(() => {
    if (bubble && bubbleEl.current) setBubbleW(bubbleEl.current.offsetWidth);
  }, [bubble, text]);

  const fromPointer = (clientX: number) => {
    const rect = trackEl.current?.getBoundingClientRect();
    if (!rect || travel === 0) return value;
    return snap(min + clamp((clientX - rect.left - THUMB_W / 2) / travel, 0, 1) * (max - min));
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (disabled || event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    setDragging(true);
    thumbEl.current?.focus({ preventScroll: true });
    setValue(fromPointer(event.clientX));
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (dragging) setValue(fromPointer(event.clientX));
  };
  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    if (!dragging) return;
    setDragging(false);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    onValueCommit?.(latest.current);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLSpanElement>) => {
    if (disabled) return;
    const big = bigStep ?? step * 10;
    const delta: Record<string, number> = { ArrowRight: step, ArrowUp: step, ArrowLeft: -step, ArrowDown: -step, PageUp: big, PageDown: -big };
    let next: number | null = null;
    if (event.key in delta) next = snap(value + (delta[event.key] ?? 0));
    else if (event.key === 'Home') next = min;
    else if (event.key === 'End') next = max;
    if (next === null) return;
    event.preventDefault();
    setValue(next);
    onValueCommit?.(next);
  };

  const steps = Math.round((max - min) / step);
  const tickMarks = ticks && steps > 0 && steps <= 20 ? Array.from({ length: steps + 1 }, (_, i) => Math.round((i / steps) * travel) + THUMB_W / 2) : [];

  return (
    <div
      ref={ref}
      data-disabled={disabled || undefined}
      className={cn('relative w-full min-w-24 touch-none select-none', disabled ? 'cursor-not-allowed' : 'cursor-pointer', tickMarks.length ? 'h-8' : 'h-6', className)}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      {...props}
    >
      <span ref={mergeRefs(measureTrack, trackEl)} className="absolute inset-x-0 isolate block h-2" style={{ top: (ROOT_H - 8) / 2 }}>
        <FrameLayer className={cn('[--frame-fill:var(--paper-sunken)]', disabled && '[--frame-color:var(--ink-faint)]')} />
        <span
          aria-hidden
          className={cn('absolute top-[2px] bottom-[2px] left-[2px] block', disabled ? 'bg-ink-faint' : 'bg-ink')}
          style={{ width: Math.max(0, thumbLeft + THUMB_W / 2 - 2) }}
        />
      </span>

      {tickMarks.map((x, i) => (
        <span key={i} aria-hidden className="absolute block h-[3px] w-px bg-ink-faint" style={{ left: x, top: ROOT_H }} />
      ))}

      <span
        ref={thumbEl}
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledby}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        aria-valuetext={formatValue ? text : undefined}
        aria-orientation="horizontal"
        aria-disabled={disabled || undefined}
        onKeyDown={onKeyDown}
        className={cn(
          'group/thumb absolute isolate block',
          demoState === 'focus' && 'outline-2 outline-offset-2 outline-ink outline-solid',
        )}
        style={{ left: thumbLeft, top: (ROOT_H - THUMB_H) / 2, width: THUMB_W, height: THUMB_H }}
      >
        <FrameLayer
          shadow={!disabled}
          className={cn(
            disabled ? '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]' : 'group-hover/thumb:[--frame-fill:var(--paper-sunken)]',
            dragging && '[--frame-fill:var(--paper-sunken)]',
          )}
        />
        <span aria-hidden className={cn('absolute top-[6px] left-[4px] block h-2 w-px', disabled ? 'bg-ink-faint' : 'bg-ink')} />
        <span aria-hidden className={cn('absolute top-[6px] left-[7px] block h-2 w-px', disabled ? 'bg-ink-faint' : 'bg-ink')} />
      </span>

      {bubble && (
        <span
          ref={bubbleEl}
          aria-hidden
          className="absolute isolate block whitespace-nowrap px-1.5 py-1 font-pixel text-px-1 text-ink"
          // The bubble is 24 px tall (16 px type, 4 px padding) and floats 4 px above the thumb.
          style={{ left: Math.round(thumbLeft + THUMB_W / 2 - bubbleW / 2), top: (ROOT_H - THUMB_H) / 2 - 4 - 24 }}
        >
          <FrameLayer shadow />
          {text}
        </span>
      )}

      {name && <input type="hidden" name={name} value={value} />}
    </div>
  );
});

export default Slider;
