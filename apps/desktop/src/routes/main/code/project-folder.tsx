/*
 * The folder a Code session works in, chosen with the system folder picker
 * (bridge.code.pickProject). Reads inside it are automatic; everything else asks.
 */
import { useId, useState } from 'react';
import { bridge } from '@/bridge';
import { Button } from '@ui/components/button';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { Panel, errorText } from '../agent/panel';

export function ProjectFolder({ dir, onPick, busy }: { dir: string | null; onPick: (dir: string) => void; busy: boolean }) {
  const headingId = useId();
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pick = async () => {
    setPicking(true);
    setError(null);
    try {
      const next = await bridge.code.pickProject();
      if (next) onPick(next);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setPicking(false);
    }
  };
  return (
    <Panel as="section" aria-labelledby={headingId} className="flex flex-col gap-4 p-5">
      <h2 id={headingId} className="font-display text-disp-1 text-ink">
        Project folder
      </h2>
      <div className="flex flex-wrap items-center gap-3">
        <PixelIcon name={dir ? 'folder-open' : 'folder'} className="shrink-0 text-ink" />
        <span className={dir ? 'min-w-0 flex-1 truncate font-pixel text-px-1 text-ink' : 'min-w-0 flex-1 text-[14px] leading-5 text-ink-muted'} title={dir ?? undefined}>
          {dir ?? 'No folder chosen yet.'}
        </span>
        <Button variant={dir ? 'secondary' : 'primary'} icon={<PixelIcon name="folder" />} loading={picking} disabled={busy} onClick={() => void pick()}>
          {dir ? 'Change folder' : 'Choose folder'}
        </Button>
      </div>
      <p className="text-[13px] leading-5 text-ink-muted">Code reads files in this folder without asking. Every edit and every command waits for your OK.</p>
      {error && (
        <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark">{error}</span>
        </p>
      )}
    </Panel>
  );
}
