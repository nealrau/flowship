/*
 * A screen task, live (decision D79): what Flow says as it works (its working
 * for each problem), each action with how it went, a question when an action
 * needs your OK, a question Flow asks you with choices A to D (agent/ask.rs,
 * the same one the notch shows), and how it ended. The latest entries stay in view; earlier
 * ones are counted above them. Events come from 'agent-task' and are kept per
 * plan in a module store, so the feed survives switching screens.
 */
import { useState } from 'react';
import { bridge } from '@/bridge';
import type { AskAnswer, AskCard } from '@/bridge/areas/ask';
import { Input } from '@ui/components/input';
import { Keycap } from '@ui/components/keycap';
import { letterOf } from '@/components/ask';
import type { AgentTaskEvent } from '@/bridge/types';
import type { WebSource } from '@/bridge/areas/abilities';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer, PixelSpinner } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { BuddiesCard } from './buddies-card';
import { FLOW } from './flow';
import { createStore, useStore } from './store';

type Entry =
  | { kind: 'say'; key: string; text: string }
  | { kind: 'step'; key: string; title: string; status: 'running' | 'done' | 'failed' | 'denied'; detail?: string }
  | { kind: 'ask'; key: string; requestId: string; title: string; reason: string; answered?: boolean }
  | { kind: 'note'; key: string; text: string }
  | { kind: 'done'; key: string; ok: boolean; text: string }
  /** The web pages the answer rests on (agent/web.rs). */
  | { kind: 'sources'; key: string; sources: WebSource[] };

const store = createStore<Record<string, Entry[]>>({});
/** Each task's goal as Flow set it from the request, with its checks and the work style. */
type Goal = Extract<AgentTaskEvent, { kind: 'goal' }>;
const goals = createStore<Record<string, Goal>>({});
let seq = 0;

function apply(event: AgentTaskEvent) {
  if (event.kind === 'goal') {
    goals.set((all) => ({ ...all, [event.planId]: event }));
    return;
  }
  store.set((all) => {
    const list = [...(all[event.planId] ?? [])];
    switch (event.kind) {
      case 'say':
        list.push({ kind: 'say', key: `s${seq++}`, text: event.text });
        break;
      case 'step': {
        const at = list.findIndex((e) => e.kind === 'step' && e.key === `step-${event.id}`);
        const entry: Entry = { kind: 'step', key: `step-${event.id}`, title: event.title, status: event.status, detail: event.detail };
        if (at >= 0) list[at] = entry;
        else list.push(entry);
        break;
      }
      case 'ask':
        list.push({ kind: 'ask', key: `ask-${event.requestId}`, requestId: event.requestId, title: event.title, reason: event.reason });
        break;
      case 'note':
        list.push({ kind: 'note', key: `n${seq++}`, text: event.text });
        break;
      case 'done':
        list.push({ kind: 'done', key: `d${seq++}`, ok: event.ok, text: event.text });
        break;
      case 'sources':
        list.push({ kind: 'sources', key: `w${seq++}`, sources: event.sources });
        break;
    }
    return { ...all, [event.planId]: list.slice(-200) };
  });
}

bridge.on('agent-task', apply);

/** The question Flow asks the person now (the front one), or null. */
const asking = createStore<AskCard | null>(null);
bridge.on('agent-ask', (card) => asking.set(() => card));
void bridge.ask
  ?.now()
  .then((card) => card && asking.set(() => card))
  .catch(() => undefined);

/** Flow's question, with its choices as lettered buttons, a field for your own answer, and Skip. */
function AskQuestion({ card }: { card: AskCard }) {
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const answer = async (a: AskAnswer) => {
    setBusy(true);
    try {
      await bridge.ask.answer(card.id, a);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-col gap-2 border-2 border-ink bg-paper px-3 py-2" role="group" aria-label={`${FLOW} asks: ${card.question}`} data-task-ask={card.id}>
      <p className="flex items-start gap-2 text-[15px] leading-6 text-ink">
        <PixelIcon name="help" className="mt-1 shrink-0" />
        <span className="min-w-0 break-words">{card.question}</span>
      </p>
      {card.why && <p className="text-[13px] leading-5 text-ink-muted">{card.why}</p>}
      <div className="flex flex-wrap gap-2">
        {card.options.map((option, i) => (
          <Button key={option} size="sm" variant="secondary" disabled={busy} onClick={() => void answer({ choice: i })} aria-label={`${letterOf(i)}: ${option}`}>
            <Keycap k={letterOf(i)} size="sm" aria-hidden />
            <span className="min-w-0 break-words">{option}</span>
          </Button>
        ))}
      </div>
      {card.allowTyped && (
        <form
          className="flex items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (draft.trim()) void answer({ text: draft.trim() });
          }}
        >
          <Input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Type your own" aria-label="Type your own answer" maxLength={500} wrapperClassName="min-w-0 flex-1" />
          <Button size="sm" type="submit" disabled={busy || !draft.trim()}>
            Send
          </Button>
        </form>
      )}
      <span className="flex items-center gap-2">
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void answer({ skip: true })}>
          Skip
        </Button>
      </span>
    </div>
  );
}

/** Entries shown at once; the rest are counted. */
const SHOWN = 12;

/** The goal Flow works toward: the outcome, each check (met or not), what is out of scope, and how it works. */
function GoalCard({ goal }: { goal: Goal }) {
  return (
    <div className="flex flex-col gap-1 border-2 border-ink px-3 py-2" data-task-goal>
      <p className="font-pixel text-px-1 text-ink">Goal: {goal.outcome}</p>
      {goal.doneWhen.length > 0 && (
        <ul className="flex flex-col gap-0.5" aria-label="Done when">
          {goal.doneWhen.map((check, i) => (
            <li key={check} className="flex items-start gap-2 text-[14px] leading-5 text-ink-muted">
              <span className="mt-[1px] shrink-0">{goal.met[i] ? <PixelIcon name="check" className="text-moss" title="Met" /> : <PixelIcon name="minus" title="Not met yet" />}</span>
              <span className="min-w-0">{check}</span>
            </li>
          ))}
        </ul>
      )}
      {goal.outOfScope.length > 0 && <p className="text-[13px] leading-5 text-ink-muted">Not part of it: {goal.outOfScope.join('; ')}</p>}
      {goal.style.length > 0 && <p className="text-[13px] leading-5 text-ink-muted">How: {goal.style.join(', ')}</p>}
    </div>
  );
}

export function TaskFeed({ planId }: { planId: string }) {
  const entries = useStore(store)[planId] ?? [];
  const goal = useStore(goals)[planId];
  const ask = useStore(asking);
  const [busy, setBusy] = useState<string | null>(null);
  const hidden = Math.max(0, entries.length - SHOWN);
  const shown = entries.slice(hidden);
  const finished = entries.some((e) => e.kind === 'done');

  // A question that was answered stops being one.
  const answer = async (requestId: string, allow: boolean) => {
    setBusy(requestId);
    try {
      await bridge.agent.taskAnswer(requestId, allow);
    } finally {
      setBusy(null);
      store.set((all) => ({ ...all, [planId]: (all[planId] ?? []).map((e) => (e.kind === 'ask' && e.requestId === requestId ? { ...e, answered: true } : e)) }));
    }
  };


  if (entries.length === 0) {
    return (
      <p className="flex items-center gap-2 border-t border-ink px-4 py-3 text-[14px] leading-5 text-ink-muted">
        <PixelSpinner />
        {FLOW} is getting started.
      </p>
    );
  }

  return (
    <section aria-label={`What ${FLOW} is doing`} aria-live="polite" className="flex flex-col gap-2 border-t border-ink px-4 py-3">
      <BuddiesCard planId={planId} />
      {goal && <GoalCard goal={goal} />}
      {hidden > 0 && <p className="font-pixel text-px-1 text-ink-faint">{hidden} earlier {hidden === 1 ? 'entry' : 'entries'}</p>}
      <ol className="flex flex-col gap-2">
        {shown.map((e) => {
          switch (e.kind) {
            case 'say':
              return (
                <li key={e.key} className="whitespace-pre-wrap text-[15px] leading-6 text-ink">
                  {e.text}
                </li>
              );
            case 'step':
              return (
                <li key={e.key} className="flex items-start gap-2 text-[14px] leading-5 text-ink-muted">
                  <span className="mt-[1px] shrink-0">
                    {e.status === 'running' && !finished ? (
                      <PixelSpinner />
                    ) : e.status === 'done' ? (
                      <PixelIcon name="check" className="text-moss" />
                    ) : e.status === 'denied' ? (
                      <PixelIcon name="lock" />
                    ) : (
                      <PixelIcon name="warning" />
                    )}
                  </span>
                  <span className="min-w-0">
                    {e.title}
                    {e.detail && e.status !== 'done' && <span className="block text-[13px] text-ink-muted">{e.detail}</span>}
                  </span>
                </li>
              );
            case 'ask':
              return (
                <li key={e.key} className={cn('flex flex-col gap-2 border-2 border-ink bg-paper px-3 py-2', e.answered && 'opacity-60')}>
                  <p className="font-pixel text-px-1 text-ink">Needs your OK: {e.title}</p>
                  <p className="break-words text-[14px] leading-5 text-ink-muted">{e.reason}</p>
                  {!e.answered && !finished && (
                    <span className="flex gap-2">
                      <Button size="sm" loading={busy === e.requestId} onClick={() => void answer(e.requestId, true)}>
                        Allow
                      </Button>
                      <Button size="sm" variant="secondary" disabled={busy === e.requestId} onClick={() => void answer(e.requestId, false)}>
                        Don&apos;t
                      </Button>
                    </span>
                  )}
                </li>
              );
            case 'note':
              // Your own words, set apart from Flow's.
              return (
                <li key={e.key} className="flex items-start gap-2 self-end text-[15px] leading-6 text-ink">
                  <span className="relative isolate max-w-[46ch] px-3 py-1">
                    <FrameLayer className="[--frame-fill:var(--paper-sunken)]" />
                    <span className="mr-1 font-pixel text-px-1 text-ink-muted">You</span>
                    {e.text}
                  </span>
                </li>
              );
            case 'done':
              return (
                <li key={e.key} className="flex items-start gap-2 text-[15px] leading-6 text-ink">
                  <PixelIcon name={e.ok ? 'check' : 'warning'} className={cn('mt-1 shrink-0', e.ok && 'text-moss')} />
                  <span className="whitespace-pre-wrap">{e.text}</span>
                </li>
              );
            case 'sources':
              return (
                <li key={e.key} className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px] leading-5 text-ink-muted">
                  <PixelIcon name="globe" className="shrink-0" />
                  <span>Sources:</span>
                  {e.sources.map((s) => (
                    <button
                      key={s.url}
                      type="button"
                      title={s.url}
                      onClick={() => void bridge.abilities.openSource(s.url).catch(() => undefined)}
                      className="max-w-[28ch] truncate text-ink underline decoration-ink-faint underline-offset-2"
                    >
                      {s.title}
                    </button>
                  ))}
                </li>
              );
          }
        })}
      </ol>
      {ask && ask.planId === planId && !finished && <AskQuestion key={ask.id} card={ask} />}
    </section>
  );
}
