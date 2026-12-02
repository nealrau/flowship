/*
 * Extra gallery sections. Each restyled component adds one function component
 * here (rendering a <Section> from ./gallery) and registers it in EXTRA_SECTIONS.
 */
import type { ComponentType } from 'react';
import { SOUNDS, playSound, useSoundPreference, type SoundName } from '@ui/sound/sfx';
import { Section, Specimen } from './gallery-kit';

function SoundSection() {
  const sound = useSoundPreference(true);
  return (
    <Section
      id="sound"
      title="Sound"
      note="Original chiptune blips, synthesized from one recipe file for the app, this gallery, and the site. Quiet, short, stepped volume. Click to hear each one."
    >
      <Specimen label={sound.on ? 'interface sounds on' : 'interface sounds off'}>
        <button type="button" onClick={() => sound.set(!sound.on)} className="px-frame font-pixel text-px-1 px-3 py-1 text-ink" aria-pressed={sound.on}>
          {sound.on ? 'sound: on' : 'sound: off'}
        </button>
      </Specimen>
      {(Object.keys(SOUNDS) as SoundName[]).map((name) => (
        <Specimen key={name} label={SOUNDS[name].when}>
          <button
            type="button"
            onClick={() => playSound(name)}
            className="px-frame font-pixel text-px-1 w-24 px-3 py-2 text-left text-ink hover:[--frame-fill:var(--paper-sunken)] active:translate-y-px"
          >
            {name}
          </button>
        </Specimen>
      ))}
    </Section>
  );
}

export const EXTRA_SECTIONS: ComponentType[] = [SoundSection];
