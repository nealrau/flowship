/*
 * The navigation's Motion switch, next to Sound (docs/design/motion.md, C5).
 * Pauses every loop on the site: scenes, the character, caret blinks, typing
 * (shown finished), and outline flourishes. On by default, off by default when
 * the OS asks for reduced motion, and remembered. Hover, press, and focus keep
 * working: they are state, not motion. Uses the shared pause and play icons.
 */
import { setMotion, useMotion } from '@site/lib/motion';
import { useSound } from '@site/lib/sound';
import { Icon } from '@site/components/icon';
import { Tooltip } from '@site/components/tooltip';
import { cn } from '@ui/lib/utils';

export function MotionToggle({ className }: { className?: string }) {
  const on = useMotion();
  const { play } = useSound();
  return (
    <span className={cn('px-btn-wrap', className)}>
      <Tooltip label={on ? 'Pause motion' : 'Play motion'}>
        <button
          type="button"
          aria-pressed={on}
          onClick={() => {
            setMotion(!on);
            play('tick');
          }}
          className={cn('px-frame px-btn px-btn--secondary px-btn--sm gap-2 px-3', !on && '[--frame-fill:var(--paper-sunken)]')}
        >
          <Icon name={on ? 'pause' : 'play'} />
          <span className="sr-only xl:not-sr-only">Motion</span>
        </button>
      </Tooltip>
    </span>
  );
}
