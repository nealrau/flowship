/*
 * The Kill Switch: a red button with the pixel skull, right next to every
 * Stop (the notch's panel, the Agent screen while a task runs, the Ghost
 * indicator and the Watch banner). It asks nothing: it is the emergency exit.
 * The app writes a small continuation record and ends every FlowShip process
 * on a thread of its own (src-tauri kill.rs), so it works even when the
 * window is busy. The next launch offers to continue.
 */
import { cn } from '@ui/components/cn';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge } from '@/bridge';

export const KILL_SWITCH = 'Kill Switch';
export const KILL_SWITCH_HINT = 'Ends every FlowShip process now. Reopen FlowShip to continue the task.';

/** Presses the Kill Switch. */
export function killSwitch(): void {
  void bridge.agent.killSwitch().catch(() => undefined);
}

/**
 * The button. `tone`: on the notch's black ('notch', 24 px tall, like its other buttons), on paper
 * ('app', the Agent screen's 40 px row), or as a small icon-only button ('icon', the Ghost indicator).
 */
export function KillSwitchButton({ tone, className }: { tone: 'notch' | 'app' | 'icon'; className?: string }) {
  const icon = tone === 'icon';
  return (
    <button
      type="button"
      aria-label={KILL_SWITCH}
      title={`${KILL_SWITCH}: ${KILL_SWITCH_HINT}`}
      onClick={killSwitch}
      data-kill-switch={tone}
      className={cn(
        'flex shrink-0 cursor-pointer items-center justify-center gap-1 bg-live text-on-live select-none active:brightness-90',
        tone === 'notch' && 'h-6 px-1.5 text-[12px] leading-4',
        tone === 'app' && 'h-10 px-3 font-pixel text-px-1',
        icon && 'h-6 w-6',
        className,
      )}
    >
      <PixelIcon name="skull" className="shrink-0" />
      {!icon && <span>{KILL_SWITCH}</span>}
    </button>
  );
}
