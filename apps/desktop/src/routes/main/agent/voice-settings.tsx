/*
 * Settings > Agent > Voice (decisions D68, D70): spoken replies on or off, the
 * five voices and the Mac voice as one choice with a Preview each, the shared
 * voice model download (the caller passes Settings' own model row), and the
 * speaking pace.
 */
import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { bridge } from '@/bridge';
import type { VoiceInfo } from '@/bridge/types';
import { APPLE_VOICE, PHONON_VOICES } from '@/lib/voices';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';
import { Slider } from '@ui/components/slider';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { useVoiceSettings } from './speech';

/** The voices with their readiness, refreshed whenever a model download moves. */
function useVoices(): VoiceInfo[] {
  const fallback = [...PHONON_VOICES.map((v) => ({ ...v, ready: false })), { ...APPLE_VOICE, ready: true }];
  const [voices, setVoices] = useState<VoiceInfo[]>(fallback);
  const refresh = useCallback(() => {
    bridge.voice
      .list()
      .then((list) => setVoices(list.map((v) => ({ ...v }))))
      .catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    return bridge.on('model-progress', (p) => {
      if (p.status !== 'downloading') refresh();
    });
  }, [refresh]);
  return voices;
}

function localeText(voice: VoiceInfo): string {
  if (voice.locale === 'system') return 'System language';
  if (voice.locale === 'en-US') return 'American English';
  if (voice.locale === 'en-GB') return 'British English';
  return voice.locale;
}

export function VoiceSettings({ modelRow }: { modelRow: ReactNode }) {
  const [voice, setVoice, ready] = useVoiceSettings();
  const voices = useVoices();
  const headingId = useId();
  const listId = useId();
  const paceId = useId();
  const radios = useRef(new Map<string, HTMLButtonElement>());
  const [pace, setPace] = useState(voice.voicePace);
  useEffect(() => setPace(voice.voicePace), [voice.voicePace]);

  const chosen = voices.find((v) => v.id === voice.agentVoice);
  const usingMacVoice = !chosen || !chosen.ready;

  const onListKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    if (!(event.target instanceof HTMLElement) || event.target.getAttribute('role') !== 'radio') return;
    event.preventDefault();
    const index = Math.max(0, voices.findIndex((v) => v.id === voice.agentVoice));
    const last = voices.length - 1;
    const next =
      event.key === 'Home' ? 0 : event.key === 'End' ? last : event.key === 'ArrowDown' || event.key === 'ArrowRight' ? (index + 1) % voices.length : (index - 1 + voices.length) % voices.length;
    const pick = voices[next];
    if (!pick) return;
    setVoice({ agentVoice: pick.id });
    radios.current.get(pick.id)?.focus();
  };

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-4">
      <h3 id={headingId} className="font-pixel text-px-1 text-ink">
        Voice
      </h3>
      <Switch
        checked={voice.speakReplies}
        disabled={!ready}
        onCheckedChange={(speakReplies) => {
          setVoice({ speakReplies });
          if (!speakReplies) void bridge.voice.stop();
        }}
        label="Spoken replies"
        description={`${FLOW} says its replies out loud on this Mac. They are always on screen as text too, and Esc stops the voice.`}
      />

      <div className="flex flex-col gap-2">
        <span id={listId} className="font-pixel text-px-1 text-ink">
          {FLOW}&apos;s voice
        </span>
        <div role="radiogroup" aria-labelledby={listId} onKeyDown={onListKey} className="flex flex-col gap-1.5">
          {voices.map((v) => {
            const selected = v.id === voice.agentVoice;
            return (
              <div key={v.id} className="flex items-center gap-2">
                <button
                  ref={(node) => {
                    if (node) radios.current.set(v.id, node);
                    else radios.current.delete(v.id);
                  }}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  tabIndex={selected || (!chosen && v.id === voices[0]?.id) ? 0 : -1}
                  disabled={!ready}
                  onClick={() => setVoice({ agentVoice: v.id })}
                  className="group/voice relative isolate flex min-w-0 flex-1 cursor-pointer items-start gap-3 px-3 py-2 text-left"
                >
                  <FrameLayer
                    className={cn(
                      selected ? '[--frame-fill:var(--paper-sunken)]' : '[--frame-color:var(--rule)] [--frame-fill:var(--paper)] group-hover/voice:[--frame-fill:var(--paper-sunken)]',
                    )}
                  />
                  <span aria-hidden className="relative isolate mt-0.5 grid size-4 shrink-0 place-items-center">
                    <FrameLayer className="[--frame-fill:var(--paper)]" />
                    {selected && <span className="block size-2 bg-ink" />}
                  </span>
                  <span className="flex min-w-0 flex-col gap-0.5">
                    <span className="flex flex-wrap items-baseline gap-x-2">
                      <span className="font-pixel text-px-1 text-ink">{v.name}</span>
                      <span className="text-[13px] leading-5 text-ink-muted">{localeText(v)}</span>
                    </span>
                    <span className="text-[13px] leading-5 text-ink-muted">{v.description}</span>
                    <span className="flex items-center gap-1.5 text-[13px] leading-5 text-ink">
                      <PixelIcon name={v.ready ? 'check' : 'download'} className="shrink-0" />
                      {v.engine === 'apple' ? 'Ready now' : v.ready ? 'Ready' : 'After the voice download'}
                    </span>
                  </span>
                </button>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<PixelIcon name="play" />}
                  aria-label={`Preview ${v.name}`}
                  onClick={() => void bridge.voice.preview(v.id)}
                >
                  Preview
                </Button>
              </div>
            );
          })}
        </div>
        <p className="flex items-start gap-2 text-[13px] leading-5 text-ink-muted">
          <PixelIcon name="info" className="mt-[2px] shrink-0" />
          <span>
            Until the voices are downloaded, {FLOW} uses the Mac voice.
            {usingMacVoice && chosen && chosen.engine === 'phonon' ? ` ${chosen.name} takes over once the download is done.` : ''}
          </span>
        </p>
      </div>

      {modelRow}

      <div className="flex flex-col gap-2">
        <span id={paceId} className="font-pixel text-px-1 text-ink">
          Pace
        </span>
        <div className="flex items-center gap-3">
          <span className="text-[13px] leading-5 text-ink-muted">Slower</span>
          <Slider
            aria-labelledby={paceId}
            min={0.8}
            max={1.2}
            step={0.05}
            value={pace}
            disabled={!ready}
            formatValue={(v) => `${v.toFixed(2)}x`}
            onValueChange={setPace}
            onValueCommit={(voicePace) => setVoice({ voicePace: Math.round(voicePace * 100) / 100 })}
            className="max-w-64 flex-1"
          />
          <span className="text-[13px] leading-5 text-ink-muted">Faster</span>
        </div>
      </div>
    </section>
  );
}
