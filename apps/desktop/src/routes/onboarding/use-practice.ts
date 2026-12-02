/*
 * The practice microphone for onboarding, shared by the Practice step and the
 * Scribe task.
 *
 * It follows the bridge (bubble, level, history) and gives the Hold button the
 * same gestures as the real key. In the browser preview it also binds the
 * backquote key as a stand-in for fn, and emulates flowship-core's dictation
 * timing: a hold of 0.5 s or more talks; a shorter tap waits 0.5 s for a second
 * press, which latches hands-free, and otherwise ends quietly (nothing typed);
 * a press while hands-free finishes; Esc cancels. In the native app the real
 * key goes through the Rust state machine, so this hook only watches its
 * events, and the Hold button sends plain start and stop.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { BubbleSnapshot, BubbleState, HistoryEntry } from '@/bridge/types';

/** flowship-core dictation.rs: TAP_MS and DOUBLE_TAP_WINDOW_MS. */
const TAP_MS = 500;
const DOUBLE_TAP_MS = 500;

type Phase = 'idle' | 'hold' | 'await' | 'latched-down' | 'latched';

const RECORDING: readonly BubbleState[] = ['listening', 'handsfree', 'command'];

export function isRecording(state: BubbleState): boolean {
  return RECORDING.includes(state);
}

export interface PracticeEvents {
  /** A dictation finished and its text was inserted (or copied). */
  onHistory?: (entry: HistoryEntry) => void;
  /** Hands-free latched (double-tap, or the key plus Space). */
  onHandsFree?: () => void;
  /** Esc or the bubble's cancel ended a dictation. Quiet ends after a tap do not count. */
  onCancelled?: () => void;
}

export interface Practice {
  /** What the speech bubble should show. Quiet ends after a tap read as hidden. */
  snapshot: BubbleSnapshot;
  getLevel: () => number;
  /** The talk key (or the Hold button) is held down right now. */
  keyDown: boolean;
  recording: boolean;
  processing: boolean;
  /** The last press was a quick tap, so nothing was recorded. */
  tapped: boolean;
  down: () => void;
  up: () => void;
  stop: () => void;
  cancel: () => void;
}

/**
 * @param enabled  Events are reported and the preview key is bound only while a
 *                 practice surface is on screen.
 */
export function usePractice(enabled: boolean, events: PracticeEvents): Practice {
  const native = bridge.native;
  const [snapshot, setSnapshot] = useState<BubbleSnapshot>({ state: 'hidden' });
  const [held, setHeld] = useState(false);
  const [tapped, setTapped] = useState(false);
  const level = useRef(0);
  const phase = useRef<Phase>('idle');
  /** This hook started the recording in flight (so leaving the step may cancel it). */
  const ours = useRef(false);
  /** Native only: the Hold button is down and owes the engine a stop. */
  const uiHold = useRef(false);
  const downAt = useRef(0);
  const timer = useRef<number | undefined>(undefined);
  const quietUntil = useRef(0);
  const lastRender = useRef(0);
  const lastState = useRef<BubbleState>('hidden');
  const eventsRef = useRef(events);
  eventsRef.current = events;
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;

  const clearTimer = () => {
    if (timer.current !== undefined) window.clearTimeout(timer.current);
    timer.current = undefined;
  };

  useEffect(() => {
    const offs = [
      bridge.on('bubble', (next) => {
        const previous = lastState.current;
        lastState.current = next.state;
        let shown = next;
        if (next.state === 'cancelled') {
          if (Date.now() < quietUntil.current) shown = { state: 'hidden' };
          else if (enabledRef.current && previous !== 'cancelled') eventsRef.current.onCancelled?.();
        }
        if (next.state === 'handsfree' && previous !== 'handsfree' && enabledRef.current) eventsRef.current.onHandsFree?.();
        if (next.state === 'hidden') quietUntil.current = 0;
        // The bubble finished on its own (its stop or cancel buttons, or native): forget any gesture in flight.
        if (!isRecording(next.state) && phase.current !== 'await') {
          phase.current = 'idle';
          ours.current = false;
          if (!uiHold.current) setHeld(false);
        }
        // While listening the engine streams the elapsed time and partial words about 30 times a
        // second; the bubble shows whole seconds, so a few renders a second are plenty.
        const now = performance.now();
        if (next.state === previous && isRecording(next.state) && now - lastRender.current < 250) return;
        lastRender.current = now;
        setSnapshot(shown);
      }),
      bridge.on('level', (value) => {
        level.current = value;
      }),
      bridge.on('history', (entry) => {
        if (enabledRef.current) eventsRef.current.onHistory?.(entry);
      }),
    ];
    void bridge.dictation.snapshot().then((s) => {
      lastState.current = s.state;
      setSnapshot(s);
    });
    return () => offs.forEach((off) => off());
  }, []);

  const down = useCallback(() => {
    setTapped(false);
    if (native) {
      if (uiHold.current || lastState.current === 'processing') return;
      uiHold.current = true;
      ours.current = true;
      setHeld(true);
      downAt.current = performance.now();
      void bridge.dictation.start();
      return;
    }
    switch (phase.current) {
      case 'idle':
        // No overlap: a new dictation waits until the last one is written down.
        if (lastState.current === 'processing') return;
        phase.current = 'hold';
        ours.current = true;
        downAt.current = performance.now();
        setHeld(true);
        void bridge.dictation.start();
        return;
      case 'await':
        clearTimer();
        phase.current = 'latched-down';
        setHeld(true);
        void bridge.dictation.start({ handsFree: true });
        return;
      case 'latched':
        phase.current = 'idle';
        setHeld(true);
        void bridge.dictation.stop();
        return;
      default:
        return;
    }
  }, [native]);

  const up = useCallback(() => {
    setHeld(false);
    if (native) {
      // Always pair the start with a stop, even if the bubble has not reported listening yet.
      if (!uiHold.current) return;
      uiHold.current = false;
      // Native taps are handled by the Rust state machine (a short press types nothing); say why.
      if (performance.now() - downAt.current < TAP_MS) setTapped(true);
      void bridge.dictation.stop();
      return;
    }
    if (phase.current === 'hold') {
      if (performance.now() - downAt.current < TAP_MS) {
        phase.current = 'await';
        clearTimer();
        timer.current = window.setTimeout(() => {
          timer.current = undefined;
          if (phase.current !== 'await') return;
          phase.current = 'idle';
          quietUntil.current = Date.now() + 2000;
          setTapped(true);
          void bridge.dictation.cancel();
        }, DOUBLE_TAP_MS);
      } else {
        phase.current = 'idle';
        void bridge.dictation.stop();
      }
    } else if (phase.current === 'latched-down') {
      phase.current = 'latched';
    }
  }, [native]);

  const stop = useCallback(() => {
    clearTimer();
    phase.current = 'idle';
    uiHold.current = false;
    setHeld(false);
    void bridge.dictation.stop();
  }, []);

  const cancel = useCallback(() => {
    if (phase.current === 'idle' && !isRecording(lastState.current)) return;
    clearTimer();
    phase.current = 'idle';
    uiHold.current = false;
    setHeld(false);
    void bridge.dictation.cancel();
  }, []);

  // Browser preview only: the backquote key stands in for fn, Esc cancels.
  useEffect(() => {
    if (!enabled || native) return;
    const isTrigger = (e: KeyboardEvent) => e.code === 'Backquote' || e.key === '`';
    const onDown = (e: KeyboardEvent) => {
      if (isTrigger(e) && !e.metaKey && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        if (!e.repeat) down();
      } else if (e.key === 'Escape' && (phase.current !== 'idle' || isRecording(lastState.current))) {
        e.preventDefault();
        cancel();
      }
    };
    const onUp = (e: KeyboardEvent) => {
      if (!isTrigger(e)) return;
      e.preventDefault();
      up();
    };
    // Leaving the window mid-hold would otherwise leave the microphone open.
    const onBlur = () => {
      if (phase.current === 'hold' || phase.current === 'latched-down') up();
    };
    window.addEventListener('keydown', onDown);
    window.addEventListener('keyup', onUp);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('keydown', onDown);
      window.removeEventListener('keyup', onUp);
      window.removeEventListener('blur', onBlur);
    };
  }, [enabled, native, down, up, cancel]);

  // Leaving the practice surfaces never leaves a recording of ours running.
  // A dictation the person started elsewhere with the real key is left alone.
  useEffect(() => {
    if (enabled) return;
    clearTimer();
    if (ours.current && (phase.current !== 'idle' || uiHold.current || isRecording(lastState.current))) {
      quietUntil.current = Date.now() + 2000;
      void bridge.dictation.cancel();
    }
    phase.current = 'idle';
    ours.current = false;
    uiHold.current = false;
    setHeld(false);
    setTapped(false);
  }, [enabled]);

  // Unmounting (closing onboarding) mid-recording cancels it too.
  useEffect(
    () => () => {
      clearTimer();
      if (ours.current && isRecording(lastState.current)) void bridge.dictation.cancel();
    },
    [],
  );

  const getLevel = useCallback(() => level.current, []);
  const recording = isRecording(snapshot.state);
  const keyDown = held || (native && (snapshot.state === 'listening' || snapshot.state === 'command'));

  return { snapshot, getLevel, keyDown, recording, processing: snapshot.state === 'processing', tapped, down, up, stop, cancel };
}
