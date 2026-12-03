/*
 * FlowSays: Flow's voice at the top of every step. The drop-shaped VoiceOrb
 * sits beside the heading, and Flow's line appears in stepped chunks, a word
 * or two per tick, with a beat after punctuation, so it reads like speech.
 * The orb speaks while the words appear, listens while the practice
 * microphone is open, and thinks while Flow plans. With reduced motion the
 * words are there at once and the orb holds still.
 *
 * Screen readers get the whole line at once from a visually hidden copy; the
 * revealing copy is hidden from them, so nothing is read half-finished.
 */
import { Children, useEffect, useMemo, useState, type ReactElement, type ReactNode } from 'react';
import { VoiceOrb, type VoiceOrbState } from '@ui/components/orb/voice-orb';
import { cn } from '@ui/components/cn';
import { useOnboarding } from './context';
import { FLOW } from './steps';

export type SpeechPart = string | ReactElement;

/** One update every 90 ms: each tick shows whatever words are due, so they land in chunks. */
const TICK_MS = 90;
const WORD_MS = 45;
const BEAT_MS = 200;

/** Lines already spoken in this session appear at once when a step is revisited. */
const spoken = new Set<string>();

export interface Unit {
  node: ReactNode;
  at: number;
}

export function toUnits(parts: readonly SpeechPart[]): Unit[] {
  const units: Unit[] = [];
  let t = 0;
  for (const part of parts) {
    if (typeof part === 'string') {
      for (const word of part.match(/\s*\S+\s*/g) ?? []) {
        units.push({ node: word, at: t });
        t += WORD_MS + (/[.,;:?!]\s*$/.test(word) ? BEAT_MS : 0);
      }
    } else {
      // Keycaps and other inline elements appear whole, as one chunk.
      units.push({ node: part, at: t });
      t += WORD_MS;
    }
  }
  return units;
}

export function textKey(parts: readonly SpeechPart[]): string {
  return parts.map((p) => (typeof p === 'string' ? p : `[${String(p.key ?? '')}]`)).join('');
}

/** How many units are showing: all at once when reduced or already spoken, else stepping up. */
export function useReveal(units: readonly Unit[], key: string, instant: boolean): number {
  const total = units.length;
  const start = instant || spoken.has(key) ? total : 0;
  const [state, setState] = useState({ key, shown: start });
  // A new line resets during render, so the old line never flashes in full.
  if (state.key !== key) setState({ key, shown: start });
  const shown = state.key === key ? state.shown : start;

  useEffect(() => {
    if (instant || spoken.has(key)) {
      setState({ key, shown: total });
      return;
    }
    const began = performance.now();
    const id = window.setInterval(() => {
      const elapsed = performance.now() - began;
      let n = 0;
      while (n < total && (units[n]?.at ?? 0) <= elapsed) n++;
      setState({ key, shown: n });
      if (n >= total) {
        spoken.add(key);
        window.clearInterval(id);
      }
    }, TICK_MS);
    return () => window.clearInterval(id);
    // `units` is derived from `key`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, instant, total]);

  return shown;
}

export interface FlowSaysProps {
  /** Unique per step, so each step's line is spoken once. */
  id: string;
  title: string;
  /** The heading's quiet second clause, in muted ink instead of a smaller label. */
  muted?: string;
  say: readonly SpeechPart[];
  /** A larger orb for the first hello. */
  large?: boolean;
  /** Extra content under the line (rare). */
  children?: ReactNode;
}

export function FlowSays({ id, title, muted, say, large = false, children }: FlowSaysProps) {
  const { reduced, practice, memory, headingRef } = useOnboarding();
  const key = `${id}:${textKey(say)}`;
  const units = useMemo(() => toUnits(say), [key]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = useReveal(units, key, reduced);
  const speaking = shown < units.length;

  const thinking = practice.processing || memory.agent.planning || memory.agent.running || memory.code.shaping;
  let orb: VoiceOrbState = 'idle';
  if (practice.recording) orb = 'listen';
  else if (thinking) orb = reduced ? 'idle' : 'think';
  else if (speaking && !reduced) orb = 'speak';

  return (
    <div className="flex items-start gap-4 sm:gap-5">
      <VoiceOrb
        shape="drop"
        state={orb}
        getLevel={orb === 'listen' ? practice.getLevel : undefined}
        grid={24}
        scale={large ? 3 : 2}
        label={orb === 'listen' ? `${FLOW} is listening` : orb === 'think' ? `${FLOW} is working` : FLOW}
        // Centred on the heading's first 40 px line; the large orb hangs from its top instead.
        className={large ? undefined : '-mt-1'}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-disp-2 text-ink outline-none">
          {title}
          {muted && (
            <>
              {' '}
              <span className="text-ink-muted">{muted}</span>
            </>
          )}
        </h1>
        <p className="max-w-[58ch] text-[15px] leading-6 text-ink-muted">
          <span aria-hidden>
            {units.map((unit, i) => (
              <span key={i} className={cn(i >= shown && 'invisible')}>
                {unit.node}
              </span>
            ))}
          </span>
          <span className="sr-only">{Children.toArray(say)}</span>
        </p>
        {children}
      </div>
    </div>
  );
}
