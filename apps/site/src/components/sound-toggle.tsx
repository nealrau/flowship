/*
 * The navigation's sound switch: the shared pixel speaker icons (sound-on,
 * sound-off), off by default and remembered.
 */
import { useSound } from '@site/lib/sound';
import { Icon } from '@site/components/icon';
import { cn } from '@ui/lib/utils';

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
        <Icon name={on ? 'sound-on' : 'sound-off'} />
        <span className="sr-only sm:not-sr-only">Sound</span>
      </button>
    </span>
  );
}
