/*
 * Step 4, the models Flow needs: one open speech model to hear you and Flow's
 * voice to talk back, both required. Only the best model for each use case is
 * offered (English, European languages, everything else), each one runs
 * smoothly on every supported Mac, and the best one for this Mac is outlined
 * in green. Downloads show stepped progress with a Cancel, and the disk note
 * explains that models live in one shared folder and are never bundled.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { ModelInfo } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { DownloadProgress, formatBytes } from '@ui/components/progress';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useOnboarding } from './context';
import { FlowSays } from './flow-says';
import { Card, IconLine, Problem, SimulatedNote } from './kit';
import { APP, FLOW, chosenSpeechModel, deviceWord } from './steps';

/** Bytes per second per downloading model, smoothed over the progress events. */
function useDownloadSpeeds(models: readonly ModelInfo[]): Record<string, number> {
  const samples = useRef(new Map<string, { at: number; bytes: number; bps?: number }>());
  const [speeds, setSpeeds] = useState<Record<string, number>>({});
  useEffect(() => {
    const now = performance.now();
    const next: Record<string, number> = {};
    for (const m of models) {
      if (m.status !== 'downloading') {
        samples.current.delete(m.id);
        continue;
      }
      const bytes = (m.progress ?? 0) * m.sizeBytes;
      const previous = samples.current.get(m.id);
      let bps = previous?.bps;
      if (previous && now > previous.at && bytes > previous.bytes) {
        const instant = ((bytes - previous.bytes) / (now - previous.at)) * 1000;
        bps = bps === undefined ? instant : bps * 0.7 + instant * 0.3;
      }
      samples.current.set(m.id, { at: now, bytes, bps });
      if (bps !== undefined) next[m.id] = bps;
    }
    setSpeeds(next);
  }, [models]);
  return speeds;
}

function message(error: unknown, fallback: string): string {
  return error instanceof Error && error.message ? error.message : typeof error === 'string' && error ? error : fallback;
}

/*
 * Browser preview only. The mock's models.cancel reports "available" but leaves
 * its progress timer running, so a cancelled download would carry on to
 * "ready". Until the mock is fixed, a download cancelled here stays cancelled
 * on screen until the person starts it again. The native bridge is trusted as is.
 */
const cancelledInPreview = new Set<string>();

export function ModelsStep() {
  const { models: reported, settings, updateSettings, platform, info, announce, native } = useOnboarding();
  const [starting, setStarting] = useState<ReadonlySet<string>>(new Set());
  const [problem, setProblem] = useState<string | null>(null);
  const [cancelVersion, setCancelVersion] = useState(0);
  const cancelling = useRef(new Set<string>());
  const previous = useRef(new Map<string, ModelInfo['status']>());
  const models = useMemo(
    () =>
      native
        ? reported
        : reported.map((m) => (cancelledInPreview.has(m.id) ? { ...m, status: 'available' as const, progress: undefined } : m)),
    // cancelVersion re-derives after a cancel or a restart.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [reported, native, cancelVersion],
  );
  const speeds = useDownloadSpeeds(models);
  // Open models only: no built-in recognizer, nothing that cannot run here.
  const speech = models.filter((m) => m.kind === 'speech' && m.source !== 'built-into-macos' && m.status !== 'unsupported');
  const language = models.filter((m) => m.kind === 'language');
  const voices = models.filter((m) => m.kind === 'voice');
  const chosen = chosenSpeechModel(models, settings);
  const device = deviceWord(platform);

  // Follow status changes: a finished download is announced; one that stopped on its own is explained.
  useEffect(() => {
    for (const m of models) {
      const before = previous.current.get(m.id);
      previous.current.set(m.id, m.status);
      if (m.status !== 'available') {
        setStarting((s) => {
          if (!s.has(m.id)) return s;
          const next = new Set(s);
          next.delete(m.id);
          return next;
        });
      }
      if (before === 'downloading' && m.status === 'ready') announce(`${m.name} is downloaded and ready.`);
      if (before === 'downloading' && m.status === 'available') {
        if (cancelling.current.delete(m.id)) announce(`Stopped downloading ${m.name}.`);
        else setProblem(`The ${m.name} download stopped before it finished. Try again and it picks up where it left off.`);
      }
    }
  }, [models, announce]);

  const download = async (m: ModelInfo) => {
    setProblem(null);
    if (cancelledInPreview.delete(m.id)) setCancelVersion((v) => v + 1);
    setStarting((s) => new Set(s).add(m.id));
    try {
      await bridge.models.download(m.id);
    } catch (error) {
      setStarting((s) => {
        const next = new Set(s);
        next.delete(m.id);
        return next;
      });
      setProblem(message(error, `${m.name} could not start downloading.`));
    }
  };

  const cancel = async (m: ModelInfo) => {
    cancelling.current.add(m.id);
    try {
      await bridge.models.cancel(m.id);
      if (!native) {
        cancelledInPreview.add(m.id);
        setCancelVersion((v) => v + 1);
      }
    } catch (error) {
      cancelling.current.delete(m.id);
      setProblem(message(error, 'The download could not be stopped.'));
    }
  };

  const use = (m: ModelInfo) => {
    void updateSettings({ speechEngine: m.id });
    announce(`Dictation now uses ${m.name}.`);
  };

  const voiceReady = voices.every((m) => m.status === 'ready' || m.status === 'unsupported');
  const say =
    speech.length === 0
      ? ['Looking for the speech models on this Mac.']
      : chosen?.status === 'ready' && voiceReady
        ? [`I can hear you and talk back now, all on ${device}. Nothing you say leaves it.`]
        : [`I need two downloads: one to hear you, and my voice so I can talk back. The one in green is the best for ${device}. Both stay here.`];

  // src-tauri paths.rs: the data folder is named after the app (brand.json).
  const modelsFolder = platform === 'windows' ? `%APPDATA%\\${APP}\\models` : `~/Library/Application Support/${APP}/models`;

  return (
    <div className="flex flex-col gap-5">
      <FlowSays id="models" title="How I hear you." muted={`Right here on ${device}.`} say={say} />

      <ul className="flex flex-col gap-3" aria-label="Speech models">
        {speech.map((m) => {
          const size = formatBytes(m.sizeBytes);
          const inUse = chosen?.id === m.id && m.status === 'ready';
          const builtIn = m.source === 'built-into-macos';
          const downloading = m.status === 'downloading' || starting.has(m.id);
          const where = builtIn ? 'Built into macOS, nothing to download.' : m.status === 'ready' ? `Downloaded, ${size} on disk.` : `Download ${size}.`;
          // Built-in models already say where they come from; their note and "license" would repeat it.
          const facts = builtIn ? `${m.languages}.` : `${m.languages}. License: ${m.license}.${m.note ? ` ${m.note}` : ''}`;

          if (downloading) {
            const received = (m.progress ?? 0) * m.sizeBytes;
            return (
              <Card as="li" key={m.id} className="px-4 py-3">
                <DownloadProgress
                  name={m.name}
                  detail={facts}
                  state="downloading"
                  received={received}
                  total={m.sizeBytes}
                  bytesPerSecond={speeds[m.id]}
                  actions={
                    <Button size="sm" variant="ghost" onClick={() => void cancel(m)} aria-label={`Cancel downloading ${m.name}`}>
                      Cancel
                    </Button>
                  }
                />
              </Card>
            );
          }

          return (
            <Card as="li" key={m.id} className={cn('flex flex-col gap-2 px-4 py-3', m.recommended && '[--frame-color:var(--moss)]')}>
              <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                <div className="flex min-w-0 flex-col gap-1">
                  <span className="font-pixel text-px-1 text-ink">{m.name}</span>
                  {m.recommended && (
                    <span className="flex items-center gap-2 font-pixel text-px-1 text-moss">
                      <PixelIcon name="check" />
                      Best for {device}
                    </span>
                  )}
                  <span className="text-[14px] leading-5 text-ink">{where}</span>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {m.status === 'unsupported' ? (
                    <span className="font-pixel text-px-1 text-ink-muted">Not on {device}</span>
                  ) : inUse ? (
                    <span className="flex items-center gap-2 font-pixel text-px-1 text-ink">
                      <PixelIcon name="check" />
                      In use
                    </span>
                  ) : m.status === 'ready' ? (
                    <Button size="sm" onClick={() => use(m)} aria-label={`Use ${m.name} for dictation`}>
                      Use this
                    </Button>
                  ) : (
                    <Button size="sm" icon={<PixelIcon name="download" />} onClick={() => void download(m)} aria-label={`Download ${m.name}, ${size}`}>
                      Download {size}
                    </Button>
                  )}
                </div>
              </div>
              <p className="text-[13px] leading-5 text-ink-muted">{facts}</p>
            </Card>
          );
        })}
      </ul>

      {voices.length > 0 && (
        <section aria-labelledby="models-voice" className="flex flex-col gap-2">
          <p id="models-voice" className="text-[14px] leading-5 text-ink">
            <span className="font-semibold">{FLOW}&apos;s voice.</span> How I talk to you during setup and answer you in Agent.
          </p>
          <ul className="flex flex-col gap-3" aria-labelledby="models-voice">
            {voices.map((m) => {
              const size = formatBytes(m.sizeBytes);
              const facts = `${m.languages}. License: ${m.license}.${m.note ? ` ${m.note}` : ''}`;
              if (m.status === 'downloading' || starting.has(m.id)) {
                return (
                  <Card as="li" key={m.id} className="px-4 py-3">
                    <DownloadProgress
                      name={m.name}
                      detail={facts}
                      state="downloading"
                      received={(m.progress ?? 0) * m.sizeBytes}
                      total={m.sizeBytes}
                      bytesPerSecond={speeds[m.id]}
                      actions={
                        <Button size="sm" variant="ghost" onClick={() => void cancel(m)} aria-label={`Cancel downloading ${m.name}`}>
                          Cancel
                        </Button>
                      }
                    />
                  </Card>
                );
              }
              return (
                <Card as="li" key={m.id} className="flex flex-col gap-2 px-4 py-3">
                  <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                    <div className="flex min-w-0 flex-col gap-1">
                      <span className="font-pixel text-px-1 text-ink">{m.name}</span>
                      <span className="text-[14px] leading-5 text-ink">{m.status === 'ready' ? `Downloaded, ${size} on disk.` : `Download ${size}. Required.`}</span>
                    </div>
                    <div className="flex shrink-0 items-center gap-2">
                      {m.status === 'ready' ? (
                        <span className="flex items-center gap-2 font-pixel text-px-1 text-ink">
                          <PixelIcon name="check" />
                          Ready
                        </span>
                      ) : m.status === 'unsupported' ? (
                        <span className="font-pixel text-px-1 text-ink-muted">Not on {device}</span>
                      ) : (
                        <Button size="sm" icon={<PixelIcon name="download" />} onClick={() => void download(m)} aria-label={`Download ${m.name}, ${size}`}>
                          Download {size}
                        </Button>
                      )}
                    </div>
                  </div>
                  <p className="text-[13px] leading-5 text-ink-muted">{facts}</p>
                </Card>
              );
            })}
          </ul>
        </section>
      )}

      {problem && <Problem>{problem}</Problem>}

      <div className="flex flex-col gap-3">
        {language.map((m) => (
          <IconLine key={m.id} icon="chip">
            <span className="font-semibold">Also {m.source === 'built-into-macos' ? 'built in' : 'here'}: {m.name}</span>{' '}
            <span className="text-ink-muted">
              {m.status === 'ready'
                ? 'for polish, voice edits, and Agent.'
                : info?.appleIntelligence === 'disabled'
                  ? 'for polish, voice edits, and Agent, once Apple Intelligence is on in System Settings.'
                  : 'is not available on this Mac, so polish, voice edits, and Agent stay off. Dictation works without it.'}
            </span>
          </IconLine>
        ))}
        <IconLine icon="folder">
          Downloads live in one shared folder, never inside the app, so updates stay small:{' '}
          <span className="font-semibold [overflow-wrap:anywhere]">{modelsFolder}</span>
        </IconLine>
        <SimulatedNote>Nothing is downloaded.</SimulatedNote>
      </div>
    </div>
  );
}
