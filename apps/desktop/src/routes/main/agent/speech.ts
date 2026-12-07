/*
 * Flow's spoken replies (decisions D68, D70): the latest 'speech' event, kept
 * outside React so the plan card and the overlay caption follow the same word,
 * and the voice settings, read from and written to bridge.settings.
 */
import { useCallback, useContext, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import { voiceDefaults } from '@/bridge/areas/voices';
import type { Settings, SpeechState } from '@/bridge/types';
import { MainContext } from '../context';
import { createStore, useStore } from './store';

export const speechStore = createStore<SpeechState | null>(null);

const unlisten = bridge.on('speech', (state) => speechStore.set({ ...state }));
import.meta.hot?.dispose(unlisten);

export const useSpeech = () => useStore(speechStore);

/** Stops Flow talking at once (Esc, Stop, or when you start talking). */
export function stopSpeaking(): void {
  if (speechStore.get()?.state === 'speaking') bridge.voice.stop().catch(() => {});
}

/** The highlighted word inside a spoken text, as plain spans (no live region, so screen readers are not flooded). */
export function splitAtRange(text: string, range: [number, number] | undefined): [string, string, string] | null {
  if (!range) return null;
  const [a, b] = range;
  if (a < 0 || b > text.length || a >= b) return null;
  return [text.slice(0, a), text.slice(a, b), text.slice(b)];
}

type VoiceSettings = Pick<Settings, 'speakReplies' | 'agentVoice' | 'voices'>;

const FALLBACK: VoiceSettings = { speakReplies: true, agentVoice: 'phonon-hadley', voices: voiceDefaults };

const pick = (s: Partial<Settings> | null | undefined): VoiceSettings => ({
  speakReplies: s?.speakReplies ?? FALLBACK.speakReplies,
  agentVoice: s?.agentVoice ?? FALLBACK.agentVoice,
  voices: s?.voices ?? FALLBACK.voices,
});

/**
 * speakReplies, agentVoice and each voice's tuning. Inside the main window the shared settings copy is the source;
 * elsewhere the bridge. A patch with `voices` carries one voice's tuning (withTuning), which the app merges into the others.
 */
export function useVoiceSettings(): [VoiceSettings, (patch: Partial<VoiceSettings>) => void, boolean] {
  const main = useContext(MainContext);
  const [own, setOwn] = useState<VoiceSettings | null>(null);
  useEffect(() => {
    if (main) return;
    let live = true;
    bridge.settings
      .get()
      .then((s) => live && setOwn(pick(s)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [main]);
  const save = useCallback(
    (patch: Partial<VoiceSettings>) => {
      if (main) void main.updateSettings(patch);
      else {
        setOwn((o) => ({ ...(o ?? FALLBACK), ...patch }));
        void bridge.settings.set(patch);
      }
    },
    [main],
  );
  const value = main ? pick(main.settings) : (own ?? FALLBACK);
  return [value, save, main ? Boolean(main.settings) : Boolean(own)];
}
