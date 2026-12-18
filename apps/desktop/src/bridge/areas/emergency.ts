/*
 * The emergency stop (src-tauri/src/emergency.rs): a few taps of one key stop
 * everything Flow does. One file per area (docs/flow-upgrade/contracts.md):
 * its settings mirror src-tauri/src/settings/emergency.rs (camelCase JSON,
 * same defaults), the rules for keys and counts mirror
 * crates/flowship-core/src/emergency.rs.
 */
import { invoke } from '@tauri-apps/api/core';

export type EmergencyKey = 'right-command' | 'right-option' | 'right-control' | 'right-shift' | 'escape';

export interface EmergencySettings {
  /** The shortcut is on. Stop everything in the menu bar menu works either way. */
  on: boolean;
  key: EmergencyKey;
  /** Taps of the key: 2 to 4, Esc at least 3. */
  presses: number;
}

export const emergencyDefaults: EmergencySettings = { on: true, key: 'right-command', presses: 3 };

/** Every key, in the order a taken one moves on to, with its name in a sentence. */
export const EMERGENCY_KEYS: readonly { value: EmergencyKey; words: string }[] = [
  { value: 'right-command', words: 'right Command' },
  { value: 'right-option', words: 'right Option' },
  { value: 'right-control', words: 'right Control' },
  { value: 'right-shift', words: 'right Shift' },
  { value: 'escape', words: 'Esc' },
];

export const keyWords = (key: EmergencyKey): string => EMERGENCY_KEYS.find((k) => k.value === key)?.words ?? key;

/** The fewest taps a key may take: Esc twice already stops a task. */
export const leastPresses = (key: EmergencyKey): number => (key === 'escape' ? 3 : 2);

/** The emergency key the dictation key takes, if it is one of them. */
export const takenBy = (pushKey: string | undefined): EmergencyKey | null => (pushKey === 'right-command' || pushKey === 'right-option' ? pushKey : null);

/** The settings as they are used: a count in range, and never the dictation key. */
export function emergencyFor(settings: EmergencySettings, pushKey: string | undefined): EmergencySettings {
  const taken = takenBy(pushKey);
  const key = settings.key === taken ? (EMERGENCY_KEYS.find((k) => k.value !== taken)?.value ?? settings.key) : settings.key;
  return { ...settings, key, presses: Math.min(4, Math.max(leastPresses(key), settings.presses)) };
}

/** Whether the shortcut can work now, and why not. */
export interface EmergencyState {
  listening: boolean;
  reason: string | null;
  needsAccessibility: boolean;
}

/** A clean tap seen by the practice area: how many so far, and whether that was the last one. */
export interface EmergencyPress {
  count: number;
  done: boolean;
}

/** Events this area sends to the webviews: name to payload. */
export interface EmergencyEvents {
  'emergency-press': EmergencyPress;
  /** The dictation key took the emergency stop's key, which moved to another one. */
  'emergency-moved': { text: string };
}

/** Commands of this area, as `bridge.emergency`. */
export interface EmergencyBridge {
  state(): Promise<EmergencyState>;
  /** Stops everything now. */
  stop(): Promise<void>;
  /** While the practice area is open, taps show there and stop nothing. Say so again every few seconds. */
  practice(on: boolean): Promise<void>;
}

export const emergencyTauri: EmergencyBridge = {
  state: () => invoke('emergency_state'),
  stop: () => invoke('emergency_stop'),
  practice: (on) => invoke('emergency_practice', { on }),
};

/** How the mock sends this area's events. */
export interface EmergencyEmit {
  (event: 'emergency-press', payload: EmergencyPress): void;
}

const CODES: Record<EmergencyKey, string> = { 'right-command': 'MetaRight', 'right-option': 'AltRight', 'right-control': 'ControlRight', 'right-shift': 'ShiftRight', escape: 'Escape' };

/** The browser preview: the page's own key events stand in for the system-wide ones, with the same limits. */
export function emergencyMock(emit: EmergencyEmit, settings: () => EmergencySettings): EmergencyBridge {
  let taps: number[] = [];
  let down: number | null = null;
  const onDown = (e: KeyboardEvent) => {
    if (e.repeat) return;
    if (e.code === CODES[settings().key]) down = e.timeStamp;
    else [taps, down] = [[], null];
  };
  const onUp = (e: KeyboardEvent) => {
    const from = down;
    down = null;
    if (e.code !== CODES[settings().key] || from === null || e.timeStamp - from >= 350) {
      taps = [];
      return;
    }
    const { presses } = settings();
    taps = [...taps, from].filter((t) => e.timeStamp - t <= presses * 300);
    const done = taps.length >= presses;
    emit('emergency-press', { count: taps.length, done });
    if (done) taps = [];
  };
  return {
    state: async () => ({ listening: true, reason: null, needsAccessibility: false }),
    stop: async () => undefined,
    async practice(on) {
      window.removeEventListener('keydown', onDown);
      window.removeEventListener('keyup', onUp);
      if (!on) return;
      window.addEventListener('keydown', onDown);
      window.addEventListener('keyup', onUp);
    },
  };
}
