/*
 * UpdateButton: a small "Update FlowShip" control for the title bar, like
 * Claude Desktop's relaunch-to-update button.
 *
 * New for FlowShip (no 21st.dev source). It stays out of the way until an
 * update is ready: then it shows the arrow-into-tray icon and a square
 * ready dot, and pressing it relaunches into the new version. Other states:
 * checking and downloading (quiet, with a stepped progress line), relaunching
 * (busy), and failed (a mark highlight; pressing retries). The dot is ink,
 * not red, because red only ever means the microphone is live.
 */
import { forwardRef, type ButtonHTMLAttributes } from 'react';
import { cn } from './cn';
import { PixelIcon } from '../icons/PixelIcon';
import { Button } from './button';
import { PixelGlyph } from './pixel';

export type UpdateState = 'idle' | 'checking' | 'downloading' | 'ready' | 'installing' | 'error';

export interface UpdateButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'children'> {
  state: UpdateState;
  /** The version that is ready, such as "0.4.0". */
  version?: string;
  /** Download progress, 0 to 1, while downloading. */
  progress?: number;
  /** Label override. Default "Update FlowShip". */
  label?: string;
}

export const UpdateButton = forwardRef<HTMLButtonElement, UpdateButtonProps>(function UpdateButton(
  { state, version, progress = 0, label = 'Update FlowShip', className, ...props },
  ref,
) {
  if (state === 'idle') return null;

  if (state === 'checking' || state === 'downloading') {
    const pct = Math.round(Math.min(1, Math.max(0, progress)) * 100);
    return (
      <span role="status" className={cn('inline-flex h-6 flex-col justify-center gap-1 px-2', className)}>
        <span className="font-pixel text-px-1 text-ink-faint">{state === 'checking' ? 'Checking for updates' : `Downloading update ${pct}%`}</span>
        {state === 'downloading' && (
          <span aria-hidden className="block h-px w-full bg-rule">
            <span className="block h-px bg-ink-muted transition-[width] duration-300 ease-[steps(4,end)]" style={{ width: `${pct}%` }} />
          </span>
        )}
      </span>
    );
  }

  const ready = state === 'ready';
  const failed = state === 'error';
  return (
    <span className={cn('relative inline-flex', className)}>
      <Button
        ref={ref}
        size="sm"
        variant={failed ? 'danger' : 'secondary'}
        loading={state === 'installing'}
        icon={failed ? <PixelIcon name="warning" /> : <PixelIcon name="download" />}
        title={ready ? `${version ? `FlowShip ${version}` : 'An update'} is ready. Relaunch to update.` : failed ? 'The update could not be installed. Try again.' : undefined}
        aria-label={ready ? `${label}, version ${version ?? 'new'} is ready, relaunches FlowShip` : undefined}
        {...props}
      >
        {state === 'installing' ? 'Relaunching' : failed ? 'Update failed, retry' : label}
      </Button>
      {ready && (
        <span aria-hidden className="pointer-events-none absolute -top-[3px] -right-[3px] block bg-paper p-px">
          <PixelGlyph name="dot" className="text-ink" />
        </span>
      )}
    </span>
  );
});

export default UpdateButton;
