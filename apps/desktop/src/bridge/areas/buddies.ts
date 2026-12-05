/*
 * The bridge for Flow Buddies (idea 7). Owner: builder-models.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/buddies.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 *
 * Buddies are helpers Flow can call for a large task; they do parts of it at
 * the same time, so the task uses the user's usage faster. Flow asks first
 * (the approval queue); these events let the Agent screen show what happens.
 */
import { invoke } from '@tauri-apps/api/core';

export interface BuddySettings {
  /** Flow may offer Buddies for a large task. Each time it still asks first. */
  enabled: boolean;
}

export const buddyDefaults: BuddySettings = { enabled: true };

/** Token counts; the cache fields come when the provider used its prompt cache. */
export interface BuddyUsage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens?: number;
  cacheWriteTokens?: number;
}

/** `BuddyEvent` in src-tauri/src/agent/buddies.rs. */
export type BuddyEvent =
  /** `total` is an estimate (from this task's own turns when `measured`); Buddies stop past `ceiling` tokens. */
  | { kind: 'asking'; planId: string; count: number; faster: number; total: number; ceiling: number; measured: boolean }
  | { kind: 'declined'; planId: string }
  | { kind: 'started'; planId: string; count: number; atOnce: number; faster: number; total: number; ceiling: number; measured: boolean }
  | { kind: 'buddy'; planId: string; index: number; part: string; status: 'waiting' | 'working' | 'done' | 'failed' | 'stopped'; text?: string }
  | { kind: 'usage'; planId: string; usage: BuddyUsage };

/** Events this area sends to the webviews: name to payload. */
export interface BuddyEvents {
  'flow-buddies': BuddyEvent;
}

/** Commands of this area, as `bridge.buddies`. */
// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface BuddyBridge {}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const buddyTauri: BuddyBridge = {};

/** Browser preview: answers from memory, so every screen works in a plain browser. */
export function buddyMock(_emit: <K extends keyof BuddyEvents>(event: K, payload: BuddyEvents[K]) => void): BuddyBridge {
  return {};
}
