/*
 * The navigation's sound switch: a pixel speaker, off by default and
 * remembered. The shared icon set has no speaker yet, so the speaker is drawn
 * here on the same 16 x 16 grid rules as packages/ui/src/icons (1 px padding,
 * 1 px strokes, stepped diagonals), the way StatusOrb draws its own star.
 * Swap to the shared icon if one named speaker is added there.
 */
import { useSound } from '@site/lib/sound';
import { cn } from '@ui/lib/utils';

const SPEAKER_ON = [
  '................',
  '................',
  '.......1........',
  '......11...1....',
  '.....1.1....1...',
  '.1111..1.1...1..',
  '.1.....1..1..1..',
  '.1.....1..1..1..',
  '.1.....1..1..1..',
  '.1.....1..1..1..',
  '.1111..1.1...1..',
  '.....1.1....1...',
  '......11...1....',
  '.......1........',
  '................',
  '................',
];

const SPEAKER_OFF = [
  '................',
  '................',
  '.......1........',
  '......11........',
  '.....1.1........',
  '.1111..1........',
  '.1.....1..1..1..',
  '.1.....1...11...',
  '.1.....1...11...',
  '.1.....1..1..1..',
  '.1111..1........',
  '.....1.1........',
  '......11........',
  '.......1........',
  '................',
  '................',
];

function Glyph({ rows }: { rows: readonly string[] }) {
  return (
    <svg width={16} height={16} viewBox="0 0 16 16" shapeRendering="crispEdges" aria-hidden="true" className="block shrink-0">
      {rows.flatMap((row, y) => [...row].map((c, x) => (c === '1' ? <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill="currentColor" /> : null)))}
    </svg>
  );
}

export function SoundToggle({ className }: { className?: string }) {
  const { on, set } = useSound();
  return (
    <span className={cn('px-btn-wrap', className)}>
      <button
        type="button"
        aria-pressed={on}
        onClick={() => set(!on)}
        title={on ? 'Sound effects are on' : 'Sound effects are off'}
        className={cn('px-frame px-btn px-btn--secondary px-btn--sm gap-2 px-3', on && '[--frame-fill:var(--paper-sunken)]')}
      >
        <Glyph rows={on ? SPEAKER_ON : SPEAKER_OFF} />
        <span className="sr-only sm:not-sr-only">Sound</span>
      </button>
    </span>
  );
}
