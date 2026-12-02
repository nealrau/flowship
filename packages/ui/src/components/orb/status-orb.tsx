/*
 * StatusOrb: a small glyph that shows what the assistant is doing.
 *
 * Adapted from "Orb" by halaska-studio on 21st.dev
 * (https://21st.dev/@halaska-studio/components/orb). Kept: the five task
 * variants (pulse Thinking, orbit Searching, sweep Writing, globe Planning,
 * spark Waiting), the 24px stage scaled to size, bare or framed-pill rendering,
 * and the delay maths that turn one swell into a wavefront or a comet chase.
 * Changed for FlowShip: square cells on integer positions, stepped keyframes
 * instead of eased curves, the decorative star character replaced by a drawn
 * pixel star, the rounded pill replaced by a stepped pixel frame, purple accent
 * removed (color is inherited from the text color or a mode pigment), and the
 * theme/accent context plumbing removed in favor of FlowShip tokens.
 */
import type { CSSProperties, ReactNode } from 'react';
import { cn } from '@ui/lib/utils';

export type StatusOrbVariant = 'pulse' | 'orbit' | 'sweep' | 'globe' | 'spark';

const TASKS: Record<StatusOrbVariant, string> = {
  pulse: 'Thinking',
  orbit: 'Searching',
  sweep: 'Writing',
  globe: 'Planning',
  spark: 'Waiting',
};

const STAGE = 24;
const LATTICE = Array.from({ length: 9 }, (_, i) => ({ x: i % 3, y: Math.floor(i / 3) }));
// Ring of 8 cells snapped to whole pixels (radius 8 around the stage centre).
const RING = Array.from({ length: 8 }, (_, i) => {
  const a = (i / 8) * Math.PI * 2;
  return { x: Math.round(12 + Math.cos(a) * 8 - 2), y: Math.round(12 + Math.sin(a) * 8 - 2) };
});
// Four-point star, 7x7, drawn on the grid.
const STAR = ['...#...', '...#...', '..###..', '#######', '..###..', '...#...', '...#...'];

export interface StatusOrbProps {
  variant?: StatusOrbVariant;
  /** Rendered size in CSS px. Use multiples of 24 for exact pixels. */
  size?: 24 | 48 | 72;
  label?: string;
  pill?: boolean;
  className?: string;
  style?: CSSProperties;
}

function cell(key: string | number, left: number, top: number, animation: string): ReactNode {
  return (
    <span
      key={key}
      className="absolute bg-current"
      style={{ left, top, width: 4, height: 4, animation }}
    />
  );
}

export function StatusOrb({ variant = 'pulse', size = 24, label, pill, className, style }: StatusOrbProps) {
  const text = label ?? `${TASKS[variant]}...`;
  let cells: ReactNode;

  if (variant === 'pulse' || variant === 'sweep') {
    cells = LATTICE.map(({ x, y }) => {
      const delay = variant === 'pulse' ? Math.hypot(x - 1, y - 1) * 260 : x * 220;
      return cell(`${x}${y}`, x * 8 + 2, y * 8 + 2, `px-orb-swell 1.6s steps(4, jump-none) ${Math.round(delay)}ms infinite`);
    });
  } else if (variant === 'orbit') {
    cells = RING.map(({ x, y }, i) => cell(i, x, y, `px-orb-swell 1.4s steps(4, jump-none) ${-(i / 8) * 1.4}s infinite`));
  } else if (variant === 'globe') {
    cells = [0, 1, 2].flatMap((row) =>
      [0, 1, 2].map((i) => cell(`${row}-${i}`, 10, row * 8 + 2, `px-orb-globe 2.4s steps(4, jump-none) ${-(i / 3) * 2.4 - row * 0.3}s infinite`)),
    );
  } else {
    cells = (
      <span className="absolute inset-0 flex items-center justify-center" style={{ animation: 'px-orb-spark 2.4s steps(3, jump-none) infinite' }}>
        <svg width={14} height={14} viewBox="0 0 7 7" shapeRendering="crispEdges" aria-hidden>
          {STAR.flatMap((row, y) =>
            [...row].map((ch, x) => (ch === '#' ? <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill="currentColor" /> : null)),
          )}
        </svg>
      </span>
    );
  }

  const glyph = (
    <span
      role={pill ? undefined : 'img'}
      aria-label={pill ? undefined : text}
      aria-hidden={pill ? true : undefined}
      className={cn('relative inline-block shrink-0', !pill && className)}
      style={{ width: size, height: size, ...(pill ? undefined : style) }}
    >
      <span className="absolute left-0 top-0" style={{ width: STAGE, height: STAGE, transform: `scale(${size / STAGE})`, transformOrigin: 'top left' }}>
        {cells}
      </span>
    </span>
  );

  if (!pill) return glyph;
  return (
    <span
      role="status"
      className={cn('px-frame inline-flex items-center gap-2 py-1 pl-2 pr-3 text-ink-muted', className)}
      style={style}
    >
      {glyph}
      <span className="font-pixel text-px-1 whitespace-nowrap text-ink">{text}</span>
    </span>
  );
}

export default StatusOrb;
