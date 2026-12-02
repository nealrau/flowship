/*
 * Browser playground for Scribe: hold the button (or the backquote key, standing
 * in for fn) to run the mock dictation flow and watch the bubble.
 */
import { useEffect, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { BubbleSnapshot, HistoryEntry } from '@/bridge/types';
import { SpeechBubble } from '@/components/speech-bubble';
import { navigate } from '@/lib/router';
import { useSoundPreference, type SoundName } from '@ui/sound/sfx';

export function Playground() {
  const [snapshot, setSnapshot] = useState<BubbleSnapshot>({ state: 'hidden' });
  const [last, setLast] = useState<HistoryEntry | null>(null);
  const level = useRef(0);
  const held = useRef(false);

  const sound = useSoundPreference(true);
  const soundRef = useRef(sound);
  soundRef.current = sound;

  useEffect(() => {
    // In the real app the Swift engine plays these; the browser preview uses the same recipes.
    const cue: Partial<Record<BubbleSnapshot['state'], SoundName>> = {
      listening: 'start', handsfree: 'lock', command: 'start', processing: 'stop', inserted: 'done', cancelled: 'cancel', error: 'error',
    };
    let lastState: BubbleSnapshot['state'] = 'hidden';
    const offs = [
      bridge.on('bubble', (s) => {
        const name = cue[s.state];
        if (name && s.state !== lastState) soundRef.current.play(name);
        lastState = s.state;
        setSnapshot(s);
      }),
      bridge.on('level', (l) => {
        level.current = l;
      }),
      bridge.on('history', setLast),
    ];
    const down = (e: KeyboardEvent) => {
      if (e.key === '`' && !e.repeat && !held.current) {
        held.current = true;
        void bridge.dictation.start();
      }
      if (e.key === 'Escape') void bridge.dictation.cancel();
    };
    const up = (e: KeyboardEvent) => {
      if (e.key === '`' && held.current) {
        held.current = false;
        void bridge.dictation.stop();
      }
    };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    return () => {
      offs.forEach((off) => off());
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
    };
  }, []);

  return (
    <main className="mx-auto flex min-h-screen max-w-3xl flex-col gap-8 px-8 pt-16">
      <h1 className="font-display text-disp-3 text-ink">FlowShip</h1>
      <p className="max-w-xl text-[15px] leading-6 text-ink-muted">
        Browser preview with a simulated microphone. Hold the button, or hold the backquote key as a stand-in for fn, then let go. Esc cancels.
      </p>
      <div className="flex items-center gap-4">
        <button
          type="button"
          className="px-frame font-pixel text-px-1 px-4 py-2 text-ink active:[--frame-fill:var(--paper-sunken)]"
          onPointerDown={() => void bridge.dictation.start()}
          onPointerUp={() => void bridge.dictation.stop()}
        >
          Hold to talk
        </button>
        <button type="button" className="px-frame font-pixel text-px-1 px-4 py-2 text-ink" onClick={() => void bridge.dictation.start({ handsFree: true })}>
          Hands-free
        </button>
        <button type="button" className="px-frame font-pixel text-px-1 px-4 py-2 text-ink" aria-pressed={sound.on} onClick={() => sound.set(!sound.on)}>
          {sound.on ? 'sound: on' : 'sound: off'}
        </button>
        <button type="button" className="font-pixel text-px-1 text-ink underline underline-offset-4" onClick={() => navigate('/gallery')}>
          Open gallery
        </button>
      </div>
      {last && (
        <div className="px-frame flex flex-col gap-2 p-4">
          <span className="font-pixel text-px-1 text-ink-faint">heard</span>
          <p className="text-[15px] leading-6 text-ink-muted">{last.raw}</p>
          <span className="font-pixel text-px-1 text-ink-faint">inserted</span>
          <p className="text-[15px] leading-6 text-ink">{last.text}</p>
          <span className="font-pixel text-px-1 text-ink-faint">edits: {last.edits.join(', ')}</span>
        </div>
      )}
      <div className="pointer-events-none fixed inset-x-0 bottom-6 flex justify-center">
        <div className="pointer-events-auto">
          <SpeechBubble
            snapshot={snapshot}
            getLevel={() => level.current}
            onStop={() => void bridge.dictation.stop()}
            onCancel={() => void bridge.dictation.cancel()}
          />
        </div>
      </div>
    </main>
  );
}
