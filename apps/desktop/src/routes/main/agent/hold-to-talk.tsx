/*
 * Hold-to-talk for the Agent and Code screens. Holding the button (pointer, or
 * Space or Return while it has focus) runs a dictation through the bridge;
 * letting go hands the written text to the screen. A press without a pointer or
 * key hold (a screen reader's activate) toggles instead: once to start, once to
 * stop. A press shorter than a third of a second is treated as a slip and
 * cancelled. Escape cancels. Vermilion appears only while the mic is open.
 */
import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { bridge } from '@/bridge';
import { cn } from '@ui/components/cn';
import { FrameLayer, PixelSpinner } from '@ui/components/pixel';
import { Waveform } from '@ui/components/waveform';
import { stopSpeaking } from './speech';
import { PixelIcon } from '@ui/icons/PixelIcon';

export type TalkState = 'idle' | 'listening' | 'writing';

const MIN_HOLD_MS = 320;
const HOLD_KEYS = new Set([' ', 'Enter']);

interface Session {
  startedAt: number;
  via: 'hold' | 'toggle';
  released: boolean;
  done: boolean;
  /** The engine is writing the result (it may have been stopped from the speech bubble). */
  finishing: boolean;
  /** The last live words, a fallback if no written result arrives. */
  heard: string;
  fallback?: number;
}

/** How long to wait for the written result once the bubble says it is done. */
const RESULT_GRACE_MS = 1200;

export interface HoldToTalk {
  state: TalkState;
  /** Live words while listening. */
  partial: string;
  /** A short line after a result, a slip or a failure. */
  notice: string | null;
  getLevel: () => number;
  press: (via: 'hold' | 'toggle') => void;
  release: () => void;
  cancel: () => void;
}

/**
 * Runs one dictation at a time and calls `onText` with what it wrote. `onText`
 * may return a notice to show afterwards ("Added what you said").
 */
export function useHoldToTalk(onText: (text: string) => string | void): HoldToTalk {
  const [state, setState] = useState<TalkState>('idle');
  const [partial, setPartial] = useState('');
  const [notice, setNotice] = useState<string | null>(null);
  const level = useRef(0);
  const session = useRef<Session | null>(null);
  const onTextRef = useRef(onText);
  onTextRef.current = onText;

  const end = useCallback((message: string | null = null) => {
    if (session.current?.fallback) window.clearTimeout(session.current.fallback);
    session.current = null;
    level.current = 0;
    setState('idle');
    setPartial('');
    setNotice(message);
  }, []);

  const deliver = useCallback(
    (text: string | undefined) => {
      const s = session.current;
      if (!s || s.done) return;
      s.done = true;
      if (s.fallback) window.clearTimeout(s.fallback);
      const clean = (text ?? '').trim();
      // A result with no letters or digits (only punctuation) means nothing was heard.
      if (!/[\p{L}\p{N}]/u.test(clean)) {
        end('Nothing was heard. Hold the button while you talk.');
        return;
      }
      end(onTextRef.current(clean) ?? null);
    },
    [end],
  );

  useEffect(() => {
    const offs = [
      bridge.on('bubble', (snap) => {
        const s = session.current;
        if (!s) return;
        if (snap.state === 'listening' || snap.state === 'handsfree' || snap.state === 'command') {
          s.heard = snap.partial ?? s.heard;
          setPartial(snap.partial ?? '');
        } else if (snap.state === 'processing') {
          s.finishing = true;
          setState('writing');
        } else if (snap.state === 'inserted' || snap.state === 'copied') {
          // The written text comes with the history entry. If it never does, use the words heard live.
          s.finishing = true;
          s.fallback ??= window.setTimeout(() => deliver(s.heard), RESULT_GRACE_MS);
        } else if (snap.state === 'error') end(snap.message ?? 'Dictation stopped with an error.');
        else if (snap.state === 'cancelled') end('Cancelled.');
        // The engine closed without writing anything (or never started): say so instead of listening on.
        else if (snap.state === 'hidden' && !s.finishing) end('Dictation ended before anything was written. Try again.');
      }),
      bridge.on('level', (l) => {
        if (session.current) level.current = l;
      }),
      // The finished entry carries the written text, as FlowShip would have inserted it.
      bridge.on('history', (entry) => {
        const s = session.current;
        if (s && (s.released || s.finishing)) deliver(entry.text);
      }),
    ];
    return () => offs.forEach((off) => off());
  }, [deliver, end]);

  // Leaving the screen mid-dictation closes the mic.
  useEffect(
    () => () => {
      if (session.current && !session.current.released) void bridge.dictation.cancel();
      session.current = null;
    },
    [],
  );

  const press = useCallback(
    (via: 'hold' | 'toggle') => {
      if (session.current) return;
      // Flow stops talking the moment you start (D70).
      stopSpeaking();
      session.current = { startedAt: Date.now(), via, released: false, done: false, finishing: false, heard: '' };
      setNotice(null);
      setPartial('');
      setState('listening');
      bridge.dictation.start(via === 'toggle' ? { handsFree: true } : undefined).catch(() => end('The microphone did not start.'));
    },
    [end],
  );

  const release = useCallback(() => {
    const s = session.current;
    if (!s || s.released) return;
    s.released = true;
    if (s.via === 'hold' && Date.now() - s.startedAt < MIN_HOLD_MS) {
      s.done = true;
      void bridge.dictation.cancel();
      end('Hold the button while you talk, then let go.');
      return;
    }
    setState('writing');
    bridge.dictation.stop().catch(() => end('Dictation did not finish.'));
  }, [end]);

  const cancel = useCallback(() => {
    const s = session.current;
    if (!s) return;
    s.released = true;
    s.done = true;
    void bridge.dictation.cancel();
    end('Cancelled.');
  }, [end]);

  const getLevel = useCallback(() => level.current, []);
  return { state, partial, notice, getLevel, press, release, cancel };
}

export interface TalkButtonProps {
  talk: HoldToTalk;
  /** What the dictation is for, spoken with the button: "your request", "the task". */
  purpose: string;
  disabled?: boolean;
  describedBy?: string;
  className?: string;
}

/** The square mic button. Pressed in, with a vermilion capsule, while listening. */
export function TalkButton({ talk, purpose, disabled = false, describedBy, className }: TalkButtonProps) {
  const holding = useRef<'pointer' | 'key' | null>(null);
  const { state, press, release, cancel } = talk;
  const listening = state === 'listening';
  const writing = state === 'writing';
  const inert = disabled || writing;

  const startHold = (kind: 'pointer' | 'key') => {
    if (inert || holding.current) return;
    holding.current = kind;
    press('hold');
  };
  const endHold = (kind: 'pointer' | 'key') => {
    if (holding.current !== kind) return;
    holding.current = null;
    release();
  };

  const label = listening ? `Listening for ${purpose}. Let go to stop.` : writing ? 'Writing down what you said' : `Hold to talk: ${purpose}`;

  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={listening}
      aria-describedby={describedBy}
      aria-disabled={inert || undefined}
      title={listening ? 'Listening. Let go to stop.' : 'Hold to talk'}
      className={cn(
        'group/talk relative isolate grid size-10 shrink-0 cursor-pointer touch-none place-items-center text-ink select-none',
        listening && 'translate-x-[2px] translate-y-[2px]',
        inert && 'cursor-not-allowed text-ink-faint',
        className,
      )}
      onPointerDown={(event: PointerEvent<HTMLButtonElement>) => {
        if (event.button !== 0) return;
        try {
          // Keep the release even if the pointer slides off the button.
          event.currentTarget.setPointerCapture(event.pointerId);
        } catch {
          // A pointer the browser no longer tracks: the hold still works without capture.
        }
        startHold('pointer');
      }}
      onPointerUp={() => endHold('pointer')}
      onPointerCancel={() => endHold('pointer')}
      onLostPointerCapture={() => endHold('pointer')}
      onKeyDown={(event: KeyboardEvent<HTMLButtonElement>) => {
        if (HOLD_KEYS.has(event.key)) {
          event.preventDefault();
          if (!event.repeat) startHold('key');
        } else if (event.key === 'Escape' && listening) {
          event.preventDefault();
          holding.current = null;
          cancel();
        }
      }}
      onKeyUp={(event: KeyboardEvent<HTMLButtonElement>) => {
        if (HOLD_KEYS.has(event.key)) {
          event.preventDefault();
          endHold('key');
        }
      }}
      onBlur={() => {
        if (holding.current) {
          holding.current = null;
          release();
        }
      }}
      onClick={(event) => {
        // Pointer and key holds never click. A click with no pointer behind it
        // (detail 0, a screen reader's activate) toggles listening.
        event.preventDefault();
        if (event.detail !== 0 || holding.current || inert) return;
        if (listening) release();
        else press('toggle');
      }}
      onContextMenu={(event) => event.preventDefault()}
    >
      <FrameLayer
        shadow={!listening}
        className={cn(
          listening ? '[--frame-fill:var(--paper-sunken)]' : 'group-hover/talk:[--frame-fill:var(--paper-sunken)]',
          inert && '[--frame-color:var(--ink-faint)] [--frame-fill:var(--paper-sunken)]',
        )}
      />
      {writing ? (
        <PixelSpinner />
      ) : (
        <PixelIcon name={listening ? 'mic-live' : 'mic'} className={listening ? '[--pixel-icon-2:var(--live)]' : undefined} />
      )}
    </button>
  );
}

/** One line under the field: live words while listening, a spinner while writing, or a notice. */
export function TalkStatus({ talk, idleHint, id, className }: { talk: HoldToTalk; idleHint: string; id?: string; className?: string }) {
  const { state, partial, notice, getLevel } = talk;
  const spoken = state === 'listening' ? 'Listening.' : state === 'writing' ? 'Writing down what you said.' : (notice ?? '');
  return (
    <div className={cn('min-w-0', className)}>
      <div id={id} className="flex min-h-6 min-w-0 items-center gap-2 text-[13px] leading-5">
        {state === 'listening' ? (
          <>
            <Waveform level={getLevel} className="h-4 w-16 shrink-0 text-live" label="Microphone level" />
            <span className="shrink-0 font-pixel text-px-1 text-ink">Listening</span>
            <span className="min-w-0 truncate text-ink-muted">{partial || 'Say it, then let go.'}</span>
          </>
        ) : state === 'writing' ? (
          <>
            <PixelSpinner className="text-ink" />
            <span className="text-ink-muted">Writing down what you said</span>
          </>
        ) : notice ? (
          <>
            <PixelIcon name="info" className="shrink-0 text-ink" />
            <span className="text-ink">{notice}</span>
          </>
        ) : (
          <span className="text-ink-muted">{idleHint}</span>
        )}
      </div>
      <span aria-live="polite" className="sr-only">
        {spoken}
      </span>
    </div>
  );
}
