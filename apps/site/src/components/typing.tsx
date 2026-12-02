/*
 * Typing for terminal and conversation text (docs/design/motion.md, recipe 6).
 *
 * Segments type one after another (50 characters per second for terminal and
 * code text, 30 for conversation) with punctuation beats, starting when the
 * block is at least 40 percent visible and resting while it is out of view.
 * The untyped remainder stays in the layout as invisible text, so nothing
 * moves while typing. A solid block caret follows the text; when typing ends
 * it blinks five times and rests solid. A click, Enter, or Space shows
 * everything at once. Assistive technology gets the full text from the start
 * in a visually hidden node; the typing layer is hidden from it.
 */
import { createContext, useContext, type HTMLAttributes, type ReactNode } from 'react';
import { cn } from '@ui/lib/utils';
import { useInView, useTypewriter, type Segment, type Typewriter } from '@site/lib/motion';

interface TypingApi extends Typewriter {
  segments: Segment[];
}

const TypingContext = createContext<TypingApi | null>(null);

/** True once segment `i` has started (or everything is done). */
export function useSegmentStarted(i: number): boolean {
  const t = useContext(TypingContext);
  return !t || t.done || t.index >= i;
}

/** True when every segment has finished. */
export function useTypingDone(): boolean {
  const t = useContext(TypingContext);
  return !t || t.done;
}

export function Typing({
  segments,
  children,
  className,
  ...rest
}: { segments: Segment[]; children: ReactNode; className?: string } & Omit<HTMLAttributes<HTMLDivElement>, 'children' | 'className'>) {
  const [ref, inView] = useInView<HTMLDivElement>(0.4);
  const typer = useTypewriter(segments, inView);
  return (
    <TypingContext.Provider value={{ ...typer, segments }}>
      <div
        ref={ref}
        {...rest}
        tabIndex={typer.done ? undefined : 0}
        onClick={() => typer.finish()}
        onKeyDown={(e) => {
          if (!typer.done && (e.key === 'Enter' || e.key === ' ')) {
            e.preventDefault();
            typer.finish();
          }
        }}
        className={cn(!typer.done && 'cursor-pointer', className)}
      >
        {children}
      </div>
    </TypingContext.Provider>
  );
}

/** A zero-width anchor so the caret never pushes the text around. */
function Caret({ kind, rest }: { kind: 'block' | 'bar'; rest: boolean }) {
  return (
    <span className="relative inline-block w-0 align-baseline" aria-hidden="true">
      <span
        className={cn(
          'absolute bottom-[-3px] left-px block bg-ink',
          kind === 'block' ? 'h-4 w-2' : 'h-5 w-0.5',
          rest && 'site-caret-rest',
        )}
      />
    </span>
  );
}

/** Segment `i`, typed. The caret shows on the segment being typed, and on the last one once all are done. */
export function Typed({ i, caret = 'block' }: { i: number; caret?: 'block' | 'bar' }) {
  const t = useContext(TypingContext);
  const seg = t?.segments[i];
  if (!t || !seg) return null;
  const full = seg.text;
  const last = i === t.segments.length - 1;
  const count = t.done || t.index > i ? full.length : t.index === i ? t.count : 0;
  const showCaret = (!t.done && t.index === i) || (t.done && last);
  return (
    <>
      <span className="sr-only">{full}</span>
      <span aria-hidden="true">
        {full.slice(0, count)}
        {showCaret && <Caret kind={caret} rest={t.done} />}
        <span className="invisible">{full.slice(count)}</span>
      </span>
    </>
  );
}
