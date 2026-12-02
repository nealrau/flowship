/*
 * The sections of the Settings page, top to bottom. Each one reads and writes
 * the shared settings from MainContext; models and updates come straight from
 * the bridge.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '@ui/components/button';
import { Select, type SelectOption } from '@ui/components/input';
import { SegmentedControl } from '@ui/components/segmented-control';
import { Slider } from '@ui/components/slider';
import { Switch } from '@ui/components/switch';
import { DownloadProgress, ProgressBar, formatBytes } from '@ui/components/progress';
import { FrameLayer } from '@ui/components/pixel';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { playSound } from '@ui/sound/sfx';
import { bridge } from '@/bridge';
import type { AgentExecution, CleanupLevel, ModelInfo, ProviderKeyStatus, PushKey, Settings, UpdateChannel } from '@/bridge/types';
import { PROVIDERS } from '@/lib/providers';
import { usePermissions, useUpdates } from '@/lib/use-bridge';
import { brand, repoUrl } from './brand';
import { useMain } from './context';
import { commandModifierCap, deviceWord, languageName, pushKeyCaps, pushKeyWords } from './format';
import { Keys, LinkButton, MarkNote, Note, Panel, RadioCards, Rule, Section, SettingRow } from './kit';
import { sectionDomId, type SettingsSection } from './routes';
import { useAgentRemoteModel } from './agent-remote';
import { PermissionSettings } from './agent/permission-settings';
import { FoldersSettings } from './agent/folders-settings';
import { VoiceSettings } from './agent/voice-settings';

/* ------------------------------------------------------------ shared */

function SettingsSectionFrame({ id, title, description, children }: { id: SettingsSection; title: string; description?: ReactNode; children: ReactNode }) {
  return (
    <Section id={sectionDomId(id)} headingId={`${sectionDomId(id)}-title`} title={title} description={description} className="scroll-mt-6">
      {children}
    </Section>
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
  const [opening, setOpening] = useState(false);

  return (
    <SettingsSectionFrame id="keyboard" title="Keyboard" description="The key you hold to talk, and the ways to start hands-free.">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow
          label="Push to talk"
          labelAs={windows ? 'span' : 'label'}
          description={`Hold it to talk, let go to insert. ${PUSH_KEY_NOTE[pushKey]}`}
          footer={
            !windows && pushKey === 'fn' && globe ? (
              <div className="flex flex-wrap items-center gap-3 pb-1">
                <MarkNote>{`Your fn key ${globe}. Set “Press Globe key to” to Do Nothing so it only talks to FlowShip.`}</MarkNote>
                <Button
                  size="sm"
                  loading={opening}
                  onClick={async () => {
                    setOpening(true);
                    try {
                      await bridge.system.openSettingsPane('keyboard');
                    } finally {
                      setOpening(false);
                    }
                  }}
                >
                  Open Keyboard settings
                </Button>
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
        <SettingRow label="Double-tap for hands-free" description={`Double-tap ${talk} to keep listening without holding it. Tap ${talk} again to finish.`}>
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
        <SettingRow label={`${talk} + Space for hands-free`} description={`Press ${talk} and Space together to start hands-free.`}>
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
          label="Edit selected text by voice"
          description={
            modifier
              ? `Select some text, hold ${talk} and ${modifier.name}, and say an edit like “make this friendlier” or “translate to Spanish”.`
              : 'Off. Turn it on to rewrite selected text by voice.'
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
                  { value: 'control', label: `${talk} + Control` },
                  { value: 'option', label: `${talk} + Option` },
                  { value: 'off', label: 'Off' },
                ]}
                value={settings?.commandModifier ?? 'control'}
                disabled={!settings}
                onValueChange={(value) => void updateSettings({ commandModifier: value })}
                className="w-52"
              />
            )
          }
        </SettingRow>
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ sound */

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
    <SettingsSectionFrame id="sound" title="Sound" description="Two short blips: one when the microphone opens, one when it closes.">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Sounds" description="So you know exactly when to start talking. They follow your system volume too.">
          {(ids) => <RowSwitch ids={ids} checked={on} disabled={!settings} onChange={(next) => void updateSettings({ sounds: next })} />}
        </SettingRow>
        <Rule />
        <SettingRow label="Volume" labelAs="span" disabled={!on} description="Press Preview to hear the start and stop sounds.">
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
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ bubble */

const BUBBLE_NOTE: Record<Settings['bubble'], string> = {
  always: 'A small bubble rests at the bottom of the screen and wakes up when you talk.',
  'while-dictating': 'The bubble shows up while you talk, then gets out of the way.',
  never: 'No bubble at all. The start and stop sounds still tell you when FlowShip is listening, if they are on.',
};

export function BubbleSection() {
  const { settings, updateSettings } = useMain();
  const value = settings?.bubble ?? 'while-dictating';
  return (
    <SettingsSectionFrame id="bubble" title="Speech bubble" description="The bubble at the bottom center of your screen shows that FlowShip is listening, and what it heard.">
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <SegmentedControl<Settings['bubble']>
          kind="radio"
          size="sm"
          aria-labelledby={`${sectionDomId('bubble')}-title`}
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
  const modelReady = system?.appleIntelligence === 'available' && settings?.polishModel !== 'off';
  const options: { value: CleanupLevel; label: string; description: ReactNode }[] = [
    { value: 'none', label: 'None', description: 'Exactly what the speech engine heard, with no changes at all.' },
    { value: 'light', label: 'Light', description: 'Takes out ums and repeated words, and fixes punctuation and capitals. Instant, and it never changes your wording.' },
    {
      value: 'medium',
      label: 'Medium',
      description: modelReady
        ? `Also smooths grammar and awkward phrasing with the language model on this ${device}. Takes a moment longer.`
        : `Also smooths grammar and awkward phrasing with an on-device language model. None is available on this ${device} right now, so Medium works like Light.`,
    },
  ];
  return (
    <SettingsSectionFrame id="cleanup" title="Cleanup" description="What FlowShip tidies up between what you say and what gets typed.">
      <RadioCards<CleanupLevel>
        aria-labelledby={`${sectionDomId('cleanup')}-title`}
        options={options}
        value={settings?.cleanup}
        onValueChange={(cleanup) => void updateSettings({ cleanup })}
      />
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

export function LanguageSection() {
  const { settings, updateSettings } = useMain();
  const options: SelectOption[] = LANGUAGES.map((code) => ({ value: code, label: code === 'auto' ? 'Automatic' : languageName(code) }));
  const value = settings?.language ?? 'auto';
  if (!options.some((o) => o.value === value)) options.push({ value, label: languageName(value) });
  return (
    <SettingsSectionFrame id="language" title="Language">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Language you speak" description="Automatic works for most people. Pick one if FlowShip keeps guessing wrong, for example when you mix languages.">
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
      </Panel>
    </SettingsSectionFrame>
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

function sourceText(model: ModelInfo, device: string): string {
  if (model.source === 'built-into-macos') return `Built into ${device === 'PC' ? 'your system' : 'macOS'}, 0 MB to download`;
  return `Download, ${formatBytes(model.sizeBytes)}`;
}

function ModelRow({ model, inUse, onUse, onChange }: { model: ModelInfo; inUse: boolean; onUse?: () => void; onChange: () => void }) {
  const { system } = useMain();
  const device = deviceWord(system?.platform);
  const [busy, setBusy] = useState(false);
  const run = async (task: () => Promise<void>) => {
    setBusy(true);
    try {
      await task();
      onChange();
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
          detail={`${model.languages}. ${model.license}.`}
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

  return (
    <div className="flex flex-col gap-2 py-4">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="flex min-w-[14rem] flex-1 flex-col gap-1">
          <p className="font-pixel text-px-1 text-ink">
            {model.name}
            {model.recommended && <span className="text-ink-muted"> (recommended)</span>}
          </p>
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
    </div>
  );
}

export function SpeechSection() {
  const { settings, updateSettings, system, notify } = useMain();
  const { models, refresh } = useModelList();
  const speech = models.filter((m) => m.kind === 'speech');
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
          message: `${m.name} is ready on this ${deviceWord(system?.platform)}.`,
          action: settings?.speechEngine !== m.id ? { label: 'Use it', onAction: () => void updateSettings({ speechEngine: m.id }) } : undefined,
        });
      }
      statuses.current.set(m.id, m.status);
    }
  }, [models, notify, settings?.speechEngine, system?.platform, updateSettings]);

  return (
    <SettingsSectionFrame
      id="speech"
      title="Speech engine and models"
      description={`Your voice turns into text on this ${deviceWord(system?.platform)}, never on a server. Pick the engine that understands you best.`}
    >
      <Panel tone="quiet" className="px-4">
        {speech.length === 0 ? (
          <p className="py-4 text-[13px] leading-5 text-ink-muted">Looking for speech engines.</p>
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
  const { models } = useModelList();
  const language = models.filter((m) => m.kind === 'language');
  const device = deviceWord(system?.platform);
  const intelligence = system?.appleIntelligence;
  const options = [
    ...language.map((m) => ({
      value: m.id,
      label: m.recommended ? `${m.name} (recommended)` : m.name,
      disabled: m.status !== 'ready' || (m.source === 'built-into-macos' && intelligence !== 'available'),
      description: (
        <>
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
      description="A language model on this computer for Medium cleanup and voice edits of selected text. Agent uses it too."
    >
      <RadioCards
        aria-labelledby={`${sectionDomId('polish')}-title`}
        options={options}
        value={settings?.polishModel}
        onValueChange={(polishModel) => void updateSettings({ polishModel })}
      />
      {intelligence && intelligence !== 'available' && (
        <MarkNote>
          {intelligence === 'disabled'
            ? 'Apple Intelligence is turned off, so the built-in model cannot run. Turn it on in System Settings to use it.'
            : `This ${device} does not support Apple Intelligence, so the built-in model is not available.`}
        </MarkNote>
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
    <SettingsSectionFrame id="history" title="History" description={`Your dictations are saved on this ${deviceWord(system?.platform)} so you can find and copy them later.`}>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow
          label="Keep history for"
          description="Older dictations are deleted on their own."
          footer={
            <p className="pb-1 text-[13px] leading-5 text-ink-muted">
              <LinkButton onClick={() => go('history', { focus: true })}>Open History</LinkButton> to look back, copy, or clear everything now.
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
      </Panel>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ appearance */

export function AppearanceSection() {
  const { settings, updateSettings, system } = useMain();
  const apple = (system?.platform ?? 'macos') === 'macos';
  return (
    <SettingsSectionFrame id="appearance" title="Appearance and startup">
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Launch at login" description={`Start FlowShip when you log in, so ${pushKeyWords(settings?.pushKey, system?.platform)} works right away.`}>
          {(ids) => <RowSwitch ids={ids} checked={settings?.launchAtLogin ?? true} disabled={!settings} onChange={(on) => void updateSettings({ launchAtLogin: on })} />}
        </SettingRow>
        <Rule />
        <SettingRow label="Theme" labelAs="span" description={`System follows ${apple ? 'macOS' : 'Windows'}, light by day and dark at night if you set it that way.`}>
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

const CHANNELS: { value: UpdateChannel; label: string; description: string }[] = [
  { value: 'stable', label: 'Stable', description: 'Tested releases. The right choice for almost everyone.' },
  { value: 'dev', label: 'Dev', description: 'Fresh builds from work in progress. New things first, and sometimes broken things too.' },
];

export function UpdatesSection() {
  const { settings, updateSettings, openUpdate } = useMain();
  const status = useUpdates();
  const [asked, setAsked] = useState(false);
  const state = status?.state ?? 'idle';
  const busy = state === 'checking' || state === 'downloading';
  const current = status?.currentVersion ?? '';

  let line: ReactNode = null;
  if (state === 'checking') line = <p className="text-[14px] leading-6 text-ink-muted">Checking for updates.</p>;
  else if (state === 'downloading') {
    const pct = Math.round((status?.progress ?? 0) * 100);
    line = (
      <div className="flex flex-col gap-2">
        <p className="text-[14px] leading-6 text-ink-muted">
          Downloading {brand.name} {status?.version}, {pct}%.
        </p>
        <ProgressBar value={pct} max={100} valueText={`${pct} percent`} aria-label="Update download" className="max-w-80" />
      </div>
    );
  } else if (state === 'ready')
    line = (
      <div className="flex flex-wrap items-center gap-3">
        <p className="text-[14px] leading-6 text-ink">
          {brand.name} {status?.version} is ready.
        </p>
        <Button size="sm" variant="primary" icon={<PixelIcon name="refresh" />} onClick={(event) => openUpdate(event.currentTarget)}>
          Relaunch to update
        </Button>
      </div>
    );
  else if (state === 'up-to-date' || (asked && state === 'idle')) line = <p className="text-[14px] leading-6 text-ink-muted">You have the newest version.</p>;
  else if (state === 'error') line = <MarkNote>{status?.message ?? 'The update check did not work. Check your connection and try again.'}</MarkNote>;

  return (
    <SettingsSectionFrame id="updates" title="Updates">
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="font-pixel text-px-1 text-ink">
            {brand.name} {current}
            <span className="text-ink-muted"> on the {status?.channel === 'dev' ? 'Dev' : 'Stable'} channel</span>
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
        <div aria-live="polite">{line}</div>
      </Panel>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow label="Check automatically" description="FlowShip checks quietly in the background and downloads updates for you. Nothing changes until you relaunch.">
          {(ids) => <RowSwitch ids={ids} checked={settings?.checkForUpdates ?? true} disabled={!settings} onChange={(on) => void updateSettings({ checkForUpdates: on })} />}
        </SettingRow>
      </Panel>
      <div className="flex flex-col gap-3">
        <h3 id="settings-channel-title" className="font-pixel text-px-1 text-ink">
          Channel
        </h3>
        <RadioCards<UpdateChannel>
          aria-labelledby="settings-channel-title"
          aria-describedby="settings-channel-note"
          options={CHANNELS}
          value={settings?.updateChannel}
          onValueChange={(updateChannel) => void updateSettings({ updateChannel })}
        />
        <Note icon="info">
          <span id="settings-channel-note">Switching from Dev back to Stable installs the newest stable build, even when its version number is lower than the Dev build you have now.</span>
        </Note>
      </div>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ privacy */

const NETWORK: { icon: IconName; title: string; text: string }[] = [
  { icon: 'download', title: 'Model downloads', text: 'Only when you choose to download a speech or language model.' },
  { icon: 'refresh', title: 'Update checks', text: 'When automatic updates are on, or when you press Check now. FlowShip fetches a small file that names the newest version from GitHub.' },
  { icon: 'code', title: 'Code mode, with your key', text: 'Your requests go straight to the provider you chose, using the API key you added. Nowhere else.' },
];

const REMOTE_AGENT = { icon: 'agent' as IconName, title: 'Agent, with a remote model', text: 'Only while “Use a remote model for Agent” is on, in Agent settings.' };

export function PrivacySection() {
  const { system, go } = useMain();
  const device = deviceWord(system?.platform);
  const [remote] = useAgentRemoteModel();
  const reaching = remote ? [...NETWORK, REMOTE_AGENT] : NETWORK;

  return (
    <SettingsSectionFrame id="privacy" title="Privacy" description="No telemetry. FlowShip sends no analytics, no crash reports, and no usage data.">
      <Panel tone="quiet" className="flex flex-col gap-1 px-4 py-4">
        <h3 className="font-pixel text-px-1 text-ink">Only these reach the internet</h3>
        <ul className="flex flex-col">
          {reaching.map((item, i) => (
            <li key={item.title}>
              {i > 0 && <Rule />}
              <div className="flex items-start gap-3 py-3">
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
      <p className="text-[13px] leading-5 text-ink-muted">
        Agent can use a remote model instead of the one on this {device}. It is {remote ? 'on' : 'off'}.{' '}
        <LinkButton onClick={() => go('settings', { section: 'agent', focus: true })}>Agent settings</LinkButton>
      </p>
    </SettingsSectionFrame>
  );
}

/* ------------------------------------------------------------ agent */

const EXECUTION: { value: AgentExecution; label: string; icon: IconName; text: (name: string) => string }[] = [
  {
    value: 'watch',
    label: 'Watch',
    icon: 'mode-watch',
    text: (name) => `Apps come forward, ${name}’s pixel cursor shows each step, and a yellow ring marks the screen while ${name} is in control. Press Esc to stop.`,
  },
  {
    value: 'ninja',
    label: 'Ninja',
    icon: 'mode-ninja',
    text: (name) => `${name} works in the background. Its own cursor moves on its own; your mouse and keyboard stay yours.`,
  },
];

export function AgentSection() {
  const { settings, updateSettings, system, go } = useMain();
  const device = deviceWord(system?.platform);
  const name = brand.assistantName;
  const value: AgentExecution = settings?.agentExecution ?? 'watch';
  const [remote, setRemote] = useAgentRemoteModel();
  const [keys, setKeys] = useState<ProviderKeyStatus[] | null>(null);
  const key = keys?.[0];
  const { models, refresh: refreshModels } = useModelList();
  const voiceModel = models.find((m) => m.kind === 'voice');

  useEffect(() => {
    let live = true;
    void bridge.code.keys().then((list) => live && setKeys(list));
    return () => {
      live = false;
    };
  }, [remote]);

  return (
    <SettingsSectionFrame id="agent" title="Agent" description={`How ${name} carries out a plan after you run it, and which model makes the plan.`}>
      <Panel tone="quiet" className="flex flex-col gap-4 px-4 py-4">
        <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
          <span id="settings-agent-execution-label" className="font-pixel text-px-1 text-ink">
            While {name} works
          </span>
          <SegmentedControl<AgentExecution>
            kind="radio"
            size="sm"
            aria-labelledby="settings-agent-execution-label"
            aria-describedby="settings-agent-execution-notes"
            disabled={!settings}
            options={EXECUTION.map((o) => ({ value: o.value, label: o.label, mark: <PixelIcon name={o.icon} /> }))}
            value={value}
            onValueChange={(agentExecution) => void updateSettings({ agentExecution })}
          />
        </div>
        <dl id="settings-agent-execution-notes" className="flex flex-col gap-3">
          {EXECUTION.map((o) => (
            <div key={o.value} className="flex flex-col gap-1">
              <dt className="font-pixel text-px-1 text-ink">{o.label}</dt>
              <dd className="text-[13px] leading-5 text-ink-muted">{o.text(name)}</dd>
            </div>
          ))}
        </dl>
      </Panel>
      <Panel tone="quiet" className="px-4 py-4">
        <PermissionSettings />
      </Panel>
      <Panel tone="quiet" className="px-4 py-4">
        <FoldersSettings />
      </Panel>
      <Panel tone="quiet" className="px-4 py-4">
        <VoiceSettings modelRow={voiceModel ? <ModelRow model={voiceModel} inUse={false} onChange={refreshModels} /> : null} />
      </Panel>
      <Panel tone="quiet" className="px-4 py-1">
        <SettingRow
          label="Use a remote model for Agent"
          description={
            <>
              <span className="mb-1.5 flex items-center gap-1.5 font-pixel text-px-1 text-ink">
                <PixelIcon name="globe" className="shrink-0" />
                Leaves your {device}
              </span>
              When on, Agent requests and the context {name} needs go to the provider of your saved Code key. Everything else stays on this {device}. Off
              unless you turn it on.
            </>
          }
          footer={
            remote && keys ? (
              key ? (
                <Note icon="key" className="pb-1">
                  Agent will use your {PROVIDERS[key.provider].name} key ({key.hint}).
                </Note>
              ) : (
                <div className="flex flex-col gap-2 pb-1">
                  <MarkNote>No Code key is saved yet, so Agent keeps using the model on this {device}.</MarkNote>
                  <p className="pl-6 text-[13px] leading-5 text-ink-muted">
                    <LinkButton onClick={() => go('code', { focus: true })}>Add a key in Code</LinkButton> to use a remote model.
                  </p>
                </div>
              )
            ) : undefined
          }
        >
          {(ids) => <RowSwitch ids={ids} checked={remote} onChange={setRemote} />}
        </SettingRow>
      </Panel>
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
                <li key={m.id}>
                  {m.name}: {m.license}.
                </li>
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
