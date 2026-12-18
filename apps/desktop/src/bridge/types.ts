/*
 * The contract between the React UI and the native core (Rust + Swift engine).
 * Every command here has a Tauri implementation (tauri.ts) and a browser mock
 * (mock.ts) so each screen can be developed and reviewed in a plain browser.
 * Rust mirrors these shapes with serde (camelCase).
 */

import type { FlowActionKind } from '@ui/icons/flow-actions';
import type { ScheduleBridge, ScheduleEvents } from './areas/schedule';
import type { AbilityBridge, AbilitySettings, WebSource } from './areas/abilities';
import type { AskBridge, AskEvents } from './areas/ask';
import type { BrowserBridge, BrowserEvents, BrowserSettings } from './areas/browser';
import type { BuddyBridge, BuddyEvents, BuddySettings } from './areas/buddies';
import type { ConverseBridge, ConverseEvents } from './areas/converse';
import type { DeviceBridge, DeviceEvents, DeviceSettings } from './areas/device';
import type { EmergencyBridge, EmergencyEvents, EmergencySettings } from './areas/emergency';
import type { GhostBridge, GhostEvents, GhostSettings } from './areas/ghost';
import type { HearEvents, HearSettings } from './areas/hear';
import type { LessonBridge, LessonEvents } from './areas/lesson';
import type { PlanBridge, PlanEvents, PlanSettings } from './areas/plan';
import type { PrivacyBridge, PrivacyEvents, PrivacySettings } from './areas/privacy';
import type { ProviderBridge, ProviderEvents, ProviderSettings } from './areas/providers';
import type { RestrictedBridge, RestrictedEvents } from './areas/restricted';
import type { TriggerBridge, TriggerEvents, TriggerSettings } from './areas/triggers';
import type { UpdateSettings } from './areas/updates';
import type { VoiceSettings, VoiceTuning } from './areas/voices';

export type Mode = 'scribe' | 'agent' | 'code';

/* ---------- Dictation ---------- */

export type BubbleState =
  | 'hidden'
  | 'listening' // push-to-talk: Fn held
  | 'handsfree' // latched: double-tap Fn or Fn+Space; tap Fn again to finish
  | 'command' // voice edit of the selection ("make this more formal")
  | 'processing' // transcribing and cleaning up
  | 'inserted' // text placed at the cursor
  | 'copied' // no text field: text is on the clipboard
  | 'cancelled'
  | 'error';

export interface BubbleSnapshot {
  state: BubbleState;
  /** What the voice is for (src-tauri bubble.rs `VoiceKind`): left out for dictation; "flow" after fn + Control or "Hey Flow"; "editing" for a voice edit. */
  kind?: 'dictation' | 'flow' | 'editing';
  /** Volatile live words while speaking, when the engine streams them. */
  partial?: string;
  /** Human message for error, copied, or blocked states. */
  message?: string;
  /** Elapsed milliseconds in the current recording. */
  elapsedMs?: number;
  /** Frontmost app the text is going to. */
  targetApp?: AppRef;
  /** Smart mode label when Flow changed behavior for this app ("prompt", "code"). */
  smartLabel?: string;
  /** A button on an error that fixes it; the bubble calls dictation.action() for it. */
  action?: BubbleAction;
  /** The live transcript is on (Settings, Speech): the popup shows the transcript box. */
  live?: boolean;
  /**
   * The text after each step that changed it, from what was heard to what is
   * inserted (live transcript only). The last stage is exactly the text inserted.
   */
  transcript?: TranscriptStage[];
  /** The words will appear while the person speaks (live words); otherwise they appear at the end. */
  liveWords?: boolean;
  /** The field is a password field: no word is sent, and `message` says so. */
  secure?: boolean;
}

/** One step of the dictation pipeline (`flowship_core::pipeline::Stage`). */
export interface TranscriptStage {
  /** "heard", or the edit: "filler words", "backtrack", "punctuation", "polish", "wake word", ... */
  kind: string;
  text: string;
}

/**
 * Fixes for a speech model problem. FlowShip never switches speech engines on
 * its own, so dictation says what is wrong and offers the fix instead:
 * download: the chosen model is not on this Mac (starts the download and opens Settings, Speech);
 * retry: the model did not load (loads it again and finishes the recording that was waiting).
 */
export interface BubbleAction {
  kind: 'download' | 'retry' | 'stop-heard';
  /** The button's text, such as "Download" or "Retry". */
  label: string;
  modelId?: string;
}

export interface AppRef {
  name: string;
  bundleId: string;
}

export type InsertMethod = 'paste' | 'accessibility' | 'typing' | 'clipboard';

export interface HistoryEntry {
  id: string;
  createdAt: string; // ISO 8601
  app?: AppRef;
  mode: 'dictation' | 'command' | 'agent' | 'code';
  /** What the recognizer heard. */
  raw: string;
  /** What FlowShip inserted after natural edits, dictionary, snippets, and style. */
  text: string;
  durationMs: number;
  words: number;
  language: string;
  insertedVia: InsertMethod;
  /** Names of the edits applied, for transparency in the history view. */
  edits: string[];
  /** Smart mode's reading of the app: ai-chat, code, terminal, email, work-chat, personal-chat, notes, browser, other. */
  appKind?: string;
}

export interface HistoryQuery {
  query?: string;
  limit?: number;
  before?: string;
}

/* ---------- Text replacement ---------- */

export interface DictionaryEntry {
  id: string;
  /** Word or phrase to recognize and spell this way. */
  term: string;
  /** If set, a literal replacement: what is heard or misspelled becomes `term`. */
  heardAs?: string;
  source: 'manual' | 'learned';
  createdAt: string;
}

export interface Snippet {
  id: string;
  trigger: string;
  expansion: string;
  createdAt: string;
}

export type AppCategory = 'personal' | 'work' | 'email' | 'other';
export type StyleTone = 'formal' | 'casual' | 'very-casual' | 'excited';

/* ---------- Settings ---------- */

/** How Agent runs: Watch takes the foreground with a yellow screen ring; Ghost works in the background. */
export type AgentExecution = 'watch' | 'ghost';
/** How fast Flow works on a screen task. Fast is the speed Flow always had; Deliberate is a pace you can follow (slower cursor, a short look at each new page, one action at a time). */
export type AgentPace = 'fast' | 'balanced' | 'deliberate';

/** A task the Kill Switch ended, waiting at launch to be continued or discarded (src-tauri kill.rs). */
export interface ContinuationCard {
  /** "Flow was stopped with the Kill Switch while: ..." */
  line: string;
  goal: string;
  request: string;
  /** Seconds since 1970. */
  at: number;
  /** The Kill Switch ended it; otherwise Flow had to stop (a controlled session, a lost permission). */
  killed: boolean;
}

/**
 * When Agent pauses for your OK.
 * Manual: every step. Auto: a local classifier runs what it can show is safe and pauses the rest.
 * Rogue: never pauses. Custom: your own rules. In every mode Flow never types passwords or asks
 * for administrator rights, and shell commands stay on the read-only list.
 */
export type AgentPermission = 'manual' | 'auto' | 'rogue' | 'custom';
export type PermissionRule = 'ask' | 'allow';

export interface AgentCustomRules {
  /** Ask or allow, per kind of step. */
  byRisk: Record<RiskLevel, PermissionRule>;
  /** File steps inside these folders run without asking. */
  trustedFolders: string[];
  /** Pages on these sites open without asking. */
  trustedSites: string[];
  /** Tool ids that always ask, whatever the rules above say. */
  alwaysAskTools: string[];
}

export type PushKey = 'fn' | 'right-option' | 'right-command' | 'f19' | 'ctrl-win';
export type UpdateChannel = 'stable' | 'dev';
export type CleanupLevel = 'none' | 'light' | 'medium';
export type PromptRefinement = 'auto' | 'on-device' | 'cloud';

export interface Settings {
  pushKey: PushKey;
  handsFree: { doubleTap: boolean; withSpace: boolean };
  /** The voice edit key with the trigger. fn + Control is Agent mode unless this is 'control'. Windows: 'control' is Alt. */
  commandModifier: 'control' | 'option' | 'off';
  sounds: boolean;
  soundVolume: number; // 0..1
  bubble: 'always' | 'while-dictating' | 'never';
  cleanup: CleanupLevel;
  backtrack: boolean;
  spokenFormatting: boolean;
  /** Smart mode: names from context, app-aware style, Prompt Mode in AI chat apps. */
  smartMode: boolean;
  /** Prompt Mode inside Smart mode (can be turned off on its own). */
  promptMode: boolean;
  /**
   * Where Prompt Mode shapes the prompt. Settings shows On device and Cloud; 'auto' (until the person picks)
   * means Cloud when a provider key or Premium is set up, else On device. Cloud sends only that dictation's words.
   */
  promptRefinement: PromptRefinement;
  learnCorrections: boolean;
  styles: Record<AppCategory, StyleTone>;
  language: string; // 'auto' or BCP 47
  speechEngine: string; // id from ModelInfo
  polishModel: string; // id from ModelInfo, or 'off'
  historyRetentionDays: number; // 0 keeps forever
  launchAtLogin: boolean;
  theme: 'system' | 'light' | 'dark';
  /** What FlowShip calls you in greetings. Defaults to the first name of the Mac account; empty means no name. */
  displayName: string;
  checkForUpdates: boolean;
  updateChannel: UpdateChannel;
  /** Agent execution mode. Watch: apps come forward, Flow's pixel cursor shows each step, a yellow ring marks the screen, Esc stops. Ghost: work happens in the background, Flow's cursor moves on its own, your mouse and keyboard stay yours. */
  agentExecution: AgentExecution;
  /** Flow's pace on screen tasks (Settings > Flow > Behavior). A request can ask for another pace for one task, or say "from now on". Defaults to Fast. */
  agentPace: AgentPace;
  /** Agent permission mode. Defaults to Auto. */
  agentPermission: AgentPermission;
  /** Rules used when agentPermission is 'custom'. */
  agentCustomRules: AgentCustomRules;
  /** Folders Agent's file tools may touch. Anything outside them is refused in every mode. */
  agentFolders: string[];
  /** Agent plans with the provider of a saved Code key (Anthropic first) instead of the on-device model. Off by default; the request, the tool list, and the app and browser names leave the device. The on-device model stays the fallback. */
  agentRemoteModel: boolean;
  /** Let other agents (Claude Code, Codex, any MCP client) use Flow for computer use. Off by default. */
  mcpEnabled: boolean;
  /** Permission mode for actions other agents ask Flow to take. Defaults to Auto; hard limits always apply. */
  mcpPermission: AgentPermission;
  /** Agent says its replies out loud. Replies are always shown on screen as text too. */
  speakReplies: boolean;
  /** While Flow works on a task it keeps listening: what you say is a note to the task; "stop", "wait" and "go on" act at once. On by default. */
  agentListenDuringTasks: boolean;
  /** Flow says a short word on how a task is going at a few moments. Off by default. */
  agentSpokenProgress: boolean;
  /** Voice id from voice.list(). */
  agentVoice: string;
  /** The chosen voice's pace, 0.8 to 1.6, as earlier builds read it. Each voice's own tuning is in `voices`. */
  voicePace: number;
  /** The pace was moved past the old default of 1 once (settings.rs). */
  voicePaceV2?: boolean;
  /** Medium cleanup became the default (D80); set once settings have moved. */
  cleanupV2?: boolean;
  /** The keys moved once when Agent mode became fn + Control (settings.rs). */
  agentKeysV1?: boolean;
  /** What Flow may learn from this Mac (D83). Nothing is read until `allowed`. */
  context: ContextSettings;
  /** Saying the wake word while dictating hands what follows to Flow (D85). */
  wakeEnabled: boolean;
  /** "Hey Flow" unless the user chose their own words. */
  wakeWord: string;
  /** Obvious mode: a plain, harmless request runs from a fixed recipe, with no model planning it (docs/obvious-mode.md). */
  obviousMode: boolean;
  /** Smart parsing: a request said while dictating with no wake word goes to Flow; Flow asks when unsure. */
  smartRequests: boolean;
  /* Flow upgrade areas: one file per area under ./settings (docs/flow-upgrade/contracts.md). */
  triggers: TriggerSettings;
  ghost: GhostSettings;
  providers: ProviderSettings;
  buddies: BuddySettings;
  plan: PlanSettings;
  device: DeviceSettings;
  privacy: PrivacySettings;
  browser: BrowserSettings;
  /** Flow hearing the Mac's own sound during a task (bridge/areas/hear.ts). */
  hear: HearSettings;
  updates: UpdateSettings;
  /** How each of Flow's voices is tuned: pace, pitch, expressiveness and volume (bridge/areas/voices.ts). */
  voices: VoiceSettings;
  /** Flow can teach lessons and search the web (bridge/areas/abilities.ts). */
  abilities: AbilitySettings;
  /** The emergency stop's key and count (bridge/areas/emergency.ts). */
  emergency: EmergencySettings;
}

/* ---------- What Flow knows (D83) ---------- */

/**
 * What Flow may learn from this Mac. Turning a source off forgets what it
 * found; turning `allowed` off forgets everything.
 */
export interface ContextSettings {
  allowed: boolean;
  /** The user answered the question (Allow or Not now), so Home stops asking. */
  asked: boolean;
  /** Names of people in Contacts (macOS asks first). */
  contacts: boolean;
  /** Names of installed apps. */
  apps: boolean;
  /** Folder names, and names in file names, in the approved folders and project folders. */
  folders: boolean;
  /** Site names from browser history. */
  browser: boolean;
  /** Apps, sites, and names that come up while dictating. */
  dictation: boolean;
  /** Names Agent requests mention. */
  tasks: boolean;
}

export type ContextSource = 'contacts' | 'apps' | 'folders' | 'browser' | 'dictation' | 'tasks';
export type KnownKind = 'person' | 'app' | 'site' | 'place' | 'word';

/** A name Flow knows. */
export interface KnownEntry {
  id: string;
  kind: KnownKind;
  /** The spelling Flow uses: "Ashlee Smith", "DeltaMath". */
  name: string;
  /** A site's address, a folder's path, an app's bundle id, a nickname's full name. */
  detail?: string;
  /** The app a site is used in. */
  app?: string;
  source: ContextSource;
  /** Visits, dictations, and requests it came up in. */
  uses: number;
  firstSeen: string;
  lastSeen: string;
}

export interface KnownPage {
  items: KnownEntry[];
  /** How many match in all. */
  total: number;
}

export interface ContextNote {
  source: ContextSource;
  text: string;
  /** The System Settings page that fixes it. */
  fix?: 'contacts' | 'full-disk';
}

export interface ContextStatus {
  allowed: boolean;
  asked: boolean;
  scanning: boolean;
  lastScan?: string;
  counts: { person: number; app: number; site: number; place: number; word: number; total: number };
  notes: ContextNote[];
}

export interface KnownQuery {
  query?: string;
  kind?: KnownKind;
  offset: number;
  limit: number;
}

/* ---------- Permissions and system ---------- */

export type PermissionKind = 'microphone' | 'accessibility' | 'inputMonitoring' | 'automation' | 'screenRecording' | 'contacts' | 'fullDiskAccess';
export type PermissionState = 'granted' | 'denied' | 'not-determined' | 'restricted';

export interface PermissionStatus {
  microphone: PermissionState;
  accessibility: PermissionState;
  inputMonitoring: PermissionState;
  automation: PermissionState;
  /** Flow's look at a window (macOS Screen Recording). Granted on Windows. */
  screenRecording: PermissionState;
  /** Names for "What Flow knows" (macOS). */
  contacts: PermissionState;
  /** Safari's history for "What Flow knows" (macOS Full Disk Access). */
  fullDiskAccess: PermissionState;
  /** What the Globe/fn key does in System Settings: we need "Do Nothing". */
  globeKeyAction: 'do-nothing' | 'emoji' | 'input-source' | 'dictation' | 'unknown';
}

export interface SystemInfo {
  platform: 'macos' | 'windows';
  appVersion: string;
  macOS: string;
  chip: string;
  memoryGb: number;
  appleIntelligence: 'available' | 'disabled' | 'unsupported';
  offline: boolean;
  /** The name on the user's account ("Neal Rau"), when the system has one. */
  fullName?: string;
}

/* ---------- Models ---------- */

export type ModelKind = 'speech' | 'language' | 'voice';

export interface ModelInfo {
  id: string;
  kind: ModelKind;
  /** Our name (brand.json, L42), such as "Sounder". */
  name: string;
  /** "Runs on <real model>, an open model (size).": the real model, always shown under ours. */
  runsOn?: string;
  /** Where it comes from, shown plainly in the UI. */
  source: 'built-into-macos' | 'download';
  sizeBytes: number;
  languages: string;
  license: string;
  status: 'ready' | 'available' | 'downloading' | 'unsupported';
  progress?: number; // 0..1 while downloading
  recommended?: boolean;
  note?: string;
}

/* ---------- Agent ---------- */

export type RiskLevel = 'read' | 'change' | 'install' | 'delete' | 'send' | 'spend' | 'settings';

export interface PlanStep {
  id: string;
  title: string;
  detail?: string;
  tool: string;
  risk: RiskLevel;
  /** True when the current permission mode pauses this step for your OK. */
  needsApproval: boolean;
  /** What the permission mode decided: run on its own, pause for your OK, or block (hard limit). */
  verdict?: 'run' | 'pause' | 'block';
  /** One plain sentence saying why, shown on the plan and the approval card. */
  reason?: string;
  /** Tool arguments the classifier reads (url, path, source). */
  args?: Record<string, string>;
  status: 'pending' | 'running' | 'waiting-approval' | 'done' | 'skipped' | 'failed';
  result?: string;
}

export interface AgentPlan {
  id: string;
  request: string;
  summary: string;
  reasoning?: string;
  /** What Flow says about the plan right now, in one breath: the plan, a question for you, or the outcome. Spoken when speakReplies is on, always shown. */
  reply?: string;
  steps: PlanStep[];
  model: string;
  createdAt: string;
}

export interface ActionLogEntry {
  id: string;
  at: string;
  planId: string;
  stepId: string;
  description: string;
  outcome: 'done' | 'denied' | 'failed' | 'undone';
  undoable: boolean;
  /** Set when another agent asked for this through Flow MCP, for example "Claude Code". */
  client?: string;
}

/** One move of the real pointer, as the sprite follows it (crates/flowship-core/src/motion.rs). */
export interface CursorGlide {
  fromX: number;
  fromY: number;
  /** How long it takes, in milliseconds. */
  ms: number;
  /** When it started, in milliseconds since 1970. */
  startedAt: number;
  /** The start velocity times the duration, in points (a new target mid-move). */
  carryX: number;
  carryY: number;
}

/** Drives the Agent overlay (route /overlay): Flow's pixel cursor and, in Watch mode, the yellow screen ring. Screen coordinates in points, origin top-left of the main display. */
export interface AgentVisual {
  active: boolean;
  mode: AgentExecution;
  /** Short status near the cursor ("Opening the App Store"). */
  label?: string;
  cursor?: {
    x: number;
    y: number;
    action: 'move' | 'point' | 'click' | 'think';
    /** Which action it is (typing, a shortcut, a drag, ...), for its own animation (src-tauri agent/types.rs ActionKind). */
    kind?: FlowActionKind;
    /** Flow moves the real pointer on this plan (Watch mode): the sprite follows it in lockstep, from the same point, on the same curve, from the same moment. */
    glide?: CursorGlide;
  };
  /** The window or element Flow is working on, when known. */
  target?: { x: number; y: number; width: number; height: number };
  /** Set when another agent is driving Flow through MCP; the ring's label names it ("Claude Code is using Flow"). */
  client?: string;
}

/** Flow is working on a task, from its start to its end ('agent-working'). The overlay keeps the screen ring up the whole time and turns it rainbow after five minutes. */
export interface AgentWorking {
  active: boolean;
  planId?: string;
  mode: AgentExecution;
  /** When the work started, in milliseconds since 1970. */
  since: number;
}

/** The camera housing at the top of a built-in display, in points from the main display's top-left. */
export interface ScreenNotch {
  x: number;
  width: number;
  height: number;
}

/* ---------- Flow for other agents (MCP, D72) ---------- */

/** An agent app that asked to use Flow through MCP (Claude Code, Codex, Claude Desktop, any MCP client). */
export interface McpClient {
  id: string;
  /** Display name from the client's MCP handshake, for example "Claude Code". */
  name: string;
  version?: string;
  /** waiting: asked and needs your answer. */
  status: 'waiting' | 'allowed' | 'denied';
  firstSeen: string;
  lastSeen?: string;
  /** How many actions it has run through Flow. */
  actions: number;
}

/* ---------- Usage: streak, tokens, savings ---------- */

/** One local day of dictation. */
export interface UsageDay {
  /** Local date, YYYY-MM-DD. */
  date: string;
  words: number;
  /** Estimated tokens: about four characters per token. */
  tokens: number;
  /** Seconds of speech. */
  seconds: number;
}

export interface UsageStats {
  /** Consecutive local days with a dictation, ending today (or yesterday until today has one). */
  streak: number;
  bestStreak: number;
  /** True once today has a dictation: the flame is lit. */
  activeToday: boolean;
  totalWords: number;
  totalTokens: number;
  totalSeconds: number;
  /** Local date of the first dictation, or null before any. */
  since: string | null;
  /** The last 84 days, oldest first, for the activity calendar. */
  days: UsageDay[];
}

/* ---------- Voice (Agent speaks) ---------- */

export interface VoiceInfo {
  /** 'phonon-hadley' and friends, or 'apple-system' for the Mac's own voice. */
  id: string;
  name: string;
  /** One line on how the voice sounds. */
  description: string;
  /** BCP 47, for example 'en-US' or 'en-GB'. */
  locale: string;
  engine: 'phonon' | 'apple';
  /** The ModelInfo id this voice needs (one shared download for all five). Apple voices need none. */
  modelId?: string;
  ready: boolean;
}

/** Live state of a spoken reply. The same text is on screen the whole time. */
export interface SpeechState {
  /** What is being spoken: a plan id or a reply id. */
  id: string;
  text: string;
  state: 'speaking' | 'done' | 'stopped';
  /** Character range of the word being spoken now, for the caption highlight. */
  range?: [number, number];
  voiceId: string;
}

/* ---------- Code ---------- */

export type ProviderId =
  | 'anthropic'
  | 'openai'
  | 'openrouter'
  | 'groq'
  | 'xai'
  | 'google'
  | 'mistral'
  | 'deepseek'
  | 'cerebras'
  | 'huggingface'
  | 'nvidia'
  | 'together'
  | 'custom';

export interface ProviderKeyStatus {
  provider: ProviderId;
  /** Never the key itself: only a masked hint such as "sk-ant-...7Qx". */
  hint: string;
  baseUrl?: string;
  model?: string;
  verified: boolean;
}

export interface StructuredTask {
  goal: string;
  context: string;
  constraints: string[];
  doneWhen: string[];
}

export type CodeEvent =
  | { kind: 'assistant-text'; text: string }
  | { kind: 'tool-request'; id: string; tool: string; summary: string; command?: string; path?: string; diff?: string; risk: RiskLevel }
  | { kind: 'tool-result'; id: string; ok: boolean; output: string }
  | { kind: 'done'; usage?: { inputTokens: number; outputTokens: number } }
  | { kind: 'error'; message: string };

/* ---------- Updates ---------- */

export interface UpdateStatus {
  state: 'idle' | 'checking' | 'available' | 'downloading' | 'ready' | 'error' | 'up-to-date';
  channel: UpdateChannel;
  currentVersion: string;
  version?: string;
  notes?: string;
  progress?: number; // 0..1 while downloading
  /** A plain sentence. Only present after a check the person asked for failed, or an install did not work. */
  message?: string;
  /** When the last check reached the server, in milliseconds since 1970. */
  lastCheckedAt?: number;
  /** A version that did not start and was replaced by the one before it. Shown once, then dismissed. */
  rolledBack?: { version: string; restored: string };
}

/* ---------- Screen tasks ---------- */

/** One update from a screen task (agent/task.rs, decision D79). */
export type AgentTaskEvent =
  | { kind: 'say'; planId: string; text: string }
  /** `action`: what the step does, for its icon beside the step line. */
  | { kind: 'step'; planId: string; id: string; title: string; status: 'running' | 'done' | 'failed' | 'denied'; detail?: string; action?: FlowActionKind }
  | { kind: 'ask'; planId: string; requestId: string; title: string; reason: string }
  /** The user sent Flow a note while it works ("wait, undo that"). */
  | { kind: 'note'; planId: string; text: string }
  /** The paragraph Flow is writing now, so far, as it streams; its 'say' follows with the whole of it. */
  | { kind: 'typing'; planId: string; text: string }
  | { kind: 'done'; planId: string; ok: boolean; text: string }
  /** The task's goal, set by Flow from the request in its first turn, with the work style and which checks the last finish check found met. */
  | { kind: 'goal'; planId: string; outcome: string; doneWhen: string[]; outOfScope: string[]; style: string[]; met: boolean[] }
  /** The web pages the answer rests on, sent just before it ends (src-tauri agent/web.rs). */
  | { kind: 'sources'; planId: string; sources: WebSource[] };

/* ---------- Events pushed from native ---------- */

export interface BridgeEvents extends TriggerEvents, GhostEvents, ProviderEvents, BuddyEvents, PlanEvents, DeviceEvents, PrivacyEvents, BrowserEvents, ConverseEvents, HearEvents, AskEvents, ScheduleEvents, EmergencyEvents, RestrictedEvents, LessonEvents {
  bubble: BubbleSnapshot;
  /** The popup's own snapshot, with the live transcript's stages; only the popup listens (the others get "bubble" without them). */
  'bubble-popup': BubbleSnapshot;
  level: number; // smoothed mic RMS 0..1, ~30 Hz while listening
  history: HistoryEntry;
  'model-progress': { id: string; progress: number; status: ModelInfo['status'] };
  permissions: PermissionStatus;
  'learned-word': DictionaryEntry;
  'agent-plan': AgentPlan;
  /** A screen task's progress: what Flow says, each action, a question, the end. */
  'agent-task': AgentTaskEvent;
  'code-event': { sessionId: string; event: CodeEvent };
  'agent-visual': AgentVisual;
  /** Flow started or finished working on a task. */
  'agent-working': AgentWorking;
  /** "Tell Flow" was pressed on the screen overlay: the Agent screen readies its note box. */
  'agent-note-open': Record<string, never>;
  /** The note box on the screen overlay closed (Esc, or Flow went on without a note). */
  'agent-note-close': Record<string, never>;
  /** What Flow knows changed: a scan started or ended, or names were removed. */
  'context-status': ContextStatus;
  /** The wake word started an Agent plan (D85); `running` while it runs. */
  'agent-wake': { plan: AgentPlan; running: boolean };
  /** The wake word asked for coding work: Code takes the request (D85). `heard`: the always-on listener heard it, so Code only fills the task box (L13). */
  'flow-wake': { target: 'code'; request: string; heard?: boolean };
  speech: SpeechState;
  /** Usage changed after a dictation. */
  stats: UsageStats;
  /** A client asked to use Flow, or its status changed. */
  'mcp-client': McpClient;
  navigate: { route: string };
  update: UpdateStatus;
}

export type Unlisten = () => void;

export interface Bridge {
  readonly native: boolean;
  on<K extends keyof BridgeEvents>(event: K, handler: (payload: BridgeEvents[K]) => void): Unlisten;

  dictation: {
    /** For practice in onboarding and the in-app try-it box. */
    start(options?: { handsFree?: boolean; command?: boolean }): Promise<void>;
    stop(): Promise<void>;
    cancel(): Promise<void>;
    /** Re-run a cancelled recording from its saved audio (within the 3 s undo window). */
    undo(): Promise<void>;
    /** Copy the last transcript to the clipboard (normal copy, not transient). */
    copyLast(): Promise<void>;
    /** Runs the error bubble's action (snapshot.action): Download or Retry. */
    action(): Promise<void>;
    snapshot(): Promise<BubbleSnapshot>;
    /** Run text through the full Scribe pipeline without audio (used by tests and the playground). */
    process(raw: string, appBundleId?: string): Promise<{ text: string; edits: string[] }>;
  };
  history: {
    list(q?: HistoryQuery): Promise<HistoryEntry[]>;
    remove(id: string): Promise<void>;
    clear(): Promise<void>;
    copy(id: string): Promise<void>;
  };
  dictionary: {
    list(): Promise<DictionaryEntry[]>;
    upsert(entry: Omit<DictionaryEntry, 'id' | 'createdAt'> & { id?: string }): Promise<DictionaryEntry>;
    remove(id: string): Promise<void>;
  };
  snippets: {
    list(): Promise<Snippet[]>;
    upsert(snippet: Omit<Snippet, 'id' | 'createdAt'> & { id?: string }): Promise<Snippet>;
    remove(id: string): Promise<void>;
  };
  settings: {
    get(): Promise<Settings>;
    set(patch: Partial<Settings>): Promise<Settings>;
  };
  /** What Flow knows from this Mac (D83). */
  context: {
    status(): Promise<ContextStatus>;
    /** Reads the Mac again now. */
    scan(): Promise<ContextStatus>;
    list(q: KnownQuery): Promise<KnownPage>;
    /** Removes a name; Flow does not learn it again. */
    remove(id: string): Promise<KnownEntry | null>;
    restore(entry: KnownEntry): Promise<void>;
    openPrivacy(pane: 'contacts' | 'full-disk'): Promise<void>;
  };
  system: {
    info(): Promise<SystemInfo>;
    permissions(): Promise<PermissionStatus>;
    requestPermission(kind: PermissionKind): Promise<PermissionState>;
    openSettingsPane(pane: PermissionKind | 'keyboard'): Promise<void>;
    /** Sets macOS "Press Globe key to" to Do Nothing in one step, so fn only talks to FlowShip. Returns the new status. */
    fixGlobeKey(): Promise<PermissionStatus>;
    completeOnboarding(): Promise<void>;
    onboardingDone(): Promise<boolean>;
  };
  models: {
    list(): Promise<ModelInfo[]>;
    /** Runs the setup's pass for this one model (the one download engine); rejects in words when another pass is running. */
    download(id: string): Promise<void>;
    /** Stops this one model; a pass fetching others goes on. */
    cancel(id: string): Promise<void>;
    remove(id: string): Promise<void>;
  };
  agent: {
    plan(request: string): Promise<AgentPlan>;
    approve(planId: string, stepId: string): Promise<PlanStep>;
    deny(planId: string, stepId: string): Promise<PlanStep>;
    run(planId: string): Promise<AgentPlan>;
    /** Stops a running plan (Esc in Watch mode, the Stop button anywhere). */
    stop(planId: string): Promise<void>;
    /** The Kill Switch: ends every FlowShip process at once, after a small continuation record. Asks nothing. */
    killSwitch(): Promise<void>;
    /** A task the Kill Switch ended, waiting to be continued (null when none, or older than 24 hours). */
    continuation(): Promise<ContinuationCard | null>;
    /** Continue it: a new task with the same request and what Flow had done; the record is deleted. */
    continueTask(): Promise<void>;
    /** Discard it: the record is deleted. */
    discardContinuation(): Promise<void>;
    /** Answers a screen task's question: allow or deny one action. */
    taskAnswer(requestId: string, allow: boolean): Promise<void>;
    /** Sends Flow a note while it works on a screen task; it reads it before its next action. Resolves to the plan it went to. */
    taskNote(planId: string | null, text: string): Promise<string>;
    /** The overlay's clickable areas (its buttons), in screen points. */
    overlayHits(rects: { x: number; y: number; width: number; height: number }[]): Promise<void>;
    /** The main display's notch, if it has one. */
    overlayNotch(): Promise<ScreenNotch | null>;
    /** Brings up the Agent screen with its note box ready (Tell Flow on the overlay, where the overlay cannot take typing). */
    openNote(): Promise<void>;
    /**
     * Tell Flow on the overlay: the overlay takes the keyboard for its own note box without bringing
     * FlowShip forward, and Flow holds its next action until the note comes. False where the overlay
     * cannot take typing (use openNote then).
     */
    noteBegin(): Promise<boolean>;
    /** The overlay's note box closed: the keyboard goes back to the app in front and Flow goes on. */
    noteEnd(why?: 'Esc' | 'sent' | 'closed'): Promise<void>;
    log(): Promise<ActionLogEntry[]>;
    undo(entryId: string): Promise<ActionLogEntry>;
  };
  stats: {
    /** Streak and totals, kept in the app's database so they outlive history retention. */
    get(): Promise<UsageStats>;
    /** Clears the streak and totals; history is untouched. */
    reset(): Promise<UsageStats>;
  };
  mcp: {
    clients(): Promise<McpClient[]>;
    /** Answers a client's request to use Flow, or changes the answer later. */
    setClient(id: string, allow: boolean): Promise<McpClient>;
    /** Removes a client; it has to ask again next time. */
    forget(id: string): Promise<void>;
    /** Stops what other agents are doing through Flow right now (one client, or all when no id). Their next request starts fresh. */
    stop(id?: string): Promise<void>;
    /** Absolute path of the flowship-mcp binary inside the installed app, for setup commands. */
    serverPath(): Promise<string>;
  };
  voice: {
    list(): Promise<VoiceInfo[]>;
    /**
     * Says a line in that voice: `text`, or the sample line when it is empty. `tuning` is how the
     * voice should sound for this once (the sliders as they stand); without it the voice's saved tuning.
     */
    preview(voiceId: string, options?: { text?: string; tuning?: VoiceTuning }): Promise<void>;
    /** Says text in the chosen voice (or the one given). Progress arrives as 'speech' events. */
    speak(text: string, options?: { id?: string; voiceId?: string }): Promise<void>;
    /** Stops at once: Esc, the Stop button, or when you start talking. */
    stop(): Promise<void>;
  };
  updates: {
    status(): Promise<UpdateStatus>;
    check(): Promise<UpdateStatus>;
    /** Installs the downloaded update and relaunches FlowShip ("Reload to update"). */
    installAndRelaunch(): Promise<void>;
    /** The network came back: check at once if the last check did not work. Quiet. */
    networkBack(): Promise<void>;
    /** The window has shown the "went back to the previous version" notice. */
    dismissNotice(): Promise<void>;
  };
  code: {
    keys(): Promise<ProviderKeyStatus[]>;
    /** Stores the key in the macOS Keychain. The key never comes back to the UI. */
    saveKey(key: string, options?: { baseUrl?: string; model?: string; provider?: ProviderId }): Promise<ProviderKeyStatus>;
    removeKey(provider: ProviderId): Promise<void>;
    /** The models a provider offers, read from its own list with the key being added (or the saved key). */
    models(provider: ProviderId, options?: { key?: string; baseUrl?: string }): Promise<string[]>;
    /** Flow and Code use this saved key from now on (the newest key is the one in use). */
    useKey(provider: ProviderId): Promise<ProviderKeyStatus[]>;
    /** Changes the model a saved key uses. */
    setModel(provider: ProviderId, model: string): Promise<ProviderKeyStatus>;
    shapeTask(spoken: string): Promise<StructuredTask>;
    start(task: StructuredTask | string, projectDir: string): Promise<{ sessionId: string }>;
    /** `always`: the user chose to allow this kind of request for the rest of the session. */
    respond(sessionId: string, requestId: string, allow: boolean, always?: boolean): Promise<void>;
    stop(sessionId: string): Promise<void>;
    pickProject(): Promise<string | null>;
  };
  /* Flow upgrade areas: one file per area under ./areas (docs/flow-upgrade/contracts.md). */
  triggers: TriggerBridge;
  ghost: GhostBridge;
  /** Talking to Flow while it works, and pausing it (src-tauri converse.rs). */
  converse: ConverseBridge;
  providers: ProviderBridge;
  buddies: BuddyBridge;
  plan: PlanBridge;
  device: DeviceBridge;
  privacy: PrivacyBridge;
  browser: BrowserBridge;
  abilities: AbilityBridge;
  /** Requests Flow does later (bridge/areas/schedule.ts). */
  schedule: ScheduleBridge;
  /** A question Flow asks the person mid-task (bridge/areas/ask.ts). */
  ask: AskBridge;
  /** Stopping everything from the keyboard (bridge/areas/emergency.ts). */
  emergency: EmergencyBridge;
  /** What macOS lets FlowShip do (bridge/areas/restricted.ts). */
  restricted: RestrictedBridge;
  /** Flow teaching on a board in its own window (bridge/areas/lesson.ts, lesson/ops.ts). */
  lesson: LessonBridge;
}
