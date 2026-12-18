/*
 * The bridge for personal data and what may go to a cloud model (idea 14),
 * and the setup interview that learns it (idea 2). Owner: builder-shell.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/privacy.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 *
 * The interview's questions and readers live in Rust (flowship_core::interview),
 * so Flow MCP asks the same ones. The browser preview runs the TypeScript
 * readers in routes/onboarding/chat-learn.ts instead.
 */
import { invoke } from '@tauri-apps/api/core';
import type { PermissionKind, PermissionState, Settings } from '../types';
import { PREMIUM_ROUTE_WORDS } from '@/lib/model-names';

/** What happens when a task on a cloud model would send what Flow knows about the names it mentions. */
export type CloudNames = 'ask' | 'never' | 'always';

/** One "Always for <provider>" answer: this kind of personal item goes to this provider without asking. */
export interface AlwaysSend {
  /** The host, as "api.anthropic.com". */
  provider: string;
  /** "person", "site", "app", "place", "dictated", "window", "folder". */
  kind: string;
}

export interface PrivacySettings {
  cloudNames: CloudNames;
  /** Left out when there are none. */
  alwaysSend?: AlwaysSend[];
}

export const privacyDefaults: PrivacySettings = { cloudNames: 'ask' };

/* ---------------------------------------------------------------- data map */

export type Leaves = 'never' | 'asks-first' | 'with-your-task';

/** One source of personal data: what Flow reads, where it keeps it, whether it can leave. */
export interface DataSource {
  id: string;
  name: string;
  reads: string;
  kept: string;
  leaves: Leaves;
  note: string;
}

/** The browser preview's copy of the data map in src-tauri/src/disclosure.rs. */
export function mockDataMap(): DataSource[] {
  const db = (what: string) => `${what}, in FlowShip's database on this device (~/Library/Application Support/FlowShip/flowship.sqlite)`;
  const asks = 'Only after you say yes, and only what a request mentions.';
  return [
    { id: 'contacts', name: 'Contacts', reads: 'First, last, nick and company names. Never numbers, emails, addresses, or notes.', kept: db('Names only'), leaves: 'asks-first', note: 'A name your request mentions goes to a cloud model only after you say yes.' },
    { id: 'apps', name: 'Apps', reads: 'The names of the apps installed on this computer.', kept: db('App names'), leaves: 'asks-first', note: asks },
    { id: 'folders', name: 'Folders', reads: 'Folder names, and the names in file names, in the folders you approve and the folders Agent may use, looked at again every 20 minutes. Never what is inside your files.', kept: db('Folder names and paths, and names from file names with the folder they are in'), leaves: 'asks-first', note: 'Only after you say yes: the folders a request mentions, and the paths of the folders Agent may use.' },
    { id: 'browser', name: 'Browser history', reads: 'The names and addresses of sites you visit often. Never the pages you read.', kept: db('Site names and addresses'), leaves: 'asks-first', note: asks },
    { id: 'dictation', name: 'Dictation', reads: 'The app and site you dictate in, names on screen that you say, spellings you fix just after you dictate, and the text before a wake word.', kept: db('Names, apps and sites'), leaves: 'asks-first', note: 'Only after you say yes: the names a request mentions, and for a wake word request, the text you just dictated and the window it went into.' },
    { id: 'tasks', name: 'Requests to Flow', reads: 'The names your requests mention, so Flow knows them next time.', kept: db('Names'), leaves: 'asks-first', note: asks },
    { id: 'interview', name: 'Getting to know you', reads: 'Your answers in the setup: your name, the people you write to, your work words, your sign-off, how you talk.', kept: db('Your name in settings, words in the dictionary, the sign-off as a snippet'), leaves: 'never', note: 'Used for dictation on this device.' },
    { id: 'history', name: 'Dictation history', reads: 'What you dictated and where it went.', kept: db('Text, for the days you choose in Settings'), leaves: 'never', note: 'Never sent anywhere.' },
    { id: 'recordings', name: 'Recordings', reads: 'Your voice while you dictate.', kept: 'Audio files on this device (~/Library/Caches/FlowShip/audio), deleted after 14 days at most', leaves: 'never', note: 'Turned into text on this device.' },
    { id: 'wake', name: 'Wake word listening', reads: 'Your voice while listening is on, checked for the wake word on this device.', kept: 'Not kept: each piece of audio is deleted from ~/Library/Caches/FlowShip/audio the moment it is checked, and words without the wake word are dropped', leaves: 'with-your-task', note: 'Only what you say after the wake word goes to Flow, as your request.' },
    { id: 'front', name: 'Front app and browser', reads: 'The name of the app in front and of your default browser, when you ask Flow for something.', kept: 'Not kept: read for each request', leaves: 'with-your-task', note: `A plan on a cloud model gets these two names with your request: to your key's provider, or on Premium ${PREMIUM_ROUTE_WORDS}.` },
    { id: 'screen', name: 'Screen', reads: 'The window a task works in, when the task needs to see it: its text, and what its text fields hold, except password and other secret fields.', kept: 'Not kept: held in memory while the task runs', leaves: 'with-your-task', note: `A task on a cloud model sends what it sees, the text in the window's fields included, to your key's provider, or on Premium ${PREMIUM_ROUTE_WORDS}.` },
    { id: 'mac-sound', name: 'Mac sound', reads: "What your Mac plays (its sound output, not the microphone), for a few seconds when a task needs to hear something, such as a note or a video's speech. Never FlowShip's own sounds.", kept: 'Not kept: held in memory while Flow listens, turned into a short text on this device, then dropped', leaves: 'with-your-task', note: `Never the sound itself. A task on a cloud model sends the short text of what Flow heard (notes, words, sounds) to your key's provider, or on Premium ${PREMIUM_ROUTE_WORDS}.` },
    { id: 'keys', name: 'API keys', reads: 'The keys you paste in Code.', kept: 'One item in the system keychain', leaves: 'with-your-task', note: 'A key goes only to its own provider, to run your task.' },
  ];
}

/* ------------------------------------------------------------ old keys */

/**
 * The line in Settings when keys saved by an earlier FlowShip were not moved
 * into the one keychain item because the keychain said no. Null when there are none.
 */
export function heldKeysLine(names: readonly string[]): string | null {
  if (names.length === 0) return null;
  const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
  const keys = names.length === 1 ? 'key' : 'keys';
  const were = names.length === 1 ? 'was' : 'were';
  return `Your ${list} ${keys} from an earlier FlowShip ${were} not moved in, because the keychain said no.`;
}

/* ---------------------------------------------------------------- interview */

export interface InterviewQuestion {
  id: string;
  prompt: string;
  hint: string;
  kind: 'text' | 'choice' | 'permission';
  choices: string[];
}

/** One thing Flow learned in the interview, with what it takes to undo it. */
export type LearnedItem =
  | { key: string; kind: 'name'; label: string; detail: string; previous: string }
  | { key: string; kind: 'dictionary'; label: string; detail: string; id: string }
  | { key: string; kind: 'snippet'; label: string; detail: string; id: string }
  | { key: string; kind: 'settings'; label: string; detail: string; previous: Record<string, unknown> };

export interface InterviewReply {
  saidBack: string;
  complete: boolean;
  next: InterviewQuestion | null;
  learned: LearnedItem[];
  /** For a permission question: its state after the system's prompt. */
  permission?: { kind: PermissionKind; state: PermissionState };
}

export interface PassPermission {
  kind: PermissionKind;
  state: PermissionState;
  required: boolean;
}

export interface InterviewStatus {
  complete: boolean;
  answered: string[];
  remaining: string[];
  permissions: PassPermission[];
}

/** A spoken answer's raw words and length, for pace and fillers. */
export interface Heard {
  raw: string;
  durationMs: number;
}

/** Events this area sends to the webviews: name to payload. */
// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface PrivacyEvents {}

/** Commands of this area, as `bridge.privacy`. */
export interface PrivacyBridge {
  /** Every source of personal data, where it is kept, and whether it can leave the device. */
  dataMap(): Promise<DataSource[]>;
  /** Saved API keys the keychain could not give back (shown as needing attention). */
  keyProblems(): Promise<string[]>;
  /** Keys from earlier builds the keychain refused once (a Deny). Never asked for at launch again. */
  heldKeys(): Promise<string[]>;
  /** "Try again": asks the keychain once more for those keys. Returns the ones still not moved. */
  retryHeldKeys(): Promise<string[]>;
  /** Restarts FlowShip so macOS applies Screen Recording, and comes back to this setup step. */
  restartForPermission(step: string): Promise<void>;
  /** The setup step the person was on when FlowShip last stopped, until setup is done. */
  resumeStep(): Promise<string | null>;
  /**
   * Remembers the setup step, each time it changes. macOS can quit and reopen FlowShip by itself
   * while a permission is switched on ("Quit & Reopen"), so the place is saved before that.
   */
  rememberStep(step: string): Promise<void>;
  interview: {
    status(): Promise<InterviewStatus>;
    next(): Promise<InterviewQuestion | null>;
    answer(id: string, answer: string, heard?: Heard | null): Promise<InterviewReply>;
    skip(id: string): Promise<InterviewReply>;
    /** Starts the conversation over; what was learned stays until removed. */
    reset(): Promise<InterviewStatus>;
  };
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const privacyTauri: PrivacyBridge = {
  dataMap: () => call('privacy_data_map'),
  keyProblems: () => call('vault_key_problems'),
  heldKeys: () => call('vault_held_keys'),
  retryHeldKeys: () => call('vault_retry_held_keys'),
  restartForPermission: (step) => call('system_restart_for_permission', { step }),
  resumeStep: () => call('system_onboarding_resume'),
  rememberStep: (step) => call('system_onboarding_remember', { step }),
  interview: {
    status: () => call('interview_status'),
    next: () => call('interview_next'),
    answer: (id, answer, heard) => call('interview_answer', { id, answer, heard: heard ?? null }),
    skip: (id) => call('interview_skip', { id }),
    reset: () => call('interview_reset'),
  },
};

/* ------------------------------------------------------ browser preview */

/** The question list, in the order the Rust engine asks it (flowship_core::interview). */
export const WAKE_YES = 'Yes, listen for it';
export const WAKE_NO = 'No, keys only';

export function mockQuestion(id: string, name: string, wakeWord: string): InterviewQuestion | null {
  const text = (prompt: string, hint: string): InterviewQuestion => ({ id, prompt, hint, kind: 'text', choices: [] });
  switch (id) {
    case 'name':
      return text('First things first: what should I call you?', 'Sam');
    case 'people':
      return text("Who do you write to most? Say a few names and I'll spell them your way.", 'Ashlee, Priya, and my manager Siobhan');
    case 'words':
      return text(`What do you work on${name ? `, ${name}` : ''}? Toss me any words I might trip on: products, places, jargon.`, "I'm a nurse. Words like metoprolol and telemetry");
    case 'apps':
      return text('Where will you talk to me most? Email, work chat, texts, notes, or AI apps?', 'Mostly Slack and email');
    case 'signoff':
      return text('How do you usually sign off a message?', 'Thanks so much, Sam');
    case 'talk':
      return text("Tell me about your day for ten seconds, any way you like. I'm listening to how you talk, not what you say.", 'Hold the key and just talk');
    case 'wake':
      return {
        id,
        prompt: `Last one. Should I listen for "${wakeWord || 'Hey Flow'}", so you can call me without a key? I listen on this computer only, and you can turn it off anytime.`,
        hint: 'The microphone light stays on while I listen.',
        kind: 'choice',
        choices: [WAKE_YES, WAKE_NO],
      };
    default:
      return null;
  }
}

export const CONVERSATION = ['name', 'people', 'words', 'apps', 'signoff', 'talk', 'wake'] as const;
const SKIPS = ["No problem, let's keep going.", 'Fair enough.', 'All good, skipping that one.'];

/** Browser preview: answers from memory, so every screen works in a plain browser. */
export function privacyMock(_emit: <K extends keyof PrivacyEvents>(event: K, payload: PrivacyEvents[K]) => void): PrivacyBridge {
  let answered: string[] = [];
  let skipped: string[] = [];
  // Loaded on use: the bridge is built from this file, so it cannot be imported at the top.
  const bridge = async () => (await import('../index')).bridge;
  const settings = async () => (await bridge()).settings.get();
  const nextQuestion = async (): Promise<InterviewQuestion | null> => {
    const s = await settings();
    const id = CONVERSATION.find((q) => !answered.includes(q) && !skipped.includes(q));
    return id ? mockQuestion(id, s.displayName, s.wakeWord) : null;
  };
  const status = async (): Promise<InterviewStatus> => {
    const b = await bridge();
    const p = await b.system.permissions();
    const s = await settings();
    const kinds: PermissionKind[] = [
      'microphone',
      'accessibility',
      'screenRecording',
      ...(s.context.allowed && s.context.contacts ? (['contacts'] as const) : []),
      ...(s.context.allowed && s.context.browser ? (['fullDiskAccess'] as const) : []),
    ];
    return {
      complete: (await nextQuestion()) === null,
      answered: [...answered],
      remaining: CONVERSATION.filter((q) => !answered.includes(q) && !skipped.includes(q)),
      permissions: kinds.map((kind) => ({ kind, state: p[kind], required: kind === 'microphone' || kind === 'accessibility' })),
    };
  };
  const reply = async (saidBack: string, learned: LearnedItem[]): Promise<InterviewReply> => {
    const next = await nextQuestion();
    return { saidBack, complete: next === null, next, learned };
  };
  return {
    async dataMap() {
      return mockDataMap();
    },
    async keyProblems() {
      return [];
    },
    async heldKeys() {
      return [];
    },
    async retryHeldKeys() {
      return [];
    },
    async restartForPermission(step) {
      // The preview "restarts" by reloading on the same step; Screen Recording comes back on.
      sessionStorage.setItem('flowship.resume', step);
      window.location.reload();
    },
    async resumeStep() {
      const step = sessionStorage.getItem('flowship.resume');
      sessionStorage.removeItem('flowship.resume');
      return step;
    },
    async rememberStep() {
      // The preview keeps its place in the address.
    },
    interview: {
      status,
      next: nextQuestion,
      async answer(id, answer, heard) {
        const b = await bridge();
        const { mockAnswer } = await import('../../routes/onboarding/chat-learn');
        const s = await settings();
        const outcome = await mockAnswer(id, answer, heard ?? null, s, (patch: Partial<Settings>) => b.settings.set(patch).then(() => {}), b, s.displayName || null);
        answered = [...answered.filter((a) => a !== id), id];
        skipped = skipped.filter((a) => a !== id);
        return reply(outcome.reaction, outcome.learned);
      },
      async skip(id) {
        const line = SKIPS[skipped.length % SKIPS.length] ?? 'Okay.';
        if (!skipped.includes(id)) skipped = [...skipped, id];
        return reply(line, []);
      },
      async reset() {
        answered = [];
        skipped = [];
        return status();
      },
    },
  };
}
