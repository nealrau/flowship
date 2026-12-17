/*
 * Talking to Flow while it works, and taking the Mac back from it (src-tauri/src/converse.rs).
 * One file per area (docs/flow-upgrade/contracts.md): the events it sends to the webviews,
 * its commands, and both implementations of them. Its two settings are plain fields on
 * Settings (`agentListenDuringTasks`, `agentSpokenProgress`).
 */
import { invoke } from '@tauri-apps/api/core';

/** The `converse` event: what the notch shows about listening and pausing during a task. */
export interface ConverseState {
  /** Flow is working on a task and listens to the person (the setting is on). */
  on: boolean;
  /** The microphone is open for it right now. */
  listening: boolean;
  /** The notch's mic toggle closed the microphone. */
  muted: boolean;
  /** Flow waits: 'input', the person is using the Mac (Watch mode); 'voice', they said wait. */
  paused?: 'input' | 'voice';
  /** The person's last words to Flow, while they show. */
  heard?: string;
}

export const converseIdle: ConverseState = { on: false, listening: false, muted: false };

/** A short line the notch shows for `ms`, then drops ("Press Esc again to stop"). */
export interface NotchHint {
  text: string;
  ms: number;
}

/** Events this area sends to the webviews: name to payload. */
export interface ConverseEvents {
  converse: ConverseState;
  /** The microphone's level while Flow listens during a task, 0 to 1, about 30 a second. */
  'listen-level': number;
  'notch-hint': NotchHint;
}

/** Commands of this area, as `bridge.converse`. */
export interface ConverseBridge {
  state(): Promise<ConverseState>;
  /** Closes the microphone while Flow works (true), or opens it again. */
  mute(muted: boolean): Promise<void>;
  /** Flow takes over again at once after a pause. */
  resume(): Promise<void>;
}

export const converseTauri: ConverseBridge = {
  state: () => invoke('converse_state'),
  mute: (muted) => invoke('converse_mute', { muted }),
  resume: () => invoke('converse_resume'),
};

/** How the mock sends this area's events (one signature, so the shared emit fits). */
export interface ConverseEmit {
  (event: 'converse', payload: ConverseState): void;
}

/** The browser preview: the toggle and Resume change the state the notch shows; `task` is the mock's own task starting and ending. */
export function converseMock(emit: ConverseEmit): ConverseBridge & { task(on: boolean): void } {
  let state: ConverseState = { ...converseIdle };
  const set = (next: Partial<ConverseState>) => {
    state = { ...state, ...next };
    emit('converse', state);
  };
  return {
    async state() {
      return state;
    },
    async mute(muted) {
      set({ muted, listening: state.on && !muted });
    },
    async resume() {
      set({ paused: undefined });
    },
    task(on) {
      set(on ? { on: true, listening: !state.muted, paused: undefined, heard: undefined } : { on: false, listening: false, paused: undefined, heard: undefined });
    },
  };
}
