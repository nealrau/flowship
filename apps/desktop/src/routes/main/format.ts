/*
 * Plain-language formatting shared by the main window's screens: what Smart
 * mode read, which edits ran, times, honest time-saved numbers, and the
 * style preview (a mirror of apply_tone in crates/flowship-core/src/text.rs).
 */
import type { HistoryEntry, InsertMethod, PushKey, StyleTone, SystemInfo } from '@/bridge/types';

export type Platform = SystemInfo['platform'];

/** "Mac" or "PC", for sentences such as "stays on this Mac". */
export function deviceWord(platform: Platform | undefined): string {
  return platform === 'windows' ? 'PC' : 'Mac';
}

/* ------------------------------------------------------------ smart mode */

const APP_KINDS: Record<string, string> = {
  'ai-chat': 'AI chat',
  code: 'Code editor',
  terminal: 'Terminal',
  email: 'Email',
  'work-chat': 'Work chat',
  'personal-chat': 'Personal chat',
  notes: 'Notes and documents',
  browser: 'Browser',
  other: 'Other app',
};

/** Smart mode's reading of an app, in words. Null when there was none. */
export function appKindLabel(kind: string | undefined): string | null {
  if (!kind) return null;
  return APP_KINDS[kind] ?? kind.replace(/-/g, ' ');
}

const EDITS: Record<string, string> = {
  'filler words': 'Removed filler words such as um and uh',
  backtrack: 'Kept only your correction when you changed your mind',
  'names from context': 'Spelled names the way they appear on screen',
  'names from your mac': 'Spelled names the way your Mac knows them',
  'code names from context': 'Matched names from the code on screen',
  punctuation: 'Added punctuation and capitals',
  'spoken list': 'Turned a spoken list into a list',
  'spoken formatting': 'Followed spoken formatting such as new line',
  dictionary: 'Used your dictionary',
  snippet: 'Expanded a snippet',
  snippets: 'Expanded a snippet',
  style: 'Matched the style for this app',
  tone: 'Matched the style for this app',
  prompt: 'Shaped it into a clear prompt',
  'prompt mode': 'Shaped it into a clear prompt',
  polish: 'Polished with the on-device language model',
  'voice edit': 'Rewrote your selection by voice',
  'fit to cursor': 'Matched the text around your cursor',
};

/** An edit name from the pipeline, as a sentence for the history view. */
export function editLabel(name: string): string {
  const known = EDITS[name.toLowerCase()];
  if (known) return known;
  return name.charAt(0).toUpperCase() + name.slice(1);
}

/** Edits without repeats, in the order they ran. */
export function uniqueEdits(edits: readonly string[]): string[] {
  return [...new Set(edits.map((e) => e.toLowerCase()))];
}

const INSERTED_VIA: Record<InsertMethod, string> = {
  paste: 'Pasted at the cursor',
  accessibility: 'Written into the field',
  typing: 'Typed at the cursor',
  clipboard: 'Left on the clipboard',
};

export function insertedViaLabel(method: InsertMethod): string {
  return INSERTED_VIA[method];
}

/* ------------------------------------------------------------ language */

export function languageName(code: string): string {
  if (!code || code === 'auto') return 'Automatic';
  try {
    const name = new Intl.DisplayNames(['en'], { type: 'language' }).of(code);
    return name ?? code;
  } catch {
    return code;
  }
}

/* ------------------------------------------------------------ time */

export function formatDuration(ms: number): string {
  const seconds = Math.max(0, ms) / 1000;
  if (seconds < 10) return `${seconds.toFixed(1)} seconds`;
  if (seconds < 60) return `${Math.round(seconds)} seconds`;
  const minutes = Math.floor(seconds / 60);
  const rest = Math.round(seconds % 60);
  return rest ? `${minutes} min ${rest} s` : `${minutes} min`;
}

function startOfDay(date: Date): number {
  const d = new Date(date);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** "Today at 12:03", "Yesterday at 9:41", "Monday, November 30 at 9:41". */
export function formatWhen(iso: string, now = new Date()): string {
  const date = new Date(iso);
  const time = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(date);
  const day = startOfDay(date);
  const today = startOfDay(now);
  if (day === today) return `Today at ${time}`;
  if (day === today - 86_400_000 || day === startOfDay(new Date(today - 1))) return `Yesterday at ${time}`;
  const sameYear = date.getFullYear() === now.getFullYear();
  const dayText = new Intl.DateTimeFormat(undefined, { weekday: 'long', month: 'long', day: 'numeric', year: sameYear ? undefined : 'numeric' }).format(date);
  return `${dayText} at ${time}`;
}

/** A short relative time for compact rows: "now", "3 min ago", "2 h ago", then the date. */
export function formatAgo(iso: string, now = Date.now()): string {
  const seconds = Math.max(0, Math.round((now - new Date(iso).getTime()) / 1000));
  if (seconds < 45) return 'just now';
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  return new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' }).format(new Date(iso));
}

export function greeting(now = new Date()): string {
  const h = now.getHours();
  if (h >= 5 && h < 12) return 'Good morning';
  if (h >= 12 && h < 17) return 'Good afternoon';
  return 'Good evening';
}

/* ------------------------------------------------------------ today */

/** Typing speed used for the time-saved estimate. Average adults type about 40 words per minute. */
export const TYPING_WPM = 40;

export interface TodayStats {
  count: number;
  words: number;
  speakingMs: number;
  /** Typing time minus speaking time, never below zero. */
  savedMinutes: number;
}

export function todayStats(rows: readonly HistoryEntry[], now = new Date()): TodayStats {
  const start = startOfDay(now);
  let count = 0;
  let words = 0;
  let speakingMs = 0;
  for (const row of rows) {
    if (row.mode !== 'dictation' && row.mode !== 'command') continue;
    if (new Date(row.createdAt).getTime() < start) continue;
    count += 1;
    words += row.words;
    speakingMs += row.durationMs;
  }
  const savedMinutes = Math.max(0, words / TYPING_WPM - speakingMs / 60_000);
  return { count, words, speakingMs, savedMinutes };
}

/** "about 4 minutes", "about 1 hour 20 minutes", or "less than a minute". */
export function describeMinutes(minutes: number): string {
  if (minutes < 0.5) return 'less than a minute';
  const whole = Math.round(minutes);
  if (whole < 60) return `about ${whole} ${whole === 1 ? 'minute' : 'minutes'}`;
  const hours = Math.floor(whole / 60);
  const rest = whole % 60;
  const h = `${hours} ${hours === 1 ? 'hour' : 'hours'}`;
  return rest ? `about ${h} ${rest} ${rest === 1 ? 'minute' : 'minutes'}` : `about ${h}`;
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

/* ------------------------------------------------------------ keys */

export interface KeySpec {
  /** What the cap shows. */
  glyph: string;
  /** What a screen reader says. */
  name: string;
}

const KEYS: Record<string, KeySpec> = {
  fn: { glyph: 'fn', name: 'fn' },
  'right-option': { glyph: 'right ⌥', name: 'Right Option' },
  'right-command': { glyph: 'right ⌘', name: 'Right Command' },
  'right-control': { glyph: 'right ⌃', name: 'Right Control' },
  'right-shift': { glyph: 'right ⇧', name: 'Right Shift' },
  f19: { glyph: 'F19', name: 'F19' },
  ctrl: { glyph: 'ctrl', name: 'Control' },
  win: { glyph: 'win', name: 'Windows key' },
  alt: { glyph: 'alt', name: 'Alt' },
  control: { glyph: '⌃', name: 'Control' },
  option: { glyph: '⌥', name: 'Option' },
  command: { glyph: '⌘', name: 'Command' },
  space: { glyph: 'space', name: 'Space' },
  esc: { glyph: 'esc', name: 'Escape' },
  k: { glyph: 'K', name: 'K' },
  comma: { glyph: ',', name: 'Comma' },
};

export function key(name: string): KeySpec {
  return KEYS[name] ?? { glyph: name, name };
}

/** The keys for the push-to-talk key, as caps. */
export function pushKeyCaps(pushKey: PushKey | undefined, platform: Platform | undefined): KeySpec[] {
  if (platform === 'windows' || pushKey === 'ctrl-win') return [key('ctrl'), key('win')];
  return [key(pushKey ?? 'fn')];
}

/** The push-to-talk key in words, for sentences: "fn", "Right Option", "Ctrl + Win". */
export function pushKeyWords(pushKey: PushKey | undefined, platform: Platform | undefined): string {
  if (platform === 'windows' || pushKey === 'ctrl-win') return 'Ctrl + Win';
  switch (pushKey) {
    case 'right-option':
      return 'Right Option';
    case 'right-command':
      return 'Right Command';
    case 'f19':
      return 'F19';
    default:
      return 'fn';
  }
}

/** The modifier that turns a dictation into a voice edit of the selection. */
export function commandModifierCap(modifier: 'control' | 'option' | 'off' | undefined, platform: Platform | undefined): KeySpec | null {
  if (modifier === 'off') return null;
  if (platform === 'windows') return key('alt');
  return modifier === 'control' ? key('control') : key('option');
}

/**
 * The modifier that starts Agent mode with the trigger: Control on a Mac, Alt on Windows (fn + Control,
 * flowship_core::bindings::modifier_function). None while voice edits use that same key.
 */
export function agentModifierCap(modifier: 'control' | 'option' | 'off' | undefined, platform: Platform | undefined): KeySpec | null {
  const voiceEdit = modifier ?? (platform === 'windows' ? 'control' : 'option');
  if (voiceEdit === 'control') return null;
  return platform === 'windows' ? key('alt') : key('control');
}

/* ------------------------------------------------------------ styles */

const TERMINAL = /[.!?]/;

/**
 * Styles change capitals and punctuation only, never wording.
 * Formal keeps everything. Casual drops the final period of short messages.
 * Very casual also lowercases sentence starts (names, "I" and acronyms stay).
 * Excited ends the last sentence with an exclamation mark.
 */
export function applyTone(text: string, tone: StyleTone, names: readonly string[] = []): string {
  const sentences = Math.max(1, (text.match(/[.!?]/g) ?? []).length);
  const endsWithPeriod = text.endsWith('.') && !text.endsWith('..');
  switch (tone) {
    case 'formal':
      return text;
    case 'casual':
      return sentences <= 10 && endsWithPeriod ? text.slice(0, -1) : text;
    case 'excited':
      return endsWithPeriod ? `${text.slice(0, -1)}!` : text;
    case 'very-casual': {
      const trimmed = endsWithPeriod ? text.slice(0, -1) : text;
      let start = true;
      return trimmed.replace(/(\n)|([\p{L}\p{N}][\p{L}\p{N}'’]*)|([^\s\p{L}\p{N}])/gu, (match, newline: string | undefined, word: string | undefined) => {
        if (newline) {
          start = true;
          return match;
        }
        if (word) {
          const capitals = word.match(/\p{Lu}/gu)?.length ?? 0;
          const keep = word === 'I' || word.startsWith("I'") || word.startsWith('I’') || names.includes(word) || capitals > 1;
          const out = start && !keep ? word.charAt(0).toLowerCase() + word.slice(1) : word;
          start = false;
          return out;
        }
        start = TERMINAL.test(match);
        return match;
      });
    }
  }
}
