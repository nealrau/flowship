// Each voice keeps its own tuning, every value stays inside its limits, and
// the words on the sliders say what a value does (docs/voices.md).
//   pnpm --filter @flowship/desktop exec vitest run voices
import { describe, expect, it } from 'vitest';
import { DEFAULT_TUNING, TUNING, TUNING_KEYS, browserDelivery, isDefault, keepTuning, tuningFor, tuningText, voiceDefaults, withTuning } from './voices';

describe("a voice's tuning", () => {
  it('starts from the same defaults as the app (settings/voices.rs)', () => {
    expect(DEFAULT_TUNING).toEqual({ pace: 1.2, pitch: 0, expressiveness: 0.5, volume: 1 });
    expect(voiceDefaults).toEqual({ tuning: {}, paceCarried: true });
    expect(TUNING_KEYS.map((key) => [key, TUNING[key].min, TUNING[key].max])).toEqual([
      ['pace', 0.8, 1.6],
      ['pitch', -3, 3],
      ['expressiveness', 0, 1],
      ['volume', 0.1, 1],
    ]);
    expect(tuningFor(undefined, 'phonon-hugh')).toEqual(DEFAULT_TUNING);
  });

  it('is kept per voice', () => {
    const zoey = { pace: 1.5, pitch: 2, expressiveness: 0.9, volume: 0.6 };
    const one = withTuning(voiceDefaults, 'phonon-zoey', zoey);
    const two = withTuning(one, 'phonon-hugh', { ...DEFAULT_TUNING, pitch: -1.5 });
    expect(tuningFor(two, 'phonon-zoey')).toEqual(zoey);
    expect(tuningFor(two, 'phonon-hugh').pitch).toBe(-1.5);
    expect(tuningFor(two, 'phonon-hadley')).toEqual(DEFAULT_TUNING);
    expect(voiceDefaults.tuning).toEqual({});
  });

  it('stays inside its limits, on clean steps', () => {
    expect(keepTuning('pace', 9)).toBe(1.6);
    expect(keepTuning('pitch', -40)).toBe(-3);
    expect(keepTuning('volume', 0)).toBe(0.1);
    expect(keepTuning('expressiveness', Number.NaN)).toBe(0.5);
    expect(keepTuning('pace', 0.8 + 0.05 * 8)).toBe(1.2);
    // A saved tuning with a value missing or out of range still reads whole.
    const saved = { tuning: { 'phonon-zoey': { pace: 3, pitch: 1 } as never }, paceCarried: true };
    expect(tuningFor(saved, 'phonon-zoey')).toEqual({ pace: 1.6, pitch: 1, expressiveness: 0.5, volume: 1 });
  });

  it('reads in plain words', () => {
    expect(tuningText('pace', 1.2)).toBe('1.20x');
    expect(tuningText('pitch', 0)).toBe('Its own pitch');
    expect(tuningText('pitch', 1)).toBe('1 semitone higher');
    expect(tuningText('pitch', -2.5)).toBe('2.5 semitones lower');
    expect(tuningText('expressiveness', 0.5)).toBe('As the voice is');
    expect(tuningText('expressiveness', 0)).toBe('100% calmer');
    expect(tuningText('expressiveness', 0.8)).toBe('60% livelier');
    expect(tuningText('volume', 0.35)).toBe('35%');
    expect(TUNING_KEYS.every((key) => isDefault(key, DEFAULT_TUNING[key]))).toBe(true);
    expect(isDefault('pitch', 0.5)).toBe(false);
  });

  it('reaches the browser preview as rate, pitch and volume', () => {
    expect(browserDelivery(DEFAULT_TUNING)).toEqual({ rate: 1.2, pitch: 1, volume: 1 });
    const low = browserDelivery({ pace: 0.8, pitch: -3, expressiveness: 0.5, volume: 0.4 });
    expect(low.rate).toBe(0.8);
    expect(low.pitch).toBeCloseTo(0.8409, 4);
    expect(low.volume).toBe(0.4);
  });
});
