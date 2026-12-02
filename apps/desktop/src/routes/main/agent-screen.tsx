/*
 * Agent screen: Flow's workspace. Ask in words or by voice, read the plan,
 * run it, answer the steps that need your OK, and see what Flow did.
 * Pieces live in ./agent/.
 */
import { useContext, useEffect, useId, useRef } from 'react';
import { isNative } from '@/bridge';
import { AgentOverlay } from '@/components/agent-overlay';
import { navigate } from '@/lib/router';
import { Button } from '@ui/components/button';
import { FrameLayer } from '@ui/components/pixel';
import { Input } from '@ui/components/input';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { AgentLog } from './agent/agent-log';
import { CapabilityNote } from './agent/capability-note';
import { FLOW } from './agent/flow';
import { TalkButton, TalkStatus, useHoldToTalk } from './agent/hold-to-talk';
import { ScreenHeading } from './agent/panel';
import { PlanCard, PlanningCard } from './agent/plan-card';
import { planStage, useAgent } from './agent/use-agent';
import { speechStore, stopSpeaking } from './agent/speech';
import { MainContext } from './context';

const EXAMPLES = [
  'Use my settings and install an extension that is the best ad blocker',
  'Open my Downloads folder',
  'Open Display settings',
];

export interface AgentScreenProps {
  /** Opens Settings. Defaults to the app's settings route. */
  onOpenSettings?: () => void;
}

export function AgentScreen({ onOpenSettings }: AgentScreenProps = {}) {
  const main = useContext(MainContext);
  const agent = useAgent();
  const { request, setRequest } = agent;
  const inputRef = useRef<HTMLInputElement | null>(null);
  const headingId = useId();
  const inputId = useId();
  const hintId = useId();
  const examplesId = useId();

  const talk = useHoldToTalk((text) => {
    const current = agent.request.trim();
    setRequest(current ? `${current} ${text}` : text);
    inputRef.current?.focus();
    return `Added what you said. Check it, then press Ask ${FLOW}.`;
  });

  const stage = agent.plan ? planStage(agent.plan, agent.runInFlight) : null;
  const locked = agent.planning || stage === 'running' || stage === 'waiting';

  // Esc stops a run and stops Flow talking, anywhere on this screen. Dialogs and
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

  return (
    <div className="@container w-full">
      <div className="mx-auto grid w-full max-w-[1200px] items-start gap-8 px-8 py-8 @4xl:grid-cols-[minmax(0,1fr)_minmax(300px,380px)]">
        <div className="flex min-w-0 flex-col gap-6">
          <ScreenHeading id={headingId} title={`Ask ${FLOW}.`} rest="It shows you the plan first." />

          <form
            aria-labelledby={headingId}
            className="flex flex-col gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              ask(request);
            }}
          >
            <label htmlFor={inputId} className="font-pixel text-px-1 text-ink">
              What should {FLOW} do?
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
            <TalkStatus
              talk={talk}
              id={hintId}
              idleHint={
                stage === 'waiting'
                  ? 'Answer the step that needs your OK before asking again.'
                  : stage === 'running'
                    ? 'The plan is running. Ask again when it finishes.'
                    : 'Type, or hold the mic while you talk. Nothing runs until you press Run plan.'
              }
            />
          </form>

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

          {agent.planning && <PlanningCard request={agent.asked} />}
          {!agent.plan && !agent.planning && agent.error && (
            <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
              <PixelIcon name="warning" className="mt-[2px] shrink-0" />
              <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{agent.error}</span>
            </p>
          )}
          <PlanCard agent={agent} onNewRequest={newRequest} />
          {/* Natively a separate click-through window (#/overlay) shows this over the whole screen. */}
          {!isNative && <AgentOverlay planId={agent.plan?.id ?? null} onStop={() => void agent.stop()} when={stage === 'running' || stage === 'waiting'} />}
        </div>

        <div className="flex min-w-0 flex-col gap-6">
          <h2 className="sr-only">{FLOW}&apos;s activity</h2>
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
          <CapabilityNote
            onOpenSettings={
              onOpenSettings ?? (() => (main ? main.go('settings', { section: 'agent', focus: true }) : navigate('/app/settings/agent')))
            }
          />
        </div>
      </div>
    </div>
  );
}
