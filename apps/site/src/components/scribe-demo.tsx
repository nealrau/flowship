/*
 * ScribeDemo: an honest simulation of dictation. The visitor holds a button
 * (pointer, finger, or Space), the bubble listens to a simulated level, and on
 * release FlowShip "types" a fixed sentence: what was heard, and what was
 * inserted. Nothing here touches the microphone.
 *
 * Interaction ideas from "Dictation Button" by aadixc0de on 21st.dev
 * (https://21st.dev/@aadixc0de/components/dictation-button, MIT, from chatcn):
 * one control with idle, listening, and transcribing states, aria-pressed
 * while listening, and a polite live region that says what changed. Changed:
 * hold-to-talk instead of a toggle (FlowShip's fn gesture), the pixel bubble
 * from the app instead of a popover, and a scripted sentence with a visible
 * before and after.
 */
import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { createSimulatedLevel } from '@ui/lib/simulated-level';
import { useSound } from '@site/lib/sound';
import { DemoBubble, type DemoBubbleState } from '@site/components/speech-bubble';
import { PxWindow } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { cn } from '@ui/lib/utils';

const HEARD = "um so let's meet at three, actually four";
const TYPED = "So let's meet at four.";
const WORDS = HEARD.split(' ');
/** About three words a second, close to conversational speech. */
const WORD_MS = 300;
/** Shorter than this is a tap, not a hold (the app uses the same idea). */
const MIN_HOLD_MS = 400;
const WRITE_MS = 900;
const AUTO_TALK_MS = WORDS.length * WORD_MS + 600;

type Phase = 'idle' | 'listening' | 'writing' | 'inserted' | 'short';

const BUBBLE: Record<Phase, DemoBubbleState> = {
  idle: 'ready',
  listening: 'listening',
  writing: 'writing',
  inserted: 'inserted',
  short: 'short',
};

const ANNOUNCE: Record<Phase, string> = {
  idle: '',
  listening: 'Listening. This is a simulation.',
  writing: 'Writing it down.',
  inserted: `Inserted: ${TYPED}`,
  short: 'Too short. Hold the button while you talk.',
};

/** The heard sentence with the parts the cleanup dropped struck through. */
function HeardMarked() {
  const Dropped = ({ children }: { children: ReactNode }) => (
    <del className="text-ink-faint decoration-ink-faint decoration-1">
      {children}
      <span className="sr-only"> (dropped)</span>
    </del>
  );
  return (
    <>
      <Dropped>um</Dropped> so let's meet at <Dropped>three, actually</Dropped> four
    </>
  );
}

export function ScribeDemo() {
  const { play } = useSound();
  const level = useMemo(() => {
    const l = createSimulatedLevel({ seed: 7 });
    l.setSpeaking(false);
    return l;
  }, []);
  const [phase, setPhase] = useState<Phase>('idle');
  const [words, setWords] = useState(0);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [done, setDone] = useState(false);
  const holding = useRef(false);
  const startedAt = useRef(0);
  const stoppedAt = useRef(0);
  const timers = useRef<number[]>([]);
  const ticker = useRef<number | undefined>(undefined);
  const titleId = useId();
  const hintId = useId();

  const clearTimers = useCallback(() => {
    timers.current.forEach((t) => window.clearTimeout(t));
    timers.current = [];
    window.clearInterval(ticker.current);
  }, []);
  const later = (fn: () => void, ms: number) => {
    timers.current.push(window.setTimeout(fn, ms));
  };
  useEffect(() => clearTimers, [clearTimers]);

  const start = useCallback(() => {
    if (holding.current) return;
    holding.current = true;
    clearTimers();
    startedAt.current = performance.now();
    level.setSpeaking(true);
    setPhase('listening');
    setWords(0);
    setElapsedMs(0);
    play('start');
    ticker.current = window.setInterval(() => {
      const t = performance.now() - startedAt.current;
      setElapsedMs(t);
      setWords(Math.min(WORDS.length, Math.floor(t / WORD_MS) + 1));
      // The sentence is over: the level falls to the room's quiet floor.
      if (t > WORDS.length * WORD_MS + 200) level.setSpeaking(false);
    }, 100);
  }, [clearTimers, level, play]);

  const stop = useCallback(() => {
    if (!holding.current) return;
    holding.current = false;
    stoppedAt.current = performance.now();
    window.clearInterval(ticker.current);
    level.setSpeaking(false);
    play('stop');
    if (stoppedAt.current - startedAt.current < MIN_HOLD_MS) {
      setPhase('short');
      timers.current.push(window.setTimeout(() => setPhase('idle'), 1800));
      return;
    }
    setWords(WORDS.length);
    setPhase('writing');
    timers.current.push(
      window.setTimeout(() => {
        setPhase('inserted');
        setDone(true);
        play('done');
      }, WRITE_MS),
    );
  }, [level, play]);

  /** Keyboard Enter and assistive technology clicks play the whole sentence through. */
  const playThrough = () => {
    if (holding.current || performance.now() - stoppedAt.current < 400) return;
    start();
    later(stop, AUTO_TALK_MS);
  };

  const listening = phase === 'listening';
  const heardLive = WORDS.slice(0, words).join(' ');

  return (
    <figure aria-labelledby={titleId} className="px-shadow m-0">
      <div className="px-frame-lg grid gap-6 p-4 sm:p-6">
        <figcaption className="grid gap-2">
          <h4 id={titleId} className="h-disp-1 text-ink">
            Try it: hold to talk
          </h4>
          <p className="prose-body text-ink-muted">
            A simulation with one fixed sentence. This page never asks for your microphone.
          </p>
        </figcaption>

        <div className="grid gap-5">
          <PxWindow title="Notes" bodyClassName="px-4 py-3">
            <p className="text-[17px] leading-7 text-ink-muted">Saturday plans</p>
            <p className="min-h-7 text-[17px] leading-7 text-ink">
              {done && <span>{TYPED}</span>}
              <span aria-hidden="true" className="ml-px inline-block h-5 w-0.5 translate-y-[3px] animate-blink bg-ink" />
            </p>
          </PxWindow>

          <div className="flex min-h-[60px] justify-center">
            <DemoBubble state={BUBBLE[phase]} getLevel={level.getLevel} elapsedMs={elapsedMs} />
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
          <span className={cn('px-btn-wrap', !listening && 'px-btn-wrap--shadow')}>
            <button
              type="button"
              aria-pressed={listening}
              aria-describedby={hintId}
              className={cn('hold-target px-frame px-btn px-btn--primary min-w-[12rem] gap-3', listening && 'translate-x-[2px] translate-y-[2px]')}
              onPointerDown={(e) => {
                if (e.pointerType === 'mouse' && e.button !== 0) return;
                try {
                  // Keep receiving pointerup even if the pointer slides off the button.
                  e.currentTarget.setPointerCapture(e.pointerId);
                } catch {
                  /* the pointer is already gone; pointerup or blur still ends the hold */
                }
                start();
              }}
              onPointerUp={stop}
              onPointerCancel={stop}
              onLostPointerCapture={stop}
              onKeyDown={(e) => {
                if (e.key === ' ') {
                  e.preventDefault();
                  if (!e.repeat) start();
                }
              }}
              onKeyUp={(e) => {
                if (e.key === ' ') {
                  e.preventDefault();
                  stop();
                }
              }}
              onBlur={stop}
              onClick={(e) => {
                if (e.detail === 0) playThrough();
              }}
              onContextMenu={(e) => e.preventDefault()}
            >
              <Icon name={listening ? 'mic-live' : 'mic'} />
              {listening ? 'Listening' : 'Hold to talk'}
            </button>
          </span>
          <p id={hintId} className="max-w-[44ch] text-[16px] leading-6 text-ink-muted">
            Hold with the pointer, a finger, or the Space key, and let go to insert. Enter plays it through.
          </p>
        </div>

        <dl className="grid gap-3">
          <div className="px-frame px-well grid gap-1 p-3 sm:grid-cols-[10rem_1fr] sm:gap-4">
            <dt className="label-px pt-1 text-ink-muted">Heard</dt>
            <dd className="text-[17px] leading-7 text-ink">
              {phase === 'listening' ? (
                heardLive ? <span>{heardLive}</span> : <span className="text-ink-faint">Listening...</span>
              ) : done || phase === 'writing' ? (
                <HeardMarked />
              ) : (
                <span className="text-ink-faint">The raw words show up here while you hold.</span>
              )}
            </dd>
          </div>
          <div className="px-frame px-card grid gap-1 p-3 sm:grid-cols-[10rem_1fr] sm:gap-4">
            <dt className="label-px pt-1 text-ink-muted">Typed</dt>
            <dd className="text-[17px] leading-7 text-ink">
              {done ? (
                <>
                  <span>{TYPED}</span>
                  <span className="mt-1 block text-[16px] leading-6 text-ink-muted">
                    Filler dropped, the correction kept only “four”, and the sentence got its capital and period.
                  </span>
                </>
              ) : (
                <span className="text-ink-faint">The cleaned-up text lands here when you let go.</span>
              )}
            </dd>
          </div>
        </dl>

        <p className="sr-only" aria-live="polite">
          {ANNOUNCE[phase]}
        </p>
      </div>
    </figure>
  );
}
