/*
 * Settings > Agent > Voice (decisions D68, D70): spoken replies on or off and
 * the pace, the five voices and the Mac voice as one compact choice with a
 * Preview each (the chosen voice's accent and character under it), and the
 * shared voice download in one line.
 */
import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { bridge } from '@/bridge';
import type { ModelInfo, VoiceInfo } from '@/bridge/types';
import { APPLE_VOICE, PHONON_VOICES, VOICE_MODEL_ID } from '@/lib/voices';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';
import { ProgressBar, formatBytes } from '@ui/components/progress';
import { Slider } from '@ui/components/slider';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { errorText } from './panel';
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

export function VoiceSettings() {
  const [voice, setVoice, ready] = useVoiceSettings();
  const voices = useVoices();
  const listId = useId();
  const paceId = useId();
  const detailId = useId();
  const radios = useRef(new Map<string, HTMLButtonElement>());
  const [pace, setPace] = useState(voice.voicePace);
  useEffect(() => setPace(voice.voicePace), [voice.voicePace]);

  const chosen = voices.find((v) => v.id === voice.agentVoice);
  const waiting = chosen && !chosen.ready;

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
    <div className="flex flex-col gap-4">
      <div className="relative isolate flex flex-wrap items-center justify-between gap-x-8 gap-y-3 px-4 py-3">
        <FrameLayer lg className="[--frame-color:var(--rule)] [--frame-fill:var(--paper-raised)]" />
        <Switch
          checked={voice.speakReplies}
          disabled={!ready}
          onCheckedChange={(speakReplies) => {
            setVoice({ speakReplies });
            if (!speakReplies) void bridge.voice.stop();
          }}
          label="Spoken replies"
          description="Esc stops the voice. Replies always show as text."
        />
        <div className="flex items-center gap-3">
          <span id={paceId} className="font-pixel text-px-1 text-ink">
            Pace
          </span>
          <Slider
            aria-labelledby={paceId}
            min={0.8}
            max={1.6}
            step={0.05}
            value={pace}
            disabled={!ready}
            formatValue={(v) => `${v.toFixed(2)}x`}
            onValueChange={setPace}
            onValueCommit={(voicePace) => setVoice({ voicePace: Math.round(voicePace * 100) / 100 })}
            className="w-40"
          />
        </div>
      </div>

      <div className="flex flex-col gap-2">
        <span id={listId} className="font-pixel text-px-1 text-ink">
          {FLOW}&apos;s voice
        </span>
        <div role="radiogroup" aria-labelledby={listId} aria-describedby={detailId} onKeyDown={onListKey} className="grid grid-cols-2 gap-1.5 @2xl:grid-cols-3">
          {voices.map((v) => {
            const selected = v.id === voice.agentVoice;
            return (
              <div key={v.id} className="flex min-w-0 items-center gap-1">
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
                  className="group/voice relative isolate flex h-9 min-w-0 flex-1 cursor-pointer items-center gap-2 px-2.5 text-left"
                >
                  <FrameLayer
                    className={cn(
                      selected ? '[--frame-fill:var(--paper-sunken)]' : '[--frame-color:var(--rule)] [--frame-fill:var(--paper)] group-hover/voice:[--frame-fill:var(--paper-sunken)]',
                    )}
                  />
                  <span aria-hidden className="relative isolate grid size-4 shrink-0 place-items-center">
                    <FrameLayer className="[--frame-fill:var(--paper)]" />
                    {selected && <span className="block size-2 bg-ink" />}
                  </span>
                  <span className="min-w-0 truncate font-pixel text-px-1 text-ink">{v.name}</span>
                  {!v.ready && (
                    <span className="ml-auto shrink-0 text-ink-muted" title="After the voice download">
                      <PixelIcon name="download" />
                      <span className="sr-only">, after the voice download</span>
                    </span>
                  )}
                </button>
                <Button size="icon-sm" variant="ghost" aria-label={`Preview ${v.name}`} title={`Preview ${v.name}`} onClick={() => void bridge.voice.preview(v.id)}>
                  <PixelIcon name="play" />
                </Button>
              </div>
            );
          })}
        </div>
        <p id={detailId} className="text-[13px] leading-5 text-ink-muted">
          {chosen ? (
            <>
              <span className="text-ink">{chosen.name}</span>: {localeText(chosen)}. {chosen.description}
              {waiting ? ` ${FLOW} uses the Mac voice until the download is done.` : ''}
            </>
          ) : null}
        </p>
      </div>

      <VoiceDownload />
    </div>
  );
}

/** The voices' shared download in one line: its size and a button, progress, or done. Download runs the setup's pass for the voices alone, and Cancel stops only them. */
function VoiceDownload() {
  const [model, setModel] = useState<ModelInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const refresh = useCallback(() => {
    bridge.models
      .list()
      .then((list) => setModel(list.find((m) => m.id === VOICE_MODEL_ID) ?? null))
      .catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    return bridge.on('model-progress', (p) => {
      if (p.id !== VOICE_MODEL_ID) return;
      setModel((m) => (m ? { ...m, progress: p.progress, status: p.status } : m));
    });
  }, [refresh]);
  if (!model) return null;
  const run = async (task: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await task();
      refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const size = formatBytes(model.sizeBytes);
  const pct = Math.round((model.progress ?? 0) * 100);
  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        {model.status === 'downloading' ? (
          <>
            <span className="text-[13px] leading-5 text-ink">Downloading {model.name}, {pct}%</span>
            <ProgressBar value={pct} max={100} valueText={`${pct} percent`} aria-label="Voice download" className="w-40" />
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => bridge.models.cancel(model.id))}>
              Cancel
            </Button>
          </>
        ) : model.status === 'ready' ? (
          <>
            <span className="flex items-center gap-1.5 text-[13px] leading-5 text-ink">
              <PixelIcon name="check" className="shrink-0" />
              {model.name} downloaded, {size}
            </span>
            <Button size="sm" variant="ghost" icon={<PixelIcon name="trash" />} loading={busy} onClick={() => void run(() => bridge.models.remove(model.id))}>
              Remove
            </Button>
          </>
        ) : model.status === 'unsupported' ? (
          <span className="text-[13px] leading-5 text-ink-muted">{model.name} does not run on this Mac. {FLOW} uses the Mac voice.</span>
        ) : (
          <>
            <span className="text-[13px] leading-5 text-ink-muted">
              The five voices are {model.name}, one {size} download. {model.license}.
            </span>
            <Button size="sm" icon={<PixelIcon name="download" />} loading={busy} onClick={() => void run(() => bridge.models.download(model.id))}>
              Download
            </Button>
          </>
        )}
      </div>
      {model.runsOn && <p className="text-[12px] leading-4 text-ink-muted">{model.runsOn}</p>}
      {error && (
        <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
          <PixelIcon name="warning" className="mt-[2px] shrink-0" />
          <span className="bg-mark px-1 text-on-mark">{error}</span>
        </p>
      )}
    </div>
  );
}
