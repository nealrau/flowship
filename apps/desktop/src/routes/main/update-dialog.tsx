/*
 * "FlowShip <version> is ready. Reload to update?" The dialog behind the
 * update button and the update notice, with the release notes.
 */
import { useId, useRef } from 'react';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import type { UpdateStatus } from '@/bridge/types';
import { brand } from './brand';
import { isDowngrade } from '@/bridge/areas/updates';
import { MarkNote, Note } from './kit';
import { onWindows, reloadWords } from './update-view';

export interface UpdateDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  status: UpdateStatus | null;
  relaunching: boolean;
  onRelaunch: () => void;
  /** The control that opened it, so the dialog opens from there. */
  origin?: Element | null;
}

export function UpdateDialog({ open, onOpenChange, status, relaunching, onRelaunch, origin }: UpdateDialogProps) {
  const titleId = useId();
  const descriptionId = useId();
  const notesId = useId();
  const relaunchRef = useRef<HTMLButtonElement | null>(null);
  const version = status?.version;
  const notes = status?.notes?.trim();

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!relaunching) onOpenChange(next);
      }}
      aria-labelledby={titleId}
      aria-describedby={descriptionId}
      initialFocus={relaunchRef}
      origin={origin}
      className="w-[min(480px,100%)]"
    >
      <div className="flex flex-col gap-5 p-5">
        <div className="flex items-start gap-3">
          <span aria-hidden className="relative isolate grid size-8 shrink-0 place-items-center text-ink">
            <FrameLayer className="[--frame-fill:var(--paper-sunken)]" />
            <PixelIcon name="download" />
          </span>
          <div className="flex min-w-0 flex-col gap-2">
            <h2 id={titleId} className="font-display text-disp-1 text-ink">
              {brand.name} {version ?? 'update'} is ready.
            </h2>
            <p id={descriptionId} className="text-[14px] leading-6 text-ink-muted">
              {reloadWords(onWindows(), brand.name)}
            </p>
          </div>
        </div>

        {notes && (
          <section aria-labelledby={notesId} className="relative isolate flex flex-col gap-2 px-4 py-3">
            <FrameLayer className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
            <h3 id={notesId} className="font-pixel text-px-1 text-ink">
              What’s new
            </h3>
            <p className="whitespace-pre-wrap text-[14px] leading-6 text-ink">{notes}</p>
          </section>
        )}

        {status?.channel === 'dev' && <Note icon="branch">This build comes from the Dev channel, so expect a few rough edges.</Note>}
        {status?.channel === 'stable' && version && isDowngrade(status.currentVersion, version) && (
          <Note icon="branch">This is the newest Stable build. Its number is lower than the Dev build you have, which is expected when you go back to Stable.</Note>
        )}
        {status?.message && <MarkNote>{status.message}</MarkNote>}

        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="secondary" disabled={relaunching} onClick={() => onOpenChange(false)}>
            Later
          </Button>
          <Button ref={relaunchRef} variant="primary" loading={relaunching} onClick={onRelaunch}>
            {relaunching ? 'Reloading' : 'Reload now'}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
