/*
 * The setup's one pass (idea 11; the owner's rule: everything is fetched by the install). Owner: builder-device.
 * One progress view for every download FlowShip needs: the total said before anything starts, what is being
 * fetched now, what is left and the time so far, and a clear way on when something fails. The same view runs in
 * the setup (after the device choice, the only place the setup downloads), in Settings, Performance (a new choice
 * fetches the difference, or the one button for what is missing), and once after an update when something the
 * profile needs is not on the disk. The model list's own Download runs this same pass for one model.
 * What it shows comes from the one list in src-tauri device/deps.rs.
 */
import { useCallback, useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import { idleInstall, type InstallPlan, type InstallStatus } from '@/bridge/areas/device';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { DownloadProgress, formatBytes } from '@ui/components/progress';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { MarkNote, Note } from './kit';

/** Minutes and seconds, "2:05". */
export function clock(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

function list(items: readonly string[]): string {
  if (items.length <= 1) return items[0] ?? '';
  return `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`;
}

/** The line above the list before the pass starts. `choice`: after a new device choice in Settings. */
export function planLine(plan: InstallPlan, device: string, choice = false): string {
  const missing = plan.items.filter((i) => i.status !== 'installed');
  if (missing.length === 0) return `Everything FlowShip needs is on ${device}. Nothing to download.`;
  if (choice) return `This choice needs ${formatBytes(plan.totalBytes)} more: ${list(missing.map((i) => i.name))}. Nothing downloads until you press Download.`;
  return `FlowShip downloads everything it needs now, in one go: ${formatBytes(plan.totalBytes)}. After this, nothing else downloads on its own, except FlowShip's own updates.`;
}

/** The pass's state in one or two sentences, for the screen and for a screen reader. */
export function statusLine(status: InstallStatus, device: string): string {
  switch (status.phase) {
    case 'running':
      return `Downloading ${formatBytes(status.doneBytes)} of ${formatBytes(status.totalBytes)}. You can keep using ${device} while this runs.`;
    case 'done':
      return status.totalBytes > 0
        ? `Everything is here: ${formatBytes(status.totalBytes)} in ${clock(status.elapsedMs)}. Nothing else downloads later, except FlowShip's own updates.`
        : `Everything FlowShip needs is on ${device}. Nothing to download.`;
    case 'failed':
      return status.message ?? (status.installed.length > 0 ? 'Most of it is here. These did not finish:' : 'These did not finish:');
    case 'cancelled':
      // The app says when what had arrived was not kept (a model the settings no longer use).
      return status.message ?? 'Stopped. What arrived is kept, and the rest picks up where it left off.';
    case 'offline':
    case 'metered':
    case 'no-space':
      return status.message ?? '';
    case 'idle':
      return '';
  }
}

export interface InstallPassBodyProps {
  plan: InstallPlan | null;
  status: InstallStatus;
  /** "this Mac" or "this PC". */
  device: string;
  onStart: (options?: { allowMetered?: boolean }) => void;
  onCancel: () => void;
  /** Leaves the view; the pass keeps going in the background. Absent where there is nowhere to go on to. */
  onContinue?: () => void;
  /** The words of the continue button before the pass starts. */
  laterLabel?: string;
  /** Shown after a new device choice: "This choice needs X more". */
  choice?: boolean;
}

/** What the right of a plan line says: here, to download, or changed on the disk since it was checked. */
export function itemState(status: InstallPlan['items'][number]['status'], device: string): string {
  switch (status) {
    case 'installed':
      return `On ${device}`;
    case 'changed':
      return 'Changed on disk, download again';
    case 'missing':
    case 'downloading':
      return 'To download';
  }
}

/** The view, as a plain component of its props, so every state can be tested. */
export function InstallPassBody({ plan, status, device, onStart, onCancel, onContinue, laterLabel = 'Later', choice = false }: InstallPassBodyProps) {
  const line = statusLine(status, device);
  const missing = plan?.items.filter((i) => i.status !== 'installed') ?? [];
  const waiting = status.phase === 'failed' ? status.failed : [];
  const later = missing.filter((i) => i.waits).map((i) => `${i.name}: ${i.waits}`);

  return (
    <div className="flex flex-col gap-3" aria-label="Downloads">
      {status.phase === 'idle' && plan && (
        <>
          <p className="text-[14px] leading-5 text-ink">{planLine(plan, device, choice)}</p>
          <ul className="flex flex-col gap-1" aria-label="What FlowShip needs">
            {plan.items.map((i) => (
              <li key={i.id} className="flex flex-wrap items-baseline justify-between gap-x-3 text-[14px] leading-5">
                <span className="text-ink">
                  <span className="font-semibold">{i.name}</span>, {formatBytes(i.sizeBytes)}. <span className="text-ink-muted">{i.role}</span>
                  {i.runsOn && <span className="block text-[12px] leading-4 text-ink-muted">{i.runsOn}</span>}
                </span>
                <span className="font-pixel text-px-1 text-ink-muted">{itemState(i.status, device)}</span>
              </li>
            ))}
          </ul>
          {plan.bundled.length > 0 && <Note>Inside the app already, nothing to fetch: {list(plan.bundled.map((b) => b.name))}.</Note>}
          {plan.notHere.map((n) => (
            <Note key={n.id}>{n.note}</Note>
          ))}
          {plan.freeBytes !== null && missing.length > 0 && <Note>Free space now: {formatBytes(plan.freeBytes)}.</Note>}
          {plan.spaceProblem && <MarkNote>{plan.spaceProblem}</MarkNote>}
        </>
      )}

      {status.phase === 'running' && (
        <DownloadProgress name="Downloading what FlowShip needs" detail={`Now: ${list(status.now) || 'starting'}. Left: ${list(status.left) || 'nothing'}. Time so far: ${clock(status.elapsedMs)}.`} state="downloading" received={status.doneBytes} total={status.totalBytes} />
      )}

      {line && (
        <p aria-live="polite" className="text-[14px] leading-5 text-ink">
          {line}
        </p>
      )}

      {waiting.length > 0 && (
        <ul className="flex flex-col gap-1" aria-label="Not downloaded yet">
          {waiting.map((w) => (
            <li key={w.id} className="text-[14px] leading-5 text-ink">
              <span className="font-semibold">{w.name}.</span> {w.reason} {w.waits}
            </li>
          ))}
        </ul>
      )}
      {(status.phase === 'failed' || status.phase === 'cancelled' || status.phase === 'offline') && onContinue && (
        <Note>Continue without them, and get them later in Settings, Performance, with one button.</Note>
      )}
      {status.phase === 'idle' && onContinue && later.length > 0 && <Note>If you wait: {later.join(' ')}</Note>}

      <div className="flex flex-wrap gap-2">
        {status.phase === 'idle' && missing.length > 0 && (
          <Button icon={<PixelIcon name="download" />} disabled={!!plan?.spaceProblem} onClick={() => onStart()}>
            Download {formatBytes(plan?.totalBytes ?? 0)}
          </Button>
        )}
        {status.phase === 'metered' && (
          <Button icon={<PixelIcon name="download" />} onClick={() => onStart({ allowMetered: true })}>
            Download anyway
          </Button>
        )}
        {(status.phase === 'failed' || status.phase === 'offline' || status.phase === 'no-space') && (
          <Button icon={<PixelIcon name="download" />} onClick={() => onStart()}>
            Try again
          </Button>
        )}
        {status.phase === 'cancelled' && (
          <Button icon={<PixelIcon name="download" />} onClick={() => onStart()}>
            Download the rest
          </Button>
        )}
        {status.phase === 'running' && (
          <Button variant="ghost" onClick={onCancel}>
            Stop
          </Button>
        )}
        {onContinue && (
          <Button variant={status.phase === 'done' || (status.phase === 'idle' && missing.length === 0) ? undefined : 'ghost'} icon={<PixelIcon name="check" />} onClick={onContinue}>
            {status.phase === 'running' ? 'Continue while it downloads' : status.phase === 'done' || (status.phase === 'idle' && missing.length === 0) ? 'Continue' : laterLabel}
          </Button>
        )}
      </div>
    </div>
  );
}

export interface InstallState {
  plan: InstallPlan | null;
  status: InstallStatus;
  start: (options?: { allowMetered?: boolean }) => Promise<void>;
  cancel: () => Promise<void>;
  refresh: () => Promise<void>;
}

/** The plan and the pass's progress, live. */
export function useInstall(): InstallState {
  const [plan, setPlan] = useState<InstallPlan | null>(null);
  const [status, setStatus] = useState<InstallStatus>(idleInstall);
  const refresh = useCallback(async () => {
    try {
      setPlan(await bridge.device.install.plan());
    } catch {
      setPlan(null);
    }
  }, []);
  useEffect(() => {
    let live = true;
    void refresh();
    void bridge.device.install
      .status()
      .then((s) => live && s.phase === 'running' && setStatus(s))
      .catch(() => undefined);
    const off = bridge.on('install-progress', (s) => {
      setStatus(s);
      if (s.phase !== 'running') void refresh();
    });
    // A file checked again in the background became ready, or changed and is to download again.
    const offModel = bridge.on('model-progress', (m) => {
      if (m.status !== 'downloading') void refresh();
    });
    return () => {
      live = false;
      off();
      offModel();
    };
  }, [refresh]);
  const start = useCallback(async (options?: { allowMetered?: boolean }) => {
    try {
      setStatus(await bridge.device.install.start(options));
    } catch (error) {
      setStatus({ ...idleInstall, phase: 'failed', message: error instanceof Error && error.message ? error.message : 'The download could not start. Try again.' });
    }
  }, []);
  const cancel = useCallback(async () => {
    await bridge.device.install.cancel().catch(() => undefined);
  }, []);
  return { plan, status, start, cancel, refresh };
}

/** The plan alone, live, for what only reads it (the setup's step marks): it can start nothing. */
export function useInstallPlan(): { plan: InstallPlan | null; refresh: () => Promise<void> } {
  const [plan, setPlan] = useState<InstallPlan | null>(null);
  const refresh = useCallback(async () => {
    try {
      setPlan(await bridge.device.install.plan());
    } catch {
      setPlan(null);
    }
  }, []);
  useEffect(() => {
    void refresh();
    const offPass = bridge.on('install-progress', (s) => {
      if (s.phase !== 'running') void refresh();
    });
    // A file checked again in the background became ready, or changed and is to download again.
    const offModel = bridge.on('model-progress', (m) => {
      if (m.status !== 'downloading') void refresh();
    });
    return () => {
      offPass();
      offModel();
    };
  }, [refresh]);
  return { plan, refresh };
}

/** The view with its live state. */
export function InstallPass({ device, onContinue, laterLabel }: { device: string; onContinue?: () => void; laterLabel?: string }) {
  const { plan, status, start, cancel } = useInstall();
  return <InstallPassBody plan={plan} status={status} device={device} onStart={(o) => void start(o)} onCancel={() => void cancel()} onContinue={onContinue} laterLabel={laterLabel} />;
}

/**
 * After an update from a version without the pass: shown once, and only when something the profile needs is not on
 * the disk (the app decides and remembers, `device::install::offer`). Mounted once in the main window.
 */
export function InstallOffer({ device }: { device: string }) {
  const titleId = useId();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let live = true;
    void bridge.device.install
      .offer()
      .then((plan) => live && plan !== null && setOpen(true))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  return (
    <Dialog open={open} onOpenChange={setOpen} aria-labelledby={titleId} className="w-[min(520px,100%)]">
      <div className="flex flex-col gap-4 p-5">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          A few things to download
        </h2>
        <p className="text-[14px] leading-6 text-ink-muted">FlowShip now downloads everything it needs in one go, so nothing downloads in the middle of your work. Some of it is not on {device} yet.</p>
        <InstallPass device={device} onContinue={() => setOpen(false)} />
      </div>
    </Dialog>
  );
}
