/*
 * Settings > Agent: the folders Flow's file steps may use (decision D71).
 * Anything outside them is refused in every mode, Rogue included. Folders are
 * added with the system folder picker and shown with ~ for the home folder.
 */
import { useContext, useId, useState } from 'react';
import { bridge } from '@/bridge';
import { Button } from '@ui/components/button';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { FLOW } from './flow';
import { errorText } from './panel';

/** /Users/name/Documents reads as ~/Documents. */
export function tildify(path: string): string {
  return path.replace(/^\/Users\/[^/]+(?=\/|$)/, '~').replace(/^[A-Za-z]:\\Users\\[^\\]+(?=\\|$)/, '~');
}

export function FoldersSettings() {
  const main = useContext(MainContext);
  const folders = main?.settings?.agentFolders ?? [];
  const headingId = useId();
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const save = (agentFolders: string[]) => void main?.updateSettings({ agentFolders });

  const add = async () => {
    setPicking(true);
    setError(null);
    try {
      const picked = await bridge.code.pickProject();
      if (picked && !folders.some((f) => tildify(f) === tildify(picked))) save([...folders, picked]);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setPicking(false);
    }
  };

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3">
      <h3 id={headingId} className="font-pixel text-px-1 text-ink">
        Folders {FLOW} can use
      </h3>
      <p className="text-[13px] leading-5 text-ink-muted">File steps outside these folders are refused in every mode, Rogue included.</p>
      {folders.length === 0 ? (
        <p className="text-[13px] leading-5 text-ink-faint">No folders yet, so every file step is refused.</p>
      ) : (
        <ul className="flex flex-col gap-1">
          {folders.map((folder) => (
            <li key={folder} className="relative isolate flex items-center gap-2 py-1 pr-1 pl-2">
              <FrameLayer className="[--frame-fill:var(--paper)] [--frame-color:var(--rule)]" />
              <PixelIcon name="folder" className="shrink-0 text-ink-muted" />
              <span className="min-w-0 flex-1 truncate font-pixel text-px-1 text-ink" title={folder}>
                {tildify(folder)}
              </span>
              <Button size="icon-sm" variant="ghost" aria-label={`Remove ${tildify(folder)}`} disabled={!main?.settings} onClick={() => save(folders.filter((f) => f !== folder))}>
                <PixelIcon name="close" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Button size="sm" icon={<PixelIcon name="plus" />} className="self-start" loading={picking} disabled={!main?.settings} onClick={() => void add()}>
        Add a folder
      </Button>
      {error && (
        <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark">{error}</span>
        </p>
      )}
    </section>
  );
}
