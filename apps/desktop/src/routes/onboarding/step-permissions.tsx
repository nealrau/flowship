/*
 * Step 2, Permissions, in one pass (idea 2). Every permission FlowShip needs
 * is on one screen, in order: Microphone, Accessibility, Screen Recording
 * (and Contacts and Full Disk Access when "What Flow knows" is on). One
 * button at a time, on the permission the pass is at: Allow raises the
 * system's own prompt the first time; after that, Open Settings opens the
 * exact pane with one line naming the switch. When a permission turns on,
 * the pass moves to the next by itself, and when nothing is left the setup
 * moves on to the next step by itself. Screen Recording is asked here so a
 * task never stops to ask for it. On Windows only the microphone needs a yes.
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
import { actionFor, currentPermission, knowsFrom, needsRestart, PERMISSION_TITLE, passFinished, passGranted, permissionPass, stateOf } from './permission-pass';
import { APP, FLOW } from './steps';

interface RowText {
  icon: IconName;
  why: ReactNode;
  /** Where to find it in System Settings, for the "finish there" hint. */
  pane: string;
}

const STATUS: Record<PermissionState, { word: string; icon?: IconName; className: string }> = {
  granted: { word: 'On', icon: 'check', className: 'text-ink' },
  'not-determined': { word: 'Not yet', className: 'text-ink-muted' },
  denied: { word: 'Off', icon: 'warning', className: 'text-ink' },
  restricted: { word: 'Blocked', icon: 'lock', className: 'text-ink' },
};

function rowText(kind: PermissionKind, windows: boolean): RowText {
  switch (kind) {
    case 'microphone':
      return {
        icon: 'mic',
        why: `So I can hear you. I only listen while you hold the ${windows ? 'keys' : 'key'}, or after the wake word if you turn it on.`,
        pane: windows ? 'Windows Settings, Privacy and security, Microphone' : 'Privacy and Security, Microphone',
      };
    case 'accessibility':
      return { icon: 'accessibility', why: 'So I can type where your cursor is, read the field you type into so names come out right, and notice the trigger key.', pane: 'Privacy and Security, Accessibility' };
    case 'screenRecording':
      return { icon: 'eye', why: `So I can see the window you ask me about. I only look when a task needs it, and the picture stays on this Mac.`, pane: 'Privacy and Security, Screen Recording' };
    case 'contacts':
      return { icon: 'user', why: 'So I spell the names of people you write to. Only names, never numbers or addresses.', pane: 'Privacy and Security, Contacts' };
    case 'fullDiskAccess':
      return { icon: 'folder', why: "So I can learn site names from Safari's history. Other browsers do not need it.", pane: 'Privacy and Security, Full Disk Access' };
    default:
      return { icon: 'lock', why: '', pane: 'Privacy and Security' };
  }
}

function errorText(error: unknown): string {
  const text = error instanceof Error ? error.message : typeof error === 'string' ? error : '';
  return text || 'The system did not answer.';
}

/** How long the pass shows "all set" before moving on by itself. */
const MOVE_ON_MS = 900;

export function PermissionsStep() {
  const { permissions, platform, announce, settings, goTo, reduced, cameBack } = useOnboarding();
  const [asking, setAsking] = useState<PermissionKind | null>(null);
  const [asked, setAsked] = useState<ReadonlySet<PermissionKind>>(new Set());
  const [later, setLater] = useState<ReadonlySet<PermissionKind>>(new Set());
  const [problem, setProblem] = useState<string | null>(null);
  const windows = platform === 'windows';
  const pass = permissionPass(platform, knowsFrom(settings?.context));
  const current = currentPermission(pass, permissions, later);
  const finished = passFinished(pass, permissions, later);
  const granted = passGranted(pass, permissions);

  // Say it out loud when a permission turns on, wherever the change came from.
  const previous = useRef(permissions);
  useEffect(() => {
    const before = previous.current;
    previous.current = permissions;
    if (!before || !permissions) return;
    for (const item of pass) {
      if (before[item.kind] !== 'granted' && permissions[item.kind] === 'granted') announce(`${PERMISSION_TITLE[item.kind]} is on.`);
    }
    // `pass` follows the platform and one setting.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [permissions, announce]);

  // Nothing left to ask: move on by itself, once, only if this visit changed something.
  const startedFinished = useRef<boolean | null>(null);
  useEffect(() => {
    if (permissions && startedFinished.current === null) startedFinished.current = finished;
  }, [permissions, finished]);
  useEffect(() => {
    if (!finished || startedFinished.current !== false) return;
    const id = window.setTimeout(() => goTo('key'), reduced ? 300 : MOVE_ON_MS);
    return () => window.clearTimeout(id);
  }, [finished, goTo, reduced]);

  const allow = async (kind: PermissionKind) => {
    setAsking(kind);
    setProblem(null);
    try {
      const result = await bridge.system.requestPermission(kind);
      if (result !== 'granted') setAsked((a) => new Set(a).add(kind));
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
      setAsked((a) => new Set(a).add(kind));
    } catch (error) {
      setProblem(errorText(error));
    }
  };

  const notNow = (kind: PermissionKind) => {
    setLater((l) => new Set(l).add(kind));
    announce(`${PERMISSION_TITLE[kind]} skipped for now.`);
  };

  const count = pass.length;
  const say = !permissions
    ? [`Checking what ${windows ? 'Windows' : 'macOS'} already allows.`]
    : finished && granted
      ? [`That's everything I need. Thank you.`]
      : finished
        ? [`That's all for now. Anything still off waits on the home screen.`]
        : windows
          ? [`Windows asks before any app can use your microphone. That's the only one I need.`]
          : cameBack
            ? [`I'm back. macOS restarted me to switch that on. Let's go on where we were.`]
            : [`macOS asks before any app can hear you, type for you, or see a window. Let's do all ${count} now, one after another, so I never stop to ask later. For Screen Recording macOS restarts me once. I come back right here.`];

  return (
    <div className="flex flex-col gap-6">
      <FlowSays id="permissions" title={windows ? 'One permission.' : 'Permissions, in one go.'} muted="Here's why." say={say} />
      <ol className="flex flex-col gap-3" aria-label="Permissions">
        {pass.map((item, index) => {
          const state = stateOf(permissions, item.kind);
          const status = STATUS[state];
          const isCurrent = current?.kind === item.kind;
          const text = rowText(item.kind, windows);
          const title = PERMISSION_TITLE[item.kind];
          const titleId = `perm-${item.kind}`;
          const action = actionFor(item.kind, state, asked.has(item.kind));
          const setAside = later.has(item.kind) && state !== 'granted';
          return (
            <Card as="li" key={item.kind} className={cn('flex items-start gap-3 px-4 py-3', !isCurrent && state !== 'granted' && 'opacity-70')} aria-current={isCurrent ? 'step' : undefined}>
              <span aria-hidden className="mt-[3px] w-4 shrink-0 font-pixel text-px-1 text-ink-muted">
                {index + 1}
              </span>
              <PixelIcon name={text.icon} className="mt-[2px] shrink-0 text-ink" />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                  <p className="flex flex-wrap items-baseline gap-x-2">
                    <span id={titleId} className="font-pixel text-px-1 text-ink">
                      {title}
                    </span>
                    <span className="font-pixel text-px-1 text-ink-muted">{item.required ? 'needed' : 'optional'}</span>
                  </p>
                  <span className={cn('flex items-center gap-2 font-pixel text-px-1', status.className)}>
                    {status.icon && <PixelIcon name={status.icon} />}
                    {setAside ? 'Later' : state === 'denied' ? <span className="bg-mark px-1 text-on-mark">{status.word}</span> : status.word}
                  </span>
                </div>
                {(isCurrent || state !== 'granted') && <p className="text-[14px] leading-5 text-ink-muted">{text.why}</p>}
                {isCurrent && action === 'settings' && !needsRestart(item.kind, state, asked.has(item.kind)) && (
                  <p className="text-[13px] leading-5 text-ink">
                    {state === 'denied' ? `${windows ? 'Windows' : 'macOS'} will not ask again. ` : ''}Turn on {APP} in {text.pane}. I'll see it the moment you do.
                  </p>
                )}
                {isCurrent && needsRestart(item.kind, state, asked.has(item.kind)) && (
                  <p className="text-[13px] leading-5 text-ink">
                    Turn on {APP} in {text.pane}. macOS then offers Quit &amp; Reopen: choose it, or press Restart {APP} here. Either way, setup comes back right here.
                  </p>
                )}
                {isCurrent && action === 'blocked' && <p className="text-[13px] leading-5 text-ink">Your organization manages this setting.</p>}
                {isCurrent && (
                  <span className="mt-2 flex flex-wrap items-center gap-2">
                    {action === 'allow' && (
                      <Button size="sm" variant="primary" loading={asking === item.kind} onClick={() => void allow(item.kind)} aria-describedby={titleId}>
                        Allow
                      </Button>
                    )}
                    {action === 'settings' && (
                      <Button size="sm" variant={needsRestart(item.kind, state, asked.has(item.kind)) ? 'secondary' : 'primary'} trailing={<PixelIcon name="external" />} onClick={() => void openSettings(item.kind)} aria-describedby={titleId}>
                        Open Settings
                      </Button>
                    )}
                    {needsRestart(item.kind, state, asked.has(item.kind)) && (
                      <Button size="sm" variant="primary" icon={<PixelIcon name="refresh" />} onClick={() => void bridge.privacy.restartForPermission('permissions')} aria-describedby={titleId}>
                        Restart {APP}
                      </Button>
                    )}
                    <Button size="sm" variant="ghost" onClick={() => notNow(item.kind)} aria-describedby={titleId}>
                      {item.required ? 'Not now' : 'Continue without it'}
                    </Button>
                  </span>
                )}
                {setAside && (
                  <span className="mt-1">
                    <Button size="sm" variant="ghost" onClick={() => setLater((l) => new Set([...l].filter((k) => k !== item.kind)))} aria-describedby={titleId}>
                      Ask me now
                    </Button>
                  </span>
                )}
              </div>
            </Card>
          );
        })}
      </ol>
      {problem && <Problem>{problem}</Problem>}
      <IconLine icon="lock">
        {APP} never reads or types into password fields. When one has focus, I stay out of it. {FLOW} looks at a window only for a task you asked for.
      </IconLine>
      <SimulatedNote>Allow pretends {windows ? 'Windows' : 'macOS'} said yes, and Open Settings opens nothing.</SimulatedNote>
    </div>
  );
}
