/*
 * Interface sounds for the site. Off by default and remembered (the shared
 * flowship-sound preference). Sounds only ever play from a click or key
 * handler, never on load or on a timer the visitor did not start.
 */
import { createContext, useContext, type ReactNode } from 'react';
import { useSoundPreference, type SoundName } from '@ui/sound/sfx';

interface SoundApi {
  on: boolean;
  set: (next: boolean) => void;
  play: (name: SoundName, volume?: number) => void;
}

const SoundContext = createContext<SoundApi>({ on: false, set: () => {}, play: () => {} });

export function SoundProvider({ children }: { children: ReactNode }) {
  const sound = useSoundPreference(false);
  return <SoundContext.Provider value={sound}>{children}</SoundContext.Provider>;
}

export function useSound(): SoundApi {
  return useContext(SoundContext);
}
