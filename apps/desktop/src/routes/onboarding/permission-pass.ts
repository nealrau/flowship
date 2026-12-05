/*
 * The one-pass permission step's logic (idea 2), pure so it can be tested.
 * The same list as flowship_core::interview::permission_pass: Microphone,
 * Accessibility and Screen Recording on macOS (so Screen Recording is never
 * first asked in the middle of a task; it never blocks the setup), plus
 * Contacts when the Contacts source of "What Flow knows" is on and Full
 * Disk Access when the browser source is. Windows asks only for the
 * microphone.
 */
import type { PermissionKind, PermissionState, PermissionStatus } from '@/bridge/types';
import type { Platform } from './steps';

export interface PassItem {
  kind: PermissionKind;
  required: boolean;
}

/** The "What Flow knows" sources that need a permission. */
export interface Knows {
  contacts: boolean;
  browser: boolean;
}

export function knowsFrom(context: { allowed: boolean; contacts: boolean; browser: boolean } | undefined): Knows {
  return { contacts: !!context?.allowed && context.contacts, browser: !!context?.allowed && context.browser };
}

export function permissionPass(platform: Platform, knows: Knows): PassItem[] {
  if (platform === 'windows') return [{ kind: 'microphone', required: true }];
  const pass: PassItem[] = [
    { kind: 'microphone', required: true },
    { kind: 'accessibility', required: true },
    { kind: 'screenRecording', required: false },
  ];
  if (knows.contacts) pass.push({ kind: 'contacts', required: false });
  if (knows.browser) pass.push({ kind: 'fullDiskAccess', required: false });
  return pass;
}

/** macOS applies Screen Recording only after the app restarts: asked, and still off. */
export function needsRestart(kind: PermissionKind, state: PermissionState, asked: boolean): boolean {
  return kind === 'screenRecording' && asked && state !== 'granted';
}

export function stateOf(p: PermissionStatus | null, kind: PermissionKind): PermissionState {
  return p?.[kind] ?? 'not-determined';
}

/** The permission the pass is on: the first one not granted and not set aside for now. */
export function currentPermission(pass: readonly PassItem[], p: PermissionStatus | null, later: ReadonlySet<PermissionKind>): PassItem | null {
  return pass.find((item) => stateOf(p, item.kind) !== 'granted' && !later.has(item.kind)) ?? null;
}

/** Every required permission is granted. */
export function passGranted(pass: readonly PassItem[], p: PermissionStatus | null): boolean {
  return !!p && pass.every((item) => !item.required || stateOf(p, item.kind) === 'granted');
}

/** The pass has nothing left to ask: everything is granted or set aside. The step then moves on by itself. */
export function passFinished(pass: readonly PassItem[], p: PermissionStatus | null, later: ReadonlySet<PermissionKind>): boolean {
  return !!p && currentPermission(pass, p, later) === null;
}

/**
 * What the button does for a permission. The system's own prompt the first
 * time; Full Disk Access has none, and after a no only the switch in
 * Settings can turn it on.
 */
export function actionFor(kind: PermissionKind, state: PermissionState, asked: boolean): 'allow' | 'settings' | 'blocked' {
  if (state === 'restricted') return 'blocked';
  if (kind === 'fullDiskAccess' || state === 'denied' || asked) return 'settings';
  return 'allow';
}

export const PERMISSION_TITLE: Record<PermissionKind, string> = {
  microphone: 'Microphone',
  accessibility: 'Accessibility',
  inputMonitoring: 'Input Monitoring',
  automation: 'Automation',
  screenRecording: 'Screen Recording',
  contacts: 'Contacts',
  fullDiskAccess: 'Full Disk Access',
};
