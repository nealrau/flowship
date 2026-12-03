/*
 * What Flow learns from the onboarding conversation (decision D77): small, pure readers that
 * turn each answer into settings, dictionary words, and snippets. They are forgiving on purpose:
 * everything they find is shown in the summary, where the user can remove anything wrong.
 */
import type { AppCategory, HistoryEntry, StyleTone } from '@/bridge/types';

const FILLERS = /\b(um+|uh+|er+|erm|hmm+|like|you know|i mean|sort of|kind of)\b/gi;
/** Only the sounds, so "like" can still mark where a list of terms begins. */
const HESITATIONS = /\b(um+|uh+|er+|erm|hmm+)\b/gi;
const LEAD_INS = /^(i'?m|i am|my name is|call me|it'?s|they call me|just|um|uh|so|well|hey|hi)\b[\s,]*/i;
const STOP = new Set(
  'a an and the or but to of in on at for with my our your their his her its is are was were be been i im me we us you they he she it this that these those some any lot lots mostly usually also really very just like words word things thing stuff people person work job do does say says called name names named mainly write writing dictate talk about from'.split(
    ' ',
  ),
);

const capitalize = (w: string) => (w ? w.charAt(0).toUpperCase() + w.slice(1) : w);

/** Splits a spoken list: commas, "and", ampersands, slashes, semicolons, new lines. */
export function splitList(text: string): string[] {
  return text
    .replace(FILLERS, ' ')
    .split(/,|;|\n|\/|&|\band\b|\bor\b|\bplus\b/i)
    .map((s) => s.replace(/[.!?"]+/g, '').replace(/\s+/g, ' ').trim())
    .filter(Boolean);
}

/** The name to greet: the first word after any lead-in, capitalized. */
export function firstName(text: string): string {
  const cleaned = text.replace(FILLERS, ' ').replace(/[.!?,"]/g, ' ').trim().replace(LEAD_INS, '').trim();
  return capitalize(cleaned.split(/\s+/)[0] ?? '').slice(0, 40);
}

/** People's names: in each list item, the capitalized words ("my manager Siobhan" gives Siobhan). */
export function names(text: string): string[] {
  const found: string[] = [];
  for (const item of splitList(text)) {
    const words = item.split(' ');
    const caps = words.filter((w, i) => /^[A-Z][\p{L}'-]+$/u.test(w) && !(i === 0 && STOP.has(w.toLowerCase())));
    const pick = caps.length > 0 ? caps.join(' ') : words.length <= 2 && !STOP.has(item.toLowerCase()) ? words.map(capitalize).join(' ') : '';
    if (pick && !found.includes(pick)) found.push(pick);
  }
  return found.slice(0, 8);
}

/** Work words: what follows "like" or "such as" when present, otherwise every uncommon item. */
export function terms(text: string): string[] {
  const after = /\b(?:like|such as|for example|including)\b(.*)$/i.exec(text.replace(HESITATIONS, ' '));
  const source = after?.[1] ?? text;
  const found: string[] = [];
  for (const item of splitList(source)) {
    const words = item.split(' ').filter((w) => !STOP.has(w.toLowerCase()));
    if (words.length === 0 || words.length > 3) continue;
    const term = words.join(' ');
    if (term.length >= 3 && !found.some((t) => t.toLowerCase() === term.toLowerCase())) found.push(term);
  }
  return found.slice(0, 8);
}

export interface AppTones {
  styles: Partial<Record<AppCategory, StyleTone>>;
  /** They mentioned AI chat apps, so Prompt Mode matters to them. */
  aiChat: boolean;
  /** Plain words for Flow's reply: "email polished, chat casual". */
  summary: string[];
}

/** Where they dictate most, mapped to a tone per app category. */
export function appTones(text: string): AppTones {
  const t = text.toLowerCase();
  const styles: Partial<Record<AppCategory, StyleTone>> = {};
  const summary: string[] = [];
  if (/\b(e-?mail|gmail|outlook|mail)\b/.test(t)) {
    styles.email = 'formal';
    summary.push('email polished');
  }
  if (/\b(slack|teams|discord|chat|work chat)\b/.test(t)) {
    styles.work = 'casual';
    summary.push('work chat casual');
  }
  if (/\b(text|texts|messages|imessage|whatsapp|signal|telegram|friends)\b/.test(t)) {
    styles.personal = 'very-casual';
    summary.push('texts relaxed');
  }
  if (/\b(notes?|docs?|notion|obsidian|writing|journal)\b/.test(t)) {
    styles.other = 'casual';
    summary.push('notes natural');
  }
  const aiChat = /\b(chatgpt|claude|gemini|perplexity|copilot|ai|prompts?)\b/.test(t);
  if (aiChat) summary.push('AI chats shaped into clear prompts');
  return { styles, aiChat, summary };
}

export interface SpeechTraits {
  wordsPerMinute: number;
  fillersPer100: number;
  /** They said punctuation out loud ("comma", "period", "new line"). */
  spokenPunctuation: boolean;
}

/** How they talk, from one spoken answer: pace, fillers, spoken punctuation. */
export function speechTraits(entry: Pick<HistoryEntry, 'raw' | 'durationMs'>): SpeechTraits {
  const raw = entry.raw.toLowerCase();
  const words = raw.split(/\s+/).filter(Boolean).length;
  const minutes = Math.max(entry.durationMs, 1) / 60_000;
  const fillers = (raw.match(/\b(um+|uh+|er+|erm|hmm+)\b/g) ?? []).length;
  return {
    wordsPerMinute: Math.round(words / minutes),
    fillersPer100: words > 0 ? Math.round((fillers / words) * 1000) / 10 : 0,
    spokenPunctuation: /\b(comma|period|full stop|question mark|new line|new paragraph)\b/.test(raw),
  };
}

/** Joins words the way people say them: "A", "A and B", "A, B, and C". */
export function sayList(items: readonly string[]): string {
  if (items.length <= 1) return items[0] ?? '';
  if (items.length === 2) return `${items[0]} and ${items[1]}`;
  return `${items.slice(0, -1).join(', ')}, and ${items[items.length - 1]}`;
}

/** One thing Flow learned in the conversation, with what it takes to undo it. */
export type LearnedItem =
  | { key: string; kind: 'name'; label: string; detail: string; previous: string }
  | { key: string; kind: 'dictionary'; label: string; detail: string; id: string }
  | { key: string; kind: 'snippet'; label: string; detail: string; id: string }
  | { key: string; kind: 'settings'; label: string; detail: string; previous: Record<string, unknown> };
