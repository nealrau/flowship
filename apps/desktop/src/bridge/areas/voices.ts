/*
 * Settings for Flow's voices (docs/voices.md): how each voice is tuned.
 * Mirrors src-tauri/src/settings/voices.rs (camelCase JSON, same defaults and
 * limits). Which voice speaks stays in Settings.agentVoice; the commands stay
 * in bridge.voice (types.ts, tauri.ts).
 *
 * Every voice keeps its own tuning, so switching voices brings back how that
 * voice was set. A voice without a saved tuning uses the defaults.
 */

/** How one voice is set. */
export interface VoiceTuning {
  /** 0.8 to 1.6; 1 is the voice's natural pace. */
  pace: number;
  /** Semitones below or above the voice's own pitch, -3 to 3. */
  pitch: number;
  /** 0 is flat and calm, 1 lively and expressive; 0.5 is the voice as the model makes it. */
  expressiveness: number;
  /** A share of full volume, 0.1 to 1. */
  volume: number;
}

export interface VoiceSettings {
  /** Voice id to its tuning. */
  tuning: Record<string, VoiceTuning>;
  /** The one pace of earlier builds was given to every voice (settings/voices.rs). */
  paceCarried: boolean;
}

export const voiceDefaults: VoiceSettings = { tuning: {}, paceCarried: true };

export type TuningKey = keyof VoiceTuning;

/** The limits, default and slider step of each control. */
export const TUNING: Record<TuningKey, { min: number; max: number; default: number; step: number }> = {
  pace: { min: 0.8, max: 1.6, default: 1.2, step: 0.05 },
  pitch: { min: -3, max: 3, default: 0, step: 0.5 },
  expressiveness: { min: 0, max: 1, default: 0.5, step: 0.05 },
  volume: { min: 0.1, max: 1, default: 1, step: 0.05 },
};

export const TUNING_KEYS: readonly TuningKey[] = ['pace', 'pitch', 'expressiveness', 'volume'];

export const DEFAULT_TUNING: VoiceTuning = { pace: TUNING.pace.default, pitch: TUNING.pitch.default, expressiveness: TUNING.expressiveness.default, volume: TUNING.volume.default };

/** A value inside its control's limits, on a clean step (no 1.2000000000000002). */
export function keepTuning(key: TuningKey, value: number): number {
  const { min, max, default: fallback } = TUNING[key];
  if (!Number.isFinite(value)) return fallback;
  return Math.round(Math.min(max, Math.max(min, value)) * 100) / 100;
}

/** How a voice is set: its saved tuning over the defaults, every value inside its limits. */
export function tuningFor(voices: VoiceSettings | undefined, voiceId: string): VoiceTuning {
  const saved = voices?.tuning?.[voiceId];
  const tuning = { ...DEFAULT_TUNING, ...saved };
  return { pace: keepTuning('pace', tuning.pace), pitch: keepTuning('pitch', tuning.pitch), expressiveness: keepTuning('expressiveness', tuning.expressiveness), volume: keepTuning('volume', tuning.volume) };
}

/** `voices` with one voice's tuning replaced; the other voices keep theirs. */
export function withTuning(voices: VoiceSettings | undefined, voiceId: string, tuning: VoiceTuning): VoiceSettings {
  return { paceCarried: true, tuning: { ...voices?.tuning, [voiceId]: tuning } };
}

/** True when a control sits on its default. */
export function isDefault(key: TuningKey, value: number): boolean {
  return Math.abs(value - TUNING[key].default) < 1e-6;
}

/** How a control's value reads, on the slider and to a screen reader. */
export function tuningText(key: TuningKey, value: number): string {
  if (key === 'pace') return `${value.toFixed(2)}x`;
  if (key === 'pitch') {
    if (isDefault('pitch', value)) return 'Its own pitch';
    const steps = Math.abs(value);
    return `${steps} ${steps === 1 ? 'semitone' : 'semitones'} ${value < 0 ? 'lower' : 'higher'}`;
  }
  if (key === 'expressiveness') {
    if (isDefault('expressiveness', value)) return 'As the voice is';
    const percent = Math.round(Math.abs(value - 0.5) * 200);
    return value < 0.5 ? `${percent}% calmer` : `${percent}% livelier`;
  }
  return `${Math.round(value * 100)}%`;
}

/** What the browser preview's speech synthesis is asked for: its rate, pitch (0 to 2) and volume. */
export function browserDelivery(tuning: VoiceTuning): { rate: number; pitch: number; volume: number } {
  return { rate: tuning.pace, pitch: 2 ** (tuning.pitch / 12), volume: tuning.volume };
}
