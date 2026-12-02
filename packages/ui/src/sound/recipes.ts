/*
 * FlowShip sound recipes: original, synthesized, chiptune-style blips that are
 * warm and quiet. One source of truth for the web (Web Audio, sfx.ts) and the
 * Swift engine (apps/desktop/engine, which renders the same recipes natively).
 * Documented in docs/design/sound.md.
 *
 * Pixel rules for sound: notes snap to the equal-tempered scale, volume moves
 * in steps (no smooth ramps), square waves pass a lowpass so they never bite.
 */

export type Wave = 'square' | 'triangle';

export interface Note {
  /** Frequency in Hz (always a real musical note). */
  hz: number;
  /** Duration in milliseconds. */
  ms: number;
  /** Silence after the note, in milliseconds. */
  gapMs?: number;
}

export interface Recipe {
  wave: Wave;
  /** Peak gain, 0..1. Kept low: FlowShip should never startle. */
  gain: number;
  /** Lowpass cutoff in Hz, applied to square waves to warm them. */
  lowpassHz?: number;
  notes: Note[];
  /** When the sound plays, for the gallery and docs. */
  when: string;
}

/** Note frequencies (A4 = 440 Hz). */
export const NOTE = {
  F3: 174.61, A3: 220.0, E5: 659.25, D5: 587.33, G5: 783.99, A5: 880.0, C6: 1046.5, E6: 1318.51, G6: 1567.98,
} as const;

export const SOUNDS = {
  start: { wave: 'square', gain: 0.07, lowpassHz: 2600, notes: [{ hz: NOTE.G5, ms: 45 }, { hz: NOTE.C6, ms: 75 }], when: 'The microphone is live and recording has started.' },
  stop: { wave: 'square', gain: 0.07, lowpassHz: 2600, notes: [{ hz: NOTE.C6, ms: 45 }, { hz: NOTE.G5, ms: 70 }], when: 'Recording stopped; FlowShip is writing it down.' },
  lock: { wave: 'triangle', gain: 0.08, notes: [{ hz: NOTE.C6, ms: 35 }, { hz: NOTE.E6, ms: 35 }, { hz: NOTE.G6, ms: 60 }], when: 'Hands-free is latched on.' },
  cancel: { wave: 'triangle', gain: 0.1, notes: [{ hz: NOTE.E5, ms: 25, gapMs: 45 }, { hz: NOTE.E5, ms: 25 }], when: 'Dictation cancelled with Esc.' },
  error: { wave: 'triangle', gain: 0.16, notes: [{ hz: NOTE.A3, ms: 90 }, { hz: NOTE.F3, ms: 120 }], when: 'Something went wrong (no microphone, nothing heard).' },
  done: { wave: 'square', gain: 0.035, lowpassHz: 3200, notes: [{ hz: NOTE.E6, ms: 30 }], when: 'Text was inserted at the cursor.' },
  tick: { wave: 'triangle', gain: 0.06, notes: [{ hz: NOTE.A5, ms: 18 }], when: 'A small selection in the interface (site and gallery only).' },
  open: { wave: 'triangle', gain: 0.06, notes: [{ hz: NOTE.D5, ms: 30 }, { hz: NOTE.A5, ms: 40 }], when: 'A panel or mode opens (site and gallery only).' },
} satisfies Record<string, Recipe>;

export type SoundName = keyof typeof SOUNDS;

/** Stepped envelope: attack in 2 steps over 4 ms, release in 4 steps over 24 ms. */
export const ENVELOPE = {
  attack: [
    { atMs: 0, level: 0.6 },
    { atMs: 2, level: 1 },
  ],
  release: [
    { beforeEndMs: 24, level: 0.6 },
    { beforeEndMs: 16, level: 0.3 },
    { beforeEndMs: 8, level: 0.1 },
    { beforeEndMs: 0, level: 0 },
  ],
} as const;
