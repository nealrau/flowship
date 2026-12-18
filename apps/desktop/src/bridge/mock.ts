/*
 * Browser mock of the native bridge. It simulates timings and state machines
 * closely enough to design every screen in a plain browser (pnpm dev).
 * Nothing here touches the network, the microphone, or the clipboard.
 */
import type { FlowActionKind } from '@ui/icons/flow-actions';
import type {
  ActionLogEntry, AgentExecution, AgentPlan, Bridge, BridgeEvents, BubbleSnapshot, CodeEvent, DictionaryEntry, HistoryEntry,
  ModelInfo, PermissionKind, PermissionState, PermissionStatus, PlanStep, ProviderId, ProviderKeyStatus, Settings,
  McpClient, Snippet, SpeechState, StructuredTask, SystemInfo, UsageDay, VoiceInfo,
} from './types';
import { PROVIDERS, detectProvider, maskKey } from '@/lib/providers';
import { runsOnLine, shownName } from '@/lib/model-names';
import { mockContext, mockContextSettings } from './mock-context';
import { scheduleMock } from './areas/schedule';
import { abilityDefaults, abilityMock } from './areas/abilities';
import { askMock } from './areas/ask';
import { browserDefaults, browserMock } from './areas/browser';
import { buddyDefaults, buddyMock } from './areas/buddies';
import { converseMock } from './areas/converse';
import { deviceDefaults, deviceMock } from './areas/device';
import { emergencyDefaults, emergencyMock } from './areas/emergency';
import { ghostDefaults, ghostMock } from './areas/ghost';
import { hearDefaults } from './areas/hear';
import { lessonMock } from './areas/lesson';
import { planDefaults, planMock } from './areas/plan';
import { privacyDefaults, privacyMock } from './areas/privacy';
import { providerDefaults, providerMock } from './areas/providers';
import { restrictedMock } from './areas/restricted';
import { triggerDefaults, triggerMock } from './areas/triggers';
import { updateDefaults, updatesMock } from './areas/updates';
import { browserDelivery, tuningFor, voiceDefaults, type VoiceTuning } from './areas/voices';
import { shapeSpokenTask } from '@/lib/task-shaper';
import { applyPermissions, DEFAULT_CUSTOM_RULES } from '@/lib/permissions';
import { CALENDAR_DAYS, estimateTokens, localDate, usageStats } from '@/lib/streak';
import { APPLE_VOICE, DEFAULT_VOICE, PHONON_VOICES, SAMPLE_LINE, VOICE_MODEL_BYTES, VOICE_MODEL_ID, effectiveVoice, forSpeech } from '@/lib/voices';

type Handler<K extends keyof BridgeEvents> = (payload: BridgeEvents[K]) => void;
const listeners = new Map<keyof BridgeEvents, Set<Handler<never>>>();

function emit<K extends keyof BridgeEvents>(event: K, payload: BridgeEvents[K]) {
  listeners.get(event)?.forEach((h) => (h as Handler<K>)(payload));
}

/** Flow listening during the mock's task (bridge/areas/converse.ts). */
const mockConverse = converseMock(emit);

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const id = () => Math.random().toString(36).slice(2, 10);
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

/* ---------- Seed data ---------- */

let history: HistoryEntry[] = [
  {
    id: id(), createdAt: ago(3), mode: 'dictation', app: { name: 'Slack', bundleId: 'com.tinyspeck.slackmacgap' },
    raw: 'hey ashlee um can we move the sync to three actually four and bring the q four numbers',
    text: 'Hey Ashlee, can we move the sync to 4 and bring the Q4 numbers?',
    durationMs: 5200, words: 13, language: 'en', insertedVia: 'paste', edits: ['filler words', 'backtrack', 'names from context', 'punctuation'], appKind: 'work-chat',
  },
  {
    id: id(), createdAt: ago(48), mode: 'dictation', app: { name: 'Mail', bundleId: 'com.apple.mail' },
    raw: 'thanks for the notes three things first the budget second the timeline third the hiring plan',
    text: 'Thanks for the notes. Three things:\n\n1. The budget\n2. The timeline\n3. The hiring plan',
    durationMs: 7400, words: 17, language: 'en', insertedVia: 'paste', edits: ['spoken list', 'punctuation'],
  },
  {
    id: id(), createdAt: ago(190), mode: 'command', app: { name: 'Notes', bundleId: 'com.apple.Notes' },
    raw: 'make this more formal', text: 'I would appreciate it if we could reschedule our meeting to Thursday.',
    durationMs: 1900, words: 12, language: 'en', insertedVia: 'accessibility', edits: ['voice edit'],
  },
  {
    id: id(), createdAt: ago(1500), mode: 'dictation', app: { name: 'Cursor', bundleId: 'com.todesktop.230313mzl4w4u92' },
    raw: 'add a retry with exponential backoff to fetch user scratch that to fetch profile',
    text: 'Add a retry with exponential backoff to fetchProfile.',
    durationMs: 4100, words: 9, language: 'en', insertedVia: 'paste', edits: ['backtrack', 'code names from context'],
  },
];

let dictionary: DictionaryEntry[] = [
  { id: id(), term: 'Ashlee', source: 'manual', createdAt: ago(9000) },
  { id: id(), term: 'FlowShip', source: 'manual', createdAt: ago(9000) },
  { id: id(), term: 'Tauri', source: 'learned', createdAt: ago(600) },
  { id: id(), term: 'kubectl', heardAs: 'cube cuddle', source: 'manual', createdAt: ago(4000) },
];

let snippets: Snippet[] = [
  { id: id(), trigger: 'my calendar link', expansion: 'https://cal.example.com/you/30min', createdAt: ago(9000) },
  { id: id(), trigger: 'sign off', expansion: 'Thanks so much,\nSam', createdAt: ago(5000) },
];

let settings: Settings = {
  pushKey: 'fn',
  handsFree: { doubleTap: true, withSpace: true },
  commandModifier: 'option',
  sounds: true,
  soundVolume: 0.6,
  bubble: 'while-dictating',
  cleanup: 'medium',
  backtrack: true,
  spokenFormatting: true,
  smartMode: true,
  promptMode: true,
  promptRefinement: 'auto',
  learnCorrections: true,
  styles: { personal: 'casual', work: 'formal', email: 'formal', other: 'formal' },
  language: 'auto',
  speechEngine: 'parakeet-tdt-0.6b-v2',
  polishModel: 'qwen3-4b-instruct-2507',
  historyRetentionDays: 30,
  launchAtLogin: true,
  theme: 'system',
  displayName: 'Sam',
  checkForUpdates: true,
  updateChannel: 'stable',
  agentExecution: 'watch',
  agentPace: 'fast',
  agentPermission: 'auto',
  agentCustomRules: DEFAULT_CUSTOM_RULES,
  agentFolders: ['~/Desktop', '~/Documents', '~/Downloads'],
  agentRemoteModel: false,
  mcpEnabled: false,
  mcpPermission: 'auto',
  speakReplies: true,
  agentListenDuringTasks: true,
  agentSpokenProgress: false,
  agentVoice: DEFAULT_VOICE,
  voicePace: 1.2,
  voicePaceV2: true,
  cleanupV2: true,
  agentKeysV1: true,
  context: mockContextSettings(),
  wakeEnabled: true,
  smartRequests: true,
  wakeWord: 'Hey Flow',
  obviousMode: true,
  triggers: triggerDefaults,
  ghost: ghostDefaults,
  providers: providerDefaults,
  buddies: buddyDefaults,
  plan: planDefaults,
  device: deviceDefaults,
  privacy: privacyDefaults,
  browser: browserDefaults,
  hear: hearDefaults,
  updates: updateDefaults,
  voices: voiceDefaults,
  abilities: abilityDefaults,
  emergency: emergencyDefaults,
};

const contextMock = mockContext(emit, () => settings.context);

let permissions: PermissionStatus = {
  microphone: 'not-determined',
  accessibility: 'not-determined',
  inputMonitoring: 'not-determined',
  automation: 'not-determined',
  screenRecording: 'not-determined',
  contacts: 'not-determined',
  fullDiskAccess: 'not-determined',
  globeKeyAction: 'emoji',
};

const system: SystemInfo = {
  platform: 'macos',
  appVersion: '0.2.0',
  macOS: '27.2',
  chip: 'Apple M-series',
  memoryGb: 16,
  appleIntelligence: 'available',
  offline: false,
  fullName: 'Sam Rivera',
};

let models: ModelInfo[] = [
  {
    id: 'parakeet-tdt-0.6b-v2', kind: 'speech', name: shownName('parakeet-tdt-0.6b-v2', 'Speech model'), runsOn: runsOnLine('parakeet-tdt-0.6b-v2'), source: 'download', sizeBytes: 476_732_896,
    languages: 'English', license: 'CC-BY-4.0', status: 'available', recommended: true,
    note: 'Best for English: the most accurate on names and fast enough to feel instant. By NVIDIA under CC-BY-4.0.',
  },
  {
    id: 'parakeet-tdt-0.6b-v3', kind: 'speech', name: shownName('parakeet-tdt-0.6b-v3', 'Speech model'), runsOn: runsOnLine('parakeet-tdt-0.6b-v3'), source: 'download', sizeBytes: 486_000_000,
    languages: '25 European languages', license: 'CC-BY-4.0', status: 'available',
    note: 'Best for the 25 European languages, English included. By NVIDIA under CC-BY-4.0.',
  },
  {
    id: 'whisper-large-v3-turbo', kind: 'speech', name: shownName('whisper-large-v3-turbo', 'Speech model'), runsOn: runsOnLine('whisper-large-v3-turbo'), source: 'download', sizeBytes: 537_310_752,
    languages: 'About 100 languages', license: 'MIT', status: 'available',
    note: 'Best for the languages the other two do not cover, about 100 in all. By OpenAI under MIT.',
  },
  {
    id: 'qwen3-4b-instruct-2507', kind: 'language', name: shownName('qwen3-4b-instruct-2507', 'Language model'), runsOn: runsOnLine('qwen3-4b-instruct-2507'), source: 'download', sizeBytes: 2_497_281_120,
    languages: 'English and about 100 more', license: 'Apache-2.0', status: 'ready', recommended: true,
    note: 'Best for this Mac: a 4 billion parameter open model that runs on its GPU. It fixes grammar and punctuation in dictation, edits text by voice, and plans Agent requests, all on device.',
  },
  {
    id: VOICE_MODEL_ID, kind: 'voice', name: shownName(VOICE_MODEL_ID, 'Voices'), runsOn: runsOnLine(VOICE_MODEL_ID), source: 'download', sizeBytes: VOICE_MODEL_BYTES,
    languages: 'English (US and UK)', license: 'Apache-2.0', status: 'available', recommended: true,
    note: 'Five voices for Agent replies: Hadley, Preston, Hugh, Bryony, and Zoey. Runs on your Mac. Until it is here, Flow uses the Mac voice.',
  },
];

// "?log=40" in the address starts the Activity page with that many past actions, to design paging.
/* ---------- A preview screen task: Flow works through problems and reads notes between actions ---------- */

let runningTask: string | null = null;
let taskNotes: string[] = [];

async function runScreenTask(plan: AgentPlan, task: AgentPlan['steps'][number], mode: AgentExecution, spot: (i: number) => { x: number; y: number }): Promise<AgentPlan> {
  const planId = plan.id;
  runningTask = planId;
  taskNotes = [];
  // "?worked=6" starts the clock six minutes ago, to see the rainbow ring.
  const worked = typeof location === 'undefined' ? NaN : Number.parseFloat(new URLSearchParams(location.search).get('worked') ?? '');
  emit('agent-working', { active: true, planId, mode, since: Date.now() - (Number.isFinite(worked) ? worked * 60_000 : 0) });
  mockConverse.task(true);
  task.status = 'running';
  emit('agent-plan', { ...plan });
  const say = (text: string) => emit('agent-task', { kind: 'say', planId, text });
  let n = 0;
  // Each step names its action, as the native side does (agent/types.rs ActionKind), so the preview shows its animation.
  const step = async (title: string, i: number, ms = 1400, kind: FlowActionKind = 'click') => {
    const sid = `t${++n}`;
    emit('agent-task', { kind: 'step', planId, id: sid, title, status: 'running', action: kind });
    if (kind === 'read') await wait(ms);
    else {
      const at = spot(i);
      emit('agent-visual', { active: true, mode, label: title, cursor: { ...at, action: 'click', kind }, target: { x: at.x - 60, y: at.y - 12, width: 120, height: 24 } });
      await wait(ms);
    }
    emit('agent-task', { kind: 'step', planId, id: sid, title, status: 'done' });
    emit('agent-visual', { active: false, mode });
  };
  const notes = async () => {
    const came = taskNotes.splice(0);
    for (const note of came) {
      if (/undo/i.test(note)) {
        say(`You asked me to undo that. Putting back my last answer.`);
        await step('Pressing cmd+z', 1, 1400, 'keys');
      } else say(`Got your note: "${note}". Doing that next.`);
    }
  };
  say('I found the DeltaMath tab in Safari and will work through the problems there.');
  for (let p = 1; p <= 40 && !stoppedPlans.has(planId); p++) {
    await notes();
    if (stoppedPlans.has(planId)) break;
    say(`Problem ${p}: 3x + ${p} = ${3 * p + p}, so 3x = ${3 * p} and x = ${p}.`);
    if (p === 1) await step('Reading the screen', p, 1400, 'read');
    await step(`Typing ${p} in the answer box`, p, 1400, 'type');
    await notes();
    if (stoppedPlans.has(planId)) break;
    await step('Pressing Submit Answer', p + 1, 1400, 'click');
    await wait(2500);
  }
  const stopped = stoppedPlans.has(planId);
  task.status = stopped ? 'skipped' : 'done';
  task.result = stopped ? 'Stopped.' : 'Done with the assignment.';
  emit('agent-task', { kind: 'done', planId, ok: !stopped, text: task.result });
  emit('agent-working', { active: false, planId, mode, since: 0 });
  mockConverse.task(false);
  runningTask = null;
  emit('agent-plan', { ...plan });
  return plan;
}

let actionLog: ActionLogEntry[] = (() => {
  const asked = typeof location === 'undefined' ? NaN : Number.parseInt(new URLSearchParams(location.search).get('log') ?? '', 10);
  const outcomes: ActionLogEntry['outcome'][] = ['done', 'done', 'failed', 'denied', 'undone'];
  return Array.from({ length: Number.isFinite(asked) ? Math.max(0, Math.min(500, asked)) : 0 }, (_, i) => ({
    id: `seed-${i}`,
    at: new Date(Date.now() - i * 7 * 60_000).toISOString(),
    planId: `seed-plan-${Math.floor(i / 4)}`,
    stepId: `s${i % 4}`,
    description: i % 3 === 0 ? `Clicked Submit on problem ${i + 1} in Safari` : i % 3 === 1 ? `Typed the answer to problem ${i + 1}` : `Opened the DeltaMath tab`,
    outcome: outcomes[i % outcomes.length] ?? 'done',
    undoable: i % 5 === 0,
    ...(i % 7 === 3 ? { client: 'Claude Code' } : {}),
  }));
})();
const downloadTimers = new Map<string, ReturnType<typeof setInterval>>();
const stoppedPlans = new Set<string>();
const plans = new Map<string, AgentPlan>();
let keys: ProviderKeyStatus[] = [];
let onboarded = false;

/* ---------- Dictation simulation ---------- */

let bubble: BubbleSnapshot = { state: 'hidden' };
let dictationToken = 0;
let learnedDemoShown = false;
let levelTimer: ReturnType<typeof setInterval> | undefined;
let startedAt = 0;
const SAMPLE = 'hey ashlee um can we move the sync to three actually four';

function setBubble(next: BubbleSnapshot) {
  bubble = next;
  emit('bubble', next);
}

function stopLevels() {
  if (levelTimer) clearInterval(levelTimer);
  levelTimer = undefined;
  emit('level', 0);
}

function startLevels() {
  stopLevels();
  let t = 0;
  levelTimer = setInterval(() => {
    t += 1;
    // Speech-like envelope: syllable bursts with pauses.
    const syllable = Math.max(0, Math.sin(t * 0.9)) * (0.55 + 0.45 * Math.sin(t * 0.13));
    const level = t % 37 > 30 ? 0.04 : Math.min(1, 0.08 + syllable * (0.7 + Math.random() * 0.3));
    emit('level', level);
    const words = SAMPLE.split(' ');
    const shown = Math.min(words.length, Math.floor(t / 4));
    setBubble({ ...bubble, partial: words.slice(0, shown).join(' '), elapsedMs: Date.now() - startedAt });
  }, 33);
}

function mockProcess(raw: string): { text: string; edits: string[] } {
  const edits: string[] = [];
  let text = raw;
  const fillers = /\b(um+|uh+|erm|you know|like,)\s*/gi;
  if (fillers.test(text)) {
    text = text.replace(fillers, '');
    edits.push('filler words');
  }
  const back = /\b(\w+)\s+(?:actually|no wait|scratch that|i mean)\s+(\w+)/i;
  if (settings.backtrack && back.test(text)) {
    text = text.replace(back, '$2');
    edits.push('backtrack');
  }
  for (const d of dictionary) {
    const re = new RegExp(`\\b${(d.heardAs ?? d.term).replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\b`, 'gi');
    if (re.test(text)) {
      text = text.replace(re, d.term);
      edits.push('dictionary');
    }
  }
  const numbers: Record<string, string> = { one: '1', two: '2', three: '3', four: '4', five: '5' };
  text = text.replace(/\bto (one|two|three|four|five)\b/gi, (_, n: string) => `to ${numbers[n.toLowerCase()]}`);
  text = text.charAt(0).toUpperCase() + text.slice(1);
  if (!/[.!?]$/.test(text)) text += /^(can|could|would|will|is|are|do|does|what|why|how|when|where)\b/i.test(text) ? '?' : '.';
  edits.push('punctuation');
  return { text, edits };
}

async function finishDictation() {
  stopLevels();
  const raw = bubble.partial ?? SAMPLE;
  setBubble({ state: 'processing', targetApp: { name: 'Slack', bundleId: 'com.tinyspeck.slackmacgap' } });
  await wait(650);
  const { text, edits } = mockProcess(raw);
  const entry: HistoryEntry = {
    id: id(), createdAt: new Date().toISOString(), mode: 'dictation', app: { name: 'Slack', bundleId: 'com.tinyspeck.slackmacgap' },
    raw, text, durationMs: Date.now() - startedAt, words: text.split(/\s+/).length, language: 'en', insertedVia: 'paste', edits,
  };
  history = [entry, ...history];
  emit('history', entry);
  recordUsage(entry.text, entry.durationMs);
  // Simulate learning from a correction a few seconds after the first dictation.
  if (!learnedDemoShown && settings.learnCorrections) {
    learnedDemoShown = true;
    setTimeout(() => {
      const learned: DictionaryEntry = { id: id(), term: 'Priya', heardAs: 'pre', source: 'learned', createdAt: new Date().toISOString() };
      dictionary = [learned, ...dictionary];
      emit('learned-word', learned);
    }, 4000);
  }
  setBubble({ state: 'inserted', message: text });
  await wait(1200);
  setBubble({ state: 'hidden' });
}

/* ---------- Agent simulation ---------- */

function adBlockerPlan(request: string): AgentPlan {
  const steps: PlanStep[] = [
    { id: 's1', title: 'Find your default browser', tool: 'system.default_browser', risk: 'read', needsApproval: false, status: 'pending' },
    { id: 's2', title: 'Choose a well-regarded blocker for that browser', detail: 'Pick from FlowShip\'s curated list and say why.', tool: 'knowledge.extensions', risk: 'read', needsApproval: false, status: 'pending' },
    { id: 's3', title: 'Open the official store page', tool: 'open.url', risk: 'read', needsApproval: false, status: 'pending', args: { url: 'https://apps.apple.com/app/id6745342698' } },
    { id: 's4', title: 'Install the extension', detail: 'You click Get or Add in the store. FlowShip never installs on its own.', tool: 'handoff.install', risk: 'install', needsApproval: true, status: 'pending', args: { url: 'https://apps.apple.com/app/id6745342698' } },
  ];
  return {
    id: id(), request, model: 'Apple on-device language model', createdAt: new Date().toISOString(),
    summary: 'Install a trusted ad blocker in your default browser.',
    reasoning: 'Your default browser decides which store to use. Installing software changes your Mac, so the last step waits for you.',
    reply: "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page. You'll click Install yourself.",
    steps,
  };
}

/* ---------- Code simulation ---------- */

async function runCodeSession(sessionId: string) {
  const send = (event: CodeEvent) => emit('code-event', { sessionId, event });
  await wait(400);
  send({ kind: 'assistant-text', text: 'I will look at how the fetch helper handles failures first.' });
  await wait(500);
  send({ kind: 'tool-request', id: 'r1', tool: 'read_file', summary: 'Read src/api/client.ts', path: 'src/api/client.ts', risk: 'read' });
  await wait(300);
  send({ kind: 'tool-result', id: 'r1', ok: true, output: 'export async function fetchProfile(id: string) {\n  const res = await fetch(`/api/profile/${id}`);\n  return res.json();\n}' });
  await wait(600);
  send({
    kind: 'tool-request', id: 'r2', tool: 'edit_file', summary: 'Add retry with backoff to fetchProfile', path: 'src/api/client.ts', risk: 'change',
    diff: '@@ -1,4 +1,12 @@\n-export async function fetchProfile(id: string) {\n-  const res = await fetch(`/api/profile/${id}`);\n-  return res.json();\n-}\n+export async function fetchProfile(id: string, attempts = 3) {\n+  for (let i = 0; i < attempts; i++) {\n+    const res = await fetch(`/api/profile/${id}`);\n+    if (res.ok) return res.json();\n+    await new Promise((r) => setTimeout(r, 2 ** i * 250));\n+  }\n+  throw new Error(`profile ${id} failed after ${attempts} attempts`);\n+}',
  });
}

/* ---------- Updates simulation ---------- */

// The updater pretends to check, download and relaunch (bridge/areas/updates.ts).
const updatesApi = updatesMock((status) => emit('update', status), () => settings.updateChannel);

/* ---------- Voice simulation ---------- */

// Speaks with the browser's on-device voices only (never network voices), so the preview can be
// heard. Without one, captions still advance at a natural pace in silence.
let speaking: SpeechState | null = null;
let speechTimer: ReturnType<typeof setTimeout> | undefined;

/** A little pitch spread so the five voices are told apart in the preview. */
const PREVIEW_PITCH: Record<string, number> = {
  'phonon-hadley': 1, 'phonon-preston': 0.8, 'phonon-hugh': 0.9, 'phonon-bryony': 1.05, 'phonon-zoey': 1.2, 'apple-system': 1,
};

function voiceList(): VoiceInfo[] {
  const modelReady = models.some((m) => m.id === VOICE_MODEL_ID && m.status === 'ready');
  return [...PHONON_VOICES.map((v) => ({ ...v, ready: modelReady })), { ...APPLE_VOICE, ready: true }];
}

/**
 * Flow never speaks in a robotic voice. The browser's on-device voices are only used when one
 * of Apple's natural (Premium or Enhanced) voices is installed; otherwise the preview stays
 * silent and the captions advance on their own. The app itself speaks with the Phonon voices.
 */
function browserVoice(locale: string): SpeechSynthesisVoice | undefined {
  if (typeof speechSynthesis === 'undefined') return undefined;
  const natural = speechSynthesis.getVoices().filter((v) => v.localService && /\((Premium|Enhanced)\)/i.test(v.name));
  const want = locale === 'system' ? navigator.language : locale;
  return natural.find((v) => v.lang.replace('_', '-') === want) ?? natural.find((v) => v.lang.startsWith('en'));
}

function stopSpeech() {
  clearTimeout(speechTimer);
  if (typeof speechSynthesis !== 'undefined') speechSynthesis.cancel();
  if (speaking) emit('speech', { ...speaking, state: 'stopped', range: undefined });
  speaking = null;
}

/** Says `raw` in the chosen voice, tuned as that voice is saved or as `tuning` says (pace, pitch and volume; the browser has no expressiveness). */
function speakText(speechId: string, raw: string, chosen: string, tuning: VoiceTuning = tuningFor(settings.voices, chosen)) {
  stopSpeech();
  const text = forSpeech(raw);
  if (!text) return;
  const voice = effectiveVoice(chosen, voiceList());
  const state: SpeechState = { id: speechId, text, state: 'speaking', voiceId: voice.id };
  speaking = state;
  emit('speech', state);
  const words = [...text.matchAll(/\S+/g)].map((m) => [m.index ?? 0, (m.index ?? 0) + m[0].length] as [number, number]);
  const finish = () => {
    if (speaking !== state) return;
    speaking = null;
    emit('speech', { ...state, state: 'done', range: undefined });
  };
  const local = browserVoice(voice.locale);
  if (local) {
    const u = new SpeechSynthesisUtterance(text);
    u.voice = local;
    const delivery = browserDelivery(tuning);
    u.rate = delivery.rate;
    u.pitch = Math.min(2, (PREVIEW_PITCH[voice.id] ?? 1) * delivery.pitch);
    u.volume = delivery.volume;
    u.onboundary = (e) => {
      if (speaking !== state || e.name !== 'word') return;
      const w = words.find(([start, end]) => e.charIndex >= start && e.charIndex < end) ?? words.find(([start]) => start >= e.charIndex);
      if (w) emit('speech', { ...state, range: w });
    };
    u.onend = finish;
    u.onerror = finish;
    speechSynthesis.speak(u);
    return;
  }
  let i = 0;
  const msPerWord = 60_000 / (165 * tuning.pace);
  const tick = () => {
    if (speaking !== state) return;
    const w = words[i++];
    if (!w) return finish();
    emit('speech', { ...state, range: w });
    speechTimer = setTimeout(tick, msPerWord);
  };
  tick();
}

/** Sets what Flow says about a plan, shows it, and speaks it when spoken replies are on. */
function sayAboutPlan(plan: AgentPlan, reply: string) {
  plan.reply = reply;
  emit('agent-plan', { ...plan });
  if (settings.speakReplies) speakText(plan.id, reply, settings.agentVoice);
}

const lowerFirst = (t: string) => t.charAt(0).toLowerCase() + t.slice(1);

/* ---------- Usage simulation ---------- */

// A believable past so the streak, the fire, and the calendar can be designed in the browser:
// a six-day run up to yesterday, and scattered days before it. Today lights up on the first dictation.
// "?streak=120" in the address sets the run, to see each flame (7 blaze, 30 violet, 60 blue, 100 rainbow).
const usageDays = new Map<string, UsageDay>();
(() => {
  const now = new Date();
  const asked = typeof location === 'undefined' ? NaN : Number.parseInt(new URLSearchParams(location.search).get('streak') ?? '', 10);
  const run = Number.isFinite(asked) && asked >= 0 ? Math.min(asked, 400) : 6;
  for (let i = Math.max(CALENDAR_DAYS, run); i >= 1; i--) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
    const active = i <= run || (i > run + 1 && (i * 7) % 5 < 2);
    if (!active) continue;
    const words = 120 + ((i * 97) % 640);
    usageDays.set(localDate(d), { date: localDate(d), words, tokens: Math.ceil(words * 1.35), seconds: Math.round(words / 2.4) });
  }
})();

function recordUsage(text: string, durationMs: number) {
  const date = localDate(new Date());
  const prev = usageDays.get(date) ?? { date, words: 0, tokens: 0, seconds: 0 };
  const words = text.trim() ? text.trim().split(/\s+/).length : 0;
  usageDays.set(date, { date, words: prev.words + words, tokens: prev.tokens + estimateTokens(text), seconds: prev.seconds + Math.round(durationMs / 1000) });
  emit('stats', usageStats([...usageDays.values()]));
}

/* ---------- Flow MCP simulation ---------- */

// Turning on "Let other agents use Flow" brings a pretend Claude Code asking to connect, so the
// approval card, the client list, and the labeled Watch ring can be designed in the browser.
let mcpClients: McpClient[] = [];
let mcpDemoTimer: ReturnType<typeof setTimeout> | undefined;
const mcpStopped = new Set<string>();

function setMcpClient(next: McpClient) {
  mcpClients = [next, ...mcpClients.filter((c) => c.id !== next.id)];
  emit('mcp-client', next);
}

function startMcpDemo() {
  clearTimeout(mcpDemoTimer);
  if (mcpClients.length > 0) return;
  mcpDemoTimer = setTimeout(() => {
    if (!settings.mcpEnabled) return;
    setMcpClient({ id: 'claude-code', name: 'Claude Code', version: '2.1', status: 'waiting', firstSeen: new Date().toISOString(), actions: 0 });
  }, 2500);
}

// An action another agent asks for that pauses for your OK arrives as a one-step plan whose id
// starts with "mcp-", the same shape as approval_plan in src-tauri/src/mcp/mod.rs (the client's
// name is in `model`). approve and deny answer it; after two minutes it stops waiting.
const MCP_APPROVAL_WAIT_MS = 120_000;
const mcpAsks = new Map<string, { plan: AgentPlan; settle: (allow: boolean | null) => void }>();
let mcpAskSeq = 0;
let mcpAskedOnce = false;

function mcpApprovalPlan(planId: string, client: string, title: string, tool: string, reason: string, status: PlanStep['status'], result?: string): AgentPlan {
  const what = lowerFirst(title);
  return {
    id: planId,
    request: `${client} asked Flow to ${what}.`,
    summary: `${client} wants Flow to ${what}.`,
    reply: `${client} wants me to ${what}. ${reason}`,
    steps: [{ id: 's1', title, tool, risk: 'change', needsApproval: true, status, verdict: 'pause', reason, ...(result ? { result } : {}) }],
    model: client,
    createdAt: new Date().toISOString(),
  };
}

/** Asks you about one action. Resolves true (yes), false (no), or null (no answer in time, or stopped). */
function askAboutAction(client: McpClient, title: string, tool: string, reason: string): Promise<boolean | null> {
  const planId = `mcp-${++mcpAskSeq}`;
  const waiting = mcpApprovalPlan(planId, client.name, title, tool, reason, 'waiting-approval');
  emit('agent-plan', waiting);
  if (settings.speakReplies) speakText(planId, `${client.name} wants me to ${lowerFirst(title)}. ${reason} Is that OK?`, settings.agentVoice);
  return new Promise((resolve) => {
    const settle = (allow: boolean | null) => {
      clearTimeout(timer);
      if (!mcpAsks.delete(planId)) return;
      const [status, result]: [PlanStep['status'], string] =
        allow === true ? ['done', 'You said yes.'] : allow === false ? ['skipped', 'You said no.'] : ['skipped', 'This is no longer waiting.'];
      emit('agent-plan', mcpApprovalPlan(planId, client.name, title, tool, reason, status, result));
      resolve(allow);
    };
    const timer = setTimeout(() => settle(null), MCP_APPROVAL_WAIT_MS);
    mcpAsks.set(planId, { plan: waiting, settle });
  });
}

function answerMcpAction(planId: string, stepId: string, allow: boolean): PlanStep {
  const ask = mcpAsks.get(planId);
  if (!ask) throw new Error('This request is no longer waiting.');
  const step = ask.plan.steps.find((s) => s.id === stepId) ?? ask.plan.steps[0];
  if (!step) throw new Error('unknown step');
  ask.settle(allow);
  return { ...step, status: allow ? 'done' : 'skipped', result: allow ? 'You said yes.' : 'You said no.' };
}

async function runMcpDemo(client: McpClient) {
  const mode = settings.agentExecution;
  const label = `${client.name} is using Flow`;
  const steps: [string, number, number, 'move' | 'point' | 'click'][] = [
    ['Reading the front window', 0.3, 0.25, 'move'],
    ['Pressing Export', 0.62, 0.18, 'point'],
    ['Pressing Export', 0.62, 0.18, 'click'],
  ];
  mcpStopped.delete(client.id);
  for (const [what, fx, fy, action] of steps) {
    if (mcpStopped.has(client.id) || !settings.mcpEnabled || mcpClients.find((c) => c.id === client.id)?.status !== 'allowed') break;
    const spot = { x: Math.round(window.innerWidth * fx), y: Math.round(window.innerHeight * fy) };
    // The first time, pressing Export pauses for your OK (Auto mode treats a press as risky enough to ask).
    if (action === 'click' && !mcpAskedOnce) {
      mcpAskedOnce = true;
      emit('agent-visual', { active: true, mode, client: client.name, label: `${label}: Waiting for your OK`, cursor: { ...spot, action: 'think' } });
      const answer = await askAboutAction(client, 'Press "Export" in Preview', 'ui.press', 'Pressing a button can save, send, or change things, so Flow checks with you first.');
      if (answer !== true) {
        emit('agent-visual', { active: false, mode });
        const description = answer === false ? 'Did not press "Export" in Preview: you said no.' : 'Did not press "Export" in Preview: no answer in 2 minutes.';
        actionLog = [{ id: id(), at: new Date().toISOString(), planId: 'mcp', stepId: 'press', description, outcome: 'denied', undoable: false, client: client.name }, ...actionLog];
        setMcpClient({ ...client, lastSeen: new Date().toISOString() });
        return;
      }
    }
    emit('agent-visual', { active: true, mode, client: client.name, label: `${label}: ${what}`, cursor: { ...spot, action } });
    await wait(900);
  }
  emit('agent-visual', { active: false, mode });
  if (mcpStopped.has(client.id)) {
    actionLog = [{ id: id(), at: new Date().toISOString(), planId: 'mcp', stepId: 'press', description: `You stopped ${client.name}.`, outcome: 'denied', undoable: false, client: client.name }, ...actionLog];
    return;
  }
  actionLog = [{ id: id(), at: new Date().toISOString(), planId: 'mcp', stepId: 'press', description: 'Pressed Export in Preview', outcome: 'done', undoable: false, client: client.name }, ...actionLog];
  setMcpClient({ ...client, actions: client.actions + 1, lastSeen: new Date().toISOString() });
}

/* ---------- The mock bridge ---------- */

const permissionDelay = 700;

export const mockBridge: Bridge = {
  native: false,
  on(event, handler) {
    let set = listeners.get(event);
    if (!set) listeners.set(event, (set = new Set()));
    set.add(handler as Handler<never>);
    return () => set?.delete(handler as Handler<never>);
  },
  dictation: {
    async start(options) {
      dictationToken++;
      startedAt = Date.now();
      setBubble({ state: options?.command ? 'command' : options?.handsFree ? 'handsfree' : 'listening', partial: '', elapsedMs: 0 });
      startLevels();
    },
    async stop() {
      if (bubble.state === 'listening' || bubble.state === 'handsfree' || bubble.state === 'command') await finishDictation();
    },
    async cancel() {
      stopLevels();
      const token = ++dictationToken;
      setBubble({ state: 'cancelled' });
      await wait(700);
      if (token === dictationToken && bubble.state === 'cancelled') setBubble({ state: 'hidden' });
    },
    async undo() {
      if (bubble.state !== 'cancelled') return;
      await finishDictation();
    },
    async copyLast() {},
    async action() {
      if (bubble.state === 'error' && bubble.action) setBubble({ state: 'hidden' });
    },
    async snapshot() {
      return bubble;
    },
    async process(raw) {
      return mockProcess(raw);
    },
  },
  history: {
    async list(q) {
      const needle = q?.query?.toLowerCase().trim();
      const rows = needle ? history.filter((h) => `${h.text} ${h.raw} ${h.app?.name ?? ''}`.toLowerCase().includes(needle)) : history;
      return rows.slice(0, q?.limit ?? 200);
    },
    async remove(entryId) {
      history = history.filter((h) => h.id !== entryId);
    },
    async clear() {
      history = [];
    },
    async copy() {},
  },
  dictionary: {
    async list() {
      return dictionary;
    },
    async upsert(entry) {
      const existing = entry.id ? dictionary.find((d) => d.id === entry.id) : undefined;
      const next: DictionaryEntry = { id: existing?.id ?? id(), createdAt: existing?.createdAt ?? new Date().toISOString(), term: entry.term, heardAs: entry.heardAs, source: entry.source };
      dictionary = existing ? dictionary.map((d) => (d.id === next.id ? next : d)) : [next, ...dictionary];
      return next;
    },
    async remove(entryId) {
      dictionary = dictionary.filter((d) => d.id !== entryId);
    },
  },
  snippets: {
    async list() {
      return snippets;
    },
    async upsert(s) {
      const existing = s.id ? snippets.find((x) => x.id === s.id) : undefined;
      const next: Snippet = { id: existing?.id ?? id(), createdAt: existing?.createdAt ?? new Date().toISOString(), trigger: s.trigger, expansion: s.expansion };
      snippets = existing ? snippets.map((x) => (x.id === next.id ? next : x)) : [next, ...snippets];
      return next;
    },
    async remove(snippetId) {
      snippets = snippets.filter((s) => s.id !== snippetId);
    },
  },
  settings: {
    async get() {
      return settings;
    },
    async set(patch) {
      const channelChanged = patch.updateChannel && patch.updateChannel !== settings.updateChannel;
      const mcpTurnedOn = patch.mcpEnabled === true && !settings.mcpEnabled;
      const contextBefore = settings.context;
      // Like the app: a voice's tuning merges into the others, and the old pace field follows the chosen voice.
      const voices = { ...settings.voices, ...patch.voices, tuning: { ...settings.voices.tuning, ...patch.voices?.tuning } };
      settings = { ...settings, ...patch, context: { ...settings.context, ...patch.context }, voices };
      settings.voicePace = tuningFor(settings.voices, settings.agentVoice).pace;
      if (patch.context) contextMock.settingsChanged(contextBefore, settings.context);
      if (channelChanged) void updatesApi.channelChanged();
      if (mcpTurnedOn) startMcpDemo();
      if (patch.mcpEnabled === false) clearTimeout(mcpDemoTimer);
      return settings;
    },
  },
  context: contextMock.api,
  system: {
    async info() {
      return system;
    },
    async permissions() {
      return permissions;
    },
    async requestPermission(kind: PermissionKind): Promise<PermissionState> {
      await wait(permissionDelay);
      permissions = { ...permissions, [kind]: 'granted' };
      emit('permissions', permissions);
      return 'granted';
    },
    async fixGlobeKey() {
      await wait(400);
      permissions = { ...permissions, globeKeyAction: 'do-nothing' };
      emit('permissions', permissions);
      return permissions;
    },
    async openSettingsPane(pane) {
      if (pane === 'keyboard') {
        await wait(permissionDelay);
        permissions = { ...permissions, globeKeyAction: 'do-nothing' };
        emit('permissions', permissions);
      } else if (pane === 'fullDiskAccess') {
        // No prompt exists for it: the preview pretends the switch was turned on.
        await wait(permissionDelay);
        permissions = { ...permissions, fullDiskAccess: 'granted' };
        emit('permissions', permissions);
      }
    },
    async completeOnboarding() {
      onboarded = true;
    },
    async onboardingDone() {
      return onboarded;
    },
  },
  models: {
    async list() {
      return models;
    },
    async download(modelId) {
      models = models.map((m) => (m.id === modelId ? { ...m, status: 'downloading', progress: 0 } : m));
      clearInterval(downloadTimers.get(modelId));
      let p = 0;
      const timer = setInterval(() => {
        p = Math.min(1, p + 0.04 + Math.random() * 0.05);
        const status = p >= 1 ? 'ready' : 'downloading';
        models = models.map((m) => (m.id === modelId ? { ...m, status, progress: p } : m));
        emit('model-progress', { id: modelId, progress: p, status });
        if (p >= 1) {
          clearInterval(timer);
          downloadTimers.delete(modelId);
        }
      }, 180);
      downloadTimers.set(modelId, timer);
    },
    async cancel(modelId) {
      clearInterval(downloadTimers.get(modelId));
      downloadTimers.delete(modelId);
      models = models.map((m) => (m.id === modelId ? { ...m, status: 'available', progress: undefined } : m));
      emit('model-progress', { id: modelId, progress: 0, status: 'available' });
    },
    async remove(modelId) {
      models = models.map((m) => (m.id === modelId ? { ...m, status: 'available', progress: undefined } : m));
      emit('model-progress', { id: modelId, progress: 0, status: 'available' });
    },
  },
  agent: {
    async plan(request) {
      await wait(900);
      const plan = /deltamath|homework|assignment|music theory/i.test(request)
        ? {
            id: id(), request, model: 'Claude, with your Anthropic key', createdAt: new Date().toISOString(),
            summary: request,
            steps: [{ id: 's1', title: request, tool: 'screen.task', risk: 'read' as const, needsApproval: false, status: 'pending' as const }],
          }
        : /ad ?block/i.test(request)
        ? adBlockerPlan(request)
        : /tidy|organi[sz]e|screenshots/i.test(request)
        ? {
            id: id(), request, model: 'Apple on-device language model', createdAt: new Date().toISOString(),
            summary: 'Move screenshots from Downloads into a Screenshots folder.',
            reply: "I'll make a Screenshots folder in Downloads and move your four screenshots into it.",
            steps: [
              { id: 's1', title: 'List files in Downloads', tool: 'files.list', risk: 'read' as const, needsApproval: false, status: 'pending' as const, args: { path: '~/Downloads' } },
              { id: 's2', title: 'Make a Screenshots folder', tool: 'files.make_folder', risk: 'change' as const, needsApproval: true, status: 'pending' as const, args: { folder: '~/Downloads/Screenshots' } },
              { id: 's3', title: 'Move 4 screenshots into it', tool: 'files.move', risk: 'change' as const, needsApproval: true, status: 'pending' as const, args: { from: '~/Downloads', to: '~/Downloads/Screenshots' } },
            ],
          }
        : {
            id: id(), request, model: 'Apple on-device language model', createdAt: new Date().toISOString(),
            summary: `Help with: ${request}`,
            steps: [{ id: 's1', title: 'Open the right app', tool: 'open.app', risk: 'read' as const, needsApproval: false, status: 'pending' as const }],
          };
      plan.steps = applyPermissions(plan.steps, settings.agentPermission, settings.agentCustomRules);
      plans.set(plan.id, plan);
      sayAboutPlan(plan, plan.reply ?? plan.summary);
      return plan;
    },
    async run(planId) {
      const plan = plans.get(planId);
      if (!plan) throw new Error('unknown plan');
      stoppedPlans.delete(planId);
      // The permission mode may have changed since planning; pending steps follow the current one.
      const decided = applyPermissions(plan.steps, settings.agentPermission, settings.agentCustomRules);
      plan.steps.forEach((s, i) => {
        const d = decided[i];
        if (s.status === 'pending' && d) Object.assign(s, { verdict: d.verdict, reason: d.reason, needsApproval: d.needsApproval });
      });
      const mode = settings.agentExecution;
      const spot = (i: number) => ({ x: Math.round(window.innerWidth * (0.25 + 0.17 * (i % 4))), y: Math.round(window.innerHeight * (0.3 + 0.12 * (i % 3))) });
      const task = plan.steps.length === 1 && plan.steps[0]?.tool === 'screen.task' ? plan.steps[0] : null;
      if (task && task.status === 'pending') return runScreenTask(plan, task, mode, spot);
      for (const [i, step] of plan.steps.entries()) {
        if (stoppedPlans.has(planId)) break;
        if (step.status !== 'pending') continue;
        if (step.verdict === 'block') {
          step.status = 'skipped';
          step.result = step.reason;
          actionLog = [{ id: id(), at: new Date().toISOString(), planId, stepId: step.id, description: `Blocked: ${step.title}. ${step.reason ?? ''}`.trim(), outcome: 'denied', undoable: false }, ...actionLog];
          emit('agent-plan', { ...plan });
          continue;
        }
        emit('agent-visual', { active: true, mode, label: step.title, cursor: { ...spot(i), action: step.needsApproval ? 'think' : 'move' } });
        if (step.needsApproval) {
          step.status = 'waiting-approval';
          sayAboutPlan(plan, `I need your OK to ${lowerFirst(step.title)}. ${step.reason ?? ''}`.trim());
          break;
        }
        step.status = 'running';
        emit('agent-plan', { ...plan });
        await wait(700);
        step.status = 'done';
        step.result =
          step.tool === 'system.default_browser' ? 'Safari'
          : step.tool === 'knowledge.extensions' ? 'uBlock Origin Lite: free and open source, from the author of uBlock Origin, and its declarative rules use no CPU while you browse.'
          : step.tool === 'open.url' ? 'Opened the App Store page for uBlock Origin Lite.'
          : step.tool === 'handoff.install' ? 'Opened the store page. Click Install there yourself; FlowShip never installs on its own.'
          : 'Done';
        const undoable = step.tool.startsWith('files.') && step.tool !== 'files.list';
        actionLog = [{ id: id(), at: new Date().toISOString(), planId, stepId: step.id, description: step.result, outcome: 'done', undoable }, ...actionLog];
        emit('agent-visual', { active: true, mode, label: step.title, cursor: { ...spot(i), action: 'click' } });
        emit('agent-plan', { ...plan });
      }
      const waiting = plan.steps.some((s) => s.status === 'waiting-approval');
      if (!waiting) {
        emit('agent-visual', { active: false, mode });
        if (!stoppedPlans.has(planId)) {
          const last = [...plan.steps].reverse().find((s) => s.status === 'done');
          const blocked = plan.steps.some((s) => s.verdict === 'block');
          const outcome = last?.result && last.result !== 'Done' ? last.result : 'All done.';
          sayAboutPlan(plan, blocked ? `${outcome} I skipped a step I'm never allowed to do.` : outcome);
        }
      }
      return plan;
    },
    async approve(planId, stepId) {
      if (planId.startsWith('mcp-')) return answerMcpAction(planId, stepId, true);
      const step = plans.get(planId)?.steps.find((s) => s.id === stepId);
      if (!step) throw new Error('unknown step');
      step.status = 'done';
      step.result = step.tool === 'handoff.install' ? 'Opened the store page. Click Install there yourself; FlowShip never installs on its own.' : 'Done';
      const undoable = step.tool.startsWith('files.') && step.tool !== 'files.list';
      actionLog = [{ id: id(), at: new Date().toISOString(), planId, stepId, description: `${step.title}: ${step.result}`, outcome: 'done', undoable }, ...actionLog];
      const plan = plans.get(planId);
      // With nothing left to run, the answer itself is the outcome; otherwise run() speaks it later.
      if (plan && !plan.steps.some((s) => s.status === 'pending')) {
        emit('agent-visual', { active: false, mode: settings.agentExecution });
        sayAboutPlan(plan, step.result === 'Done' ? 'All done.' : step.result);
      }
      return step;
    },
    async deny(planId, stepId) {
      if (planId.startsWith('mcp-')) return answerMcpAction(planId, stepId, false);
      const step = plans.get(planId)?.steps.find((s) => s.id === stepId);
      if (!step) throw new Error('unknown step');
      step.status = 'skipped';
      actionLog = [{ id: id(), at: new Date().toISOString(), planId, stepId, description: `You said no to: ${step.title}`, outcome: 'denied', undoable: false }, ...actionLog];
      const plan = plans.get(planId);
      if (plan) {
        emit('agent-visual', { active: false, mode: settings.agentExecution });
        sayAboutPlan(plan, `OK, I won't ${lowerFirst(step.title)}. Nothing else will run unless you ask.`);
      }
      return step;
    },
    async killSwitch() {
      // The browser preview has no processes to end.
    },
    async continuation() {
      return null;
    },
    async continueTask() {},
    async discardContinuation() {},
    async stop(planId) {
      stoppedPlans.add(planId);
      stopSpeech();
      emit('agent-visual', { active: false, mode: settings.agentExecution });
    },
    async taskAnswer() {
      // The preview's screen task never asks.
    },
    async taskNote(planId, text) {
      const target = planId ?? runningTask;
      if (!target || target !== runningTask) throw new Error('Flow is not working on a task right now.');
      const note = text.trim();
      if (!note) throw new Error('Say or type something for Flow first.');
      emit('agent-task', { kind: 'note', planId: target, text: note });
      taskNotes.push(note);
      return target;
    },
    async overlayHits() {
      // The browser preview takes clicks anywhere.
    },
    async overlayNotch() {
      // "?notch=1" draws the ring around a notch like a 14-inch MacBook Pro's.
      if (typeof location === 'undefined' || !new URLSearchParams(location.search).has('notch')) return null;
      const width = 186;
      return { x: Math.round((window.innerWidth - width) / 2), width, height: 32 };
    },
    async openNote() {
      emit('navigate', { route: '/agent' });
      emit('agent-note-open', {});
    },
    async noteBegin() {
      if (!runningTask) throw new Error('Flow is not working on a task right now.');
      return true;
    },
    async noteEnd() {
      // The preview's page always has the keyboard.
    },
    async log() {
      return actionLog;
    },
    async undo(entryId) {
      const entry = actionLog.find((e) => e.id === entryId);
      if (!entry) throw new Error('unknown entry');
      entry.outcome = 'undone';
      return entry;
    },
  },
  stats: {
    async get() {
      return usageStats([...usageDays.values()]);
    },
    async reset() {
      usageDays.clear();
      const next = usageStats([]);
      emit('stats', next);
      return next;
    },
  },
  mcp: {
    async clients() {
      return mcpClients;
    },
    async setClient(clientId, allow) {
      const c = mcpClients.find((x) => x.id === clientId);
      if (!c) throw new Error('unknown client');
      const next: McpClient = { ...c, status: allow ? 'allowed' : 'denied', lastSeen: new Date().toISOString() };
      setMcpClient(next);
      if (allow) void runMcpDemo(next);
      return next;
    },
    async forget(clientId) {
      mcpClients = mcpClients.filter((c) => c.id !== clientId);
    },
    async serverPath() {
      return '/Applications/FlowShip.app/Contents/MacOS/flowship-mcp';
    },
    async stop(clientId) {
      for (const c of mcpClients) if (!clientId || c.id === clientId) mcpStopped.add(c.id);
      // A stopped client's question is no longer waiting.
      for (const ask of [...mcpAsks.values()]) if (!clientId || ask.plan.model === mcpClients.find((c) => c.id === clientId)?.name) ask.settle(null);
      emit('agent-visual', { active: false, mode: settings.agentExecution });
    },
  },
  voice: {
    async list() {
      return voiceList();
    },
    async preview(voiceId, options) {
      speakText('preview', options?.text?.trim() || SAMPLE_LINE, voiceId, options?.tuning);
    },
    async speak(text, options) {
      speakText(options?.id ?? id(), text, options?.voiceId ?? settings.agentVoice);
    },
    async stop() {
      stopSpeech();
    },
  },
  updates: updatesApi,
  code: {
    async keys() {
      return keys;
    },
    async saveKey(key, options) {
      const provider: ProviderId = options?.provider ?? detectProvider(key).provider;
      const status: ProviderKeyStatus = { provider, hint: maskKey(key), baseUrl: options?.baseUrl, model: options?.model, verified: true };
      keys = [status, ...keys.filter((k) => k.provider !== provider)];
      return status;
    },
    async removeKey(provider) {
      keys = keys.filter((k) => k.provider !== provider);
    },
    async models(provider) {
      // Sample lists for designing the picker; the native side asks the provider.
      await wait(400);
      const lists: Partial<Record<ProviderId, string[]>> = {
        anthropic: ['claude-haiku-5-5', 'claude-opus-5-5', 'claude-sonnet-5-5'],
        google: ['gemini-3.8-flash', 'gemini-3.8-flash-lite', 'gemini-4-hydrogen'],
        groq: ['llama-3.3-70b-versatile', 'openai/gpt-oss-120b', 'qwen/qwen3.8-27b'],
        openrouter: ['google/gemma-4-31b-it:free', 'nvidia/nemotron-3.5-super-vl:free', 'openai/gpt-4.1'],
      };
      const list = lists[provider];
      if (!list) throw new Error(`${PROVIDERS[provider]?.name ?? provider} listed no models for this key. Type the model's name instead.`);
      return list;
    },
    async useKey(provider) {
      const picked = keys.find((k) => k.provider === provider);
      if (picked) keys = [picked, ...keys.filter((k) => k.provider !== provider)];
      return keys;
    },
    async setModel(provider, model) {
      keys = keys.map((k) => (k.provider === provider ? { ...k, model } : k));
      const status = keys.find((k) => k.provider === provider);
      if (!status) throw new Error('That key is not saved.');
      return status;
    },
    async shapeTask(spoken): Promise<StructuredTask> {
      return shapeSpokenTask(spoken);
    },
    async start() {
      const sessionId = id();
      void runCodeSession(sessionId);
      return { sessionId };
    },
    async respond(sessionId, requestId, allow) {
      emit('code-event', { sessionId, event: { kind: 'tool-result', id: requestId, ok: allow, output: allow ? 'Edited src/api/client.ts' : 'Denied by you.' } });
      await wait(400);
      if (allow) {
        emit('code-event', { sessionId, event: { kind: 'assistant-text', text: 'Done. fetchProfile now retries 3 times with 250, 500, and 1000 ms waits.' } });
        emit('code-event', { sessionId, event: { kind: 'done', usage: { inputTokens: 1840, outputTokens: 212 } } });
      } else {
        emit('code-event', { sessionId, event: { kind: 'assistant-text', text: 'Understood, I left the file unchanged. Tell me what you would like instead.' } });
        emit('code-event', { sessionId, event: { kind: 'done', usage: { inputTokens: 1840, outputTokens: 64 } } });
      }
    },
    async stop() {},
    async pickProject() {
      return '~/Projects/example-app';
    },
  },
  triggers: triggerMock(emit),
  // A request typed in the notch: planned and run like one said in Agent mode (wake.rs hand_request).
  ghost: ghostMock(emit, async (text) => {
    const plan = await mockBridge.agent.plan(text);
    emit('agent-wake', { plan, running: plan.steps.length > 0 });
    if (plan.steps.length > 0) void mockBridge.agent.run(plan.id).catch(() => undefined);
  }),
  converse: mockConverse,
  providers: providerMock(emit),
  buddies: buddyMock(emit),
  plan: planMock(emit),
  device: deviceMock(emit),
  privacy: privacyMock(emit),
  browser: browserMock(emit),
  abilities: abilityMock(),
  schedule: scheduleMock(emit),
  ask: askMock(emit),
  emergency: emergencyMock(emit, () => settings.emergency),
  restricted: restrictedMock(),
  lesson: lessonMock(),
};
