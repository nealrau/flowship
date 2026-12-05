/*
 * What Flow learns from the onboarding conversation (decision D77): small, pure readers that
 * turn each answer into settings, dictionary words, and snippets. They are forgiving on purpose:
 * everything they find is shown in the summary, where the user can remove anything wrong.
 */
import type { AppCategory, Bridge, HistoryEntry, Settings, StyleTone } from '@/bridge/types';
import type { LearnedItem } from '@/bridge/areas/privacy';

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

/** "Neal" from "N E A L", "N-E-A-L", "NeaL": letters joined, first one capital. */
function asWord(letters: string): string {
  const joined = letters.replace(/[^\p{L}\p{N}]/gu, '');
  return joined ? joined.charAt(0).toUpperCase() + joined.slice(1).toLowerCase() : '';
}

/**
 * Words spelled out loud. Speech models write them as single letters ("V E R
 * A M A S T") or run some together ("Nea L"), so after "spelled" every short
 * piece up to the next pause is a letter group. Returns each spelled word and
 * the word said just before "spelled" (usually the misheard one), if any.
 */
export function spelled(text: string): { word: string; before?: string }[] {
  const out: { word: string; before?: string }[] = [];
  const re = /(?:([\p{L}][\p{L}'-]*)[\s,]+)?\b(?:spelled|spelt|spelling|that'?s)\b[\s:,]+((?:[\p{L}\p{N}]{1,3}(?:[\s.-]+|(?=[,;:!?])|$)){2,})/giu;
  for (const m of text.matchAll(re)) {
    const word = asWord(m[2] ?? '');
    if (word.length < 2) continue;
    const before = m[1] && !STOP.has(m[1].toLowerCase()) ? m[1] : undefined;
    out.push({ word, before });
  }
  // Letters said one by one without "spelled": "it's S M I L E".
  for (const m of text.matchAll(/(?:^|\s)((?:\p{Lu}[\s.-]+){3,}\p{Lu})(?=[\s.,!?]|$)/gu)) {
    const word = asWord(m[1] ?? '');
    if (word.length >= 4 && !out.some((o) => o.word === word)) out.push({ word });
  }
  return out;
}

/** A sound key for names (American Soundex): Neal, Neil, and Kneel... share N400. */
export function soundKey(word: string): string {
  const w = word.toLowerCase().replace(/[^a-z]/g, '');
  if (!w) return '';
  const code = (c: string) =>
    'bfpv'.includes(c) ? '1' : 'cgjkqsxz'.includes(c) ? '2' : 'dt'.includes(c) ? '3' : c === 'l' ? '4' : 'mn'.includes(c) ? '5' : c === 'r' ? '6' : '';
  let out = w.charAt(0).toUpperCase();
  let last = code(w.charAt(0));
  for (const c of w.slice(1)) {
    const k = code(c);
    if (k && k !== last) out += k;
    if (c !== 'h' && c !== 'w') last = k;
    if (out.length === 4) break;
  }
  return out.padEnd(4, '0');
}

/**
 * The name to greet. Speech models cannot hear the difference between Neal
 * and Neil, so the name on the Mac's account wins when what was heard sounds
 * like it, and a spelled name ("N E A L") wins over what was heard.
 */
export function firstName(text: string, accountName?: string | null): string {
  const cleaned = text.replace(FILLERS, ' ').replace(/[!?,"]/g, ' ').trim().replace(LEAD_INS, '').trim();
  const heard = capitalize(cleaned.replace(/[.]/g, ' ').trim().split(/\s+/)[0] ?? '').slice(0, 40);
  const account = (accountName ?? '').trim().split(/\s+/)[0] ?? '';
  const spelledName = spelled(text)[0]?.word;
  if (account) {
    const close = (w: string) => !!w && (w.toLowerCase() === account.toLowerCase() || soundKey(w) === soundKey(account));
    if (close(heard) || (spelledName && close(spelledName))) return account.slice(0, 40);
  }
  return (spelledName ?? heard).slice(0, 40);
}

/** People's names: in each list item, the capitalized words ("my manager Siobhan" gives Siobhan). */
export function names(text: string): string[] {
  const found: string[] = [];
  for (const { word } of spelled(text)) if (!found.includes(word)) found.push(word);
  const withoutSpelling = text.replace(/\b(?:spelled|spelt|spelling)\b[\s:,]+(?:[\p{L}\p{N}]{1,3}(?:[\s.-]+|(?=[,;:!?])|$)){2,}/giu, ' ');
  for (const item of splitList(withoutSpelling)) {
    const words = item.split(' ');
    const caps = words.filter((w, i) => /^[A-Z][\p{L}'-]+$/u.test(w) && !(i === 0 && STOP.has(w.toLowerCase())));
    const pick = caps.length > 0 ? caps.join(' ') : words.length <= 2 && !STOP.has(item.toLowerCase()) ? words.map(capitalize).join(' ') : '';
    // A spelled name replaces the way it was heard.
    if (pick && !found.includes(pick) && !found.some((f) => soundKey(f) === soundKey(pick) && !pick.includes(' '))) found.push(pick);
  }
  return found.slice(0, 8);
}

/** A word for the dictionary, and how it was heard when that differs. */
export interface Term {
  term: string;
  heardAs?: string;
}

/** Words a person says to describe a name rather than to name it. */
const JOINERS = /\b(?:which is|that is|it's|its|is|just|all|one word|as one word|no spaces?|together|written as|spelled as)\b/gi;

/**
 * Work words, the way people explain them out loud:
 *
 * - spelled ones: "a startup called Veromast, spelled V E R A M A S T" gives
 *   Veramast, heard as Veromast;
 * - joined ones: "smile math, which is just one word, no spaces" gives
 *   SmileMath, heard as "smile math";
 * - named ones: what follows "called" or "named";
 * - written ones: capitalized or CamelCase words in the middle of a sentence
 *   (FlowShip), and the items of a list after "like" or "such as".
 */
export function terms(text: string): Term[] {
  const found: Term[] = [];
  const add = (term: string, heardAs?: string) => {
    const t = term.trim();
    if (t.length < 2 || STOP.has(t.toLowerCase())) return;
    const same = found.find((f) => f.term.toLowerCase() === t.toLowerCase());
    if (same) {
      same.heardAs ??= heardAs;
      return;
    }
    // A better spelling of a word found already replaces it.
    const heardBefore = found.findIndex((f) => heardAs && f.term.toLowerCase() === heardAs.toLowerCase());
    if (heardBefore >= 0) found.splice(heardBefore, 1);
    found.push(heardAs && heardAs.toLowerCase() !== t.toLowerCase() ? { term: t, heardAs } : { term: t });
  };
  const clean = text.replace(HESITATIONS, ' ').replace(/\s+/g, ' ');

  // Spelled words, with the word they correct.
  const spellings = spelled(clean);
  for (const { word, before } of spellings) add(word, before);
  let rest = clean.replace(/\b(?:spelled|spelt|spelling)\b[\s:,]+(?:[\p{L}\p{N}]{1,3}(?:[\s.-]+|(?=[,;:!?])|$)){2,}/giu, ' ');

  // Joined words: the two or three words before "one word" or "no spaces".
  for (const m of rest.matchAll(/((?:[\p{L}][\p{L}'-]*[\s,]+){1,6}?)(?:which is |that is |it's |is )?(?:just |all )?(?:as )?(?:one word|no spaces?)\b/giu)) {
    const before = (m[1] ?? '').replace(JOINERS, ' ').replace(/[,]/g, ' ').trim().split(/\s+/).filter((w) => w && !STOP.has(w.toLowerCase()));
    const parts = before.slice(-3);
    if (parts.length >= 2) add(parts.map(capitalize).join(''), parts.join(' ').toLowerCase());
  }
  rest = rest.replace(/\b(?:one word|no spaces?)\b/gi, ' ');

  // Named words: what follows "called" or "named".
  for (const m of rest.matchAll(/\b(?:called|named)\s+([\p{L}][\p{L}\p{N}'-]*(?:\s+[\p{Lu}][\p{L}\p{N}'-]*)?)/gu)) {
    const named = (m[1] ?? '').trim();
    if (named && !spellings.some((s) => s.before?.toLowerCase() === named.split(' ')[0]?.toLowerCase())) add(named.split(' ').map(capitalize).join(' '));
  }

  // Written words: capitalized or CamelCase, not at a sentence start.
  for (const sentence of rest.split(/[.!?]\s*/)) {
    const words = sentence.trim().split(/[\s,;:]+/).filter(Boolean);
    words.forEach((w, i) => {
      const bare = w.replace(/[^\p{L}\p{N}'-]/gu, '');
      const camel = /\p{Ll}\p{Lu}/u.test(bare) || /^\p{Lu}{2,}\p{Ll}/u.test(bare);
      const capital = /^\p{Lu}/u.test(bare) && i > 0 && bare !== 'I' && !/^I'/.test(bare);
      if ((camel || capital) && bare.length >= 3 && !STOP.has(bare.toLowerCase())) {
        const known = spellings.some((s) => s.before?.toLowerCase() === bare.toLowerCase());
        if (!known) add(bare);
      }
    });
  }

  // A list after "like" or "such as" ("words like Kubernetes, Postgres, and Figma").
  const listed = /\b(?:like|such as|for example|including)\b(.*)$/i.exec(rest);
  if (listed) {
    for (const item of splitList(listed[1] ?? '')) {
      const words = item.split(' ').filter((w) => !STOP.has(w.toLowerCase()));
      if (words.length >= 1 && words.length <= 3) add(words.join(' '));
    }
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
    styles.other = 'formal';
    summary.push('notes in full sentences');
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

export type { LearnedItem } from '@/bridge/areas/privacy';

interface Outcome {
  reaction: string;
  learned: LearnedItem[];
}

const key = (kind: string, value: string) => `${kind}:${value.toLowerCase()}`;

/**
 * The browser preview's interview answers (the app reads them in Rust,
 * flowship_core::interview): turns one answer into real settings, dictionary
 * words, or snippets, and Flow's reply.
 */
export async function mockAnswer(
  id: string,
  answer: string,
  heard: { raw: string; durationMs: number } | null,
  settings: Settings | null,
  updateSettings: (patch: Partial<Settings>) => Promise<void>,
  bridge: Pick<Bridge, 'dictionary' | 'snippets'>,
  accountName: string | null,
): Promise<Outcome> {
  const skip = { reaction: "No problem, let's keep going.", learned: [] };
  if (!answer.trim() && id !== 'talk') return skip;
  switch (id) {
    case 'name': {
      const name = firstName(answer, accountName);
      if (!name) return skip;
      await updateSettings({ displayName: name });
      return {
        reaction: `Nice to meet you, ${name}.`,
        learned: [{ key: key('name', name), kind: 'name', label: 'Your name', detail: name, previous: settings?.displayName ?? '' }],
      };
    }
    case 'people':
    case 'words': {
      const found = id === 'people' ? names(answer).map((term) => ({ term, heardAs: undefined as string | undefined })) : terms(answer);
      const learned: LearnedItem[] = [];
      for (const { term, heardAs } of found) {
        const entry = await bridge.dictionary.upsert(heardAs ? { term, heardAs, source: 'manual' } : { term, source: 'manual' });
        const detail = heardAs ? `${term} (heard as ${heardAs})` : term;
        learned.push({ key: key('dictionary', term), kind: 'dictionary', label: id === 'people' ? 'A name' : 'A word', detail, id: entry.id });
      }
      const said = found.map((f) => f.term);
      if (found.length === 0) return { reaction: 'Noted.', learned };
      return { reaction: id === 'people' ? `Got it. I'll spell ${sayList(said)} just like that.` : `${sayList(said)}. They're in your dictionary now.`, learned };
    }
    case 'apps': {
      const tones = appTones(answer);
      const styleKeys = Object.keys(tones.styles);
      if (styleKeys.length === 0 && !tones.aiChat) return { reaction: "I'll match the tone to each app as you go.", learned: [] };
      const previous: Record<string, unknown> = { styles: settings?.styles };
      const patch: Partial<Settings> = {};
      if (settings && styleKeys.length > 0) patch.styles = { ...settings.styles, ...tones.styles };
      if (tones.aiChat) {
        previous.smartMode = settings?.smartMode;
        previous.promptMode = settings?.promptMode;
        patch.smartMode = true;
        patch.promptMode = true;
      }
      await updateSettings(patch);
      return { reaction: `Then I'll keep ${sayList(tones.summary)}.`, learned: [{ key: 'settings:apps', kind: 'settings', label: 'Tone by app', detail: tones.summary.join(', '), previous }] };
    }
    case 'signoff': {
      const expansion = answer.trim().replace(/^["']|["']$/g, '');
      if (!expansion) return skip;
      const snippet = await bridge.snippets.upsert({ trigger: 'sign off', expansion });
      return { reaction: `Say "sign off" anytime and I'll write that out.`, learned: [{ key: 'snippet:sign off', kind: 'snippet', label: 'Snippet "sign off"', detail: expansion, id: snippet.id }] };
    }
    case 'talk': {
      if (!heard) return { reaction: "Thanks. Next time, say it out loud and I'll learn your pace.", learned: [] };
      const traits = speechTraits(heard);
      // Medium for everyone (D80): Flow's own model fixes grammar and punctuation; the ums only change what Flow says.
      const ums = traits.fillersPer100 >= 3;
      const previous: Record<string, unknown> = { cleanup: settings?.cleanup, spokenFormatting: settings?.spokenFormatting };
      await updateSettings({ cleanup: 'medium', ...(traits.spokenPunctuation ? { spokenFormatting: true } : {}) });
      const pace = traits.wordsPerMinute > 0 ? `About ${traits.wordsPerMinute} words a minute` : 'Got your pace';
      return {
        reaction: `${pace}${ums ? ', with a few ums in there' : ''}. I'll ${ums ? 'tidy those up and fix the punctuation for you' : 'keep your wording and fix the punctuation'}.`,
        learned: [
          {
            key: 'settings:talk',
            kind: 'settings',
            label: 'How you talk',
            detail: `${traits.wordsPerMinute} words a minute, cleanup medium${traits.spokenPunctuation ? ', spoken punctuation on' : ''}`,
            previous,
          },
        ],
      };
    }
    case 'wake': {
      const yes = /^(yes|y|sure|ok|okay)\b/i.test(answer.trim()) || answer.trim() === 'Yes, listen for it';
      const word = settings?.wakeWord || 'Hey Flow';
      const previous = { triggers: { ...(settings?.triggers ?? {}) } };
      await updateSettings({ triggers: { ...(settings?.triggers as Settings['triggers']), listen: yes } });
      return yes
        ? { reaction: `Okay. Say "${word}" and I'm here. Click the microphone in the menu bar to stop me listening.`, learned: [{ key: 'wake:on', kind: 'settings', label: 'Wake word', detail: `Listening for "${word}"`, previous }] }
        : { reaction: 'Okay, keys only. You can turn the wake word on in Settings.', learned: [{ key: 'wake:off', kind: 'settings', label: 'Wake word', detail: 'Off', previous }] };
    }
    default:
      return skip;
  }
}
