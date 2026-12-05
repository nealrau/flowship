/*
 * /gallery: every component in every state, in the browser, with no native build.
 * New components register a section in GALLERY_SECTIONS (gallery-sections.tsx).
 */
import { useMemo, useState } from 'react';
import { VoiceOrb, type VoiceOrbShape, type VoiceOrbState } from '@ui/components/orb/voice-orb';
import { StatusOrb, type StatusOrbVariant } from '@ui/components/orb/status-orb';
import { DotFlow, DotLoader, DOT_FRAMES } from '@ui/components/dot-flow';
import { Waveform } from '@ui/components/waveform';
import { createSimulatedLevel } from '@ui/lib/simulated-level';
import { SpeechBubble, BUBBLE_STATES } from '@/components/speech-bubble';
import { EXTRA_SECTIONS } from './gallery-sections';
import { PopupMotionSection } from './gallery-popup';
import { LiveTranscriptSection } from './gallery-transcript';

import { Section, Specimen } from './gallery-kit';
import { MODELS as NAMES } from '@/lib/model-names';

const SWATCHES: { token: string; job: string }[] = [
  { token: 'paper', job: 'page' },
  { token: 'paper-raised', job: 'cards, bubble' },
  { token: 'paper-sunken', job: 'wells, terminal' },
  { token: 'ink', job: 'text, borders' },
  { token: 'ink-muted', job: 'secondary text' },
  { token: 'ink-faint', job: 'meta, placeholders' },
  { token: 'rule', job: 'hairlines' },
  { token: 'live', job: 'mic is live, only' },
  { token: 'mark', job: 'warnings, errors' },
  { token: 'sepia', job: 'Scribe' },
  { token: 'moss', job: 'Agent' },
  { token: 'slate', job: 'Code' },
];

const SHAPES: VoiceOrbShape[] = ['drop', 'star', 'cursor'];
const ORB_STATES: VoiceOrbState[] = ['idle', 'listen', 'think', 'speak', 'error'];
const STATUS: StatusOrbVariant[] = ['pulse', 'orbit', 'sweep', 'globe', 'spark'];

function ThemeSwitch() {
  const [theme, setTheme] = useState<'system' | 'light' | 'dark'>('system');
  const apply = (t: typeof theme) => {
    setTheme(t);
    if (t === 'system') document.documentElement.removeAttribute('data-theme');
    else document.documentElement.setAttribute('data-theme', t);
  };
  return (
    <div className="flex gap-2" role="radiogroup" aria-label="Theme">
      {(['system', 'light', 'dark'] as const).map((t) => (
        <button
          key={t}
          type="button"
          role="radio"
          aria-checked={theme === t}
          onClick={() => apply(t)}
          className={`px-frame font-pixel text-px-1 px-3 py-1 ${theme === t ? '[--frame-fill:var(--ink)] text-paper' : 'text-ink'}`}
        >
          {t}
        </button>
      ))}
    </div>
  );
}

export function Gallery() {
  const voice = useMemo(() => createSimulatedLevel({ seed: 3 }), []);
  const voice2 = useMemo(() => createSimulatedLevel({ seed: 9, loudness: 0.9 }), []);
  const peaks = useMemo(() => Array.from({ length: 64 }, (_, i) => 0.2 + 0.8 * Math.abs(Math.sin(i * 0.7) * Math.cos(i * 0.23))), []);

  return (
    <main className="mx-auto flex max-w-6xl flex-col px-8 pb-24 pt-10">
      <header className="flex flex-wrap items-end justify-between gap-6 pb-6">
        <div>
          <h1 className="font-display text-disp-3 text-ink">Gallery</h1>
          <p className="mt-2 text-[15px] leading-6 text-ink-muted">Every FlowShip component in every state. Light and dark follow the switch.</p>
        </div>
        <ThemeSwitch />
      </header>

      <Section id="color" title="Color" note="Paper and ink do the work. Vermilion means the microphone is live and appears nowhere else.">
        {SWATCHES.map((s) => (
          <Specimen key={s.token} label={`${s.token}: ${s.job}`}>
            <span className="px-frame block size-16" style={{ ['--frame-fill' as string]: `var(--${s.token})` }} />
          </Specimen>
        ))}
      </Section>

      <Section id="type" title="Type" note="Inkstep Display and Inkstep Mono, drawn on a grid. Shown only at integer multiples of their grids.">
        <div className="flex flex-col gap-3">
          <span className="font-display text-disp-4 text-ink">Talk, it types.</span>
          <span className="font-display text-disp-3 text-ink">Talk, it types.</span>
          <span className="font-display text-disp-2 text-ink">Talk, it types. Scribe, Agent, Code.</span>
          <span className="font-display text-disp-1 text-ink">The quick brown fox jumps over the lazy dog. 0123456789</span>
          <span className="font-pixel text-px-2 text-ink">Hold fn to talk {'→'} release to insert</span>
          <span className="font-pixel text-px-1 text-ink">The quick brown fox jumps over the lazy dog. 0O 1lI {'⌘'} {'⌥'} {'⎋'}</span>
          <span className="font-pixel text-px-1 text-ink">{'┌──────┐'} box drawing {'│'} {'└──────┘'}</span>
        </div>
      </Section>

      <Section id="voice-orb" title="Voice orb" note="Adapted from Bloop Orb (adrielzimbril). Shape and motion tell the modes apart: Scribe drop, Agent star, Code cursor. Listening uses the live level.">
        {SHAPES.map((shape) =>
          ORB_STATES.map((state) => (
            <Specimen key={`${shape}-${state}`} label={`${shape} / ${state}`}>
              <VoiceOrb shape={shape} state={state} getLevel={state === 'listen' ? voice.getLevel : undefined} grid={24} scale={3} />
            </Specimen>
          )),
        )}
      </Section>

      <Section id="status-orb" title="Status orb" note="Adapted from Orb (halaska-studio). Square cells, stepped motion.">
        {STATUS.map((v) => (
          <Specimen key={v} label={v}>
            <span className="text-ink-muted">
              <StatusOrb variant={v} size={48} />
            </span>
          </Specimen>
        ))}
        {STATUS.map((v) => (
          <Specimen key={`pill-${v}`} label={`${v} pill`}>
            <StatusOrb variant={v} pill />
          </Specimen>
        ))}
      </Section>

      <Section id="dots" title="Dot matrix" note="Adapted from Dot Flow (paceui). One frame set per pipeline stage.">
        {(Object.keys(DOT_FRAMES) as (keyof typeof DOT_FRAMES)[]).map((k) => (
          <Specimen key={k} label={k}>
            <span className="text-ink">
              <DotLoader frames={DOT_FRAMES[k]} duration={130} />
            </span>
          </Specimen>
        ))}
        <Specimen label="flow">
          <DotFlow
            items={[
              { title: 'Listening', frames: DOT_FRAMES.transcribing, repeatCount: 2 },
              { title: 'Cleaning up', frames: DOT_FRAMES.polishing, repeatCount: 2 },
              { title: 'Inserting', frames: DOT_FRAMES.inserting, repeatCount: 2 },
            ]}
          />
        </Specimen>
      </Section>

      <Section id="waveform" title="Waveform" note="Adapted from Waveform (chatcn via aadixc0de). Bars move one whole step per sample.">
        <Specimen label="live, mic">
          <Waveform level={voice.getLevel} className="h-8 w-48 text-live" />
        </Specimen>
        <Specimen label="live, agent voice">
          <Waveform level={voice2.getLevel} className="h-8 w-48 text-ink" />
        </Specimen>
        <Specimen label="resting">
          <Waveform active={false} className="h-8 w-48 text-ink" />
        </Specimen>
        <Specimen label="recording, 40% played">
          <Waveform peaks={peaks} progress={0.4} className="h-8 w-48 text-ink" />
        </Specimen>
      </Section>

      <Section id="bubble" title="Speech bubble" note="Bottom centre while you talk. Never takes focus. Every state below.">
        {BUBBLE_STATES.map((state) => (
          <Specimen key={state} label={state}>
            <SpeechBubble
              snapshot={{
                state,
                elapsedMs: 7300,
                partial: 'can we move the sync to four',
                message: state === 'copied' ? 'Hey Ashlee, can we move the sync to 4 and bring the Q4 numbers?' : state === 'error' ? 'Microphone is busy in another app.' : undefined,
              }}
              getLevel={voice.getLevel}
            />
          </Specimen>
        ))}
        <Specimen label="error with its fix">
          <SpeechBubble
            snapshot={{
              state: 'error',
              message: `${NAMES.sounder.name} is not downloaded yet.`,
              action: { kind: 'download', label: 'Download', modelId: 'parakeet-tdt-0.6b-v2' },
            }}
          />
        </Specimen>
      </Section>

      <PopupMotionSection />

      <LiveTranscriptSection />

      {EXTRA_SECTIONS.map((S, i) => (
        <S key={i} />
      ))}
    </main>
  );
}
