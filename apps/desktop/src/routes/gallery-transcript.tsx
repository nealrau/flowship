/*
 * Gallery: the live transcript (components/transcript-box.tsx). Each example
 * plays a script of the snapshots the app sends: the recognizer's live words
 * while recording, then the stages of the dictation in the final state. Each
 * stage is the 400 px popup in the live window's size, 440 by 200. "play"
 * starts every example again; the film strip holds one add and one strike still.
 */
import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from 'react';
import { createSimulatedLevel } from '@ui/lib/simulated-level';
import { FRAME_MS } from '@ui/components/motion';
import { cn } from '@ui/lib/utils';
import type { BubbleSnapshot, TranscriptStage } from '@/bridge/types';
import { SpeechBubble } from '@/components/speech-bubble';
import { TX_CLASS, TranscriptBox, ensureTranscriptStyles, useLiveTranscript } from '@/components/transcript-box';
import { WORD_ENTER_FRAMES, WORD_LEAVE_FRAMES, createTranscript } from '@/lib/transcript';
import { Section } from './gallery-kit';

interface Step {
  at: number;
  snapshot: BubbleSnapshot;
}

const listening = (partial: string, elapsedMs = 1000): BubbleSnapshot => ({ state: 'listening', live: true, liveWords: true, partial, elapsedMs });
const inserted = (transcript: TranscriptStage[], message?: string): BubbleSnapshot => ({ state: 'inserted', live: true, transcript, message });
const stage = (kind: string, text: string): TranscriptStage => ({ kind, text });

/** Partial words arriving one after another. */
function speaking(words: string[], from = 0, every = 260): Step[] {
  return words.map((_, i) => ({ at: from + i * every, snapshot: listening(words.slice(0, i + 1).join(' '), (from + i * every) + 400) }));
}

const BURST = 'so the plan for the launch is to ship the beta on Monday then write the notes on Tuesday and then send the whole thing to the press list on Wednesday morning before nine';

const SCRIPTS: { id: string; label: string; steps: Step[] }[] = [
  {
    id: 'plain',
    label: 'plain dictation',
    steps: [
      ...speaking('can we move the sync to four'.split(' ')),
      { at: 2200, snapshot: inserted([stage('heard', 'can we move the sync to four'), stage('punctuation', 'Can we move the sync to four?')]) },
    ],
  },
  {
    id: 'revision',
    label: 'a recognizer revision',
    steps: [
      { at: 0, snapshot: listening('send it to') },
      { at: 400, snapshot: listening('send it to mark') },
      { at: 900, snapshot: listening('send it to Marcus') },
      { at: 1400, snapshot: listening('send it to Marcus today') },
      { at: 2200, snapshot: inserted([stage('heard', 'send it to Marcus today'), stage('punctuation', 'Send it to Marcus today.')]) },
    ],
  },
  {
    id: 'fillers',
    label: 'fillers removed',
    steps: [
      { at: 0, snapshot: { state: 'processing', live: true } },
      { at: 500, snapshot: inserted([stage('heard', 'um so I think we should uh ship it'), stage('filler words', 'so I think we should ship it'), stage('punctuation', 'So I think we should ship it.')]) },
    ],
  },
  {
    id: 'scratch',
    label: '"scratch that"',
    steps: [
      { at: 0, snapshot: { state: 'processing', live: true } },
      { at: 500, snapshot: inserted([stage('heard', 'I will be late scratch that I am on my way'), stage('backtrack', 'I am on my way'), stage('punctuation', 'I am on my way.')]) },
    ],
  },
  {
    id: 'correction',
    label: 'a self-correction',
    steps: [
      { at: 0, snapshot: { state: 'processing', live: true } },
      { at: 500, snapshot: inserted([stage('heard', "let's meet at three actually four"), stage('backtrack', "let's meet at four"), stage('punctuation', "Let's meet at four.")]) },
    ],
  },
  {
    id: 'medium',
    label: 'a Medium cleanup rewrite',
    steps: [
      { at: 0, snapshot: { state: 'processing', live: true } },
      {
        at: 900,
        snapshot: inserted([
          stage('heard', 'hey can you like send me the the deck before the call'),
          stage('filler words', 'hey can you send me the the deck before the call'),
          stage('polish', 'Hey, could you send me the deck before the call?'),
        ]),
      },
    ],
  },
  {
    id: 'burst',
    label: 'a long burst',
    steps: [
      { at: 0, snapshot: listening('') },
      { at: 300, snapshot: listening(BURST, 3000) },
      { at: 1600, snapshot: inserted([stage('heard', BURST), stage('punctuation', `${BURST.charAt(0).toUpperCase()}${BURST.slice(1)}.`)]) },
    ],
  },
  {
    id: 'agent',
    label: 'the Agent request',
    steps: [
      { at: 0, snapshot: { state: 'processing', live: true } },
      { at: 400, snapshot: inserted([stage('heard', 'Hey Flow, find the invoice from March and send it to Priya'), stage('wake word', 'find the invoice from March and send it to Priya')], 'Flow is on it') },
    ],
  },
  {
    id: 'heard',
    label: 'the heard request with Stop',
    steps: [{ at: 0, snapshot: { state: 'error', live: true, message: 'Flow heard: "book the usual table". It starts in a few seconds.', action: { kind: 'stop-heard', label: 'Stop' } } }],
  },
  {
    id: 'password',
    label: 'a password field',
    steps: [{ at: 0, snapshot: { state: 'listening', live: true, secure: true, partial: '', elapsedMs: 1000, message: 'That is a password field, so FlowShip did not type there.' } }],
  },
  {
    id: 'at-end',
    label: 'Longest battery: the words at the end',
    steps: [
      { at: 0, snapshot: { state: 'listening', live: true, liveWords: false, partial: '', elapsedMs: 1000 } },
      { at: 1800, snapshot: inserted([stage('heard', 'see you at the station at noon'), stage('punctuation', 'See you at the station at noon.')]) },
    ],
  },
];

function Stage({ label, children }: { label: string; children: ReactNode }) {
  return (
    <figure className="flex flex-col items-start gap-2">
      <div className="relative h-[200px] w-[440px] border border-dashed border-rule bg-paper-sunken">
        <div className="absolute inset-0 flex items-end justify-center pb-3">{children}</div>
      </div>
      <figcaption className="font-pixel text-px-1 text-ink-faint">{label}</figcaption>
    </figure>
  );
}

function Example({ steps, label, reduced, getLevel }: { steps: Step[]; label: string; reduced?: boolean; getLevel: () => number }) {
  const [snapshot, setSnapshot] = useState<BubbleSnapshot>(steps[0]?.snapshot ?? { state: 'hidden' });
  useEffect(() => {
    const timers = steps.slice(1).map((s) => setTimeout(() => setSnapshot(s.snapshot), s.at));
    return () => timers.forEach(clearTimeout);
  }, [steps]);
  const live = useLiveTranscript(snapshot, 'shown', { reduced });
  return (
    <Stage label={reduced ? `${label}, reduced motion` : label}>
      <SpeechBubble snapshot={snapshot} getLevel={getLevel} renderTranscript={(text) => <TranscriptBox transcript={live.transcript} now={live.now} text={text} liveWords={snapshot.liveWords ?? false} onLines={live.onLines} />} />
    </Stage>
  );
}

/** One word held at one frame of its reveal or its collapse. */
function Frame({ kind, frame }: { kind: 'add' | 'strike'; frame: number }) {
  const style: CSSProperties = { animationDelay: `-${frame * FRAME_MS + 1}ms`, animationPlayState: 'paused' };
  const word =
    kind === 'add' ? (
      <ins className={cn('tx-word', TX_CLASS.enter)} style={style}>
        Marcus
      </ins>
    ) : frame < 0 ? (
      <del className={cn('tx-word', TX_CLASS.struck)}>Mark</del>
    ) : (
      <del className={cn('tx-word', TX_CLASS.struck, TX_CLASS.leave)} style={style}>
        Mark
      </del>
    );
  const label = kind === 'add' ? `add, frame ${frame + 1}` : frame < 0 ? 'strike, held' : `strike, collapse frame ${frame + 1}`;
  return (
    <figure className="flex flex-col items-start gap-2">
      <div className="px-frame flex h-12 w-40 items-center px-3 font-pixel text-px-1 text-ink" style={{ lineHeight: '20px' }}>
        <span>send it to&nbsp;</span>
        {word}
      </div>
      <figcaption className="font-pixel text-px-1 text-ink-faint">{label}</figcaption>
    </figure>
  );
}

export function LiveTranscriptSection() {
  const voice = useMemo(() => createSimulatedLevel({ seed: 11 }), []);
  const [run, setRun] = useState(0);
  useEffect(ensureTranscriptStyles, []);
  // Mounting the box once makes its styles and lengths ready for the film strip.
  const empty = useMemo(() => createTranscript(true), []);
  return (
    <Section
      id="live-transcript"
      title="Live transcript"
      note="The words as they are heard, and what FlowShip changes. New words flow in with the popup's pixel reveal; a discarded word is struck, stays readable, then collapses. What is not struck is exactly what is inserted. Each example plays the snapshots the app sends; the dashed box is the window while the setting is on."
    >
      <div className="flex w-full flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={() => setRun((r) => r + 1)}
          className="px-frame font-pixel text-px-1 px-3 py-1 text-ink hover:[--frame-fill:var(--paper-sunken)] active:translate-y-px"
        >
          play
        </button>
        <span className="hidden">
          <TranscriptBox transcript={empty} now={0} />
        </span>
      </div>
      {SCRIPTS.map((s) => (
        <Example key={`${s.id}-${run}`} steps={s.steps} label={s.label} getLevel={voice.getLevel} />
      ))}
      {SCRIPTS.map((s) => (
        <Example key={`${s.id}-reduced-${run}`} steps={s.steps} label={s.label} reduced getLevel={voice.getLevel} />
      ))}
      {Array.from({ length: WORD_ENTER_FRAMES }, (_, k) => (
        <Frame key={`add-${k}`} kind="add" frame={k} />
      ))}
      <Frame kind="strike" frame={-1} />
      {Array.from({ length: WORD_LEAVE_FRAMES }, (_, k) => (
        <Frame key={`strike-${k}`} kind="strike" frame={k} />
      ))}
    </Section>
  );
}
