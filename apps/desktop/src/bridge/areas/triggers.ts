/*
 * The bridge for trigger keys and the wake word (idea 1). Owner: builder-shell.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/triggers.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 *
 * Bindings: the trigger key alone, or held with one more key (a letter or a
 * digit, as the user's own keyboard layout types it), starts a function the
 * user assigns. Agent mode is the trigger with Control (agentKeys below), so
 * no letter is taken by default. The rules match flowship_core::bindings: one function per
 * chord, the trigger alone always starts something that listens, and a
 * default second key works only with fn or F19. With Right Option or Right
 * Command as the trigger, only second keys the user added on purpose
 * (confirmed, after the warning of what they replace) work.
 */
import { invoke } from '@tauri-apps/api/core';

export type BoundFunction = 'dictation' | 'hands-free' | 'voice-edit' | 'assistant' | 'code' | 'paste-last';

/** `trigger` or `trigger+a`. */
export type ChordId = string;

export interface BindingSetting {
  chord: ChordId;
  function: BoundFunction;
  /** Added by the user on purpose, after being told what it replaces. */
  confirmed?: boolean;
}

export interface TriggerSettings {
  /** The always-on wake word listener. Off until the user says yes. */
  listen: boolean;
  /** Ask before running what the listener heard, every time. */
  confirmHeard: boolean;
  /** Which chord starts which function. */
  bindings: BindingSetting[];
  /** The live transcript in the dictation popup (Settings, Speech). On by default. */
  liveTranscript: boolean;
}

/** A fresh install: fn dictates. Agent mode is fn + Control, so no letter is taken. */
export const DEFAULT_BINDINGS: BindingSetting[] = [{ chord: 'trigger', function: 'dictation', confirmed: false }];

/**
 * What a modifier held with the trigger starts (flowship_core::bindings::modifier_function):
 * Control (Alt on Windows) is Agent mode unless voice edits use it; Option is voice edits when they use it.
 */
export function modifierStarts(modifier: 'control' | 'option', voiceEdit: 'control' | 'option' | 'off'): 'assistant' | 'voice-edit' | null {
  if (modifier === 'control') return voiceEdit === 'control' ? 'voice-edit' : 'assistant';
  return voiceEdit === 'option' ? 'voice-edit' : null;
}

export const triggerDefaults: TriggerSettings = { listen: false, confirmHeard: false, bindings: DEFAULT_BINDINGS, liveTranscript: true };

/** The push keys whose letters already mean something: no default second key. */
export function isModifierTrigger(pushKey: string): boolean {
  return pushKey === 'right-option' || pushKey === 'right-command' || pushKey === 'ctrl-win';
}

/** The bindings that work with this trigger key. */
export function effective(list: readonly BindingSetting[], pushKey: string): BindingSetting[] {
  return list.filter((b) => b.chord === 'trigger' || b.confirmed || !isModifierTrigger(pushKey));
}

/** What the trigger with this key does without FlowShip (flowship_core::bindings::replaces). */
export function replaces(pushKey: string, key: string): string | null {
  const k = key.toLowerCase();
  if (pushKey === 'f19') return null;
  if (pushKey === 'fn') {
    const globe: Record<string, string> = {
      a: 'moves the focus to the Dock',
      c: 'opens Control Center',
      e: 'opens the emoji picker',
      f: 'makes the window full screen',
      h: 'shows the desktop',
      m: 'moves the focus to the menu bar',
      n: 'opens Notification Center',
      q: 'starts a Quick Note',
    };
    return globe[k] ?? null;
  }
  if (pushKey === 'right-option') return 'types a special character, like å or ß';
  if (pushKey === 'right-command') {
    const command: Record<string, string> = {
      a: 'selects all',
      c: 'copies',
      v: 'pastes',
      x: 'cuts',
      z: 'undoes',
      s: 'saves',
      q: 'quits the app',
      w: 'closes the window',
      n: 'opens a new window',
      t: 'opens a new tab',
      f: 'finds',
      p: 'prints',
      o: 'opens a file',
      h: 'hides the app',
      m: 'minimizes the window',
    };
    return command[k] ?? 'is a shortcut in many apps';
  }
  return 'may be a Windows shortcut';
}

export const FUNCTIONS: { id: BoundFunction; label: string; alone: boolean }[] = [
  { id: 'dictation', label: 'Dictation', alone: true },
  { id: 'hands-free', label: 'Hands-free dictation', alone: false },
  { id: 'voice-edit', label: 'Edit selected text by voice', alone: true },
  { id: 'assistant', label: 'Ask Flow', alone: true },
  { id: 'code', label: 'Give Code a task', alone: true },
  { id: 'paste-last', label: 'Paste last transcript', alone: false },
];

export function functionLabel(f: BoundFunction): string {
  return FUNCTIONS.find((x) => x.id === f)?.label ?? f;
}

/** The function inside a sentence: "A already starts Flow." */
export function functionName(f: BoundFunction): string {
  const names: Record<BoundFunction, string> = {
    dictation: 'dictation',
    'hands-free': 'hands-free dictation',
    'voice-edit': 'voice edits',
    assistant: 'Flow',
    code: 'Code',
    'paste-last': 'paste last',
  };
  return names[f];
}

/** The second key of a chord, or null for the trigger alone. */
export function chordKey(chord: ChordId): string | null {
  const m = /^trigger\+([a-z0-9])$/.exec(chord.trim().toLowerCase());
  return m ? (m[1] ?? null) : null;
}

/** A key the user pressed, as a chord: letters and digits only. */
export function chordFor(key: string): ChordId | null {
  const k = key.trim().toLowerCase();
  return /^[a-z0-9]$/.test(k) ? `trigger+${k}` : null;
}

/** "fn + A", "fn". */
export function chordWords(chord: ChordId, trigger: string): string {
  const key = chordKey(chord);
  return key ? `${trigger} + ${key.toUpperCase()}` : trigger;
}

export type BindResult = { ok: true; bindings: BindingSetting[] } | { ok: false; message: string };

function order(list: BindingSetting[]): BindingSetting[] {
  return [...list].sort((a, b) => (a.chord === 'trigger' ? -1 : b.chord === 'trigger' ? 1 : a.chord.localeCompare(b.chord)));
}

/** Checks a whole set: one function per chord, a listening function on the trigger alone. */
export function validate(list: readonly BindingSetting[]): string | null {
  const seen = new Map<string, BoundFunction>();
  for (const b of list) {
    const before = seen.get(b.chord);
    if (before) return `${b.chord === 'trigger' ? 'The trigger key' : `Trigger + ${chordKey(b.chord)?.toUpperCase()}`} already starts ${functionName(before)}.`;
    seen.set(b.chord, b.function);
    if (b.chord === 'trigger' && !FUNCTIONS.find((f) => f.id === b.function)?.alone) return `The trigger key alone starts a recording, so it cannot start ${functionName(b.function)}.`;
  }
  if (!seen.has('trigger')) return 'The trigger key alone needs a function.';
  return null;
}

/**
 * Changes what a chord starts (its row in Settings): the new function
 * replaces the old one, a default included, and leaves its own old chord,
 * except the trigger alone, which always keeps one.
 */
export function assign(list: readonly BindingSetting[], chord: ChordId, fn: BoundFunction): BindResult {
  const next = order([...list.filter((b) => b.chord !== chord && !(b.function === fn && b.chord !== 'trigger')), { chord, function: fn, confirmed: true }]);
  const problem = validate(next);
  return problem ? { ok: false, message: problem } : { ok: true, bindings: next };
}

/** Adds a new chord. A key that already starts something is refused: two functions never share a chord. */
export function add(list: readonly BindingSetting[], key: string, fn: BoundFunction): BindResult {
  const chord = chordFor(key);
  if (!chord) return { ok: false, message: 'Use a letter or a number.' };
  const taken = list.find((b) => b.chord === chord);
  if (taken) return { ok: false, message: `${key.toUpperCase()} already starts ${functionName(taken.function)}. Pick another key, or change that one first.` };
  return assign(list, chord, fn);
}

/** Takes a chord off. The trigger alone stays. */
export function remove(list: readonly BindingSetting[], chord: ChordId): BindResult {
  if (chord === 'trigger') return { ok: false, message: 'The trigger key alone needs a function.' };
  return { ok: true, bindings: list.filter((b) => b.chord !== chord) };
}

export function resetBindings(): BindingSetting[] {
  return DEFAULT_BINDINGS.map((b) => ({ ...b }));
}

/** Who has the microphone open. */
export interface MicState {
  dictation: boolean;
  listening: boolean;
  /** Flow listens to the person while it works on a task. */
  task: boolean;
}

/** Events this area sends to the webviews: name to payload. */
export interface TriggerEvents {
  /** The microphone opened or closed (dictation or the wake word listener). */
  mic: MicState;
}

/** A button's rectangle in the popup window, in CSS px from its top-left. */
export interface HitRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Whether the always-on listener can be turned on here, and if not, why (one plain line). */
export interface ListenAvailability {
  available: boolean;
  reason: string | null;
}

/** Commands of this area, as `bridge.triggers`. */
export interface TriggerBridge {
  micState(): Promise<MicState>;
  /** The listener needs a system that can tell when the screen is locked (L13). */
  availability(): Promise<ListenAvailability>;
  /** Where the popup's buttons are: the panel takes clicks only there. */
  bubbleHits(rects: HitRect[]): Promise<void>;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const triggerTauri: TriggerBridge = {
  micState: () => call('listen_mic_state'),
  availability: () => call('listen_availability'),
  bubbleHits: (rects) => call('bubble_hits', { rects }),
};

/** Browser preview: answers from memory, so every screen works in a plain browser. */
export function triggerMock(_emit: <K extends keyof TriggerEvents>(event: K, payload: TriggerEvents[K]) => void): TriggerBridge {
  return {
    async micState() {
      const { bridge } = await import('../index');
      const settings = await bridge.settings.get();
      return { dictation: false, listening: settings.triggers.listen, task: false };
    },
    async availability() {
      return { available: true, reason: null };
    },
    async bubbleHits() {
      // The browser preview has no panel to make click-through.
    },
  };
}
