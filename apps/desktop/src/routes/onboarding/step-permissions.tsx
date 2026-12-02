/*
 * Step 2, Permissions: Microphone and Accessibility are required, Input
 * Monitoring is optional (Apple DTS: Accessibility already covers listening
 * and posting events). Each row shows live status, a Grant button, and a way
 * into System Settings, and says plainly why it is needed. On Windows only the
 * microphone needs a yes.
 */
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { bridge } from '@/bridge';
import type { PermissionKind, PermissionState } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card, IconLine, Problem, SimulatedNote } from './kit';
import { APP, permissionsOk } from './steps';

interface Row {
  kind: PermissionKind;
  icon: IconName;
  title: string;
  required: boolean;
  why: ReactNode;
  /** Where to find it in System Settings, for the "finish there" hint. */
  pane: string;
  note?: ReactNode;
}

const STATUS: Record<PermissionState, { word: string; icon?: IconName; className: string }> = {
  granted: { word: 'Granted', icon: 'check', className: 'text-ink' },
  'not-determined': { word: 'Not yet', className: 'text-ink-muted' },
  denied: { word: 'Denied', icon: 'warning', className: 'text-ink' },
  restricted: { word: 'Blocked', icon: 'lock', className: 'text-ink' },
};

function errorText(error: unknown): string {
  const text = error instanceof Error ? error.message : typeof error === 'string' ? error : '';
  return text || 'The system did not answer.';
}

export function PermissionsStep() {
  const { permissions, platform, info, announce } = useOnboarding();
  const [asking, setAsking] = useState<PermissionKind | null>(null);
  const [waiting, setWaiting] = useState<ReadonlySet<PermissionKind>>(new Set());
  const [problem, setProblem] = useState<string | null>(null);
  const windows = platform === 'windows';
  const macMajor = Number.parseInt(info?.macOS ?? '', 10);

  const rows: Row[] = windows
    ? [
        {
          kind: 'microphone',
          icon: 'mic',
          title: 'Microphone',
          required: true,
          why: 'So I can hear you while you hold the keys. I only listen when you ask me to.',
          pane: 'Windows Settings, Privacy and security, Microphone',
        },
      ]
    : [
        {
          kind: 'microphone',
          icon: 'mic',
          title: 'Microphone',
          required: true,
          why: 'So I can hear you while you hold the key. I only listen when you ask me to.',
          pane: 'Privacy and Security, Microphone',
        },
        {
          kind: 'accessibility',
          icon: 'accessibility',
          title: 'Accessibility',
          required: true,
          why: 'So I can type where your cursor is, read the field you are typing into so names come out right, and notice the fn key.',
          pane: 'Privacy and Security, Accessibility',
          note:
            macMajor >= 27 ? <>On macOS {info?.macOS}, System Settings may list this as Device Control and Data Access.</> : undefined,
        },
        {
          kind: 'inputMonitoring',
          icon: 'keyboard',
          title: 'Input Monitoring',
          required: false,
          why: 'Only if macOS asks for it on your Mac. Accessibility already covers what I need.',
          pane: 'Privacy and Security, Input Monitoring',
        },
      ];

  // Say it out loud when a permission turns on, wherever the change came from.
  const previous = useRef(permissions);
  useEffect(() => {
    const before = previous.current;
    previous.current = permissions;
    if (!before || !permissions) return;
    for (const row of rows) {
      if (before[row.kind] !== 'granted' && permissions[row.kind] === 'granted') announce(`${row.title} is on.`);
    }
    // `rows` only changes with the platform.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [permissions, announce]);

  const grant = async (kind: PermissionKind) => {
    setAsking(kind);
    setProblem(null);
    try {
      const result = await bridge.system.requestPermission(kind);
      if (result !== 'granted') setWaiting((w) => new Set(w).add(kind));
    } catch (error) {
      setProblem(errorText(error));
    } finally {
      setAsking(null);
    }
  };

  const openSettings = async (kind: PermissionKind) => {
    setProblem(null);
    try {
      await bridge.system.openSettingsPane(kind);
      setWaiting((w) => new Set(w).add(kind));
    } catch (error) {
      setProblem(errorText(error));
    }
  };

  const ok = permissionsOk(permissions, platform);
  const say = !permissions
    ? [`Checking what ${windows ? 'Windows' : 'macOS'} already allows.`]
    : ok
      ? [`That's everything I need. Thank you.`]
      : windows
        ? [`Windows asks before any app can use your microphone. That's the only one I need.`]
        : [`macOS asks before any app can hear you or type for you. I need the first two. The third only matters if your Mac asks for it.`];

  return (
    <div className="flex flex-col gap-6">
      <FlowSays
        id="permissions"
        title={windows ? 'One permission.' : 'Two permissions.'}
        muted="Here's why."
        say={say}
      />
      <ul className="flex flex-col gap-3" aria-label="Permissions">
        {rows.map((row) => {
          const state: PermissionState = permissions?.[row.kind] ?? 'not-determined';
          const status = STATUS[state];
          const granted = state === 'granted';
          const titleId = `perm-${row.kind}`;
          return (
            <Card as="li" key={row.kind} className="flex items-start gap-3 px-4 py-3">
              <PixelIcon name={row.icon} className="mt-[2px] shrink-0 text-ink" />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                  <p className="flex flex-wrap items-baseline gap-x-2">
                    <span id={titleId} className="font-pixel text-px-1 text-ink">
                      {row.title}
                    </span>
                    <span className="font-pixel text-px-1 text-ink-muted">{row.required ? 'required' : 'optional'}</span>
                  </p>
                  <span className={cn('flex items-center gap-2 font-pixel text-px-1', status.className)}>
                    {status.icon && <PixelIcon name={status.icon} />}
                    {state === 'denied' ? <span className="bg-mark px-1 text-on-mark">{status.word}</span> : status.word}
                  </span>
                </div>
                <p className="text-[14px] leading-5 text-ink-muted">{row.why}</p>
                {row.note && <p className="text-[13px] leading-5 text-ink-muted">{row.note}</p>}
                {!granted && state === 'denied' && (
                  <p className="text-[13px] leading-5 text-ink">
                    {windows ? 'Windows' : 'macOS'} will not ask again. Turn on {APP} in {row.pane}.
                  </p>
                )}
                {!granted && state !== 'denied' && waiting.has(row.kind) && (
                  <p className="text-[13px] leading-5 text-ink">
                    Finish in {windows ? 'Windows Settings' : 'System Settings'}: turn on {APP} in {row.pane}. This row updates by itself.
                  </p>
                )}
                {state === 'restricted' && <p className="text-[13px] leading-5 text-ink">Your organization manages this setting.</p>}
                {!granted && state !== 'restricted' && (
                  <span className="mt-2 flex flex-wrap items-center gap-2">
                    {state === 'not-determined' && (
                      <Button
                        size="sm"
                        variant={row.required ? 'primary' : 'secondary'}
                        loading={asking === row.kind}
                        disabled={asking !== null && asking !== row.kind}
                        onClick={() => void grant(row.kind)}
                        aria-label={`Grant ${row.title}`}
                      >
                        Grant
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant={state === 'denied' ? 'secondary' : 'ghost'}
                      trailing={<PixelIcon name="external" />}
                      onClick={() => void openSettings(row.kind)}
                      aria-label={`Open Settings for ${row.title}`}
                    >
                      Open Settings
                    </Button>
                  </span>
                )}
              </div>
            </Card>
          );
        })}
      </ul>
      {problem && <Problem>{problem}</Problem>}
      <IconLine icon="lock">
        {APP} never reads or types into password fields. When one has focus, I stay out of it.
      </IconLine>
      <SimulatedNote>Grant pretends {windows ? 'Windows' : 'macOS'} said yes, and Open Settings opens nothing.</SimulatedNote>
    </div>
  );
}
