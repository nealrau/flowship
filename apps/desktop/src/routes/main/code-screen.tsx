/*
 * Code screen: a coding session with your own key. Save a provider key (it
 * goes to the Keychain), pick a project folder, say or type the task, and
 * watch the session in the terminal, answering every edit and command.
 * Pieces live in ./code/.
 */
import { useCallback, useContext, useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import type { ProviderId, ProviderKeyStatus } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { PixelSpinner } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { ScreenHeading, errorText } from './agent/panel';
import { KeyPanel, providerName, providerOf } from './code/key-setup';
import { ProjectFolder } from './code/project-folder';
import { SessionView } from './code/session-view';
import { TaskComposer } from './code/task-composer';
import { projectFolder, useCodeSession } from './code/use-code-session';
import { useStore } from './agent/store';
import { MainContext } from './context';

export function CodeScreen() {
  const main = useContext(MainContext);
  const [keys, setKeys] = useState<ProviderKeyStatus[] | null>(null);
  const [keysError, setKeysError] = useState<string | null>(null);
  const dir = useStore(projectFolder);
  const code = useCodeSession();
  const headingId = useId();

  const loadKeys = useCallback(() => {
    bridge.code
      .keys()
      .then((list) => {
        setKeys(list.map((k) => ({ ...k })));
        setKeysError(null);
      })
      .catch((e: unknown) => setKeysError(errorText(e)));
  }, []);
  useEffect(loadKeys, [loadKeys]);

  const [keyFocus, setKeyFocus] = useState(0);
  const onKeysChange = (change: { saved?: ProviderKeyStatus; removed?: ProviderId }) => {
    if (change.removed) setKeys((list) => list?.filter((k) => k.provider !== change.removed) ?? null);
    // The form or the removed row is gone: keep focus in the key panel.
    setKeyFocus((n) => n + 1);
    loadKeys();
    if (change.saved)
      main?.notify({ kind: 'success', title: 'Key saved to your Keychain', message: `${providerName(providerOf(change.saved))}, ${change.saved.hint}. It is never shown again.` });
    if (change.removed) main?.notify({ kind: 'info', title: 'Key removed', message: `The ${providerName(change.removed)} key is gone from your Keychain.` });
  };

  const active = keys?.[0];
  const provider = active ? providerName(providerOf(active)) : 'your provider';
  const { status } = code.session;
  const busy = status === 'starting' || status === 'running';
  const blocked = !dir ? 'Choose a project folder first.' : null;

  return (
    <div className="@container w-full">
      <div className="mx-auto flex w-full max-w-[1040px] flex-col gap-6 px-8 py-8">
        <ScreenHeading id={headingId} title="Code with your own key." rest="Every edit waits for your OK." />

        <p className="flex max-w-[68ch] items-start gap-2 text-[14px] leading-6 text-ink">
          <PixelIcon name="globe" className="mt-1 shrink-0" />
          <span>
            Code mode sends your prompt and the files you approve to {active ? provider : 'the provider you chose'}, using your key; nothing else leaves your Mac.
          </span>
        </p>

        {keys === null ? (
          <p role="status" className="flex items-center gap-2 text-[14px] leading-5 text-ink-muted">
            {keysError ? (
              <>
                <PixelIcon name="warning" className="shrink-0 text-ink" />
                <span className="bg-mark px-1 text-on-mark">Could not read your saved keys. {keysError}</span>
                <Button size="sm" onClick={loadKeys}>
                  Try again
                </Button>
              </>
            ) : (
              <>
                <PixelSpinner className="text-ink" />
                Checking the Keychain for a saved key
              </>
            )}
          </p>
        ) : (
          <>
            {keys.length === 0 ? (
              <div className="max-w-[640px]">
                <KeyPanel keys={keys} onChange={onKeysChange} focusToken={keyFocus} />
              </div>
            ) : (
              <div className="grid items-start gap-6 @3xl:grid-cols-2">
                <KeyPanel keys={keys} onChange={onKeysChange} focusToken={keyFocus} />
                <ProjectFolder dir={dir} onPick={projectFolder.set} busy={busy} />
              </div>
            )}

            {keys.length > 0 && (
              <>
                <div data-code-composer>
                  <TaskComposer
                    blocked={blocked}
                    busy={busy}
                    providerName={provider}
                    onSend={(task) => {
                      if (dir) void code.start(task, dir, provider);
                    }}
                  />
                </div>
                {status !== 'idle' && <SessionView code={code} />}
              </>
            )}
          </>
        )}
      </div>
    </div>
  );
}
