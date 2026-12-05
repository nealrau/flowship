/*
 * The bridge for the device setup (ideas 10 and 11). Owner: builder-device.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/device.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 *
 * The rules that turn a computer and a preference into models and settings
 * live in Rust (flowship_core::device). The interface only asks for the result
 * (`info`), saves the user's answer (`setPreference`), and shows both.
 */
import { invoke } from '@tauri-apps/api/core';
import { runsOnLine, shownName } from '@/lib/model-names';

/** How the user wants this computer to perform while FlowShip runs. */
export type DevicePreference = 'quality' | 'balanced' | 'battery';

/** The models and settings the device setup last chose; a value the user later changed by hand is left alone. */
export interface DeviceApplied {
  speechEngine: string | null;
  polishModel: string | null;
  agentVoice: string | null;
}

export interface DeviceSettings {
  /** null until the setup asked. */
  preference: DevicePreference | null;
  applied: DeviceApplied;
  /** The setup's one pass ran, or was offered once after an update. */
  passOffered: boolean;
}

export const deviceDefaults: DeviceSettings = { preference: null, applied: { speechEngine: null, polishModel: null, agentVoice: null }, passOffered: false };

/** What FlowShip read about this computer. A zero means it could not be read. */
export interface DeviceSpecs {
  system: 'macos' | 'windows';
  chip: string;
  memoryGb: number;
  cores: number;
  graphics: 'apple' | 'dedicated' | 'integrated' | 'none';
  /** Memory of a separate graphics card in GB; 0 when unknown or shared with the main memory. */
  videoMemoryGb: number;
  power: 'plugged' | 'battery' | 'unknown';
  freeDiskGb: number;
}

/** A model a profile needs that is not on this computer yet. */
export interface DeviceDownload {
  id: string;
  /** Our name (brand.json, L42). */
  name: string;
  /** "Runs on <real model>, an open model (size).", for a model brand.json names. */
  runsOn?: string | null;
  sizeBytes: number;
}

/** What one preference means on this computer. */
export interface DeviceProfile {
  preference: DevicePreference;
  /** false for the profile FlowShip had before the setup asked (nothing chosen yet). */
  chosen: boolean;
  /** Our names (brand.json, L42), with the real model each runs on. */
  speechModel: { id: string; name: string; runsOn?: string | null };
  languageModel: { id: string; name: string; runsOn?: string | null };
  voice: 'phonon' | 'system';
  /** The language model's kept context, in tokens: where it starts and the most it grows to. */
  contextStart: number;
  contextMax: number;
  /** How many tokens a request to Flow's model may take beside the kept context. A longer one is not refused: it runs alone, up to 16,384 tokens, with the kept context let go for the moment. */
  requestMax: number;
  warmLanguageAtLaunch: boolean;
  languageIdleSeconds: number;
  voiceIdleSeconds: number;
  animation: 'full' | 'reduced';
  wake: 'continuous' | 'gated';
  buddyLimit: number;
  processorOnly: boolean;
  /** Everything this profile uses, in MB, and what of it is still to download. */
  downloadMb: number;
  missing: DeviceDownload[];
  /** Memory with every model loaded and a request of `requestMax` tokens running, the share this preference allows, and what stays when idle models close, in MB. */
  peakMb: number;
  budgetMb: number;
  restingMb: number;
  /** Memory for the moment a very long text runs alone (16,384 tokens, the kept context let go), and the larger share allowed for that moment, in MB. */
  longPeakMb: number;
  longBudgetMb: number;
  /** Both peaks are within their shares. False only on a computer below the 8 GB FlowShip is built for. */
  fits: boolean;
}

export interface DeviceInfo {
  specs: DeviceSpecs;
  /** What the user chose, or null before the setup asked. */
  preference: DevicePreference | null;
  /** The choice to show first for this computer. */
  recommended: DevicePreference;
  /** Flow's own language model runs on this system. False on Windows today: the profiles then leave it out of their memory and downloads, and the screens say so. */
  languageModelRuns: boolean;
  /** One profile per preference, quality first. */
  profiles: DeviceProfile[];
  /** The profile in use: the chosen preference's, or the one FlowShip had before the setup asked. Its models are the ones the person has, so a model they kept by hand is the one shown and the one asked for. */
  current: DeviceProfile;
  /** The language model Flow runs right now, or null when none is downloaded. It can differ from the chosen one while that downloads. */
  running: { id: string; name: string; runsOn?: string | null } | null;
  /** Ids of the models downloading now. */
  downloading: string[];
}

/** The answer to a change of preference. */
export interface DeviceChange {
  info: DeviceInfo;
  /** The settings the change moved, in words ("Flow's model"). Empty when nothing needed to move. */
  changed: string[];
  /** Settings the user chose by hand (or chose before this setting existed) and were left as they are. */
  kept: string[];
  /** Ids of the models this change started downloading. */
  downloading: string[];
  /** The setup's pass this change started for what the choice needs and is missing, or null. */
  install?: InstallStatus | null;
}

/** One dependency the settings in use need (src-tauri device/deps.rs, the one list). */
export interface InstallItem {
  id: string;
  /** Our name for a model (brand.json, L42); the plain name for the rest. */
  name: string;
  /** "Runs on <real model>, an open model (size).", for a model. */
  runsOn?: string | null;
  role: string;
  origin: 'download' | 'bundled' | 'installer' | 'never';
  from: string;
  sizeBytes: number;
  /** `changed`: it was installed, then changed on the disk and failed its hash, so it was moved aside and is downloaded again. */
  status: 'installed' | 'missing' | 'downloading' | 'changed';
  /** The function that waits for it, in words. */
  waits: string | null;
}

/** What the setup's pass would fetch now. */
export interface InstallPlan {
  items: InstallItem[];
  /** Bytes still to fetch. */
  totalBytes: number;
  /** Free space on the disk, or null when it could not be read. */
  freeBytes: number | null;
  /** Too little room, in words, or null. */
  spaceProblem: string | null;
  /** Models of the list that do not run on this system, with why. */
  notHere: { id: string; note: string }[];
  /** The helper programs inside the app: nothing to fetch. */
  bundled: { id: string; name: string; origin: string; from: string }[];
}

export interface InstallWaiting {
  id: string;
  name: string;
  waits: string;
  reason: string;
}

/** What the pass is doing (`install-progress`). */
export interface InstallStatus {
  phase: 'idle' | 'running' | 'done' | 'failed' | 'offline' | 'metered' | 'no-space' | 'cancelled';
  totalBytes: number;
  doneBytes: number;
  /** Names being fetched now. */
  now: string[];
  /** Names still to finish. */
  left: string[];
  /** Ids on the disk. */
  installed: string[];
  elapsedMs: number;
  failed: InstallWaiting[];
  message: string | null;
  /** How far each model of the pass is: the model list's rows show the pass's own progress. */
  items: { id: string; doneBytes: number; totalBytes: number }[];
}

/** The setup's one pass. */
export interface InstallBridge {
  plan(): Promise<InstallPlan>;
  /** Fetches what is missing. `allowMetered`: the person said to go ahead on a metered connection. */
  start(options?: { allowMetered?: boolean }): Promise<InstallStatus>;
  status(): Promise<InstallStatus>;
  cancel(): Promise<void>;
  /** After an update: the plan when the pass should be shown once, else null. */
  offer(): Promise<InstallPlan | null>;
}

/** Events this area sends to the webviews: name to payload. */
export interface DeviceEvents {
  /** The profile changed: every window follows its animation level. */
  'device-profile': { animation: 'full' | 'reduced' };
  /** The setup's pass moved. */
  'install-progress': InstallStatus;
}

/** Commands of this area, as `bridge.device`. */
export interface DeviceBridge {
  /** Reads this computer again and says what each preference means on it. */
  info(): Promise<DeviceInfo>;
  /** Saves the answer, applies it to the models and settings, and applies it again whenever it changes. */
  setPreference(preference: DevicePreference, options?: { download?: boolean }): Promise<DeviceChange>;
  install: InstallBridge;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const deviceTauri: DeviceBridge = {
  info: () => call('device_info'),
  setPreference: (preference, options) => call('device_set_preference', { preference, download: options?.download ?? false }),
  install: {
    plan: () => call('device_install_plan'),
    start: (options) => call('device_install_start', { allowMetered: options?.allowMetered ?? false }),
    status: () => call('device_install_status'),
    cancel: () => call('device_install_cancel'),
    offer: () => call('device_install_offer'),
  },
};

export const idleInstall: InstallStatus = { phase: 'idle', totalBytes: 0, doneBytes: 0, now: [], left: [], installed: [], elapsedMs: 0, failed: [], message: null, items: [] };

/** The page's motion switch (docs/design/motion.md C5): reduced animation is `data-motion="off"` on <html>. */
export function applyAnimation(level: 'full' | 'reduced'): void {
  if (typeof document === 'undefined') return;
  if (level === 'reduced') document.documentElement.setAttribute('data-motion', 'off');
  else if (document.documentElement.getAttribute('data-motion') === 'off') document.documentElement.removeAttribute('data-motion');
}

/* ------------------------------------------------------------ preview */

/** A model as the app names it: ours from brand.json, with the real model under it. */
const named = (id: string) => ({ id, name: shownName(id, id), runsOn: runsOnLine(id) ?? null });
const MOCK_MODELS = { large: named('qwen3-4b-instruct-2507'), small: named('qwen3-1.7b') };
const MOCK_SPEECH = named('parakeet-tdt-0.6b-v2');
const MOCK_GATE = { id: 'silero-vad-v6.2', name: 'Silero voice gate' };

/** The list's sizes in bytes (src-tauri device/deps.rs). A Rust test reads this object and fails when one differs. */
export const MOCK_SIZES: Record<string, number> = {
  'parakeet-tdt-0.6b-v2': 475_491_840,
  'silero-vad-v6.2': 1_241_056,
  'qwen3-4b-instruct-2507': 2_497_281_120,
  'qwen3-1.7b': 1_107_409_472,
  'phonon-31m-en': 66_075_633,
};

/** What one download fetches: a speech model comes with its voice gate. */
const downloadBytes = (id: string): number => (MOCK_SIZES[id] ?? 0) + (id === MOCK_SPEECH.id ? (MOCK_SIZES[MOCK_GATE.id] ?? 0) : 0);
const MOCK_ROLES: Record<string, { role: string; waits: string; from: string }> = {
  'parakeet-tdt-0.6b-v2': { role: 'Hears dictation in English.', waits: 'Dictation waits for it.', from: 'huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf, pinned revision' },
  'qwen3-4b-instruct-2507': { role: "Flow's on-device model for 12 GB or more: Medium cleanup, voice edits and Agent without a key.", waits: 'Medium cleanup, voice edits and Agent without a key wait for it.', from: 'huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF, pinned revision' },
  'qwen3-1.7b': { role: "Flow's on-device model for less memory or the battery choice.", waits: 'Medium cleanup, voice edits and Agent without a key wait for it.', from: 'huggingface.co/unsloth/Qwen3-1.7B-GGUF, pinned revision' },
  'phonon-31m-en': { role: "Flow's five voices for spoken replies.", waits: 'Spoken replies wait for it.', from: 'huggingface.co/gradium/phonon-31m-en and gradium/phonon-voices, pinned revisions' },
  'silero-vad-v6.2': { role: 'Keeps silence from becoming text. Fetched with each speech model, one copy shared.', waits: 'Dictation waits for it.', from: 'huggingface.co/handy-computer/silero-vad-v6.2-gguf, pinned revision' },
};
const MOCK_BUNDLED = [
  { id: 'flowship-engine', name: 'Speech and system helper', origin: 'bundled', from: 'Inside the app: Contents/MacOS/flowship-engine' },
  { id: 'flowship-voice', name: 'Voice worker', origin: 'bundled', from: 'Inside the app, beside FlowShip' },
  { id: 'flowship-mcp', name: 'Flow MCP and Chrome host', origin: 'bundled', from: 'Inside the app, beside FlowShip' },
  { id: 'flowship-llm', name: 'Language model worker', origin: 'bundled', from: 'Inside the app, beside FlowShip' },
];

/** The computer the preview pretends to be: a MacBook Pro with 16 GB, on battery. */
export const mockSpecs: DeviceSpecs = { system: 'macos', chip: 'Apple M6', memoryGb: 16, cores: 12, graphics: 'apple', videoMemoryGb: 0, power: 'battery', freeDiskGb: 214 };

/** The models the preview computer has downloaded. The preview starts with the speech model and the large model, like the mock model list. */
export type MockHave = ReadonlySet<string>;

/** The same rules as flowship_core::device, kept short, for the preview only. */
export function mockProfile(specs: DeviceSpecs, preference: DevicePreference, have: MockHave = new Set([MOCK_SPEECH.id, MOCK_MODELS.large.id, 'phonon-31m-en'])): DeviceProfile {
  const small = specs.memoryGb !== 0 && specs.memoryGb < 12;
  const gpu = specs.graphics === 'apple' || specs.graphics === 'dedicated';
  const large = !small && gpu && preference !== 'battery';
  const light = preference === 'battery' || small;
  const language = large ? MOCK_MODELS.large : MOCK_MODELS.small;
  const voice = preference === 'battery' && specs.system === 'macos' ? 'system' : 'phonon';
  const [contextStart, contextMax] = light ? [1536, 3072] : [2048, 4096];
  const requestMax = preference === 'quality' && !small ? 16384 : light ? 4096 : 12288;
  const speechMb = 629;
  const kb = large ? 158 : 123;
  const contextMb = (tokens: number) => Math.round((tokens * kb) / 1024);
  // Flow's language model does not run on Windows yet: nothing of it is loaded or downloaded there.
  const runs = specs.system === 'macos';
  const languageMb = runs ? (large ? 2382 : 1056) + 130 + (light ? contextMb(Math.max(contextMax, requestMax)) : contextMb(contextMax) + contextMb(requestMax)) : 0;
  const peakMb = 400 + speechMb + languageMb + (voice === 'phonon' ? 340 : 0) + 30;
  const share = preference === 'quality' ? 50 : preference === 'balanced' ? 40 : 35;
  const budgetMb = Math.round(((specs.memoryGb || 16) * 1024 * share) / 100);
  // A very long text: the kept context let go, a context of 16,384 tokens alone, held to three fifths of the memory for that moment.
  const longPeakMb = runs ? 400 + speechMb + (large ? 2382 : 1056) + 130 + contextMb(16384) + (voice === 'phonon' ? 340 : 0) + 30 : peakMb;
  const longBudgetMb = Math.round(((specs.memoryGb || 16) * 1024 * 60) / 100);
  const missing = [
    ...(have.has(MOCK_SPEECH.id) ? [] : [{ id: MOCK_SPEECH.id, name: MOCK_SPEECH.name, sizeBytes: downloadBytes(MOCK_SPEECH.id) }]),
    ...(!runs || have.has(language.id) ? [] : [{ id: language.id, name: language.name, sizeBytes: downloadBytes(language.id) }]),
    ...(voice === 'phonon' && !have.has('phonon-31m-en') ? [{ ...named('phonon-31m-en'), sizeBytes: downloadBytes('phonon-31m-en') }] : []),
  ];
  return {
    preference,
    chosen: true,
    speechModel: MOCK_SPEECH,
    languageModel: language,
    voice,
    contextStart,
    contextMax,
    requestMax,
    warmLanguageAtLaunch: preference !== 'battery',
    languageIdleSeconds: preference === 'quality' ? (small ? 180 : 900) : preference === 'balanced' ? (small ? 180 : 300) : 120,
    voiceIdleSeconds: preference === 'quality' ? 300 : preference === 'balanced' ? 90 : 30,
    animation: preference === 'battery' || !gpu ? 'reduced' : 'full',
    wake: light || !gpu ? 'gated' : 'continuous',
    buddyLimit: preference === 'battery' ? 2 : small ? 2 : preference === 'quality' ? 4 : 3,
    processorOnly: !gpu,
    downloadMb: 455 + (runs ? (large ? 2382 : 1056) : 0) + (voice === 'phonon' ? 66 : 0),
    missing,
    peakMb,
    budgetMb,
    restingMb: 400 + speechMb + 30,
    longPeakMb,
    longBudgetMb,
    fits: peakMb <= budgetMb && longPeakMb <= longBudgetMb,
  };
}

/** What FlowShip had before the setup asked: the large model on a computer that can hold it, as it always was. */
export function mockUnchosen(specs: DeviceSpecs, have?: MockHave): DeviceProfile {
  const base = mockProfile(specs, 'balanced', have);
  const large = specs.memoryGb === 0 || specs.memoryGb >= 12;
  const language = large ? MOCK_MODELS.large : MOCK_MODELS.small;
  return {
    ...base,
    chosen: false,
    languageModel: language,
    voice: 'phonon',
    contextStart: 2048,
    contextMax: 4096,
    requestMax: 16384,
    languageIdleSeconds: 300,
    voiceIdleSeconds: 90,
    animation: 'full',
    wake: 'continuous',
    buddyLimit: 3,
    warmLanguageAtLaunch: true,
  };
}

export function mockInfo(specs: DeviceSpecs, preference: DevicePreference | null, have?: MockHave, downloading: string[] = []): DeviceInfo {
  const profiles = (['quality', 'balanced', 'battery'] as const).map((p) => mockProfile(specs, p, have));
  const recommended: DevicePreference = !(specs.graphics === 'apple' || specs.graphics === 'dedicated') ? 'battery' : specs.memoryGb >= 24 ? 'quality' : 'balanced';
  const current = preference ? (profiles.find((p) => p.preference === preference) as DeviceProfile) : mockUnchosen(specs, have);
  const owned = have ?? new Set([MOCK_SPEECH.id, MOCK_MODELS.large.id]);
  const chosenModel = current.languageModel;
  // A smaller model stands in while the chosen one downloads; a larger one only on a computer that can hold it.
  const standIn = [MOCK_MODELS.small, MOCK_MODELS.large].find((m) => owned.has(m.id) && (m.id === chosenModel.id || m.id === MOCK_MODELS.small.id || specs.memoryGb === 0 || specs.memoryGb >= 12));
  const running = owned.has(chosenModel.id) ? chosenModel : (standIn ?? null);
  return { specs, preference, recommended, languageModelRuns: specs.system === 'macos', profiles, current, running: specs.system === 'macos' ? running : null, downloading };
}

/** How the preview sends this area's events (one signature per event, so the bridge's own emitter fits). */
export interface DeviceEmit {
  (event: 'device-profile', payload: DeviceEvents['device-profile']): void;
  (event: 'install-progress', payload: DeviceEvents['install-progress']): void;
}

/** Browser preview: answers from memory, so every screen works in a plain browser. The preview computer starts with
 * the speech model, the large model and the voices, like the mock model list; a choice that needs another model shows
 * the setup's pass at work, fetching a pretend 300 MB a second. */
export function deviceMock(emit: DeviceEmit, onDisk?: Iterable<string>): DeviceBridge {
  let preference: DevicePreference | null = null;
  // `onDisk`: what the pretend computer starts with (tests start with nothing, as a new install does).
  const have = new Set<string>(onDisk ?? [MOCK_SPEECH.id, MOCK_GATE.id, MOCK_MODELS.large.id, 'phonon-31m-en']);
  const downloading = new Set<string>();
  let status: InstallStatus = idleInstall;
  let timer: ReturnType<typeof setInterval> | undefined;
  const info = () => mockInfo(mockSpecs, preference, have, [...downloading]);
  const need = () => {
    const p = info().current;
    // One line per entry of the list, the speech model's voice gate on its own line, as the app shows them.
    const ids = [p.speechModel, MOCK_GATE, p.languageModel, ...(p.voice === 'phonon' ? [named('phonon-31m-en')] : [])];
    return ids.map((m) => ({ ...m, sizeBytes: MOCK_SIZES[m.id] ?? 0 }));
  };
  const plan = (): InstallPlan => {
    const items = need().map((m) => ({
      id: m.id,
      name: m.name,
      runsOn: 'runsOn' in m ? (m.runsOn as string | null) : null,
      role: MOCK_ROLES[m.id]?.role ?? '',
      origin: 'download' as const,
      from: MOCK_ROLES[m.id]?.from ?? '',
      sizeBytes: m.sizeBytes,
      status: have.has(m.id) ? ('installed' as const) : downloading.has(m.id) ? ('downloading' as const) : ('missing' as const),
      waits: MOCK_ROLES[m.id]?.waits ?? null,
    }));
    const totalBytes = items.filter((i) => i.status !== 'installed').reduce((sum, i) => sum + i.sizeBytes, 0);
    return { items, totalBytes, freeBytes: mockSpecs.freeDiskGb * 1_073_741_824, spaceProblem: null, notHere: [], bundled: MOCK_BUNDLED };
  };
  const startPass = (): InstallStatus => {
    if (status.phase === 'running') return status;
    const todo = need().filter((m) => !have.has(m.id));
    const total = todo.reduce((sum, m) => sum + m.sizeBytes, 0);
    const began = Date.now();
    const done = new Map<string, number>(todo.map((m) => [m.id, 0]));
    for (const m of todo) downloading.add(m.id);
    const tick = () => {
      // Three at a time, about 100 MB a second each.
      const active = todo.filter((m) => (done.get(m.id) ?? 0) < m.sizeBytes).slice(0, 3);
      for (const m of active) done.set(m.id, Math.min(m.sizeBytes, (done.get(m.id) ?? 0) + 100_000_000));
      for (const m of todo) if ((done.get(m.id) ?? 0) >= m.sizeBytes) {
        have.add(m.id);
        downloading.delete(m.id);
      }
      const left = todo.filter((m) => !have.has(m.id));
      const doneBytes = [...done.values()].reduce((a, b) => a + b, 0);
      status = {
        phase: left.length === 0 ? 'done' : 'running',
        totalBytes: total,
        doneBytes,
        now: left.slice(0, 3).map((m) => m.name),
        left: left.map((m) => m.name),
        installed: need().filter((m) => have.has(m.id)).map((m) => m.id),
        elapsedMs: Date.now() - began,
        failed: [],
        message: null,
        items: todo.map((m) => ({ id: m.id, doneBytes: done.get(m.id) ?? 0, totalBytes: m.sizeBytes })),
      };
      emit('install-progress', status);
      if (left.length === 0) clearInterval(timer);
    };
    status = { ...idleInstall, phase: total > 0 ? 'running' : 'done', totalBytes: total, left: todo.map((m) => m.name), installed: need().filter((m) => have.has(m.id)).map((m) => m.id) };
    if (total > 0) timer = setInterval(tick, 300);
    return status;
  };
  return {
    info: async () => info(),
    setPreference: async (next, options) => {
      const before = info().current;
      preference = next;
      const after = info();
      const changed: string[] = [];
      if (before.languageModel.id !== after.current.languageModel.id) changed.push("Flow's on-device model");
      if (before.voice !== after.current.voice) changed.push("Flow's voice");
      if (before.animation !== after.current.animation) emit('device-profile', { animation: after.current.animation });
      // What the choice needs is fetched by the setup's pass, as the app does (unless the caller only saves the choice for now).
      const missing = after.current.missing.map((m) => m.id);
      // Only a button that said how much downloads: no flag, or `download: false`, saves the choice alone.
      const install = options?.download !== true || missing.length === 0 ? null : startPass();
      return { info: info(), changed, kept: [], downloading: install ? missing : [], install };
    },
    install: {
      plan: async () => plan(),
      start: async () => startPass(),
      status: async () => status,
      cancel: async () => {
        clearInterval(timer);
        for (const id of downloading) downloading.delete(id);
        status = { ...status, phase: 'cancelled', now: [] };
        emit('install-progress', status);
      },
      offer: async () => null,
    },
  };
}
