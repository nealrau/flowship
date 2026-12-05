/*
 * The task for a Code session. Type it, or hold the mic and say it: speech is
 * shaped (bridge.code.shapeTask) into an editable card with Goal, Context,
 * Constraints and Done when, which the user reviews before Send. Typed text can
 * be sent as it is, or shaped into the same card first.
 */
import { useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { StructuredTask } from '@/bridge/types';
import { taskToPrompt } from '@/lib/task-shaper';
import { Button } from '@ui/components/button';
import { Field, Input, Textarea } from '@ui/components/input';
import { FrameLayer, PixelSpinner } from '@ui/components/pixel';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { TalkButton, TalkStatus, useHoldToTalk } from '../agent/hold-to-talk';
import { Panel, errorText } from '../agent/panel';
import { useStore } from '../agent/store';
import { FLOW } from '../agent/flow';
import { taskDraft, type CardDraft } from './use-code-session';
import { leaveOffered, offeredLine, takeOffered } from './wake-take';

const toDraft = (task: StructuredTask): CardDraft => ({
  goal: task.goal,
  context: task.context,
  constraints: task.constraints.join('\n'),
  doneWhen: task.doneWhen.join('\n'),
});

const lines = (text: string) =>
  text
    .split('\n')
    .map((l) => l.replace(/^\s*[-*]\s*/, '').trim())
    .filter(Boolean);

const toTask = (draft: CardDraft): StructuredTask => ({
  goal: draft.goal.trim(),
  context: draft.context.trim(),
  constraints: lines(draft.constraints),
  doneWhen: lines(draft.doneWhen),
});

export interface TaskComposerProps {
  /** Why Send is not possible yet, if it is not. */
  blocked: string | null;
  busy: boolean;
  providerName: string;
  onSend: (task: StructuredTask | string) => void;
}

/**
 * A task Flow brought while the person had their own text in the box (a
 * request the listener heard, or one that could not start): shown beside
 * their text, never over it. They use it or leave it.
 */
export function OfferedTask({ task, flow, onUse, onLeave }: { task: string; flow: string; onUse: () => void; onLeave: () => void }) {
  return (
    <div role="status" className="relative isolate flex flex-col gap-2 p-3">
      <FrameLayer className="[--frame-fill:var(--paper)]" />
      <p className="text-[13px] leading-5 text-ink-muted">{offeredLine(flow)}</p>
      <p className="text-[14px] leading-5 text-ink">{task}</p>
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="secondary" onClick={onUse}>
          Use this task instead
        </Button>
        <Button variant="ghost" onClick={onLeave}>
          Keep my text
        </Button>
      </div>
    </div>
  );
}

export function TaskComposer({ blocked, busy, providerName, onSend }: TaskComposerProps) {
  // The draft outlives this screen, so a task dictated before a detour is still here after it.
  const { text, card, heard, offered } = useStore(taskDraft);
  const setText = (next: string | ((previous: string) => string)) =>
    taskDraft.set((d) => ({ ...d, text: typeof next === 'function' ? next(d.text) : next }));
  const setCard = (next: CardDraft | null) => taskDraft.set((d) => ({ ...d, card: next }));
  const setHeard = (next: string | null) => taskDraft.set((d) => ({ ...d, heard: next }));
  const [shaping, setShaping] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const headingId = useId();
  const textId = useId();
  const hintId = useId();
  const goalRef = useRef<HTMLInputElement | null>(null);
  const textRef = useRef<HTMLTextAreaElement | null>(null);
  const focusGoal = useRef(false);

  const shape = async (spoken: string, fromVoice: boolean) => {
    setShaping(true);
    setError(null);
    try {
      const task = await bridge.code.shapeTask(spoken);
      setCard(toDraft(task));
      setHeard(fromVoice ? spoken : null);
      focusGoal.current = true;
    } catch (e) {
      setError(`Could not shape that into a task. ${errorText(e)} The words are in the box instead.`);
      setText((t) => (t.trim() ? `${t.trim()}\n${spoken}` : spoken));
    } finally {
      setShaping(false);
    }
  };

  useEffect(() => {
    if (card && focusGoal.current) {
      focusGoal.current = false;
      goalRef.current?.focus();
    }
  }, [card]);

  const talk = useHoldToTalk((spoken) => {
    void shape(spoken, true);
  });

  const cardTask = card ? toTask(card) : null;
  const empty = card ? !cardTask?.goal : !text.trim();
  const sendDisabled = Boolean(blocked) || empty || shaping;
  const sendLabel = `Send to ${providerName}`;

  const send = () => {
    if (sendDisabled || busy) return;
    onSend(card && cardTask ? cardTask : text.trim());
  };

  const sendButton = (
    <Button type="submit" variant="primary" icon={<PixelIcon name="send" />} disabled={sendDisabled && !busy} loading={busy}>
      {busy ? 'Working' : sendLabel}
    </Button>
  );

  return (
    <Panel as="section" aria-labelledby={headingId} className="flex flex-col gap-3 p-4">
      <h2 id={headingId} className="sr-only">
        {card ? 'Task card' : 'Task'}
      </h2>

      <form
        className="flex flex-col gap-3"
        onSubmit={(event) => {
          event.preventDefault();
          send();
        }}
      >
        {!card && (
          <div className="flex flex-col gap-2">
            <label htmlFor={textId} className="font-pixel text-px-1 text-ink">
              Task
            </label>
            <div className="flex items-start gap-3">
              <TalkButton talk={talk} purpose="the task" disabled={busy || shaping} describedBy={hintId} />
              <Textarea
                ref={textRef}
                id={textId}
                value={text}
                onChange={(event) => setText(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
                    event.preventDefault();
                    send();
                  }
                }}
                rows={4}
                autoGrow
                maxRows={7}
                placeholder="Add a retry with backoff to fetchProfile. Keep the signature. Done when the tests pass."
                aria-describedby={hintId}
              />
            </div>
            {shaping ? (
              <p className="flex min-h-6 items-center gap-2 text-[13px] leading-5 text-ink-muted" role="status">
                <PixelSpinner className="text-ink" />
                Shaping what you said into a task card
              </p>
            ) : (
              <TalkStatus talk={talk} id={hintId} idleHint="Hold the mic to talk it through. Command Return sends." />
            )}
          </div>
        )}

        {card && (
          <div className="relative isolate flex flex-col gap-3 p-3">
            <FrameLayer lg className="[--frame-fill:var(--paper)]" />
            {heard && (
              <p className="text-[13px] leading-5 text-ink-muted">
                <span className="mr-2 font-pixel text-px-1 text-ink">You said</span>
                {heard}
              </p>
            )}
            <Field label="Goal" required error={card.goal.trim() ? undefined : 'Say what should change.'}>
              <Input ref={goalRef} value={card.goal} onChange={(event) => setCard({ ...card, goal: event.target.value })} />
            </Field>
            <Field label="Context">
              <Textarea
                value={card.context}
                onChange={(event) => setCard({ ...card, context: event.target.value })}
                rows={1}
                autoGrow
                maxRows={3}
                placeholder="Files, names, how it works today"
              />
            </Field>
            <div className="grid gap-3 @md:grid-cols-2">
              <Field label="Constraints">
                <Textarea
                  value={card.constraints}
                  onChange={(event) => setCard({ ...card, constraints: event.target.value })}
                  rows={1}
                  autoGrow
                  maxRows={3}
                  placeholder="One per line: what to keep or avoid"
                />
              </Field>
              <Field label="Done when">
                <Textarea
                  value={card.doneWhen}
                  onChange={(event) => setCard({ ...card, doneWhen: event.target.value })}
                  rows={1}
                  autoGrow
                  maxRows={3}
                  placeholder="One per line: how you will know it worked"
                />
              </Field>
            </div>
          </div>
        )}

        {offered && <OfferedTask task={offered} flow={FLOW} onUse={() => taskDraft.set((d) => takeOffered(d))} onLeave={() => taskDraft.set((d) => leaveOffered(d))} />}

        {error && (
          <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
            <PixelIcon name="warning" className="mt-[2px] shrink-0" />
            <span className="bg-mark px-1 text-on-mark [box-decoration-break:clone] [-webkit-box-decoration-break:clone]">{error}</span>
          </p>
        )}

        <div className="flex flex-wrap items-center gap-3">
          {sendButton}
          {card ? (
            <Button
              variant="ghost"
              onClick={() => {
                if (cardTask) setText(taskToPrompt(cardTask));
                setCard(null);
                setHeard(null);
                requestAnimationFrame(() => textRef.current?.focus());
              }}
              disabled={busy}
            >
              Edit as plain text
            </Button>
          ) : (
            <Button variant="ghost" icon={<PixelIcon name="style" />} disabled={!text.trim() || shaping || busy} onClick={() => void shape(text.trim(), false)}>
              Shape into a task card
            </Button>
          )}
          {blocked && !busy && <span className="text-[13px] leading-5 text-ink-muted">{blocked}</span>}
        </div>
      </form>
    </Panel>
  );
}
