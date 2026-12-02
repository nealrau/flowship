/*
 * DotLoader and DotFlow: a 7x7 dot matrix that plays frame sequences, with a
 * label that changes with each sequence.
 *
 * Adapted from "Dot Flow" by paceui on 21st.dev
 * (https://21st.dev/@paceui/components/dot-flow), including its DotLoader.
 * Kept: the frame model (each frame lists the active cells of a 7x7 grid), the
 * interval player with repeat counts and onComplete chaining. Changed for
 * FlowShip: square 3px cells with a 1px gap, token colors instead of white on
 * black, the GSAP blur/slide text transition replaced by a stepped width change
 * (no blur, no gsap dependency), a framed pixel container, reduced-motion
 * support (shows the last frame, no cycling), and FlowShip frame sets.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentProps } from 'react';
import { cn } from '@ui/lib/utils';

export type DotFrames = number[][];

export interface DotLoaderProps extends Omit<ComponentProps<'div'>, 'children'> {
  frames: DotFrames;
  isPlaying?: boolean;
  /** Milliseconds per frame. */
  duration?: number;
  /** -1 loops forever. */
  repeatCount?: number;
  onComplete?: () => void;
  dotClassName?: string;
}

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => setReduced(mq.matches);
    update();
    mq.addEventListener('change', update);
    return () => mq.removeEventListener('change', update);
  }, []);
  return reduced;
}

export function DotLoader({
  frames,
  isPlaying = true,
  duration = 120,
  repeatCount = -1,
  onComplete,
  dotClassName,
  className,
  ...props
}: DotLoaderProps) {
  const gridRef = useRef<HTMLDivElement>(null);
  const index = useRef(0);
  const repeats = useRef(0);
  const reduced = usePrefersReducedMotion();

  const apply = useCallback(
    (dots: HTMLElement[], frameIndex: number) => {
      const frame = frames[frameIndex];
      if (!frame) return;
      dots.forEach((dot, i) => dot.classList.toggle('is-on', frame.includes(i)));
    },
    [frames],
  );

  useEffect(() => {
    index.current = 0;
    repeats.current = 0;
  }, [frames]);

  useEffect(() => {
    const children = gridRef.current?.children;
    if (!children) return;
    const dots = Array.from(children) as HTMLElement[];
    if (reduced || !isPlaying) {
      apply(dots, reduced ? Math.floor(frames.length / 2) : index.current % frames.length);
      if (reduced && onComplete && repeatCount !== -1) {
        const t = setTimeout(onComplete, duration * frames.length * repeatCount);
        return () => clearTimeout(t);
      }
      return;
    }
    const timer = setInterval(() => {
      apply(dots, index.current);
      if (index.current + 1 >= frames.length) {
        if (repeatCount !== -1 && repeats.current + 1 >= repeatCount) {
          clearInterval(timer);
          onComplete?.();
        }
        repeats.current++;
      }
      index.current = (index.current + 1) % frames.length;
    }, duration);
    return () => clearInterval(timer);
  }, [frames, isPlaying, apply, duration, repeatCount, onComplete, reduced]);

  return (
    <div {...props} ref={gridRef} aria-hidden className={cn('grid w-fit grid-cols-7 gap-px', className)}>
      {Array.from({ length: 49 }, (_, i) => (
        <div key={i} className={cn('size-[3px] bg-rule [&.is-on]:bg-current', dotClassName)} />
      ))}
    </div>
  );
}

export interface DotFlowItem {
  title: string;
  frames: DotFrames;
  duration?: number;
  repeatCount?: number;
}

export interface DotFlowProps {
  items: DotFlowItem[];
  className?: string;
}

export function DotFlow({ items, className }: DotFlowProps) {
  const [index, setIndex] = useState(0);
  const [width, setWidth] = useState<number | undefined>(undefined);
  const textRef = useRef<HTMLSpanElement>(null);
  const item = items[index % items.length] ?? items[0];

  useLayoutEffect(() => {
    if (textRef.current) setWidth(textRef.current.offsetWidth + 1);
  }, [index]);

  const next = useCallback(() => setIndex((i) => (i + 1) % items.length), [items.length]);
  if (!item) return null;

  return (
    <div role="status" aria-live="polite" className={cn('px-frame inline-flex items-center gap-3 px-3 py-2 text-ink', className)}>
      <DotLoader frames={item.frames} onComplete={next} repeatCount={item.repeatCount ?? 1} duration={item.duration ?? 120} />
      <span className="relative overflow-hidden" style={{ width, transition: 'width 240ms steps(4, end)' }}>
        <span ref={textRef} className="font-pixel text-px-1 inline-block whitespace-nowrap">
          {item.title}
        </span>
      </span>
    </div>
  );
}

/* FlowShip frame sets. Cell index = row * 7 + column. */
const ring = (r: number): number[] => {
  const out: number[] = [];
  for (let y = 3 - r; y <= 3 + r; y++) for (let x = 3 - r; x <= 3 + r; x++) if (Math.max(Math.abs(x - 3), Math.abs(y - 3)) === r) out.push(y * 7 + x);
  return out;
};
const column = (x: number): number[] => Array.from({ length: 7 }, (_, y) => y * 7 + x);

export const DOT_FRAMES = {
  /** Speech becoming text: rings close in toward the centre. */
  transcribing: [ring(3), ring(2), ring(1), ring(0), [], ring(0), ring(1)],
  /** Cleanup pass: a column sweeps left to right. */
  polishing: [0, 1, 2, 3, 4, 5, 6].map((x) => [...column(x), ...(x > 0 ? column(x - 1) : [])]),
  /** Insertion: a block drops into place. */
  inserting: [[3], [3, 10], [3, 10, 17], [10, 17, 24], [17, 24, 31], [24, 31, 38], [31, 38, 45], [38, 45], [45], []],
  /** Downloading: rows fill bottom up. */
  downloading: Array.from({ length: 8 }, (_, n) => Array.from({ length: n * 7 }, (_, i) => 48 - i)),
} satisfies Record<string, DotFrames>;

export default DotFlow;
