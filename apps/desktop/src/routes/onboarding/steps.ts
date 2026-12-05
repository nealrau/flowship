/*
 * The onboarding steps, their titles, and the checks that decide whether a
 * visited step is finished or still needs attention. Pure functions only, so
 * the rail, the steps, and the summary on the last step agree.
 */
import type { InstallPlan } from '@/bridge/areas/device';
import type { AgentPlan, ModelInfo, PermissionStatus, PushKey, Settings } from '@/bridge/types';
import brand from '../../../../../brand.json';

/** The app's and the assistant's names come from brand.json, so a rename stays a one-file change (D61). */
export const APP = brand.name;
export const FLOW = brand.assistantName;

/**
 * The setup downloads in one place: the pass in the This Mac (This PC) step, right after the choice it downloads for
 * (builder-device). There is no separate step for the speech model and the voices: they are lines of that pass.
 * The account step (sign in with Google, or continue free) comes right after hello. Step names are lower case letters
 * only: the setup remembers its step by name across restarts (system_onboarding_remember checks that).
 */
export const STEPS = ['hello', 'account', 'permissions', 'key', 'device', 'chat', 'modes', 'ready'] as const;
export type StepId = (typeof STEPS)[number];
export type Platform = 'macos' | 'windows';

export function stepTitle(step: StepId, platform: Platform): string {
  switch (step) {
    case 'hello':
      return 'Hello';
    case 'account':
      return 'Account';
    case 'permissions':
      return 'Permissions';
    case 'key':
      return platform === 'windows' ? 'Talk key' : 'fn key';
    case 'device':
      return platform === 'windows' ? 'This PC' : 'This Mac';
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

/** The permissions the setup cannot go on without: Microphone and Accessibility on macOS; only the microphone on Windows. Screen Recording is asked in the same pass but never blocks the setup (macOS often applies it only after a restart). */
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

/**
 * The This Mac step is done when the pass's plan (device_install_plan) has nothing left to fetch: what the person's
 * choice needs is on the disk. Only the plan decides, so a model the choice does not use (the Phonon voices on Longest
 * battery, which speaks with the Mac voice) never marks the setup. Null while the plan is read.
 */
export function installOk(plan: InstallPlan | null): boolean | null {
  if (!plan) return null;
  return plan.items.every((i) => i.status === 'installed');
}

/** Which visited steps are done (true), still need the person (false: "needs attention"), or are not known yet (null). The downloads count through the pass's plan only. */
export function stepAttention(input: { permissions: PermissionStatus | null; settings: Settings | null; models?: readonly ModelInfo[]; plan: InstallPlan | null; platform: Platform }): Record<StepId, boolean | null> {
  const { permissions, settings, plan, platform } = input;
  return {
    hello: true,
    // Never needs attention: continuing free is a finished choice.
    account: true,
    permissions: permissionsOk(permissions, platform),
    key: keyOk(permissions, settings, platform),
    device: installOk(plan),
    chat: true,
    modes: true,
    ready: true,
  };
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
