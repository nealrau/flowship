/*
 * How Flow runs a plan (decision D66): Watch (apps come forward, Flow's cursor
 * shows each step, a yellow ring marks the screen, Esc stops) or Ghost (steps
 * run in the background, the user keeps working). The choice is a setting,
 * read from and written to bridge.settings, so it matches Settings > Agent.
 */
import { useCallback, useContext, useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import type { AgentExecution, AgentPace, AgentPermission } from '@/bridge/types';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { FLOW } from './flow';

export const EXECUTION_LINE: Record<AgentExecution, string> = {
  watch: `Watch: apps come forward, ${FLOW}'s cursor shows each step, and a yellow ring marks the screen. Press Esc twice to stop, or move the mouse to pause it.`,
  ghost: `Ghost: steps run in the background while you keep working. ${FLOW}'s own cursor shows where it is; your mouse and keyboard stay yours.`,
};

export const HONEST_NOTE = `${FLOW} acts through macOS (opening apps and pages, scripts, Shortcuts, files). It never moves your own mouse.`;

/** The modes in a few words, for the line under the plan's run choices. */
export const EXECUTION_SHORT: Record<AgentExecution, string> = {
  watch: 'Watch: you see each step, and Esc stops.',
  ghost: 'Ghost: runs in the background while you work.',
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

/** What each pace means, under the picker. */
export const PACE_LINE: Record<AgentPace, string> = {
  fast: `${FLOW} works at full speed.`,
  balanced: `${FLOW} takes a short look at each new page before it acts.`,
  deliberate: `A pace you can follow: ${FLOW}'s cursor glides slowly, it pauses briefly on each new page, and it takes one action at a time. Say "at a human pace" in a request for one task, or add "from now on" to change this.`,
};

/** Flow's pace on screen tasks: Fast (as always), Balanced, Deliberate. */
export function PacePicker({ value, onChange, disabled, describedBy, className }: { value: AgentPace; onChange: (next: AgentPace) => void; disabled?: boolean; describedBy?: string; className?: string }) {
  const labelId = useId();
  return (
    <div className={className ?? 'flex items-center gap-2'}>
      <span id={labelId} className="font-pixel text-px-1 text-ink-muted">
        Pace
      </span>
      <SegmentedControl<AgentPace>
        kind="radio"
        size="sm"
        aria-labelledby={labelId}
        aria-describedby={describedBy}
        value={value}
        onValueChange={onChange}
        disabled={disabled}
        options={[
          { value: 'fast', label: 'Fast' },
          { value: 'balanced', label: 'Balanced' },
          { value: 'deliberate', label: 'Deliberate' },
        ]}
      />
    </div>
  );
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
          { value: 'ghost', label: word('ghost', 'Ghost'), mark: <PixelIcon name="mode-ghost" /> },
        ]}
      />
    </div>
  );
}

/* ------------------------------------------------ Ghost and Rogue together */

/**
 * The warning for Ghost and Rogue on together (idea 3), in plain words: Flow
 * works out of sight and does not stop to ask, so the user may not see what
 * it did until it is done. Null unless both are on.
 */
export function ghostRogueWarning(execution: AgentExecution, permission: AgentPermission, subject: 'flow' | 'clients' = 'flow'): string | null {
  if (execution !== 'ghost' || permission !== 'rogue') return null;
  if (subject === 'clients')
    return `Ghost and Rogue are both on. Other agents you allowed can use your apps through ${FLOW} out of sight, without asking you first, so you may not see what they did until it is done.`;
  return `Ghost and Rogue are both on. ${FLOW} works out of sight and does not stop to ask you first, so you may not see what it did until it is done.`;
}

/** Shows the warning while Ghost and Rogue are both on; it appears as soon as the second one is turned on. */
export function GhostRogueWarning({ execution, permission, subject = 'flow', className }: { execution: AgentExecution; permission: AgentPermission; subject?: 'flow' | 'clients'; className?: string }) {
  const text = ghostRogueWarning(execution, permission, subject);
  return (
    <div role="status" aria-live="polite" className={className}>
      {text && (
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink" data-ghost-rogue>
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{text}</span>
        </p>
      )}
    </div>
  );
}
