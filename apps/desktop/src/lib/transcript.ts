/*
 * The live transcript's state: every word on screen, with what it is doing.
 * Pure and immutable; time is a number the caller passes, so tests drive the
 * clock. The page keeps one of these per popup and forgets it when the popup
 * is gone (routes/bubble.tsx).
 *
 *   entering  flows in: a stepped pixel reveal from `appear` for WORD_ENTER_MS
 *   shown     part of the text
 *   struck    discarded: struck and dim, readable for STRIKE_HOLD_MS
 *   leaving   collapses in steps for WORD_LEAVE_MS, then it is gone
 *
 * The words not struck (entering and shown) are always exactly the newest
 * text, which is what will be inserted.
 */
import { FRAME_MS } from '@ui/components/motion';
import { diffWords, words as splitWords } from './word-diff';

export const WORD_ENTER_FRAMES = 3;
/** One word's reveal: coarse blocks to full detail in three frames. */
export const WORD_ENTER_MS = WORD_ENTER_FRAMES * FRAME_MS;
export const WORD_LEAVE_FRAMES = 2;
/** A struck word's collapse, in two frames. */
export const WORD_LEAVE_MS = WORD_LEAVE_FRAMES * FRAME_MS;
/** Between two new words of one burst, at most. */
export const WORD_STAGGER_MS = 40;
/** A burst of new words has finished flowing in by then. */
export const BURST_MS = 300;
/** How long a struck word stays readable before it collapses. */
export const STRIKE_HOLD_MS = 700;

export type WordState = 'entering' | 'shown' | 'struck' | 'leaving';

export interface TxWord {
  readonly id: number;
  readonly text: string;
  readonly state: WordState;
  /** When its reveal starts (its turn in the burst). */
  readonly appear: number;
  /** When its strike hold or its collapse started. */
  readonly since: number;
  /** When it was made: its reveal is `appear - born` after it mounts. */
  readonly born: number;
  /** The snapshot that brought it, and the stage of that snapshot. */
  readonly batch: number;
  readonly stage: number;
  /** Brought in by an edit (a replace, or a later stage), not first heard: shown as an insertion. */
  readonly edit: boolean;
}

export interface Transcript {
  readonly words: readonly TxWord[];
  readonly motion: boolean;
  readonly nextId: number;
  readonly batch: number;
  /** Words of the text that left from the front (a long dictation keeps only its last lines). */
  readonly dropped: number;
  /** Lines the box shows now, and when the step up to the newest one ends (no step with reduced motion). */
  readonly lines: number;
  readonly stepUntil: number;
}

/** The box shows three lines: words further back than this leave the document, so a long dictation costs the same as a short one. */
export const MAX_SHOWN_WORDS = 60;
/** A new line: the lines step up by one line height in two frames. */
export const LINE_STEP_FRAMES = 2;
export const LINE_STEP_MS = LINE_STEP_FRAMES * FRAME_MS;

export function createTranscript(motion: boolean): Transcript {
  return { words: [], motion, nextId: 1, batch: 0, dropped: 0, lines: 0, stepUntil: 0 };
}

/** The box measured how many lines its words take: one more than before steps the lines up (not with reduced motion). */
export function setLines(t: Transcript, lines: number, now: number): Transcript {
  if (lines === t.lines) return t;
  const stepUntil = t.motion && t.lines > 0 && lines > t.lines ? now + LINE_STEP_MS : t.stepUntil;
  return { ...t, lines, stepUntil };
}

/** Whether the lines are stepping up now. */
export function stepping(t: Transcript, now: number): boolean {
  return t.motion && now < t.stepUntil;
}

/** Keeps only the last MAX_SHOWN_WORDS live words (and the struck ones among them); the rest leave from the front. */
function keepTail(t: Transcript): Transcript {
  let liveCount = 0;
  for (const w of t.words) if (live(w)) liveCount += 1;
  if (liveCount <= MAX_SHOWN_WORDS) return t;
  let drop = liveCount - MAX_SHOWN_WORDS;
  let cut = 0;
  while (cut < t.words.length && drop > 0) {
    if (live(t.words[cut] as TxWord)) drop -= 1;
    cut += 1;
  }
  // Struck words right after the cut go with it.
  while (cut < t.words.length && !live(t.words[cut] as TxWord)) cut += 1;
  return { ...t, words: t.words.slice(cut), dropped: t.dropped + liveCount - MAX_SHOWN_WORDS };
}

/** Motion on or off from now on; words already moving land at once when it goes off. */
export function setMotion(t: Transcript, motion: boolean, now: number): Transcript {
  if (t.motion === motion) return t;
  const words = motion ? t.words : t.words.filter((w) => w.state !== 'leaving').map((w) => (w.state === 'entering' ? { ...w, state: 'shown' as const, appear: Math.min(w.appear, now) } : w));
  return { ...t, motion, words };
}

const live = (w: TxWord) => w.state === 'entering' || w.state === 'shown';

/** The text the words not struck make: what will be inserted. */
export function keptText(t: Transcript): string {
  return t.words
    .filter(live)
    .map((w) => w.text)
    .join(' ');
}

/** Whether the word is in its pixel reveal now (never with reduced motion). */
export function revealing(t: Transcript, w: TxWord, now: number): boolean {
  return t.motion && w.state !== 'leaving' && now < w.appear + WORD_ENTER_MS;
}

/** One snapshot of the text (a recognizer's live words, say). */
export function applyText(t: Transcript, text: string, now: number): Transcript {
  return applyStages(t, [text], now);
}

/**
 * The stages of one dictation at once, from what was heard to what is
 * inserted: each stage's removals are struck, words a middle stage made and a
 * later one changed never show, and the words new to this batch then flow in
 * in reading order, the burst capped at BURST_MS.
 */
export function applyStages(t: Transcript, stages: readonly string[], now: number): Transcript {
  const batch = t.batch + 1;
  let state: Transcript = { ...t, batch };
  stages.forEach((text, stage) => {
    state = applyOne(state, text, now, batch, stage);
  });
  return keepTail(retime(state, batch, now));
}

function applyOne(t: Transcript, text: string, now: number, batch: number, stage: number): Transcript {
  const liveWords = t.words.filter(live);
  // Only the part of the text still shown is compared: the words that left from the front stay gone.
  const all = splitWords(text);
  const next = t.dropped > 0 ? all.slice(Math.min(t.dropped, all.length)) : all;
  const ops = diffWords(
    liveWords.map((w) => w.text),
    next,
  );

  // The struck and leaving words before each live word, and after the last.
  const gaps: TxWord[][] = Array.from({ length: liveWords.length + 1 }, () => []);
  let g = 0;
  for (const w of t.words) {
    if (live(w)) g += 1;
    else gaps[g]?.push(w);
  }

  const out: TxWord[] = [];
  let nextId = t.nextId;
  let gap = 0;
  let inGap = 0;
  /** Writes the rest of gap `k` and every gap before it. */
  const closeGapsThrough = (k: number) => {
    while (gap <= k) {
      const words = gaps[gap] ?? [];
      for (; inGap < words.length; inGap += 1) out.push(words[inGap] as TxWord);
      gap += 1;
      inGap = 0;
    }
  };
  const strike = (w: TxWord) => {
    // Made by an earlier stage of this same batch: never shown, so it simply goes.
    if (w.batch === batch && w.stage > 0) return;
    // Readable for the whole hold after it has appeared.
    out.push({ ...w, state: 'struck', since: t.motion ? Math.max(now, w.appear + WORD_ENTER_MS) : now });
  };
  const add = (word: string) => {
    // A struck word of this place said again comes back as it was.
    const words = gaps[gap] ?? [];
    for (let k = inGap; k < words.length; k += 1) {
      const candidate = words[k] as TxWord;
      if (candidate.text === word) {
        for (; inGap < k; inGap += 1) out.push(words[inGap] as TxWord);
        inGap = k + 1;
        out.push({ ...candidate, state: 'shown', since: now });
        return;
      }
    }
    out.push({ id: nextId, text: word, state: t.motion ? 'entering' : 'shown', appear: now, since: now, born: now, batch, stage, edit: stage > 0 });
    nextId += 1;
  };

  for (const op of ops) {
    if (op.op === 'add') {
      add(next[op.to] as string);
      continue;
    }
    closeGapsThrough(op.from);
    const w = liveWords[op.from] as TxWord;
    if (op.op === 'keep') out.push(w);
    else if (op.op === 'remove') strike(w);
    else {
      strike(w);
      out.push({ id: nextId, text: next[op.to] as string, state: t.motion ? 'entering' : 'shown', appear: now, since: now, born: now, batch, stage, edit: true });
      nextId += 1;
    }
  }
  closeGapsThrough(liveWords.length);
  return { ...t, words: out, nextId };
}

/** Gives the words new to `batch` their turn in reading order, and struck ones their full hold after they appear. */
function retime(t: Transcript, batch: number, now: number): Transcript {
  const count = t.motion ? t.words.filter((w) => w.batch === batch).length : 0;
  const stagger = count > 1 ? Math.min(WORD_STAGGER_MS, (BURST_MS - WORD_ENTER_MS) / (count - 1)) : 0;
  let turn = 0;
  const words = t.words.map((w) => {
    if (w.batch !== batch) return w;
    const appear = t.motion ? now + turn * stagger : now;
    turn += 1;
    if (!t.motion) return { ...w, appear, since: now };
    if (w.state === 'struck') return { ...w, appear, since: appear + WORD_ENTER_MS };
    return { ...w, appear };
  });
  return { ...t, words };
}

/** Moves every word on to where it is at `now`. */
export function advance(t: Transcript, now: number): Transcript {
  let changed = false;
  const out: TxWord[] = [];
  for (const original of t.words) {
    let w: TxWord | null = original;
    for (;;) {
      if (w.state === 'entering' && now >= w.appear + WORD_ENTER_MS) w = { ...w, state: 'shown' };
      else if (w.state === 'struck' && now >= w.since + STRIKE_HOLD_MS) w = t.motion ? { ...w, state: 'leaving', since: w.since + STRIKE_HOLD_MS } : null;
      else if (w.state === 'leaving' && now >= w.since + WORD_LEAVE_MS) w = null;
      else break;
      if (w === null) break;
    }
    if (w !== original) changed = true;
    if (w) out.push(w);
  }
  // A line step that has ended is over.
  const stepUntil = t.stepUntil > 0 && now >= t.stepUntil ? 0 : t.stepUntil;
  if (stepUntil !== t.stepUntil) changed = true;
  return changed ? { ...t, words: out, stepUntil } : t;
}

/** When `advance` next changes something, or null when nothing is moving. */
export function nextChange(t: Transcript): number | null {
  let soonest: number | null = t.stepUntil > 0 ? t.stepUntil : null;
  for (const w of t.words) {
    const at = w.state === 'entering' ? w.appear + WORD_ENTER_MS : w.state === 'struck' ? w.since + STRIKE_HOLD_MS : w.state === 'leaving' ? w.since + WORD_LEAVE_MS : null;
    if (at !== null && (soonest === null || at < soonest)) soonest = at;
  }
  return soonest;
}
