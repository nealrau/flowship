/*
 * The Settings sections, one page each. Each reads and writes the shared
 * settings from MainContext; models and updates come straight from the bridge.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { Input, Select, type SelectOption } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { Slider } from '@ui/components/slider';
import { Switch } from '@ui/components/switch';
import { DownloadProgress, ProgressBar, formatBytes } from '@ui/components/progress';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { playSound } from '@ui/sound/sfx';
import { bridge } from '@/bridge';
import { ghostDefaults } from '@/bridge/areas/ghost';
import type { CleanupLevel, ModelInfo, PushKey, Settings, UpdateChannel } from '@/bridge/types';
import { usePermissions, useUpdates } from '@/lib/use-bridge';
import { useDevice } from '@/lib/use-device';
import { localModel } from '@/lib/model-names';
import { brand, repoUrl } from './brand';
import { useMain } from './context';
import { agentModifierCap, commandModifierCap, deviceWord, languageName, pushKeyCaps, pushKeyWords } from './format';
import { Keys, LinkButton, MarkNote, Note, Panel, RadioCards, Rule, Section, SettingRow } from './kit';
import { pageTitleId } from './routes';
import { useAgentRemoteModel } from './agent-remote';
import { FLOW } from './agent/flow';
import { SettingsPageBody } from './pages';
import { CHOICE_NAMES } from '../onboarding/device-choice';
import { TriggerBindings } from './trigger-bindings';
import { OldKeysLine } from './old-keys';
import { CHANNELS, RELOAD_LABEL, channelInfo, switchNote, updateLine } from './update-view';

/* ------------------------------------------------------------ shared */

/** One page of a Settings section, under its tabs (settings-screen.tsx draws the section's heading and tabs). */
function SettingsSectionFrame({ id, title, description, children }: { id: string; title: string; description?: ReactNode; children: ReactNode }) {
  return (
    <SettingsPageBody titleId={pageTitleId(id)} title={title} description={description}>
      {children}
    </SettingsPageBody>
  );
}

/** A Switch wired to a settings row's label and description. */
function RowSwitch({ ids, checked, onChange, disabled }: { ids: { controlId: string; labelId: string; descriptionId: string | undefined }; checked: boolean; onChange: (on: boolean) => void; disabled?: boolean }) {
  return <Switch id={ids.controlId} aria-labelledby={ids.labelId} aria-describedby={ids.descriptionId} checked={checked} disabled={disabled} onCheckedChange={onChange} />;
}

type Update = (patch: Partial<Settings>) => Promise<void>;

/* ------------------------------------------------------------ keyboard */

const PUSH_KEYS: SelectOption<PushKey>[] = [
  { value: 'fn', label: 'fn (the Globe key)' },
  { value: 'right-option', label: 'Right Option' },
  { value: 'right-command', label: 'Right Command' },
  { value: 'f19', label: 'F19' },
];

const PUSH_KEY_NOTE: Record<PushKey, string> = {
  fn: 'On newer Apple keyboards fn is the Globe key, bottom left.',
  'right-option': 'The left Option key keeps working as usual.',
  'right-command': 'The left Command key keeps working as usual.',
  f19: 'For keyboards with an F19 key, or a key you remapped to it.',
  'ctrl-win': 'Hold Ctrl and the Windows key together.',
};

const GLOBE_DOES: Record<string, string> = {
  emoji: 'opens the emoji picker',
  'input-source': 'switches the keyboard language',
  dictation: 'starts Apple Dictation',
};

export function KeyboardSection() {
  const { settings, updateSettings, system } = useMain();
  const permissions = usePermissions();
  const platform = system?.platform;
  const windows = platform === 'windows';
  const talk = pushKeyWords(settings?.pushKey, platform);
  const pushKey: PushKey = windows ? 'ctrl-win' : settings?.pushKey ?? 'fn';
  const globe = permissions ? GLOBE_DOES[permissions.globeKeyAction] : undefined;
  const modifier = commandModifierCap(settings?.commandModifier, platform);
  const agentKey = agentModifierCap(settings?.commandModifier, platform);
  const primary = windows ? 'Alt' : 'Control';
  const wakeWord = settings?.wakeWord || 'Hey Flow';
  const [fixing, setFixing] = useState(false);
  const [fixFailed, setFixFailed] = useState(false);

  // One press sets "Press Globe key to" to Do Nothing; if that fails, the pane is a click away.
  const fixGlobe = async () => {
    setFixing(true);
    setFixFailed(false);
    try {
      const next = await bridge.system.fixGlobeKey();
      if (next.globeKeyAction !== 'do-nothing') setFixFailed(true);
    } catch {
      setFixFailed(true);
    } finally {
      setFixing(false);
    }
  };

  return (
    <SettingsSectionFrame id="keyboard" title="Keyboard">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow
          label="Push to talk"
          labelAs={windows ? 'span' : 'label'}
          description={PUSH_KEY_NOTE[pushKey]}
          footer={
            !windows && pushKey === 'fn' && globe ? (
              <div className="flex flex-col gap-2 pb-1">
                <div className="flex flex-wrap items-center gap-3">
                  <MarkNote>{`Your fn key ${globe}.`}</MarkNote>
                  <Button size="sm" variant="primary" loading={fixing} onClick={() => void fixGlobe()}>
                    Fix it
                  </Button>
                </div>
                {fixFailed && (
                  <p className="pl-6 text-[13px] leading-5 text-ink-muted">
                    That did not work. Set “Press Globe key to” to Do Nothing in{' '}
                    <LinkButton onClick={() => void bridge.system.openSettingsPane('keyboard')}>Keyboard settings</LinkButton>.
                  </p>
                )}
              </div>
            ) : undefined
          }
        >
          {(ids) =>
            windows ? (
              <Keys keys={pushKeyCaps('ctrl-win', platform)} />
            ) : (
              <span className="flex items-center gap-3">
                <Keys keys={pushKeyCaps(pushKey, platform)} className="hidden @md:inline-flex" />
                <Select<PushKey>
                  id={ids.controlId}
                  aria-labelledby={ids.labelId}
                  aria-describedby={ids.descriptionId}
                  options={PUSH_KEYS}
                  value={pushKey}
                  disabled={!settings}
                  onValueChange={(value) => void updateSettings({ pushKey: value })}
                  className="w-52"
                />
              </span>
            )
          }
        </SettingRow>
        <Rule />
        <SettingRow label="Double-tap for hands-free" description={`Tap ${talk} again to finish.`}>
          {(ids) => (
            <RowSwitch
              ids={ids}
              checked={settings?.handsFree.doubleTap ?? true}
              disabled={!settings}
              onChange={(on) => settings && void updateSettings({ handsFree: { ...settings.handsFree, doubleTap: on } })}
            />
          )}
        </SettingRow>
        <Rule />
        <SettingRow label={`${talk} + Space for hands-free`}>
          {(ids) => (
            <RowSwitch
              ids={ids}
              checked={settings?.handsFree.withSpace ?? true}
              disabled={!settings}
              onChange={(on) => settings && void updateSettings({ handsFree: { ...settings.handsFree, withSpace: on } })}
            />
          )}
        </SettingRow>
        <Rule />
        <SettingRow
          label="Agent mode"
          labelAs="span"
          description={
            agentKey
              ? `Hold ${talk} and ${agentKey.name}, and say what Flow should do. Pressing ${agentKey.name} while you dictate switches to Agent mode, and so does saying “${wakeWord}”.`
              : `Voice edits use ${primary} now, so ${talk} and ${primary} edit text. ${windows ? 'Turn voice edits off' : 'Set voice edits to Option'} to start Agent mode with ${primary}.`
          }
        >
          {() => (agentKey ? <Keys keys={[...pushKeyCaps(pushKey, platform), agentKey]} /> : <span className="text-[13px] text-ink-muted">Off</span>)}
        </SettingRow>
        <Rule />
        <SettingRow
          label="Edit selected text by voice"
          description={
            modifier
              ? `Select text, hold ${talk} and ${modifier.name}, and say an edit like “make this friendlier”.${settings?.commandModifier === 'control' ? ` ${talk} and ${primary} then no longer start Agent mode.` : ''}`
              : undefined
          }
        >
          {(ids) =>
            windows ? (
              <RowSwitch
                ids={ids}
                checked={settings?.commandModifier !== 'off'}
                disabled={!settings}
                onChange={(on) => void updateSettings({ commandModifier: on ? 'control' : 'off' })}
              />
            ) : (
              <Select<Settings['commandModifier']>
                id={ids.controlId}
                aria-labelledby={ids.labelId}
                aria-describedby={ids.descriptionId}
                options={[
                  { value: 'option', label: `${talk} + Option` },
                  { value: 'control', label: `${talk} + Control` },
                  { value: 'off', label: 'Off' },
                ]}
                value={settings?.commandModifier ?? 'option'}
                disabled={!settings}
                onValueChange={(value) => void updateSettings({ commandModifier: value })}
                className="w-52"
              />
            )
          }
        </SettingRow>
        <Rule />
        <TriggerBindings settings={settings} update={updateSettings} talk={talk} windows={windows} />
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ sound */

/** The notch's taps on the trackpad. They live here, in Sound and feel; Flow > The notch links to them. */
export const HAPTICS_LABEL = 'Feel the notch';
export const HAPTICS_LINE = `A tap on the trackpad when your pointer reaches or leaves the notch, a firmer one when ${FLOW} starts listening, and a double tap when its answer is ready.`;

export function SoundSection() {
  const { settings, updateSettings } = useMain();
  const on = settings?.sounds ?? true;
  const [volume, setVolume] = useState(Math.round((settings?.soundVolume ?? 0.6) * 100));
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (settings) setVolume(Math.round(settings.soundVolume * 100));
  }, [settings?.soundVolume]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const preview = () => {
    const v = volume / 100;
    playSound('start', v);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => playSound('stop', v), 420);
  };

  return (
    <SettingsSectionFrame id="sound" title="Sound and feel">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Sounds" description="A blip when the microphone opens and one when it closes. They follow your system volume.">
          {(ids) => <RowSwitch ids={ids} checked={on} disabled={!settings} onChange={(next) => void updateSettings({ sounds: next })} />}
        </SettingRow>
        <Rule />
        <SettingRow label="Volume" labelAs="span" disabled={!on}>
          {(ids) => (
            <span className="flex items-center gap-3">
              <span className="w-36">
                <Slider
                  aria-labelledby={ids.labelId}
                  aria-describedby={ids.descriptionId}
                  min={0}
                  max={100}
                  step={5}
                  value={volume}
                  disabled={!settings || !on}
                  formatValue={(v) => `${v}%`}
                  onValueChange={setVolume}
                  onValueCommit={(v) => void updateSettings({ soundVolume: v / 100 })}
                />
              </span>
              <Button size="sm" icon={<PixelIcon name="play" />} onClick={preview} disabled={volume === 0}>
                Preview
              </Button>
            </span>
          )}
        </SettingRow>
      </Panel>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label={HAPTICS_LABEL} description={HAPTICS_LINE}>
          {(ids) => (
            <RowSwitch
              ids={ids}
              checked={settings?.ghost?.haptics ?? true}
              disabled={!settings}
              onChange={(haptics) => void updateSettings({ ghost: { ...(settings?.ghost ?? ghostDefaults), haptics } })}
            />
          )}
        </SettingRow>
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ bubble */

const BUBBLE_NOTE: Record<Settings['bubble'], string> = {
  always: 'Rests at the bottom of the screen and wakes when you talk.',
  'while-dictating': 'Shows while you talk, then hides.',
  never: 'Only the start and stop sounds tell you FlowShip is listening.',
};

export function BubbleSection() {
  const { settings, updateSettings } = useMain();
  const value = settings?.bubble ?? 'while-dictating';
  return (
    <SettingsSectionFrame id="bubble" title="Speech bubble" description="Shows that FlowShip is listening, and what it heard.">
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <SegmentedControl<Settings['bubble']>
          kind="radio"
          size="sm"
          aria-labelledby={pageTitleId('bubble')}
          aria-describedby="settings-bubble-note"
          className="self-start"
          disabled={!settings}
          options={[
            { value: 'always', label: 'Always' },
            { value: 'while-dictating', label: 'While dictating' },
            { value: 'never', label: 'Never' },
          ]}
          value={value}
          onValueChange={(bubble) => void updateSettings({ bubble })}
        />
        <p id="settings-bubble-note" className="text-[13px] leading-5 text-ink-muted">
          {BUBBLE_NOTE[value]}
        </p>
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ cleanup */

export function CleanupSection() {
  const { settings, updateSettings, system, go } = useMain();
  const device = deviceWord(system?.platform);
  const { models } = useModelList();
  // Medium uses Flow's own on-device model (D80) once it is downloaded and not turned off.
  // The device setup says which model runs now (a smaller one stands in while the chosen one downloads).
  const { info: deviceInfo } = useDevice();
  const modelReady = settings?.polishModel !== 'off' && (deviceInfo ? deviceInfo.running !== null : models.some((m) => m.kind === 'language' && m.status === 'ready'));
  const options: { value: CleanupLevel; label: string; description: ReactNode }[] = [
    { value: 'none', label: 'None', description: 'Exactly what the speech engine heard.' },
    { value: 'light', label: 'Light', description: 'Takes out ums and repeated words, and fixes punctuation and capitals. Instant, and it never changes your wording.' },
    {
      value: 'medium',
      label: 'Medium',
      description: modelReady
        ? `Also fixes grammar, punctuation and awkward phrasing with the open model that runs on this ${device}. Takes a moment longer.`
        : `Also fixes grammar, punctuation and awkward phrasing with the open model that runs on this ${device}, once it is downloaded (Settings, Polish model). Until then Medium works like Light.`,
    },
  ];
  const level = settings?.cleanup ?? 'light';
  return (
    <SettingsSectionFrame id="cleanup" title="Cleanup">
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <SegmentedControl<CleanupLevel>
          kind="radio"
          size="sm"
          aria-labelledby={pageTitleId('cleanup')}
          aria-describedby="settings-cleanup-note"
          className="self-start"
          disabled={!settings}
          options={options.map((o) => ({ value: o.value, label: o.label }))}
          value={level}
          onValueChange={(cleanup) => void updateSettings({ cleanup })}
        />
        <p id="settings-cleanup-note" className="min-h-10 text-[13px] leading-5 text-ink-muted">
          {options.find((o) => o.value === level)?.description}
        </p>
      </Panel>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Backtrack" description="When you change your mind mid-sentence, like “at three, actually four”, keep only the correction.">
          {(ids) => <RowSwitch ids={ids} checked={settings?.backtrack ?? true} disabled={!settings} onChange={(on) => void updateSettings({ backtrack: on })} />}
        </SettingRow>
        <Rule />
        <SettingRow label="Spoken formatting" description="Say “new line”, “new paragraph”, or “bullet point” to format as you talk.">
          {(ids) => <RowSwitch ids={ids} checked={settings?.spokenFormatting ?? true} disabled={!settings} onChange={(on) => void updateSettings({ spokenFormatting: on })} />}
        </SettingRow>
        <Rule />
        <SettingRow
          label="Learn corrections"
          description={
            <>
              When you fix a word FlowShip got wrong right after dictating, your spelling goes into the{' '}
              <LinkButton onClick={() => go('dictionary', { focus: true })}>Dictionary</LinkButton>.
            </>
          }
        >
          {(ids) => <RowSwitch ids={ids} checked={settings?.learnCorrections ?? true} disabled={!settings} onChange={(on) => void updateSettings({ learnCorrections: on })} />}
        </SettingRow>
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ language */

const LANGUAGES = ['auto', 'en', 'es', 'fr', 'de', 'it', 'pt', 'nl', 'sv', 'da', 'nb', 'fi', 'pl', 'cs', 'tr', 'ru', 'uk', 'ja', 'ko', 'zh', 'hi', 'ar'];

/** The language you speak: a row on the Speech engine and language page. */
function LanguageRow() {
  const { settings, updateSettings } = useMain();
  const options: SelectOption[] = LANGUAGES.map((code) => ({ value: code, label: code === 'auto' ? 'Automatic' : languageName(code) }));
  const value = settings?.language ?? 'auto';
  if (!options.some((o) => o.value === value)) options.push({ value, label: languageName(value) });
  return (
    <SettingRow label="Language you speak" description="Pick one if FlowShip keeps guessing wrong, for example when you mix languages.">
      {(ids) => (
        <Select
          id={ids.controlId}
          aria-labelledby={ids.labelId}
          aria-describedby={ids.descriptionId}
          options={options}
          value={value}
          disabled={!settings}
          onValueChange={(language) => void updateSettings({ language })}
          className="w-52"
        />
      )}
    </SettingRow>
  );
}

/* ------------------------------------------------------------ models */

/** The model list, refreshed after changes the bridge does not announce (removing a download). */
function useModelList() {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const refresh = useCallback(() => void bridge.models.list().then((list) => setModels([...list])), []);
  useEffect(() => {
    refresh();
    return bridge.on('model-progress', (p) => setModels((ms) => ms.map((m) => (m.id === p.id ? { ...m, progress: p.progress, status: p.status } : m))));
  }, [refresh]);
  return { models, refresh };
}

/** A model's title: our name (brand.json, L42), and under it the open model it runs on, with its size. */
export function ModelTitle({ model }: { model: Pick<ModelInfo, 'name' | 'runsOn'> }) {
  return (
    <>
      <p className="font-pixel text-px-1 text-ink">{model.name}</p>
      {model.runsOn && <p className="text-[12px] leading-4 text-ink-muted">{model.runsOn}</p>}
    </>
  );
}

/** The credits line: the open model's own name and licence, with our name beside it. */
export function creditLine(model: Pick<ModelInfo, 'id' | 'name' | 'license'>): string {
  const real = localModel(model.id)?.runsOn;
  return real ? `${real} (${model.name}): ${model.license}.` : `${model.name}: ${model.license}.`;
}

function sourceText(model: ModelInfo, device: string): string {
  if (model.source === 'built-into-macos') return `Built into ${device === 'PC' ? 'your system' : 'macOS'}, 0 MB to download`;
  return `Download, ${formatBytes(model.sizeBytes)}`;
}

/**
 * One model of the list. Its Download runs the setup's pass for this one model (one download engine, one kind of
 * progress: the row shows the pass's progress for it), and its Cancel stops this model alone, never the rest of a pass.
 */
function ModelRow({ model, inUse, onUse, onChange }: { model: ModelInfo; inUse: boolean; onUse?: () => void; onChange: () => void }) {
  const { system } = useMain();
  const device = deviceWord(system?.platform);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const run = async (task: () => Promise<void>) => {
    setBusy(true);
    setProblem(null);
    try {
      await task();
      onChange();
    } catch (error) {
      // In words, from the app: another download is running, or this model does not run here.
      setProblem(error instanceof Error && error.message ? error.message : typeof error === 'string' && error ? error : 'That did not work. Try again.');
    } finally {
      setBusy(false);
    }
  };

  if (model.status === 'downloading') {
    const received = Math.round((model.progress ?? 0) * model.sizeBytes);
    return (
      <div className="py-4">
        <DownloadProgress
          name={model.name}
          detail={`${model.runsOn ? `${model.runsOn} ` : ''}${model.languages}. ${model.license}.`}
          state="downloading"
          received={received}
          total={model.sizeBytes}
          actions={
            <Button size="sm" variant="ghost" onClick={() => void run(() => bridge.models.cancel(model.id))}>
              Cancel
            </Button>
          }
        />
      </div>
    );
  }

  let action: ReactNode;
  if (model.status === 'unsupported') action = <span className="text-[13px] leading-5 text-ink-muted">Not supported on this {device}</span>;
  else if (model.status === 'available')
    action = (
      <Button size="sm" icon={<PixelIcon name="download" />} loading={busy} onClick={() => void run(() => bridge.models.download(model.id))}>
        Download
      </Button>
    );
  else if (inUse)
    action = (
      <span className="flex items-center gap-1.5 font-pixel text-px-1 text-ink">
        <PixelIcon name="check" />
        In use
      </span>
    );
  else if (onUse)
    action = (
      <Button size="sm" onClick={onUse}>
        Use this
      </Button>
    );
  // Models nobody picks between (Flow's voices): ready is all there is to say.
  else
    action = (
      <span className="flex items-center gap-1.5 font-pixel text-px-1 text-ink">
        <PixelIcon name="check" />
        Ready
      </span>
    );

  const best = model.recommended && model.kind === 'speech';
  return (
    <div className={cn('flex flex-col gap-2 py-4', best && '-mx-3 border-2 border-moss px-3')}>
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="flex min-w-[14rem] flex-1 flex-col gap-1">
          <ModelTitle model={model} />
          {best && (
            <p className="flex items-center gap-2 font-pixel text-px-1 text-moss">
              <PixelIcon name="check" />
              Best for {device}
            </p>
          )}
          <p className="text-[13px] leading-5 text-ink-muted">
            {sourceText(model, device)}. {model.languages}. License: {model.license}.
          </p>
          {model.note && <p className="text-[13px] leading-5 text-ink-muted">{model.note}</p>}
        </div>
        <span className="flex shrink-0 items-center gap-2">
          {action}
          {model.source === 'download' && model.status === 'ready' && (
            <Button
              size="sm"
              variant="ghost"
              icon={<PixelIcon name="trash" />}
              disabled={inUse || busy}
              title={inUse ? 'Switch to another engine before removing this one.' : undefined}
              aria-label={`Remove ${model.name}`}
              onClick={() => void run(() => bridge.models.remove(model.id))}
            >
              Remove
            </Button>
          )}
        </span>
      </div>
      {model.source === 'download' && model.status === 'ready' && inUse && (
        <p className="text-[13px] leading-5 text-ink-faint">To remove it, switch to another engine first.</p>
      )}
      {problem && <MarkNote>{problem}</MarkNote>}
    </div>
  );
}

/** The live transcript setting (Settings, Speech). The line is the disclosure (L47): the popup is not hidden from screen sharing. */
export const LIVE_TRANSCRIPT_LABEL = 'Live transcript';
export const LIVE_TRANSCRIPT_NOTE = 'Shows your words as you speak, and the words FlowShip removes. People can see them if you share your screen.';
/** When the words appear, by the device profile's names (live words run on the faster ones, L45). */
export const LIVE_TRANSCRIPT_PACE = `With ${CHOICE_NAMES.quality} or ${CHOICE_NAMES.balanced}, the words appear while you speak. With ${CHOICE_NAMES.battery}, or on a smaller computer, they appear when you stop.`;

/** The switch and its lines, apart from the screen's data so it can be shown on its own. */
export function LiveTranscriptRow({ on, disabled, onChange }: { on: boolean; disabled?: boolean; onChange: (next: boolean) => void }) {
  return (
    <SettingRow
      label={LIVE_TRANSCRIPT_LABEL}
      description={
        <>
          {LIVE_TRANSCRIPT_NOTE} {LIVE_TRANSCRIPT_PACE}
        </>
      }
    >
      {(ids) => <RowSwitch ids={ids} checked={on} disabled={disabled} onChange={onChange} />}
    </SettingRow>
  );
}

export function SpeechSection() {
  const { settings, updateSettings, system, notify } = useMain();
  const { models, refresh } = useModelList();
  // Open models only: no built-in recognizer, nothing that cannot run on this computer.
  const speech = models.filter((m) => m.kind === 'speech' && m.source !== 'built-into-macos' && m.status !== 'unsupported');
  const statuses = useRef(new Map<string, ModelInfo['status']>());

  // Say so when a download finishes.
  useEffect(() => {
    for (const m of models) {
      const before = statuses.current.get(m.id);
      if (before === 'downloading' && m.status === 'ready' && m.kind === 'speech') {
        notify({
          id: `model-${m.id}`,
          kind: 'success',
          title: 'Download finished',
          message: `${m.name} is ready on this ${deviceWord(system?.platform)}.${m.runsOn ? ` ${m.runsOn}` : ''}`,
          action: settings?.speechEngine !== m.id ? { label: 'Use it', onAction: () => void updateSettings({ speechEngine: m.id }) } : undefined,
        });
      }
      statuses.current.set(m.id, m.status);
    }
  }, [models, notify, settings?.speechEngine, system?.platform, updateSettings]);

  return (
    <SettingsSectionFrame
      id="speech"
      title="Speech engine and language"
      description={`Your voice turns into text on this ${deviceWord(system?.platform)}, never on a server.`}
    >
      <Panel tone="quiet" className="px-4 py-1">
        <LanguageRow />
        <Rule />
        <LiveTranscriptRow
          on={settings?.triggers.liveTranscript ?? true}
          disabled={!settings}
          onChange={(next) => settings && void updateSettings({ triggers: { ...settings.triggers, liveTranscript: next } })}
        />
      </Panel>
      <Panel tone="quiet" className="px-4">
        {speech.length === 0 ? (
          <p className="py-4 text-[13px] leading-5 text-ink-muted">Looking for speech engines</p>
        ) : (
          speech.map((model, i) => (
            <div key={model.id}>
              {i > 0 && <Rule />}
              <ModelRow model={model} inUse={settings?.speechEngine === model.id} onUse={() => void updateSettings({ speechEngine: model.id })} onChange={refresh} />
            </div>
          ))
        )}
      </Panel>
    </SettingsSectionFrame>
  );
}

export function PolishSection() {
  const { settings, updateSettings, system } = useMain();
  const { models, refresh } = useModelList();
  const language = models.filter((m) => m.kind === 'language');
  const device = deviceWord(system?.platform);
  // Every language model that is not the one in use: still to download, or downloaded earlier and removable.
  const others = language.filter((m) => !(m.status === 'ready' && m.id === settings?.polishModel));
  const options = [
    ...language.map((m) => ({
      value: m.id,
      label: m.recommended ? `${m.name} (recommended)` : m.name,
      disabled: m.status !== 'ready',
      description: (
        <>
          {m.runsOn ? `${m.runsOn} ` : ''}
          {sourceText(m, device)}. {m.note ?? ''}
        </>
      ),
    })),
    { value: 'off', label: 'Off', disabled: false, description: <>No language model. Cleanup stays at Light, and voice edits are turned off.</> },
  ];
  return (
    <SettingsSectionFrame
      id="polish"
      title="Polish model"
      description="For Medium cleanup and voice edits of selected text. Agent uses it too."
    >
      <RadioCards
        aria-labelledby={pageTitleId('polish')}
        options={options}
        value={settings?.polishModel}
        onValueChange={(polishModel) => void updateSettings({ polishModel })}
      />
      {others.length > 0 && (
        <Panel tone="quiet" className="px-4">
          {others.map((m) => (
            <ModelRow key={m.id} model={m} inUse={false} onUse={() => void updateSettings({ polishModel: m.id })} onChange={refresh} />
          ))}
        </Panel>
      )}
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ history */

const RETENTION: SelectOption[] = [
  { value: '1', label: '1 day' },
  { value: '7', label: '7 days' },
  { value: '30', label: '30 days' },
  { value: '90', label: '90 days' },
  { value: '365', label: '1 year' },
  { value: '0', label: 'Forever' },
];

export function HistorySection() {
  const { settings, updateSettings, system, go } = useMain();
  const value = String(settings?.historyRetentionDays ?? 30);
  const options = RETENTION.some((o) => o.value === value) ? RETENTION : [...RETENTION, { value, label: `${value} days` }];
  return (
    <SettingsSectionFrame id="history" title="History" description={`Kept on this ${deviceWord(system?.platform)} only.`}>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow
          label="Keep history for"
          description="Older dictations are deleted."
          footer={
            <p className="pb-1 text-[13px] leading-5 text-ink-muted">
              <LinkButton onClick={() => go('history', { focus: true })}>Open History</LinkButton>
            </p>
          }
        >
          {(ids) => (
            <Select
              id={ids.controlId}
              aria-labelledby={ids.labelId}
              aria-describedby={ids.descriptionId}
              options={options}
              value={value}
              disabled={!settings}
              onValueChange={(days) => void updateSettings({ historyRetentionDays: Number(days) })}
              className="w-40"
            />
          )}
        </SettingRow>
        <Rule />
        <SettingRow label="Streak" labelAs="span" description="Days in a row, tokens, and money saved. History stays.">
          {() => <StreakReset />}
        </SettingRow>
      </Panel>
    </SettingsSectionFrame>
  );
}

/** Resets the streak and totals after a second click within five seconds. */
function StreakReset() {
  const [armed, setArmed] = useState(false);
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const id = window.setTimeout(() => setArmed(false), 5000);
    return () => window.clearTimeout(id);
  }, [armed]);
  if (done) return <span className="text-[13px] leading-5 text-ink-muted">Streak reset</span>;
  return (
    <Button
      size="sm"
      variant={armed ? 'danger' : 'secondary'}
      onClick={() => {
        if (!armed) {
          setArmed(true);
          return;
        }
        void bridge.stats
          .reset()
          .then(() => setDone(true))
          .catch(() => setArmed(false));
      }}
    >
      {armed ? 'Click again to reset' : 'Reset streak'}
    </Button>
  );
}

/* ------------------------------------------------------------ appearance */

/** The name in greetings. Saved when you leave the field or press Return. */
function NameField({ ids }: { ids: { controlId: string; labelId: string; descriptionId: string | undefined } }) {
  const { settings, updateSettings } = useMain();
  const saved = settings?.displayName ?? '';
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  const save = () => {
    const next = draft.trim();
    if (next !== saved) void updateSettings({ displayName: next });
  };
  return (
    <Input
      id={ids.controlId}
      aria-describedby={ids.descriptionId}
      value={draft}
      disabled={!settings}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={save}
      onKeyDown={(event) => {
        if (event.key === 'Enter') save();
      }}
      autoComplete="given-name"
      spellCheck={false}
      maxLength={40}
      wrapperClassName="w-52"
    />
  );
}

export function AppearanceSection() {
  const { settings, updateSettings, system } = useMain();
  return (
    <SettingsSectionFrame id="appearance" title="Appearance and startup">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Your name" description="For greetings. Leave it empty for none.">
          {(ids) => <NameField ids={ids} />}
        </SettingRow>
        <Rule />
        <SettingRow label="Launch at login" description={`When off, ${pushKeyWords(settings?.pushKey, system?.platform)} does nothing until you open FlowShip.`}>
          {(ids) => <RowSwitch ids={ids} checked={settings?.launchAtLogin ?? true} disabled={!settings} onChange={(on) => void updateSettings({ launchAtLogin: on })} />}
        </SettingRow>
        <Rule />
        <SettingRow label="Theme" labelAs="span">
          {(ids) => (
            <SegmentedControl<Settings['theme']>
              kind="radio"
              size="sm"
              aria-labelledby={ids.labelId}
              aria-describedby={ids.descriptionId}
              disabled={!settings}
              options={[
                { value: 'system', label: 'System', mark: <PixelIcon name="laptop" /> },
                { value: 'light', label: 'Light', mark: <PixelIcon name="sun" /> },
                { value: 'dark', label: 'Dark', mark: <PixelIcon name="moon" /> },
              ]}
              value={settings?.theme ?? 'system'}
              onValueChange={(theme) => void updateSettings({ theme })}
            />
          )}
        </SettingRow>
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ updates */

export function UpdatesSection() {
  const { settings, updateSettings, openUpdate } = useMain();
  const status = useUpdates();
  const [asked, setAsked] = useState(false);
  const state = status?.state ?? 'idle';
  const busy = state === 'checking' || state === 'downloading';
  const current = status?.currentVersion ?? '';

  const line = updateLine(status, asked, brand.name, Date.now());
  const channel = settings?.updateChannel ?? 'stable';
  const shown = status?.channel ?? channel;
  let body: ReactNode;
  if (line.kind === 'progress') {
    body = (
      <div className="flex flex-col gap-2">
        <p className="text-[14px] leading-6 text-ink-muted">{line.text}</p>
        <ProgressBar value={line.percent} max={100} valueText={`${line.percent} percent`} aria-label="Update download" className="max-w-80" />
      </div>
    );
  } else if (line.kind === 'ready') {
    body = (
      <div className="flex flex-wrap items-center gap-3">
        <p className="text-[14px] leading-6 text-ink">{line.text}</p>
        <Button size="sm" variant="primary" icon={<PixelIcon name="refresh" />} onClick={(event) => openUpdate(event.currentTarget)}>
          {RELOAD_LABEL}
        </Button>
      </div>
    );
  } else if (line.kind === 'problem') body = <MarkNote>{line.text}</MarkNote>;
  else body = <p className="text-[14px] leading-6 text-ink-muted">{line.text}</p>;

  return (
    <SettingsSectionFrame id="updates" title="Updates">
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="font-pixel text-px-1 text-ink">
            {brand.name} {current}
            <span className="text-ink-muted"> on the {channelInfo(shown).label} channel</span>
          </p>
          <Button
            size="sm"
            icon={<PixelIcon name="refresh" />}
            loading={busy}
            onClick={() => {
              setAsked(true);
              void bridge.updates.check();
            }}
          >
            {busy ? 'Checking' : 'Check now'}
          </Button>
        </div>
        <div aria-live="polite">{body}</div>
      </Panel>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Check automatically" description="Looks when FlowShip starts, every few hours, and when the network comes back. Nothing changes until you reload.">
          {(ids) => <RowSwitch ids={ids} checked={settings?.checkForUpdates ?? true} disabled={!settings} onChange={(on) => void updateSettings({ checkForUpdates: on })} />}
        </SettingRow>
      </Panel>
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <span id="settings-channel-title" className="font-pixel text-px-1 text-ink">
            Channel
          </span>
          <SegmentedControl<UpdateChannel>
            kind="radio"
            size="sm"
            aria-labelledby="settings-channel-title"
            aria-describedby="settings-channel-note"
            disabled={!settings}
            options={CHANNELS.map((c) => ({ value: c.value, label: c.label }))}
            value={settings?.updateChannel ?? 'stable'}
            onValueChange={(updateChannel) => void updateSettings({ updateChannel })}
          />
        </div>
        <ul id="settings-channel-note" className="flex flex-col gap-1 text-[13px] leading-5 text-ink-muted">
          {CHANNELS.map((c) => (
            <li key={c.value} className={c.value === channel ? 'text-ink' : undefined}>
              <span className="font-pixel text-px-1">{c.label}.</span> {c.what}
            </li>
          ))}
        </ul>
        {switchNote(current, channel) && <p className="text-[13px] leading-5 text-ink">{switchNote(current, channel)}</p>}
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ privacy */

const NETWORK: { icon: IconName; title: string; text: string }[] = [
  { icon: 'download', title: 'Model downloads', text: 'Only when you download a speech, language, or voice model.' },
  { icon: 'refresh', title: 'Update checks', text: 'A small file from GitHub that names the newest version.' },
  { icon: 'code', title: 'Code mode, with your key', text: 'Your requests go straight to the provider of your key.' },
];

const REMOTE_AGENT = { icon: 'agent' as IconName, title: 'Agent, with a remote model', text: 'Your requests go to the provider of your Code key.' };
const OTHER_AGENTS = { icon: 'link' as IconName, title: 'Other agents', text: 'What Flow sees goes to the app that asked, and on to its provider.' };

export function PrivacySection() {
  const { system, go } = useMain();
  const device = deviceWord(system?.platform);
  const { settings } = useMain();
  const [remote] = useAgentRemoteModel();
  const reaching = [...NETWORK, ...(remote ? [REMOTE_AGENT] : []), ...(settings?.mcpEnabled ? [OTHER_AGENTS] : [])];

  return (
    <SettingsSectionFrame id="privacy" title="Privacy" description="No telemetry. FlowShip sends no analytics, no crash reports, and no usage data.">
      <Panel tone="quiet" className="flex flex-col gap-1 px-4 py-4">
        <h3 className="font-pixel text-px-1 text-ink">Only these reach the internet</h3>
        <ul className="flex flex-col">
          {reaching.map((item, i) => (
            <li key={item.title}>
              {i > 0 && <Rule />}
              <div className="flex items-start gap-3 py-2">
                <PixelIcon name={item.icon} className="mt-[2px] shrink-0 text-ink" />
                <p className="text-[14px] leading-6 text-ink-muted">
                  <span className="font-medium text-ink">{item.title}.</span> {item.text}
                </p>
              </div>
            </li>
          ))}
        </ul>
        <Rule />
        <p className="flex items-start gap-3 pt-3 text-[14px] leading-6 text-ink">
          <PixelIcon name="lock" className="mt-[2px] shrink-0" />
          <span>Everything else stays on this {device}: your voice, what you dictate, your history, your dictionary, and your snippets.</span>
        </p>
      </Panel>
      <OldKeysLine />
      {!remote && (
        <p className="text-[13px] leading-5 text-ink-muted">
          Agent can use a remote model instead.{' '}
          <LinkButton onClick={() => go('settings', { section: 'performance', page: 'models', focus: true })}>Remote model</LinkButton>
        </p>
      )}
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ about */

export function AboutSection() {
  const { system } = useMain();
  const { models } = useModelList();
  const status = useUpdates();
  const version = status?.currentVersion ?? system?.appVersion ?? '';
  const machine = system
    ? system.platform === 'windows'
      ? `Windows on ${system.chip}, ${system.memoryGb} GB memory`
      : `macOS ${system.macOS} on ${system.chip}, ${system.memoryGb} GB memory`
    : '';
  const repoName = brand.repo;
  return (
    <SettingsSectionFrame id="about" title="About">
      <Panel tone="quiet" className="flex flex-col gap-4 px-4 py-4">
        <div className="flex items-center gap-3">
          <PixelIcon name="ship" size={32} className="shrink-0 text-ink [--pixel-icon-2:var(--ink-muted)]" />
          <div className="flex flex-col gap-1">
            <p className="font-display text-disp-1 text-ink">{brand.name}</p>
            <p className="text-[13px] leading-5 text-ink-muted">
              Version {version}
              {machine ? `. ${machine}.` : '.'}
            </p>
          </div>
        </div>
        <p className="text-[14px] leading-6 text-ink">{brand.tagline}</p>
        <div className="flex flex-col gap-1.5">
          <h3 className="font-pixel text-px-1 text-ink">Licenses</h3>
          <p className="text-[14px] leading-6 text-ink-muted">
            {brand.name}’s code is open source under MIT or Apache 2.0, your choice. The Inkstep typefaces are under the SIL Open Font License 1.1.
          </p>
          {models.length > 0 && (
            <ul className="flex flex-col gap-0.5 text-[13px] leading-5 text-ink-muted">
              {models.map((m) => (
                <li key={m.id}>{creditLine(m)}</li>
              ))}
            </ul>
          )}
        </div>
        <div>
          <a href={repoUrl} target="_blank" rel="noreferrer" className="group/gh relative isolate inline-flex h-8 items-center gap-2 px-3 font-pixel text-px-1 text-ink">
            <FrameLayer className="group-hover/gh:[--frame-fill:var(--paper-sunken)]" />
            <PixelIcon name="github" className="shrink-0" />
            {repoName} on GitHub
            <PixelIcon name="external" className="shrink-0 text-ink-muted motion-safe:group-hover/gh:translate-x-px motion-safe:group-hover/gh:-translate-y-px" />
            <span className="sr-only">(opens in your browser)</span>
          </a>
        </div>
      </Panel>
    </SettingsSectionFrame>
  );
}
