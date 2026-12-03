/*
 * How Flow runs a plan (decision D66): Watch (apps come forward, Flow's cursor
 * shows each step, a yellow ring marks the screen, Esc stops) or Ninja (steps
 * run in the background, the user keeps working). The choice is a setting,
 * read from and written to bridge.settings, so it matches Settings > Agent.
 */
import { useCallback, useContext, useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import type { AgentExecution } from '@/bridge/types';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { FLOW } from './flow';

export const EXECUTION_LINE: Record<AgentExecution, string> = {
  watch: `Watch: apps come forward, ${FLOW}'s cursor shows each step, and a yellow ring marks the screen. Press Esc to stop.`,
  ninja: `Ninja: steps run in the background while you keep working. ${FLOW}'s own cursor shows where it is; your mouse and keyboard stay yours.`,
};

export const HONEST_NOTE = `${FLOW} acts through macOS (opening apps and pages, scripts, Shortcuts, files). It never moves your own mouse.`;

/** The modes in a few words, for the line under the plan's run choices. */
export const EXECUTION_SHORT: Record<AgentExecution, string> = {
  watch: 'Watch: you see each step, and Esc stops.',
  ninja: 'Ninja: runs in the background while you work.',
};

/** The current mode and a setter. Inside the main window the shared settings copy is the source; elsewhere the bridge. */
export function useAgentExecution(): [AgentExecution, (next: AgentExecution) => void] {
  const main = useContext(MainContext);
  const [own, setOwn] = useState<AgentExecution | null>(null);

  // Outside the main window there is no shared copy: read the bridge, and again when the window comes back.
  useEffect(() => {
    if (main) return;
    let live = true;
    const read = () => {
      bridge.settings
        .get()
        .then((s) => live && setOwn(s.agentExecution ?? 'watch'))
        .catch(() => {});
    };
    read();
    window.addEventListener('focus', read);
    return () => {
      live = false;
      window.removeEventListener('focus', read);
    };
  }, [main]);

  const set = useCallback(
    (next: AgentExecution) => {
      if (main) void main.updateSettings({ agentExecution: next });
      else {
        setOwn(next);
        void bridge.settings.set({ agentExecution: next });
      }
    },
    [main],
  );

  return [(main ? main.settings?.agentExecution : own) ?? 'watch', set];
}

export function ExecutionPicker({
  value,
  onChange,
  disabled,
  label = 'Run in',
  describedBy,
  compact = false,
  className,
}: {
  value: AgentExecution;
  onChange: (next: AgentExecution) => void;
  disabled?: boolean;
  label?: string;
  describedBy?: string;
  /** Only the chosen mode keeps its word, on a narrow window or always (the others keep it for screen readers). */
  compact?: boolean | 'always';
  className?: string;
}) {
  const word = (v: AgentExecution, text: string) =>
    compact && v !== value ? <span className={compact === 'always' ? 'sr-only' : 'sr-only @lg:not-sr-only'}>{text}</span> : text;
  const labelId = useId();
  return (
    <div className={className ?? 'flex items-center gap-2'}>
      <span id={labelId} className="font-pixel text-px-1 text-ink-muted">
        {label}
      </span>
      <SegmentedControl<AgentExecution>
        kind="radio"
        size="sm"
        aria-labelledby={labelId}
        aria-describedby={describedBy}
        value={value}
        onValueChange={onChange}
        disabled={disabled}
        options={[
          { value: 'watch', label: word('watch', 'Watch'), mark: <PixelIcon name="mode-watch" /> },
          { value: 'ninja', label: word('ninja', 'Ninja'), mark: <PixelIcon name="mode-ninja" /> },
        ]}
      />
    </div>
  );
}
