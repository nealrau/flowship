/*
 * Getting to know you (decision D77). Right after the speech model is in place, Flow talks
 * with the user: the orb on the left, a pixel comic speech bubble with Flow's line, and the
 * user's reply in a bubble of their own. A few short questions, one at a time, answered by
 * holding the talk key or by typing, each one skippable, and last the wake word choice.
 * The questions come from the interview engine in Rust (flowship_core::interview), the same
 * one Flow MCP asks from, so an interview left halfway can be finished in either place. Every
 * answer turns into something real at once (the name Flow greets you by, dictionary words,
 * app tones, a sign-off snippet, cleanup that fits how you talk, the wake word), Flow says
 * back what it took from it, and the summary at the end lists everything with a Remove
 * button. Nothing here leaves the Mac.
 *
 * Flow's lines appear at speaking pace (the FlowSays reveal) and are spoken aloud when spoken
 * replies are on and a natural voice is available (D75); otherwise they are read on screen.
 */
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { VoiceOrb, type VoiceOrbState } from '@ui/components/orb/voice-orb';
import { Button } from '@ui/components/button';
import { Textarea } from '@ui/components/input';
import { FrameLayer } from '@ui/components/pixel';
import { cn } from '@ui/components/cn';
import { bridge } from '@/bridge';
import type { Settings } from '@/bridge/types';
import { CONVERSATION, type InterviewQuestion, type InterviewReply, type LearnedItem } from '@/bridge/areas/privacy';
import { useOnboarding } from './context';
import { textKey, toUnits, useReveal, type SpeechPart } from './flow-says';
import { PushKeycaps } from './kit';
import { TalkControls } from './talk-controls';
import { FLOW, effectivePushKey, pushKeyWords } from './steps';

/** The conversation's questions, for the progress dots (permission questions have none). */
const CONVERSATION_IDS: readonly string[] = CONVERSATION;

/** Undoes one learned item. */
async function forget(item: LearnedItem, updateSettings: (patch: Partial<Settings>) => Promise<void>) {
  if (item.kind === 'dictionary') await bridge.dictionary.remove(item.id);
  else if (item.kind === 'snippet') await bridge.snippets.remove(item.id);
  else if (item.kind === 'name') await updateSettings({ displayName: item.previous });
  else {
    const restore = Object.fromEntries(Object.entries(item.previous).filter(([, v]) => v !== undefined));
    if (Object.keys(restore).length > 0) await updateSettings(restore as Partial<Settings>);
  }
}

/** The comic bubble's stepped tail, pointing left at the orb; drawn in whole pixels. */
function BubbleTail() {
  const rows = ['.....o', '....of', '...off', '..offf', '.offff', 'oooooo'];
  return (
    <svg aria-hidden viewBox="0 0 6 6" width={12} height={12} shapeRendering="crispEdges" className="absolute -left-[10px] top-7">
      {rows.flatMap((row, y) =>
        [...row].map((c, x) =>
          c === '.' ? null : <rect key={`${x}-${y}`} x={x} y={y} width={1} height={1} fill={c === 'o' ? 'var(--ink)' : 'var(--paper-raised)'} />,
        ),
      )}
    </svg>
  );
}

/** Flow's line, revealed at speaking pace inside the comic bubble. */
function ComicBubble({ id, say, srText, onDone }: { id: string; say: readonly SpeechPart[]; srText: string; onDone?: () => void }) {
  const { reduced } = useOnboarding();
  const k = `chat:${id}:${textKey(say)}`;
  const units = useMemo(() => toUnits(say), [k]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = useReveal(units, k, reduced);
  const done = shown >= units.length;
  const doneRef = useRef(onDone);
  doneRef.current = onDone;
  useEffect(() => {
    if (done) doneRef.current?.();
  }, [done, k]);
  return (
    <div className="relative isolate min-w-0 flex-1 px-5 py-4">
      <FrameLayer lg shadow className="[--frame-fill:var(--paper-raised)]" />
      <BubbleTail />
      <p className="font-display text-disp-1 text-ink" aria-live="polite">
        <span aria-hidden>
          {units.map((unit, i) => (
            <span key={i} className={cn(i >= shown && 'invisible')}>
              {unit.node}
            </span>
          ))}
        </span>
        <span className="sr-only">{srText}</span>
      </p>
    </div>
  );
}

function plain(say: readonly SpeechPart[], keyWords: string): string {
  return say.map((p) => (typeof p === 'string' ? p : keyWords)).join('');
}

export function ChatStep() {
  const { memory, remember, settings, updateSettings, reloadSettings, platform, practice, reduced, goTo, headingRef, announce } = useOnboarding();
  const chat = memory.chat;
  const pushKey = effectivePushKey(settings, platform);
  const keyWords = pushKeyWords(pushKey);
  const [busy, setBusy] = useState(false);
  const [revealed, setRevealed] = useState(false);
  const answerRef = useRef<HTMLTextAreaElement | null>(null);
  const name = settings?.displayName ?? '';
  const question = chat.question;
  const dot = question ? CONVERSATION_IDS.indexOf(question.id) : -1;

  const say: SpeechPart[] = (() => {
    if (chat.phase === 'intro')
      return [
        `Hi, I'm ${FLOW}. Before you start, can I learn a little about how you talk? A few quick questions, about two minutes. Hold `,
        <PushKeycaps key="k" pushKey={pushKey} size="sm" /> as ReactElement,
        ' to answer, or just type.',
      ];
    if (chat.phase === 'react') return [chat.reaction];
    if (chat.phase === 'summary')
      return [chat.learned.length > 0 ? `Here's what I picked up${name ? `, ${name}` : ''}. Remove anything that's off.` : `All set${name ? `, ${name}` : ''}. You can teach me more anytime in Settings.`];
    return [question?.prompt ?? ''];
  })();
  const lineId = `${chat.phase}-${question?.id ?? ''}`;

  // Speak each new line when spoken replies are on; the app picks a natural voice or stays silent (D75).
  const spoken = plain(say, keyWords);
  // The line being spoken now has finished (or nothing is being spoken), so the next may start.
  const [voiceDone, setVoiceDone] = useState(true);
  useEffect(() => {
    setRevealed(false);
    if (!settings?.speakReplies || !spoken) {
      setVoiceDone(true);
      return;
    }
    setVoiceDone(false);
    void bridge.voice.speak(spoken, { id: 'onboarding' }).catch(() => setVoiceDone(true));
  }, [lineId]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => bridge.on('speech', (s) => s.id === 'onboarding' && s.state !== 'speaking' && setVoiceDone(true)), []);
  useEffect(() => () => void bridge.voice.stop().catch(() => {}), []);

  // After a reaction has been read and said in full, move on (never cut Flow off mid-sentence).
  useEffect(() => {
    if (chat.phase !== 'react' || !revealed || !voiceDone) return;
    const id = window.setTimeout(
      () => {
        remember('chat', chat.pending ? { phase: 'ask', question: chat.pending, pending: null, answer: '', heard: null } : { phase: 'summary', question: null, answer: '', heard: null });
      },
      reduced ? 500 : 600,
    );
    return () => window.clearTimeout(id);
  }, [chat.phase, chat.pending, revealed, voiceDone, reduced, remember]);

  // Keep the reply box ready for the talk key: dictation types into the focused field.
  useEffect(() => {
    if (chat.phase === 'ask' && question?.kind === 'text') answerRef.current?.focus();
  }, [chat.phase, question]);

  /** Asks the engine where to start (an interview left halfway picks up there). */
  const begin = async () => {
    setBusy(true);
    try {
      const first = await bridge.privacy.interview.next();
      remember('chat', first ? { phase: 'ask', question: first, pending: null, answer: '', heard: null } : { phase: 'summary', question: null });
    } finally {
      setBusy(false);
    }
  };

  const startOver = async () => {
    await bridge.privacy.interview.reset();
    await begin();
  };

  /** Sends the typed or spoken answer, a choice, or a skip (empty). */
  const submit = async (given?: string) => {
    if (!question || busy) return;
    const answer = (given ?? chat.answer).trim();
    setBusy(true);
    try {
      const heard = chat.heard ? { raw: chat.heard.raw, durationMs: chat.heard.durationMs } : null;
      const reply: InterviewReply =
        answer || (question.id === 'talk' && heard) ? await bridge.privacy.interview.answer(question.id, answer, heard) : await bridge.privacy.interview.skip(question.id);
      const learned = [...chat.learned.filter((l) => !reply.learned.some((n) => n.key === l.key)), ...reply.learned];
      const reaction = reply.saidBack.charAt(0).toUpperCase() + reply.saidBack.slice(1);
      remember('chat', { phase: 'react', reaction, learned, pending: reply.next });
      announce(reaction);
      await reloadSettings();
    } catch {
      remember('chat', { phase: 'react', reaction: "Hmm, I couldn't save that one. Let's keep going.", pending: null });
    } finally {
      setBusy(false);
    }
  };

  const remove = async (item: LearnedItem) => {
    try {
      await forget(item, updateSettings);
      remember('chat', { learned: chat.learned.filter((l) => l.key !== item.key) });
      announce(`Removed ${item.detail}.`);
    } catch {
      announce(`Couldn't remove ${item.detail}. Try again in Settings.`);
    }
  };

  let orb: VoiceOrbState = 'idle';
  if (practice.recording) orb = 'listen';
  else if (practice.processing || busy) orb = reduced ? 'idle' : 'think';
  else if (!revealed && !reduced) orb = 'speak';

  return (
    <div className="flex flex-col gap-6">
      <h1 ref={headingRef} tabIndex={-1} className="sr-only">
        Getting to know you
      </h1>
      <div className="flex items-start gap-5">
        <VoiceOrb
          shape="drop"
          state={orb}
          getLevel={orb === 'listen' ? practice.getLevel : undefined}
          grid={24}
          scale={4}
          label={orb === 'listen' ? `${FLOW} is listening` : orb === 'think' ? `${FLOW} is thinking` : FLOW}
          className="shrink-0"
        />
        <ComicBubble id={lineId} say={say} srText={spoken} onDone={() => setRevealed(true)} />
      </div>

      {chat.phase !== 'intro' && chat.phase !== 'summary' && dot >= 0 && (
        <div className="flex items-center gap-1.5 self-end" role="img" aria-label={`Question ${dot + 1} of ${CONVERSATION_IDS.length}`}>
          {CONVERSATION_IDS.map((id, i) => (
            <span key={id} className={cn('block size-2.5', i < dot || (i === dot && chat.phase === 'react') ? 'bg-ink' : '[box-shadow:inset_0_0_0_2px_var(--rule)]')} />
          ))}
        </div>
      )}

      {chat.phase === 'intro' && (
        <div className="flex flex-wrap items-center justify-end gap-3">
          <Button variant="ghost" onClick={() => goTo('modes')}>
            Maybe later
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void begin()}>
            Sure, ask away
          </Button>
        </div>
      )}

      {chat.phase === 'ask' && question && question.kind !== 'text' && <ChoiceRow question={question} busy={busy} onPick={(choice) => void submit(choice)} />}

      {chat.phase === 'ask' && question && question.kind === 'text' && (
        <div className="flex flex-col gap-3">
          <div className="relative isolate ml-auto w-full max-w-[36rem] px-4 py-3">
            <FrameLayer className="[--frame-color:var(--rule)] [--frame-fill:var(--paper)]" />
            <Textarea
              ref={answerRef}
              value={chat.answer}
              rows={2}
              aria-label="Your answer"
              placeholder={`Hold ${keyWords} and talk, or type. For example: ${question.hint}`}
              onChange={(event) => remember('chat', { answer: event.target.value })}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey) {
                  event.preventDefault();
                  void submit();
                }
              }}
              className="border-0 bg-transparent"
            />
          </div>
          <div className="flex flex-wrap items-start gap-3">
            <TalkControls className="min-w-0 flex-1" />
            <Button variant={chat.answer.trim() ? 'primary' : 'secondary'} onClick={() => void submit()} loading={busy} className="shrink-0">
              {chat.answer.trim() ? 'Next' : 'Skip'}
            </Button>
          </div>
        </div>
      )}

      {chat.phase === 'summary' && (
        <div className="flex flex-col gap-4">
          {chat.learned.length > 0 && (
            <ul className="relative isolate flex flex-col px-4 py-2">
              <FrameLayer className="[--frame-color:var(--rule)]" />
              {chat.learned.map((item, i) => (
                <li key={item.key} className={cn('flex items-center gap-3 py-2.5', i > 0 && 'border-t border-dotted border-rule')}>
                  <span className="w-36 shrink-0 font-pixel text-px-1 text-ink-muted">{item.label}</span>
                  <span className="min-w-0 flex-1 truncate text-[15px] leading-6 text-ink">{item.detail}</span>
                  <Button size="sm" variant="ghost" onClick={() => void remove(item)} aria-label={`Remove ${item.detail}`}>
                    Remove
                  </Button>
                </li>
              ))}
            </ul>
          )}
          <div className="flex flex-wrap items-center justify-end gap-3">
            <Button variant="ghost" onClick={() => void startOver()}>
              Start over
            </Button>
            <Button variant="primary" onClick={() => goTo('modes')}>
              Looks right
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

/** A choice question (the wake word) or a permission question: one button per answer. "Not now" skips. */
function ChoiceRow({ question, busy, onPick }: { question: InterviewQuestion; busy: boolean; onPick: (choice: string) => void }) {
  const last = question.choices.length - 1;
  return (
    <div className="flex flex-col items-end gap-2">
      <p className="text-[13px] leading-5 text-ink-muted">{question.hint}</p>
      <div className="flex flex-wrap items-center justify-end gap-3">
        {question.choices.map((choice, i) => (
          <Button key={choice} variant={i === 0 ? 'primary' : 'secondary'} disabled={busy} onClick={() => onPick(question.kind === 'permission' && i === last ? '' : choice)}>
            {choice}
          </Button>
        ))}
      </div>
    </div>
  );
}
