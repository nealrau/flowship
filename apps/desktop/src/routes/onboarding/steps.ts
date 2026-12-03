/*
 * The onboarding steps, their titles, and the checks that decide whether a
 * visited step is finished or still needs attention. Pure functions only, so
 * the rail, the steps, and the summary on the last step agree.
 */
import type { AgentPlan, ModelInfo, PermissionStatus, PushKey, Settings } from '@/bridge/types';
import brand from '../../../../../brand.json';

/** The app's and the assistant's names come from brand.json, so a rename stays a one-file change (D61). */
export const APP = brand.name;
export const FLOW = brand.assistantName;

export const STEPS = ['hello', 'permissions', 'key', 'models', 'chat', 'modes', 'ready'] as const;
export type StepId = (typeof STEPS)[number];
export type Platform = 'macos' | 'windows';

export function stepTitle(step: StepId, platform: Platform): string {
  switch (step) {
    case 'hello':
      return 'Hello';
    case 'permissions':
      return 'Permissions';
    case 'key':
      return platform === 'windows' ? 'Talk key' : 'fn key';
    case 'models':
      return 'Speech and voice';
    case 'chat':
      return 'Getting to know you';
    case 'modes':
      return 'Try each mode';
    case 'ready':
      return 'Ready';
  }
}

export function stepFromRoute(route: string): StepId | null {
  const match = /^\/onboarding\/([a-z]+)/.exec(route);
  const id = match?.[1];
  return id && (STEPS as readonly string[]).includes(id) ? (id as StepId) : null;
}

/** The key held to talk on this system. Windows always uses Ctrl and Win. */
export function effectivePushKey(settings: Settings | null, platform: Platform): PushKey {
  if (platform === 'windows') return 'ctrl-win';
  const key = settings?.pushKey ?? 'fn';
  return key === 'ctrl-win' ? 'fn' : key;
}

/** The push key in words, for sentences: "Hold fn", "Hold right Option". */
export function pushKeyWords(key: PushKey): string {
  switch (key) {
    case 'right-option':
      return 'right Option';
    case 'right-command':
      return 'right Command';
    case 'f19':
      return 'F19';
    case 'ctrl-win':
      return 'Ctrl and Win';
    case 'fn':
      return 'fn';
  }
}

export function deviceWord(platform: Platform): string {
  return platform === 'windows' ? 'this PC' : 'this Mac';
}

/** Microphone and Accessibility on macOS; only the microphone on Windows. */
export function permissionsOk(p: PermissionStatus | null, platform: Platform): boolean | null {
  if (!p) return null;
  return p.microphone === 'granted' && (platform === 'windows' || p.accessibility === 'granted');
}

/** fn is ready when the Globe key does nothing, or another key is in use. */
export function keyOk(p: PermissionStatus | null, settings: Settings | null, platform: Platform): boolean | null {
  if (platform === 'windows') return true;
  if (!p || !settings) return null;
  return effectivePushKey(settings, platform) !== 'fn' || p.globeKeyAction === 'do-nothing';
}

/** The speech model dictation will use, if it is ready. */
export function chosenSpeechModel(models: readonly ModelInfo[], settings: Settings | null): ModelInfo | undefined {
  const speech = models.filter((m) => m.kind === 'speech');
  return speech.find((m) => m.id === settings?.speechEngine) ?? speech.find((m) => m.status === 'ready');
}

export function speechOk(models: readonly ModelInfo[], settings: Settings | null): boolean | null {
  if (models.length === 0 || !settings) return null;
  return chosenSpeechModel(models, settings)?.status === 'ready';
}

/** The models step is done: the speech model and Flow's voice are both here (the voice is required). */
export function modelsOk(models: readonly ModelInfo[], settings: Settings | null): boolean | null {
  const speech = speechOk(models, settings);
  if (speech === null) return null;
  const voiceReady = models.filter((m) => m.kind === 'voice').every((m) => m.status === 'ready' || m.status === 'unsupported');
  return speech && voiceReady;
}

/** The mock (and any bridge) may mutate plan objects it already sent, so keep our own copy. */
export function copyPlan(plan: AgentPlan): AgentPlan {
  return { ...plan, steps: plan.steps.map((s) => ({ ...s })) };
}

/** Appends dictated text to what is already in a field, the way a paste at the end would. */
export function appendText(previous: string, next: string): string {
  if (!previous.trim()) return next;
  return `${previous.replace(/\s+$/, '')} ${next}`;
}
