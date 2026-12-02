/*
 * Web Audio player for FlowShip's sound recipes. No audio files: every sound
 * is synthesized from recipes.ts at play time. Sound only ever plays in
 * response to a user action (browsers require it, and calm design wants it).
 */
import { useCallback, useEffect, useState } from 'react';
import { ENVELOPE, SOUNDS, type SoundName } from './recipes';

let ctx: AudioContext | null = null;

function audio(): AudioContext | null {
  if (typeof window === 'undefined') return null;
  const Ctor = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctor) return null;
  ctx ??= new Ctor();
  if (ctx.state === 'suspended') void ctx.resume();
  return ctx;
}

/** Plays a sound now. `volume` scales the recipe's own gain (0..1). */
export function playSound(name: SoundName, volume = 1): void {
  const ac = audio();
  if (!ac) return;
  const recipe = SOUNDS[name];
  const out = ac.createGain();
  out.gain.value = Math.max(0, Math.min(1, volume));
  let tail: AudioNode = out;
  if ('lowpassHz' in recipe && recipe.lowpassHz) {
    const lp = ac.createBiquadFilter();
    lp.type = 'lowpass';
    lp.frequency.value = recipe.lowpassHz;
    lp.Q.value = 0.5;
    lp.connect(out);
    tail = lp;
  }
  out.connect(ac.destination);

  let t = ac.currentTime + 0.005;
  for (const note of recipe.notes) {
    const osc = ac.createOscillator();
    osc.type = recipe.wave;
    osc.frequency.setValueAtTime(note.hz, t);
    const env = ac.createGain();
    env.gain.setValueAtTime(0, t);
    const dur = note.ms / 1000;
    for (const step of ENVELOPE.attack) env.gain.setValueAtTime(recipe.gain * step.level, t + step.atMs / 1000);
    for (const step of ENVELOPE.release) env.gain.setValueAtTime(recipe.gain * step.level, t + Math.max(0.004, dur - step.beforeEndMs / 1000));
    osc.connect(env).connect(tail);
    osc.start(t);
    osc.stop(t + dur + 0.01);
    t += dur + ('gapMs' in note && note.gapMs ? note.gapMs / 1000 : 0);
  }
}

const KEY = 'flowship-sound';
const listeners = new Set<(on: boolean) => void>();

function readPref(fallback: boolean): boolean {
  try {
    const v = window.localStorage.getItem(KEY);
    return v === null ? fallback : v === 'on';
  } catch {
    return fallback;
  }
}

/**
 * A remembered on/off switch for interface sounds. The marketing site
 * defaults to off; the gallery defaults to on because it exists to audition.
 */
export function useSoundPreference(defaultOn: boolean) {
  const [on, setOn] = useState(defaultOn);
  useEffect(() => {
    setOn(readPref(defaultOn));
    const sync = (v: boolean) => setOn(v);
    listeners.add(sync);
    return () => {
      listeners.delete(sync);
    };
  }, [defaultOn]);
  const set = useCallback((next: boolean) => {
    try {
      window.localStorage.setItem(KEY, next ? 'on' : 'off');
    } catch {
      /* storage can be unavailable in private windows; the switch still works for this page */
    }
    listeners.forEach((l) => l(next));
    if (next) playSound('tick');
  }, []);
  const play = useCallback((name: SoundName, volume?: number) => {
    if (on) playSound(name, volume);
  }, [on]);
  return { on, set, play };
}

export { SOUNDS, type SoundName };
