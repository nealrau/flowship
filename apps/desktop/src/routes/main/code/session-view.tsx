/*
 * The live session: the terminal transcript, Stop, and the approval prompts.
 * Edits show their diff, commands show the exact command, and nothing that is
 * not a read happens until the user answers.
 */
import { useEffect, useRef } from 'react';
import { ApprovalCard, ApprovalDetail } from '@ui/components/approval-card';
import { Button } from '@ui/components/button';
import { DiffView } from '@ui/components/diff-view';
import { FrameLayer } from '@ui/components/pixel';
import { Terminal } from '@ui/components/terminal';
import { PixelIcon } from '@ui/icons/PixelIcon';
import type { RiskLevel } from '@/bridge/types';
import type { CodeSession, Prompt } from './use-code-session';
import { usageText } from './terminal-format';

const RISK_LINE: Partial<Record<RiskLevel, string>> = {
  install: 'This installs software on your Mac.',
  delete: 'This deletes files, and they may not come back.',
  send: 'This sends something over the network.',
  spend: 'This can cost money.',
  settings: 'This changes a setting on your Mac.',
};

function promptTitle(prompt: Prompt): string {
  const { request } = prompt;
  if (request.tool === 'edit_file' && request.path) return `Edit ${request.path}`;
  if (request.tool === 'run_command') return 'Run a command';
  return request.summary || request.tool;
}

function PromptCard({ prompt, folder, onDecide }: { prompt: Prompt; folder: string; onDecide: CodeSession['answer'] }) {
  const { request } = prompt;
  const title = promptTitle(prompt);
  if (prompt.decision) {
    return (
      <div className="flex flex-col gap-1">
        <ApprovalCard mode="code" title={title} decision={prompt.decision} />
        {(prompt.auto || prompt.stopped) && (
          <p className="pl-3 text-[13px] leading-5 text-ink-muted">{prompt.stopped ? 'The session stopped before you answered.' : 'Allowed without asking, because you chose Always allow.'}</p>
        )}
      </div>
    );
  }
  const command = request.tool === 'run_command' || Boolean(request.command);
  let detail;
  if (request.diff) detail = <DiffView diff={request.diff} file={request.path} maxHeight={280} />;
  else if (request.command) detail = <ApprovalDetail label="Command">{`$ ${request.command}`}</ApprovalDetail>;
  else if (request.path) detail = <ApprovalDetail label="File">{request.path}</ApprovalDetail>;
  const risk = RISK_LINE[request.risk] ?? (command ? `Runs in ${folder} with your permissions.` : undefined);
  return (
    <ApprovalCard
      mode="code"
      title={title}
      description={request.summary && request.summary !== title ? request.summary : undefined}
      detail={detail}
      risk={risk}
      alwaysLabel={command ? 'Always allow this command' : request.tool === 'edit_file' ? 'Allow all edits this session' : 'Always allow this session'}
      onDecide={(decision) => onDecide(request.id, decision)}
    />
  );
}

export function SessionView({ code }: { code: CodeSession }) {
  const { session, answer, stop } = code;
  const { folder, title } = session;
  const running = session.status === 'running' || session.status === 'starting';
  const pending = session.prompts.find((p) => !p.decision);
  const pendingId = pending?.request.id;
  const regionRef = useRef<HTMLDivElement | null>(null);
  const promptRef = useRef<HTMLDivElement | null>(null);

  // A new question: bring it to the user unless they are busy somewhere else.
  // Only for questions that arrive while this view is open, not on its first render.
  const shownPending = useRef(pendingId);
  useEffect(() => {
    if (pendingId === shownPending.current) return;
    shownPending.current = pendingId;
    if (!pendingId) return;
    const active = document.activeElement;
    const composer = active?.closest('[data-code-composer]');
    if (!active || active === document.body || composer || regionRef.current?.contains(active)) promptRef.current?.focus({ preventScroll: false });
  }, [pendingId]);

  // Buttons that vanish (Stop, an answered prompt) hand focus to the transcript, not to the page.
  const focusTranscript = () => regionRef.current?.querySelector<HTMLElement>('section[tabindex="0"]')?.focus({ preventScroll: true });
  const ended = !running;
  const shownEnded = useRef(ended);
  useEffect(() => {
    if (ended === shownEnded.current) return;
    shownEnded.current = ended;
    if (ended && (document.activeElement === document.body || !document.activeElement)) focusTranscript();
  }, [ended]);
  const decide: CodeSession['answer'] = (requestId, decision, auto) => {
    focusTranscript();
    answer(requestId, decision, auto);
  };
  const stopNow = () => {
    focusTranscript();
    stop();
  };

  const exitCode = session.status === 'done' ? 0 : session.status === 'error' ? 1 : null;

  return (
    <div ref={regionRef} className="flex flex-col gap-4">
      <h2 className="sr-only">Session</h2>
      <Terminal
        text={session.text}
        title={title}
        cwd={folder}
        running={running}
        exitCode={exitCode}
        startedAt={session.startedAt}
        durationMs={session.finishedAt && session.startedAt ? session.finishedAt - session.startedAt : undefined}
        height={380}
        defaultWrap
        onInterrupt={stopNow}
        actions={
          running ? (
            <Button size="sm" variant="secondary" icon={<PixelIcon name="stop" />} onClick={stopNow} title="Stop the session (Control C)">
              Stop
            </Button>
          ) : undefined
        }
      />

      {session.prompts.length > 0 && (
        <div className="flex flex-col gap-3">
          {session.prompts.map((prompt) =>
            prompt.decision ? (
              <PromptCard key={prompt.request.id} prompt={prompt} folder={folder} onDecide={decide} />
            ) : (
              <div
                key={prompt.request.id}
                ref={prompt.request.id === pendingId ? promptRef : undefined}
                tabIndex={-1}
                role="group"
                aria-label="Code needs your OK"
                className="relative isolate"
              >
                <FrameLayer lg shadow />
                <PromptCard prompt={prompt} folder={folder} onDecide={decide} />
              </div>
            ),
          )}
        </div>
      )}

      <p role="status" className="text-[13px] leading-5 text-ink-muted">
        {session.status === 'starting' && 'Starting the session.'}
        {session.status === 'running' && (pending ? 'Waiting for your answer below.' : 'Working. Stop ends the session at once.')}
        {session.status === 'done' && `Done${session.usage ? `: ${usageText(session.usage)}` : ''}.`}
        {session.status === 'error' && `The session ended with an error${session.error ? `: ${session.error}` : ''}.`}
        {session.status === 'stopped' && 'Stopped. Nothing else runs in this session.'}
      </p>
    </div>
  );
}
