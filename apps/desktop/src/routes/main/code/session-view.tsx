/*
 * The live session: the terminal transcript filling the page, Stop, and the
 * approval prompts. A prompt asks in an alert dialog (CodePrompt), so it is
 * never out of sight: edits show their diff, commands show the exact command,
 * and nothing that is not a read happens until the user answers. Answers are
 * written into the transcript.
 */
import { useEffect, useRef } from 'react';
import { ApprovalDetail, ApprovalDialog } from '@ui/components/approval-card';
import { Button } from '@ui/components/button';
import { DiffView } from '@ui/components/diff-view';
import { Terminal } from '@ui/components/terminal';
import { PixelIcon } from '@ui/icons/PixelIcon';
import type { RiskLevel } from '@/bridge/types';
import { useRemainingHeight } from '../pages';
import { WORDS } from '@/lib/system-words';
import type { CodeSession, Prompt } from './use-code-session';
import { usageText } from './terminal-format';

const RISK_LINE: Partial<Record<RiskLevel, string>> = {
  install: `This installs software on your ${WORDS.computer}.`,
  delete: 'This deletes files, and they may not come back.',
  send: 'This sends something over the network.',
  spend: 'This can cost money.',
  settings: `This changes a setting on your ${WORDS.computer}.`,
};

function promptTitle(prompt: Prompt): string {
  const { request } = prompt;
  if (request.tool === 'edit_file' && request.path) return `Edit ${request.path}`;
  if (request.tool === 'run_command') return 'Run a command';
  return request.summary || request.tool;
}

/** The question for the prompt that waits, as an alert dialog: focus starts on Deny, Escape denies. */
export function CodePrompt({ code }: { code: CodeSession }) {
  const { session, answer } = code;
  const pending = session.prompts.find((p) => !p.decision);
  // Keep the last question on screen while the dialog leaves.
  const last = useRef<Prompt | undefined>(pending);
  if (pending) last.current = pending;
  const shown = pending ?? last.current;
  if (!shown) return null;
  const { request } = shown;
  const title = promptTitle(shown);
  const command = request.tool === 'run_command' || Boolean(request.command);
  let detail;
  if (request.diff) detail = <DiffView diff={request.diff} file={request.path} maxHeight={220} />;
  else if (request.command) detail = <ApprovalDetail label="Command">{`$ ${request.command}`}</ApprovalDetail>;
  else if (request.path) detail = <ApprovalDetail label="File">{request.path}</ApprovalDetail>;
  const risk = RISK_LINE[request.risk] ?? (command ? `Runs in ${session.folder} with your permissions.` : undefined);
  return (
    <ApprovalDialog
      open={Boolean(pending)}
      mode="code"
      title={title}
      description={request.summary && request.summary !== title ? request.summary : undefined}
      detail={detail}
      risk={risk}
      alwaysLabel={command ? 'Always allow this command' : request.tool === 'edit_file' ? 'Allow all edits this session' : 'Always allow this session'}
      onDecide={(decision) => {
        if (pending) answer(pending.request.id, decision);
      }}
    />
  );
}

export function SessionView({ code, onNewTask }: { code: CodeSession; onNewTask: () => void }) {
  const { session, stop } = code;
  const { folder, title } = session;
  const running = session.status === 'running' || session.status === 'starting';
  const pending = session.prompts.find((p) => !p.decision);
  const regionRef = useRef<HTMLDivElement | null>(null);
  const terminalRef = useRef<HTMLDivElement | null>(null);
  // The terminal takes the page down to the status line: its own title bar (36), the gap and the
  // status row (52), and the page's bottom padding (24).
  const height = useRemainingHeight(terminalRef, 36 + 52 + 24, 160);

  // Buttons that vanish (Stop) hand focus to the transcript, not to the page.
  const focusTranscript = () => regionRef.current?.querySelector<HTMLElement>('section[tabindex="0"]')?.focus({ preventScroll: true });
  const ended = !running;
  const shownEnded = useRef(ended);
  useEffect(() => {
    if (ended === shownEnded.current) return;
    shownEnded.current = ended;
    if (ended && (document.activeElement === document.body || !document.activeElement)) focusTranscript();
  }, [ended]);
  const stopNow = () => {
    focusTranscript();
    stop();
  };

  const exitCode = session.status === 'done' ? 0 : session.status === 'error' ? 1 : null;

  return (
    <div ref={regionRef} className="flex flex-col gap-3">
      <div ref={terminalRef}>
        <Terminal
          text={session.text}
          title={title}
          cwd={folder}
          running={running}
          exitCode={exitCode}
          startedAt={session.startedAt}
          durationMs={session.finishedAt && session.startedAt ? session.finishedAt - session.startedAt : undefined}
          height={height}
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
      </div>
      <div className="flex min-h-10 flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <p role="status" className="min-w-0 text-[13px] leading-5 text-ink-muted">
          {session.status === 'starting' && 'Starting the session'}
          {session.status === 'running' && (pending ? 'Waiting for your answer.' : 'Working. Stop ends the session at once.')}
          {session.status === 'done' && `Done${session.usage ? `: ${usageText(session.usage)}` : ''}.`}
          {session.status === 'error' && `The session ended with an error${session.error ? `: ${session.error}` : ''}.`}
          {session.status === 'stopped' && 'Stopped. Nothing else runs in this session.'}
        </p>
        {!running && (
          <Button size="sm" icon={<PixelIcon name="plus" />} onClick={onNewTask}>
            New task
          </Button>
        )}
      </div>
    </div>
  );
}
