/*
 * Agent screen: Flow's workspace, in three pages listed under Agent in the
 * sidebar. Ask: say or type a request, read the plan, run it. Activity: what
 * Flow did, with Undo. What Flow can do: the model, how it acts, and its
 * limits. A step that needs your OK asks in a dialog on any of them, and Esc
 * stops a run (and Flow's voice) on all of them. Pieces live in ./agent/.
 */
import { useContext, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { bridge, isNative } from '@/bridge';
import type { ProviderId } from '@/bridge/types';
import { AgentOverlay } from '@/components/agent-overlay';
import { PROVIDERS } from '@/lib/providers';
import { navigate } from '@/lib/router';
import { Button } from '@ui/components/button';
import { FrameLayer } from '@ui/components/pixel';
import { Input } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useAgentRemoteModel } from './agent-remote';
import { AgentLog } from './agent/agent-log';
import { CapabilityNote } from './agent/capability-note';
import { FLOW } from './agent/flow';
import { TalkButton, TalkStatus, useHoldToTalk } from './agent/hold-to-talk';
import { ScreenHeading } from './agent/panel';
import { PlanCard, PlanningCard, StepApproval } from './agent/plan-card';
import { planStage, useAgent, type AgentController } from './agent/use-agent';
import { speechStore, stopSpeaking } from './agent/speech';
import { MainContext } from './context';
import { Screen } from './kit';
import { RunsWhere } from './runs-where';
import { ContextPage } from './context-screen';

const EXAMPLES = [
  'Use my settings and install an extension that is the best ad blocker',
  'Open my Downloads folder',
  'Open Display settings',
];

export interface AgentScreenProps {
  /** The page: ask, activity, or about. */
  page?: string;
  /** Opens Settings. Defaults to the app's settings route. */
  onOpenSettings?: () => void;
}

/** The provider Agent plans with when the remote model is on and a Code key is saved; null on this Mac. */
function useCloudProvider(): string | null {
  const [remote] = useAgentRemoteModel();
  const [provider, setProvider] = useState<ProviderId | null>(null);
  useEffect(() => {
    if (!remote) {
      setProvider(null);
      return;
    }
    let live = true;
    bridge.code
      .keys()
      .then((keys) => live && setProvider(keys[0]?.provider ?? null))
      .catch(() => live && setProvider(null));
    return () => {
      live = false;
    };
  }, [remote]);
  return remote && provider ? PROVIDERS[provider].name : null;
}

/* --------------------------------------------------------------- notes */

// "Tell Flow" on the screen overlay asks for the note box; the Ask page may mount after the request.
let noteWanted = false;
const noteListeners = new Set<() => void>();
bridge.on('agent-note-open', () => {
  noteWanted = true;
  noteListeners.forEach((listener) => listener());
});

/**
 * While Flow works on a screen task, the Ask box becomes a note to Flow
 * ("wait, undo that"): typed and sent, or held-to-talk and sent as soon as it
 * is written. Flow reads it before its next action and keeps working.
 */
function NoteComposer({ planId }: { planId: string }) {
  const inputRef = useRef<HTMLInputElement | null>(null);
  const inputId = useId();
  const hintId = useId();
  const [note, setNote] = useState('');
  const [sending, setSending] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const send = async (text: string) => {
    const t = text.trim();
    if (!t) return;
    setSending(true);
    try {
      await bridge.agent.taskNote(planId, t);
      setNote('');
      setNotice(`Sent. ${FLOW} reads it before its next step and keeps going.`);
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    } finally {
      setSending(false);
    }
  };

  const talk = useHoldToTalk((text) => {
    void send(text);
    return `Sent what you said. ${FLOW} reads it before its next step.`;
  });

  useEffect(() => {
    const take = () => {
      if (!noteWanted) return;
      noteWanted = false;
      inputRef.current?.focus();
      // Tell Flow holds Flow's next step until the note is sent (D89).
      setNotice(`${FLOW} is waiting for your note. Send it, or go back to your work and ${FLOW} carries on.`);
    };
    take();
    noteListeners.add(take);
    return () => {
      noteListeners.delete(take);
    };
  }, []);

  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        void send(note);
      }}
    >
      <label htmlFor={inputId} className="font-pixel text-px-1 text-ink">
        Tell {FLOW} something while it works
      </label>
      <div className="flex items-center gap-3">
        <TalkButton talk={talk} purpose={`a note for ${FLOW}`} describedBy={hintId} />
        <Input
          ref={inputRef}
          id={inputId}
          value={note}
          onChange={(event) => setNote(event.target.value)}
          placeholder="Wait, undo that"
          autoComplete="off"
          aria-describedby={hintId}
          wrapperClassName="h-10"
          className="text-[15px]"
        />
        <Button type="submit" variant="primary" size="lg" icon={<PixelIcon name="send" />} disabled={!note.trim()} loading={sending}>
          Send
        </Button>
      </div>
      <TalkStatus talk={{ ...talk, notice: talk.notice ?? notice }} id={hintId} idleHint={`${FLOW} keeps working while you type or talk. It reads your note before its next step.`} />
    </form>
  );
}

/* ---------------------------------------------------------------- ask */

function AskPage({ agent, marker }: { agent: AgentController; marker: ReactNode }) {
  const main = useContext(MainContext);
  const { request, setRequest } = agent;
  const inputRef = useRef<HTMLInputElement | null>(null);
  const headingId = useId();
  const inputId = useId();
  const hintId = useId();
  const examplesId = useId();
  const name = main?.settings?.displayName.trim().split(/\s+/)[0] ?? '';

  const talk = useHoldToTalk((text) => {
    const current = agent.request.trim();
    setRequest(current ? `${current} ${text}` : text);
    inputRef.current?.focus();
    return `Added what you said. Press Ask ${FLOW} when it reads right.`;
  });

  const stage = agent.plan ? planStage(agent.plan, agent.runInFlight) : null;
  const locked = agent.planning || stage === 'running' || stage === 'waiting';
  const showingPlan = Boolean(agent.plan) || agent.planning;
  // A screen task running now takes notes instead of new requests.
  const taskPlan = agent.plan && stage === 'running' && agent.plan.steps.some((s) => s.tool === 'screen.task' && s.status === 'running') ? agent.plan.id : null;

  const ask = (text: string) => {
    const t = text.trim();
    if (!t || locked) return;
    void agent.ask(t);
  };

  const newRequest = () => {
    agent.discard();
    setRequest('');
    inputRef.current?.focus();
  };

  const hint =
    stage === 'waiting' ? 'Answer the step that needs your OK first.' : stage === 'running' ? 'The plan is running. Ask again when it finishes.' : showingPlan ? '' : 'Hold the mic to talk.';

  return (
    <>
      <ScreenHeading id={headingId} title={`Ask ${FLOW}.`} rest={showingPlan ? undefined : 'It shows you the plan first.'} marker={marker} />

      {taskPlan ? (
        <NoteComposer planId={taskPlan} />
      ) : (
      <form
        aria-labelledby={headingId}
        className="flex flex-col gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          ask(request);
        }}
      >
        <label htmlFor={inputId} className={showingPlan ? 'sr-only' : 'font-pixel text-px-1 text-ink'}>
          What should {FLOW} do{name ? `, ${name}` : ''}?
        </label>
        <div className="flex items-center gap-3">
          <TalkButton talk={talk} purpose="your request" disabled={locked} describedBy={hintId} />
          <Input
            ref={inputRef}
            id={inputId}
            value={request}
            onChange={(event) => setRequest(event.target.value)}
            placeholder="Open Display settings"
            autoComplete="off"
            aria-describedby={hintId}
            wrapperClassName="h-10"
            className="text-[15px]"
          />
          <Button type="submit" variant="primary" size="lg" icon={<PixelIcon name="agent" />} disabled={!request.trim() || locked} loading={agent.planning}>
            Ask {FLOW}
          </Button>
        </div>
        {(hint || talk.state !== 'idle' || talk.notice) && <TalkStatus talk={talk} id={hintId} idleHint={hint} />}
      </form>
      )}

      {!showingPlan && (
        <div className="flex flex-col gap-1" role="group" aria-labelledby={examplesId}>
          <p id={examplesId} className="font-pixel text-px-1 text-ink-muted">
            Try one of these
          </p>
          <ul className="flex flex-col">
            {EXAMPLES.map((example) => (
              <li key={example}>
                <button
                  type="button"
                  disabled={locked}
                  onClick={() => {
                    setRequest(example);
                    ask(example);
                  }}
                  className="group/ex relative isolate flex w-full cursor-pointer items-center gap-2 px-2 py-1.5 text-left text-[14px] leading-5 text-ink disabled:cursor-not-allowed disabled:text-ink-faint"
                >
                  <FrameLayer className="[--frame-color:transparent] [--frame-fill:transparent] group-enabled/ex:group-hover/ex:[--frame-fill:var(--paper-sunken)]" />
                  <PixelIcon name="arrow-right" className="shrink-0 text-ink-muted" />
                  {example}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {agent.planning && <PlanningCard request={agent.asked} />}
      {!agent.plan && !agent.planning && agent.error && (
        <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{agent.error}</span>
        </p>
      )}
      <PlanCard agent={agent} onNewRequest={newRequest} />
    </>
  );
}

/* ------------------------------------------------------------- screen */

export function AgentScreen({ page, onOpenSettings }: AgentScreenProps = {}) {
  const main = useContext(MainContext);
  const agent = useAgent();
  const current = page === 'activity' || page === 'about' || page === 'knows' ? page : 'ask';
  const headingId = useId();
  const cloud = useCloudProvider();
  const marker = cloud ? <RunsWhere where="cloud" what={`your requests go to ${cloud}`} /> : <RunsWhere where="local" />;
  const stage = agent.plan ? planStage(agent.plan, agent.runInFlight) : null;
  const openSettings = onOpenSettings ?? (() => (main ? main.go('settings', { section: 'agent', page: 'remote', focus: true }) : navigate('/app/settings/agent/remote')));

  // Esc stops a run and stops Flow talking, on every Agent page. Dialogs and
  // the mic button handle their own Esc first (they mark it handled).
  const live = useRef({ stage, stop: agent.stop });
  live.current = { stage, stop: agent.stop };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.repeat) return;
      if (document.querySelector('[aria-modal="true"]')) return;
      const { stage: now, stop } = live.current;
      const running = now === 'running' || now === 'waiting';
      const speaking = speechStore.get()?.state === 'speaking';
      if (!running && !speaking) return;
      event.preventDefault();
      if (running) void stop();
      stopSpeaking();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <Screen>
      <div data-page-root className="flex flex-col gap-3">
        {current === 'ask' && <AskPage agent={agent} marker={marker} />}
        {current === 'activity' && (
          <>
            <ScreenHeading id={headingId} title="Activity" marker={marker} />
            <AgentLog
              log={agent.log}
              toolOf={agent.toolOf}
              verdictOf={agent.verdictOf}
              undoing={agent.undoing}
              onUndo={(id) =>
                void agent.undo(id).then((entry) => {
                  if (entry) main?.notify({ kind: 'success', title: 'Undone', message: entry.description });
                })
              }
            />
          </>
        )}
        {current === 'knows' && main && <ContextPage />}
        {current === 'about' && (
          <>
            <ScreenHeading id={headingId} title={`What ${FLOW} can do`} marker={marker} />
            <CapabilityNote onOpenSettings={openSettings} cloudProvider={cloud} />
          </>
        )}
      </div>
      <StepApproval agent={agent} />
      {/* Natively a separate click-through window (#/overlay) shows this over the whole screen. */}
      {!isNative && <AgentOverlay planId={agent.plan?.id ?? null} onStop={() => void agent.stop()} when={stage === 'running' || stage === 'waiting'} />}
    </Screen>
  );
}
