/*
 * Stepper: numbered progress through onboarding (microphone, accessibility,
 * the Fn key, the model download, done).
 *
 * Adapted from "Steps" by adit-firdaus on 21st.dev
 * (https://21st.dev/@adit-firdaus/components/steps). Kept: the items model
 * (title, description, an optional status override, an optional icon), status
 * derived from `current` (complete, current, upcoming) with `error` as the one
 * status a caller declares, horizontal and vertical layouts, the optional
 * clickable mode where finished steps go back and upcoming steps stay
 * disabled, an ordered list with aria-current="step", spoken status words in a
 * visually hidden span, and connectors that fill in as steps complete.
 * Changed for FlowShip: react-icons checkmark and alert replaced by the
 * pixel check icon and a drawn "!"; round markers become 24 px stepped frames (complete is solid
 * ink, current is a double frame, upcoming is a sunken well, error is mark);
 * the connector is a dotted pixel rule that an ink bar fills in six steps; the
 * sliding thumb and spring press feedback are dropped for a 1 px press.
 */
import type { HTMLAttributes, ReactNode } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { FrameLayer, PixelGlyph, dottedColumn, dottedRule } from './pixel';

export type StepStatus = 'complete' | 'current' | 'upcoming' | 'error';

export interface StepItem {
  title: ReactNode;
  description?: ReactNode;
  /** Overrides the status derived from `current`, for a step that failed. */
  status?: StepStatus;
  /** Replaces the number inside the marker. */
  icon?: ReactNode;
}

export interface StepperProps extends Omit<HTMLAttributes<HTMLOListElement>, 'onChange'> {
  items: readonly StepItem[];
  /** Zero-based index of the step in progress. Use items.length when all are done. */
  current: number;
  orientation?: 'horizontal' | 'vertical';
  /** Finished steps become buttons that go back to them. */
  clickable?: boolean;
  onStepChange?: (index: number) => void;
}

const SPOKEN: Record<StepStatus, string> = {
  complete: 'Completed',
  current: 'Current step',
  upcoming: 'Not started',
  error: 'Needs attention',
};

const MARKER: Record<StepStatus, string> = {
  complete: '[--frame-fill:var(--ink)]',
  current: 'before:[box-shadow:inset_0_0_0_1px_var(--ink),inset_0_0_0_2px_var(--paper-raised),inset_0_0_0_3px_var(--ink)]',
  upcoming: '[--frame-fill:var(--paper-sunken)] [--frame-color:var(--ink-faint)]',
  error: '[--frame-fill:var(--mark)]',
};

function Marker({ status, index, icon }: { status: StepStatus; index: number; icon?: ReactNode }) {
  return (
    <span
      aria-hidden
      className={cn(
        'relative isolate grid size-6 shrink-0 place-items-center font-pixel text-px-1',
        status === 'complete' ? 'text-paper' : status === 'upcoming' ? 'text-ink-faint' : status === 'error' ? 'text-on-mark' : 'text-ink',
      )}
    >
      <FrameLayer className={MARKER[status]} />
      {icon ?? (status === 'complete' ? <PixelIcon name="check" /> : status === 'error' ? <PixelGlyph name="bang" /> : index + 1)}
    </span>
  );
}

export function Stepper({
  items,
  current,
  orientation = 'horizontal',
  clickable = false,
  onStepChange,
  className,
  'aria-label': ariaLabel = 'Progress',
  ...props
}: StepperProps) {
  const statusAt = (i: number): StepStatus => items[i]?.status ?? (i < current ? 'complete' : i === current ? 'current' : 'upcoming');
  const vertical = orientation === 'vertical';

  return (
    <ol
      aria-label={ariaLabel}
      data-orientation={orientation}
      className={cn(vertical ? 'flex flex-col' : 'flex w-full items-start', className)}
      {...props}
    >
      {items.map((item, i) => {
        const status = statusAt(i);
        const last = i === items.length - 1;
        const filled = status === 'complete';
        const interactive = clickable && status !== 'upcoming';
        const body = (
          <>
            <Marker status={status} index={i} icon={item.icon} />
            <span className={cn('flex min-w-0 flex-col gap-1', vertical ? 'pt-1' : 'pr-3')}>
              <span className={cn('font-pixel text-px-1', status === 'upcoming' ? 'text-ink-muted' : 'text-ink')}>{item.title}</span>
              {item.description && <span className="text-[13px] leading-5 text-ink-muted">{item.description}</span>}
            </span>
            <span className="sr-only">{SPOKEN[status]}</span>
          </>
        );
        const bodyClass = cn('flex text-left', vertical ? 'items-start gap-3' : 'flex-col items-start gap-2');
        return (
          <li
            key={i}
            data-status={status}
            aria-current={status === 'current' ? 'step' : undefined}
            className={cn('relative min-w-0', vertical ? (last ? '' : 'pb-6') : last ? 'flex-none' : 'flex-1')}
          >
            {clickable ? (
              <button
                type="button"
                disabled={!interactive}
                onClick={() => onStepChange?.(i)}
                className={cn(bodyClass, 'cursor-pointer enabled:active:translate-y-px disabled:cursor-default')}
              >
                {body}
              </button>
            ) : (
              <span className={bodyClass}>{body}</span>
            )}
            {!last && (
              <span
                aria-hidden
                className={cn('absolute block', vertical ? 'top-8 bottom-1 left-[11px] w-0.5' : 'top-[11px] right-2 left-8 h-0.5')}
              >
                <span className="absolute inset-0 block bg-ink-faint" style={vertical ? dottedColumn(2, 2, 2) : dottedRule(2, 2, 2)} />
                <span
                  className={cn(
                    'absolute top-0 left-0 block bg-ink transition-[width,height] duration-300 ease-[steps(6,end)]',
                    vertical ? cn('w-full', filled ? 'h-full' : 'h-0') : cn('h-full', filled ? 'w-full' : 'w-0'),
                  )}
                />
              </span>
            )}
          </li>
        );
      })}
    </ol>
  );
}

export default Stepper;
