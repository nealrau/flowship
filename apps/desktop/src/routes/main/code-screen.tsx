/*
 * Code screen: a coding session with your own key, in three pages listed
 * under Code in the sidebar. Task: say or type it, then send. Session: the
 * terminal, filling the page. Key and folder: the provider key (kept in the
 * Keychain) and the project folder. A prompt that needs your OK asks in a
 * dialog on any of them. Pieces live in ./code/.
 */
import { useCallback, useContext, useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import type { ProviderId, ProviderKeyStatus } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { PixelSpinner } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { ScreenHeading, errorText } from './agent/panel';
import { KeyPanel, providerName, providerOf, type KeysChange } from './code/key-setup';
import { ProjectFolder } from './code/project-folder';
import { CodePrompt, SessionView } from './code/session-view';
import { TaskComposer } from './code/task-composer';
import { projectFolder, taskDraft, useCodeSession, useWakeRequest } from './code/use-code-session';
import { draftWith, takeWakeRequest } from './code/wake-take';
import { FLOW } from './agent/flow';
import { tildify } from './agent/folders-settings';
import { useStore } from './agent/store';
import { MainContext } from './context';
import { LinkButton, Screen } from './kit';
import { RunsWhere } from './runs-where';

type CodePage = 'task' | 'session' | 'setup';

export function CodeScreen({ page }: { page?: string } = {}) {
  const main = useContext(MainContext);
  const current: CodePage = page === 'session' || page === 'setup' ? page : 'task';
  const [keys, setKeys] = useState<ProviderKeyStatus[] | null>(null);
  const [keysError, setKeysError] = useState<string | null>(null);
  const dir = useStore(projectFolder);
  const code = useCodeSession();
  const headingId = useId();
  const go = (to: CodePage, focus = true) => main?.go('code', { page: to, focus });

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
  const onKeysChange = (change: KeysChange) => {
    if (change.removed) setKeys((list) => list?.filter((k) => k.provider !== change.removed) ?? null);
    if (change.reordered) setKeys(change.reordered);
    // The form or the removed row is gone: keep focus in the key panel.
    if (change.saved || change.removed) setKeyFocus((n) => n + 1);
    loadKeys();
    if (change.reordered?.[0]) main?.notify({ kind: 'success', title: `${FLOW} now uses your ${providerName(providerOf(change.reordered[0]))} key`, message: 'For Code and for screen work.' });
    if (change.changed) main?.notify({ kind: 'success', title: 'Model changed', message: `${providerName(providerOf(change.changed))} now runs ${change.changed.model}.` });
    if (change.saved) main?.notify({ kind: 'success', title: 'Key saved to your Keychain', message: `${providerName(providerOf(change.saved))}, ${change.saved.hint}. It is never shown again.` });
    if (change.removed) main?.notify({ kind: 'info', title: 'Key removed', message: `The ${providerName(change.removed)} key is gone from your Keychain.` });
  };

  const active = keys?.[0];
  const provider = active ? providerName(providerOf(active)) : 'your provider';
  const { status } = code.session;
  const busy = status === 'starting' || status === 'running';

  // "Hey Flow, fix the failing test" while dictating (D85), or from a key: with a folder
  // chosen and nothing running, the session starts; otherwise the task waits in the box.
  // What the always-on listener heard only ever waits in the box (L13).
  useWakeRequest((wake) => {
    takeWakeRequest(
      wake,
      {
        dir,
        hasKey: Boolean(active),
        busy,
        start: (task, folder) => void code.start(task, folder, provider),
        draft: (task) => {
          // Never over what the person wrote: an empty box takes it, otherwise it is offered beside their text.
          const { next, where } = draftWith(taskDraft.get(), task);
          taskDraft.set(next);
          return where;
        },
        go: (to) => go(to),
        notify: (title, message) => main?.notify({ kind: 'info', title, message }),
      },
      FLOW,
    );
  }, keys !== null);
  const marker = <RunsWhere where="cloud" what={`prompts and the files you approve go to ${active ? provider : 'the provider of your key'}`} />;

  const title = current === 'task' ? 'Code freely with your own key.' : current === 'session' ? 'Session' : 'Key and folder';

  let body;
  if (keys === null) {
    body = (
      <p role="status" className="flex flex-wrap items-center gap-2 text-[14px] leading-5 text-ink-muted">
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
    );
  } else if (current === 'setup') {
    body = (
      <>
        <p className="flex max-w-[68ch] items-start gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name="runs-cloud" className="mt-[2px] shrink-0 text-ink [--pixel-icon-2:var(--slate)]" />
          <span>Your prompt and the files you approve go to {active ? provider : 'the provider of your key'}. Nothing else leaves your Mac.</span>
        </p>
        <KeyPanel keys={keys} onChange={onKeysChange} focusToken={keyFocus} />
        {keys.length > 0 && <ProjectFolder dir={dir} onPick={projectFolder.set} busy={busy} />}
      </>
    );
  } else if (keys.length === 0) {
    body = (
      <div className="flex flex-wrap items-center gap-3">
        <p className="text-[14px] leading-6 text-ink-muted">Code needs an API key first.</p>
        <Button variant="primary" icon={<PixelIcon name="key" />} onClick={() => go('setup')}>
          Add a key
        </Button>
      </div>
    );
  } else if (current === 'session') {
    body =
      status === 'idle' ? (
        <p className="text-[14px] leading-6 text-ink-muted">
          No session yet. <LinkButton onClick={() => go('task')}>Write a task</LinkButton>
        </p>
      ) : (
        <SessionView code={code} onNewTask={() => go('task')} />
      );
  } else {
    body = (
      <>
        <p className="flex min-w-0 items-center gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name={dir ? 'folder-open' : 'folder'} className="shrink-0 text-ink" />
          {dir ? (
            <span className="min-w-0 truncate font-pixel text-px-1 text-ink" title={dir}>
              {tildify(dir)}
            </span>
          ) : (
            <span>No project folder yet.</span>
          )}
          <LinkButton onClick={() => go('setup')}>{dir ? 'Change' : 'Choose one'}</LinkButton>
        </p>
        <div data-code-composer>
          <TaskComposer
            blocked={!dir ? 'Choose a project folder first.' : null}
            busy={busy}
            providerName={provider}
            onSend={(task) => {
              if (!dir) return;
              void code.start(task, dir, provider);
              go('session');
            }}
          />
        </div>
        {status !== 'idle' && (
          <p className="text-[13px] leading-5 text-ink-muted">
            {busy ? 'A session is running.' : 'Your last session is still open.'} <LinkButton onClick={() => go('session')}>Open the session</LinkButton>
          </p>
        )}
      </>
    );
  }

  return (
    <Screen>
      <div data-page-root className="flex flex-col gap-4">
        <ScreenHeading id={headingId} title={title} marker={marker} />
        {body}
      </div>
      <CodePrompt code={code} />
    </Screen>
  );
}
