/*
 * Settings > Agent > Voice (decisions D68, D70; docs/voices.md): spoken
 * replies on or off; the five voices, each with a line on its character and a
 * Preview, and the Mac voice that stands in for them; the chosen voice's own
 * tuning (pace, pitch, expressiveness and volume, each with a reset); a line
 * to type and hear; and the shared voice download in one line.
 *
 * A slider moves the page's own copy of the tuning at once, so the next
 * preview already uses it, and saves it for that voice when the drag or key
 * press settles. Every voice keeps its own tuning.
 */
import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { bridge } from '@/bridge';
import { DEFAULT_TUNING, TUNING, TUNING_KEYS, isDefault, keepTuning, tuningFor, tuningText, withTuning, type TuningKey, type VoiceTuning } from '@/bridge/areas/voices';
import type { ModelInfo, VoiceInfo } from '@/bridge/types';
import { APPLE_VOICE, PHONON_VOICES, SAMPLE_LINE, VOICE_MODEL_ID } from '@/lib/voices';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { Textarea } from '@ui/components/input';
import { FrameLayer } from '@ui/components/pixel';
import { ProgressBar, formatBytes } from '@ui/components/progress';
import { Slider } from '@ui/components/slider';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from './flow';
import { errorText } from './panel';
import { useSpeech, useVoiceSettings } from './speech';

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

/** The longest line the preview says (the app cuts it there too). */
const MAX_LINE = 600;

const TUNING_LABEL: Record<TuningKey, string> = { pace: 'Pace', pitch: 'Pitch', expressiveness: 'Expressiveness', volume: 'Volume' };

/** One control of a voice's tuning: its name, its value in words, a reset to its default, and the slider. */
export function TuningSlider({ name, value, disabled, note, onChange, onCommit }: { name: TuningKey; value: number; disabled?: boolean; note?: string; onChange: (value: number) => void; onCommit: (value: number) => void }) {
  const labelId = useId();
  const limits = TUNING[name];
  const atDefault = isDefault(name, value);
  const label = TUNING_LABEL[name];
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div className="flex min-w-0 items-center gap-2">
        <span id={labelId} className={cn('shrink-0 font-pixel text-px-1', disabled ? 'text-ink-muted' : 'text-ink')}>
          {label}
        </span>
        <span className="ml-auto min-w-0 truncate text-right text-[13px] leading-5 text-ink-muted">{note ?? tuningText(name, value)}</span>
        <Button
          size="icon-sm"
          variant="ghost"
          disabled={disabled || atDefault}
          aria-label={`Reset ${label.toLowerCase()} to ${tuningText(name, limits.default).toLowerCase()}`}
          title={`Reset ${label.toLowerCase()}`}
          onClick={() => {
            onChange(limits.default);
            onCommit(limits.default);
          }}
        >
          <PixelIcon name="undo" />
        </Button>
      </div>
      <Slider
        aria-labelledby={labelId}
        min={limits.min}
        max={limits.max}
        step={limits.step}
        value={value}
        disabled={disabled}
        formatValue={(v) => note ?? tuningText(name, v)}
        onValueChange={(v) => onChange(keepTuning(name, v))}
        onValueCommit={(v) => onCommit(keepTuning(name, v))}
        className="w-full"
      />
    </div>
  );
}

/** One voice: the choice itself (a radio) with its accent and a line on its character, and its Preview. */
function VoiceCard({
  voice,
  selected,
  tabbable,
  disabled,
  register,
  onChoose,
  onPreview,
}: {
  voice: VoiceInfo;
  selected: boolean;
  tabbable: boolean;
  disabled: boolean;
  register: (node: HTMLButtonElement | null) => void;
  onChoose: () => void;
  onPreview: () => void;
}) {
  const descriptionId = useId();
  return (
    <div className="flex min-w-0 items-center gap-1">
      <button
        ref={register}
        type="button"
        role="radio"
        aria-checked={selected}
        aria-describedby={descriptionId}
        tabIndex={tabbable ? 0 : -1}
        disabled={disabled}
        onClick={onChoose}
        className="group/voice relative isolate flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 px-2.5 py-1 text-left"
      >
        <FrameLayer className={cn(selected ? '[--frame-fill:var(--paper-sunken)]' : '[--frame-color:var(--rule)] [--frame-fill:var(--paper)] group-hover/voice:[--frame-fill:var(--paper-sunken)]')} />
        <span aria-hidden className="relative isolate grid size-4 shrink-0 place-items-center">
          <FrameLayer className="[--frame-fill:var(--paper)]" />
          {selected && <span className="block size-2 bg-ink" />}
        </span>
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-2">
            <span className="shrink-0 font-pixel text-px-1 text-ink">{voice.name}</span>
            <span className="min-w-0 truncate text-[12px] leading-5 text-ink-muted">{localeText(voice)}</span>
            {!voice.ready && (
              <span className="ml-auto shrink-0 text-ink-muted" title="After the voice download">
                <PixelIcon name="download" />
                <span className="sr-only">, after the voice download</span>
              </span>
            )}
          </span>
          <span id={descriptionId} className="text-[13px] leading-[18px] text-ink-muted">
            {voice.description}
          </span>
        </span>
      </button>
      <Button size="icon-sm" variant="ghost" aria-label={`Preview ${voice.name}`} title={`Preview ${voice.name}`} onClick={onPreview}>
        <PixelIcon name="play" />
      </Button>
    </div>
  );
}

export function VoiceSettings() {
  const [voice, setVoice, ready] = useVoiceSettings();
  const voices = useVoices();
  const speech = useSpeech();
  const listId = useId();
  const tuningId = useId();
  const lineId = useId();
  const radios = useRef(new Map<string, HTMLButtonElement>());
  const [line, setLine] = useState('');

  const chosen = voices.find((v) => v.id === voice.agentVoice);
  const chosenId = chosen?.id ?? voice.agentVoice;
  const isMac = chosenId === APPLE_VOICE.id;
  const waiting = chosen && !chosen.ready;
  // How the chosen voice is named inside a sentence.
  const spokenName = isMac ? 'the Mac voice' : (chosen?.name ?? 'the voice');

  // The sliders as they stand. They follow the saved tuning of whichever voice is chosen.
  const saved = tuningFor(voice.voices, chosenId);
  const savedKey = `${chosenId}:${saved.pace}:${saved.pitch}:${saved.expressiveness}:${saved.volume}`;
  const [draft, setDraft] = useState<VoiceTuning>(saved);
  useEffect(() => setDraft(saved), [savedKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const saveTuning = (next: VoiceTuning) => setVoice({ voices: withTuning(voice.voices, chosenId, next) });
  const allDefault = TUNING_KEYS.every((key) => isDefault(key, draft[key]));
  const speaking = speech?.state === 'speaking';

  const preview = (id: string) => {
    const tuning = id === chosenId ? draft : tuningFor(voice.voices, id);
    void bridge.voice.preview(id, { text: line.trim() || undefined, tuning }).catch(() => {});
  };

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
    <div className="flex flex-col gap-2.5">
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

      {/* A grid, so the download's one line sits beside the heading and its notes under the voices. */}
      <div className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] items-center gap-x-4 gap-y-2">
        <span id={listId} className="font-pixel text-px-1 text-ink">
          {FLOW}&apos;s voice
        </span>
        <VoiceDownload waitingFor={waiting ? chosen.name : null} />
        <div role="radiogroup" aria-labelledby={listId} onKeyDown={onListKey} className="col-span-2 row-start-2 grid grid-cols-1 gap-x-2 gap-y-1 @2xl:grid-cols-2">
          {voices.map((v) => (
            <VoiceCard
              key={v.id}
              voice={v}
              selected={v.id === voice.agentVoice}
              tabbable={v.id === voice.agentVoice || (!chosen && v.id === voices[0]?.id)}
              disabled={!ready}
              register={(node) => {
                if (node) radios.current.set(v.id, node);
                else radios.current.delete(v.id);
              }}
              onChoose={() => setVoice({ agentVoice: v.id })}
              onPreview={() => preview(v.id)}
            />
          ))}
        </div>
      </div>

      <div role="group" aria-labelledby={tuningId} className="flex min-w-0 flex-col gap-2">
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-4">
          <span id={tuningId} className="font-pixel text-px-1 text-ink">
            How {spokenName} sounds
          </span>
          <Button
            size="sm"
            variant="ghost"
            disabled={!ready || allDefault}
            onClick={() => {
              setDraft(DEFAULT_TUNING);
              saveTuning(DEFAULT_TUNING);
            }}
          >
            Reset all
          </Button>
        </div>
        <div className="grid grid-cols-1 gap-x-6 gap-y-1 @2xl:grid-cols-2">
          {TUNING_KEYS.map((key) => {
            // The Mac voice has no control for it; it follows the other three.
            const unavailable = key === 'expressiveness' && isMac;
            return (
              <TuningSlider
                key={key}
                name={key}
                value={draft[key]}
                disabled={!ready || unavailable}
                note={unavailable ? 'Not for the Mac voice' : undefined}
                onChange={(value) => setDraft((d) => ({ ...d, [key]: value }))}
                onCommit={(value) => saveTuning({ ...draft, [key]: value })}
              />
            );
          })}
        </div>
      </div>

      <div className="flex min-w-0 items-stretch gap-2">
        <Textarea
          id={lineId}
          rows={2}
          maxLength={MAX_LINE}
          value={line}
          aria-label={`A line for ${spokenName} to say`}
          placeholder={`Type a line to hear it in this voice. Empty, ${FLOW} says the sample line.`}
          onChange={(event) => setLine(event.target.value)}
          onKeyDown={(event) => {
            // Enter plays; Shift+Enter starts a new line.
            if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
              event.preventDefault();
              preview(chosenId);
            }
          }}
        />
        <div className="flex shrink-0 flex-col justify-between gap-1">
          <Button size="sm" icon={<PixelIcon name="play" />} disabled={!ready} onClick={() => preview(chosenId)}>
            Play
          </Button>
          <Button size="sm" variant="secondary" icon={<PixelIcon name="stop" />} disabled={!speaking} onClick={() => void bridge.voice.stop().catch(() => {})}>
            Stop
          </Button>
        </div>
      </div>
    </div>
  );
}

/**
 * The voices' shared download, in two pieces of the grid it sits in: one line beside the heading (its size and a
 * button, progress, or done), and under the voices what stands in while the chosen voice is not ready, what the
 * voices run on, and a download that failed. Download runs the setup's pass for the voices alone, and Cancel
 * stops only them.
 */
function VoiceDownload({ waitingFor }: { waitingFor: string | null }) {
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
    <>
      <div className="flex min-w-0 flex-wrap items-center justify-end gap-x-3 gap-y-1">
        {model.status === 'downloading' ? (
          <>
            <span className="text-[13px] leading-5 text-ink">Downloading {model.name}, {pct}%</span>
            <ProgressBar value={pct} max={100} valueText={`${pct} percent`} aria-label="Voice download" className="w-32" />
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
      {(waitingFor || model.runsOn || error) && (
        <div className="col-span-2 row-start-3 flex flex-col gap-1">
          <p className="text-[12px] leading-4 text-ink-muted">
            {waitingFor ? `The Mac voice speaks for ${waitingFor} until then. ` : ''}
            {model.runsOn}
          </p>
          {error && (
            <p role="alert" className="flex items-start gap-2 text-[13px] leading-5 text-ink">
              <PixelIcon name="warning" className="mt-[2px] shrink-0" />
              <span className="bg-mark px-1 text-on-mark">{error}</span>
            </p>
          )}
        </div>
      )}
    </>
  );
}
