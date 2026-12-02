/*
 * The navigation's sound switch: the shared pixel speaker icons (sound-on,
 * sound-off), off by default and remembered.
 */
import { useSound } from '@site/lib/sound';
import { Icon } from '@site/components/icon';
import { Tooltip } from '@site/components/tooltip';
import { cn } from '@ui/lib/utils';

export function SoundToggle({ className }: { className?: string }) {
  const { on, set } = useSound();
  return (
    <span className={cn('px-btn-wrap', className)}>
      <Tooltip label={on ? 'Sound effects on' : 'Sound effects off'}>
        <button
          type="button"
          aria-pressed={on}
          onClick={() => set(!on)}
          className={cn('px-frame px-btn px-btn--secondary px-btn--sm gap-2 px-3', on && '[--frame-fill:var(--paper-sunken)]')}
        >
          <Icon name={on ? 'sound-on' : 'sound-off'} />
          <span className="sr-only xl:not-sr-only">Sound</span>
        </button>
      </Tooltip>
    </span>
  );
}
