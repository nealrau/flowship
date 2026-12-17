/*
 * When Flow pauses for your OK (decision D69): Manual, Auto, Rogue, Custom.
 * The mode and the Custom rules are settings (agentPermission,
 * agentCustomRules), so the Agent screen and Settings > Agent show and change
 * the same values. Turning on Rogue asks first, in a dialog that opens from
 * the control; Cancel keeps the mode that was on.
 */
import { useCallback, useContext, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { bridge } from '@/bridge';
import type { AgentCustomRules, AgentPermission } from '@/bridge/types';
import { DEFAULT_CUSTOM_RULES } from '@/lib/permissions';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { Dialog } from '@ui/components/dialog';
import { SegmentedControl } from '@ui/components/segmented-control';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { FLOW } from './flow';
import { GhostRogueWarning, useAgentExecution } from './execution';

/* ------------------------------------------------------------- the modes */

export interface PermissionInfo {
  value: AgentPermission;
  label: string;
  line: string;
  /** The mode's pixel icon (drawn for D69): a raised palm, a helm wheel, a pirate flag, rule toggles. */
  icon: IconName;
}

export const PERMISSIONS: readonly PermissionInfo[] = [
  { value: 'manual', label: 'Manual', line: 'Asks before every step.', icon: 'mode-manual' },
  { value: 'auto', label: 'Auto', line: 'Runs safe steps, pauses anything risky.', icon: 'mode-auto' },
  { value: 'rogue', label: 'Rogue', line: 'Never pauses. Hard limits still apply.', icon: 'mode-rogue' },
  { value: 'custom', label: 'Custom', line: 'Your own rules.', icon: 'mode-custom' },
];

export const PERMISSION_INFO = Object.fromEntries(PERMISSIONS.map((p) => [p.value, p])) as Record<AgentPermission, PermissionInfo>;

/** The hard limits, in the words the UI uses everywhere. */
export const HARD_LIMITS = `${FLOW} never types, reads, or changes passwords and never asks for administrator rights. Installs stay a hand-off: you click Install.`;

/* ------------------------------------------------------------ the setting */

export interface AgentPermissionState {
  mode: AgentPermission;
  rules: AgentCustomRules;
  ready: boolean;
  setMode: (next: AgentPermission) => void;
  setRules: (next: AgentCustomRules) => void;
}

/** The mode and rules. Inside the main window the shared settings copy is the source; elsewhere the bridge. */
export function useAgentPermission(): AgentPermissionState {
  const main = useContext(MainContext);
  const [own, setOwn] = useState<{ mode: AgentPermission; rules: AgentCustomRules } | null>(null);

  useEffect(() => {
    if (main) return;
    let live = true;
    const read = () => {
      bridge.settings
        .get()
        .then((s) => live && setOwn({ mode: s.agentPermission ?? 'auto', rules: s.agentCustomRules ?? DEFAULT_CUSTOM_RULES }))
        .catch(() => {});
    };
    read();
    window.addEventListener('focus', read);
    return () => {
      live = false;
      window.removeEventListener('focus', read);
    };
  }, [main]);

  const save = useCallback(
    (patch: { agentPermission?: AgentPermission; agentCustomRules?: AgentCustomRules }) => {
      if (main) void main.updateSettings(patch);
      else {
        setOwn((o) => ({ mode: patch.agentPermission ?? o?.mode ?? 'auto', rules: patch.agentCustomRules ?? o?.rules ?? DEFAULT_CUSTOM_RULES }));
        void bridge.settings.set(patch);
      }
    },
    [main],
  );

  const settings = main ? main.settings : null;
  return {
    mode: (main ? settings?.agentPermission : own?.mode) ?? 'auto',
    rules: (main ? settings?.agentCustomRules : own?.rules) ?? DEFAULT_CUSTOM_RULES,
    ready: main ? Boolean(settings) : Boolean(own),
    setMode: useCallback((agentPermission: AgentPermission) => save({ agentPermission }), [save]),
    setRules: useCallback((agentCustomRules: AgentCustomRules) => save({ agentCustomRules }), [save]),
  };
}

/* -------------------------------------------------------------- the picker */

export interface PermissionPickerProps {
  permission: AgentPermissionState;
  /** Whose actions the mode governs: Flow's own plans, or other agents using Flow (D72). */
  subject?: 'flow' | 'clients';
  /** Visible label before the control. */
  label: ReactNode;
  disabled?: boolean;
  /** Shown after the control while Custom is on (the Agent screen's "Edit rules"). */
  extra?: ReactNode;
  /** Ids of elements that describe the control (the mode's line). */
  describedBy?: string;
  /** Only the chosen mode keeps its word, on a narrow window or always (the others keep it for screen readers). */
  compact?: boolean | 'always';
  className?: string;
}

/** Four modes in the indented segmented control. Picking Rogue asks first. */
export function PermissionPicker({ permission, subject = 'flow', label, disabled, extra, describedBy, compact = false, className }: PermissionPickerProps) {
  const { mode, setMode, ready } = permission;
  const labelId = useId();
  const pickerRef = useRef<HTMLDivElement | null>(null);
  const [asking, setAsking] = useState(false);

  return (
    <div className={cn('flex flex-wrap items-center gap-x-3 gap-y-2', className)}>
      <span id={labelId} className="font-pixel text-px-1 text-ink-muted">
        {label}
      </span>
      <SegmentedControl<AgentPermission>
        ref={pickerRef}
        kind="radio"
        size="sm"
        aria-labelledby={labelId}
        aria-describedby={describedBy}
        disabled={disabled || !ready}
        value={mode}
        onValueChange={(next) => {
          if (next === 'rogue' && mode !== 'rogue') setAsking(true);
          else setMode(next);
        }}
        options={PERMISSIONS.map((p) => ({
          value: p.value,
          label: compact && p.value !== mode ? <span className={compact === 'always' ? 'sr-only' : 'sr-only @lg:not-sr-only'}>{p.label}</span> : p.label,
          mark: <PixelIcon name={p.icon} />,
        }))}
      />
      {extra}
      <RogueDialog
        open={asking}
        subject={subject}
        origin={pickerRef}
        previous={PERMISSION_INFO[mode].label}
        onCancel={() => setAsking(false)}
        onConfirm={() => {
          setAsking(false);
          setMode('rogue');
        }}
      />
    </div>
  );
}

/** The selected mode's one line, for under the picker. */
export function PermissionLine({ mode, subject = 'flow', id, className }: { mode: AgentPermission; subject?: 'flow' | 'clients'; id?: string; className?: string }) {
  const info = PERMISSION_INFO[mode];
  const [execution] = useAgentExecution();
  return (
    <>
    <p id={id} className={cn('flex items-start gap-2 text-[13px] leading-5 text-ink-muted', className)}>
      <PixelIcon name={info.icon} className="mt-[2px] shrink-0 text-ink" />
      <span>
        <span className="font-pixel text-px-1 text-ink">{info.label}</span> {info.line}
        {mode === 'rogue' ? ` ${HARD_LIMITS}` : ''}
        {subject === 'clients' ? ' Payments other agents ask for always wait for your OK, in every mode.' : ''}
      </span>
    </p>
    <GhostRogueWarning execution={execution} permission={mode} subject={subject} />
    </>
  );
}

/* ---------------------------------------------------------- Rogue dialog */

/**
 * What Rogue does, in the words of its dialog. They must say only what the permission rule does
 * (`decide_ui` in crates/flowship-core/src/ui_risk.rs): Rogue runs deleting, sending, and changing settings
 * without asking, and installs and spending still wait in every mode (`Class::always_asks`). A test checks
 * these words against that rule.
 */
export const ROGUE_WORDS = {
  flow: {
    acts: `${FLOW} will delete, share, and change settings without asking you first. Every step of a plan runs as soon as you press Run.`,
    waits: 'Installs, spending money, and submitting, sending or posting still wait for your OK.',
    pages: `A web page ${FLOW} reads can try to steer it, and in Rogue nothing stops ${FLOW} from sending what it read.`,
  },
  clients: {
    acts: `Apps you allowed, like Claude Code, will press, type, delete, share, and change settings through ${FLOW} without asking you first.`,
    waits: 'Installs, payments, and submitting, sending or posting still wait for your OK.',
    pages: '',
  },
} as const;

function RogueDialog({
  open,
  subject,
  origin,
  previous,
  onCancel,
  onConfirm,
}: {
  open: boolean;
  subject: 'flow' | 'clients';
  origin: React.RefObject<HTMLDivElement | null>;
  previous: string;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const titleId = useId();
  const bodyId = useId();
  const cancelRef = useRef<HTMLButtonElement | null>(null);
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onCancel();
      }}
      role="alertdialog"
      aria-labelledby={titleId}
      aria-describedby={bodyId}
      initialFocus={cancelRef}
      origin={origin}
      className="w-[min(480px,100%)]"
    >
      <div className="flex flex-col gap-4 p-5">
        <h2 id={titleId} className="flex items-center gap-2 font-display text-disp-1 text-ink">
          <PixelIcon name="mode-rogue" className="shrink-0" />
          Turn on Rogue mode?
        </h2>
        <div id={bodyId} className="flex flex-col gap-3 text-[14px] leading-5 text-ink">
          <p>
            {ROGUE_WORDS[subject].acts} {ROGUE_WORDS[subject].waits}
          </p>
          {ROGUE_WORDS[subject].pages && <p>{ROGUE_WORDS[subject].pages}</p>}
          <p className="text-ink-muted">
            {FLOW} still never types, reads, or changes passwords and never asks for administrator rights.
            {subject === 'clients' ? ' Esc still stops them.' : ' Installs stay a hand-off where you click Install.'}
          </p>
        </div>
        <div className="flex flex-wrap justify-end gap-2 pt-1">
          <Button ref={cancelRef} variant="ghost" onClick={onCancel}>
            Keep {previous}
          </Button>
          <Button variant="danger" onClick={onConfirm}>
            Turn on Rogue
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
