/*
 * The word-level difference the live transcript shows: what stays, what is
 * struck, what flows in, and what replaces what. Words are compared exactly,
 * so a change of letter case or punctuation on one word is a replace of that
 * word only. Kept words are matched by a longest common subsequence after the
 * common start and end are taken off, which keeps the usual small edit fast
 * (400 words take well under 2 ms, tested).
 */

/** One step: `from` indexes the old words, `to` the new ones. */
export type WordOp =
  | { op: 'keep'; from: number; to: number }
  | { op: 'remove'; from: number }
  | { op: 'add'; to: number }
  | { op: 'replace'; from: number; to: number };

/** Scripts written without spaces between words. */
const UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]/u;

type Segmenter = { segment(text: string): Iterable<{ segment: string; isWordLike?: boolean }> };
let segmenter: Segmenter | null | undefined;

function wordSegmenter(): Segmenter | null {
  if (segmenter === undefined) {
    const Intl_ = Intl as unknown as { Segmenter?: new (locale?: string, options?: { granularity: 'word' }) => Segmenter };
    segmenter = Intl_.Segmenter ? new Intl_.Segmenter(undefined, { granularity: 'word' }) : null;
  }
  return segmenter;
}

/**
 * The words of a text: split on white space, punctuation staying on its
 * word; a run in a script without spaces (Chinese, Japanese, Thai) is split
 * into its words with Intl.Segmenter where the engine has it.
 */
export function words(text: string): string[] {
  const out: string[] = [];
  for (const token of text.split(/\s+/)) {
    if (!token) continue;
    const seg = UNSPACED.test(token) ? wordSegmenter() : null;
    if (!seg) {
      out.push(token);
      continue;
    }
    const start = out.length;
    for (const { segment, isWordLike } of seg.segment(token)) {
      // Punctuation joins the word before it, as it does with spaces.
      if (!isWordLike && out.length > start) out[out.length - 1] += segment;
      else out.push(segment);
    }
  }
  return out;
}

/** Above this many cells the middle is treated as replaced whole, so time stays bounded. */
const MAX_CELLS = 4_000_000;

let work = 0;
/** The cells and comparisons the last `diffWords` visited: a measure of its cost that does not depend on the machine. */
export function lastDiffWork(): number {
  return work;
}

/**
 * The steps that turn `before` into `after`, in reading order. Between two
 * kept words, removed and added words pair up as replaces (in order), then
 * the rest are removes, then adds: an added word lands after the struck ones.
 */
export function diffWords(before: readonly string[], after: readonly string[]): WordOp[] {
  const n = before.length;
  const m = after.length;
  let start = 0;
  while (start < n && start < m && before[start] === after[start]) start += 1;
  let endA = n;
  let endB = m;
  while (endA > start && endB > start && before[endA - 1] === after[endB - 1]) {
    endA -= 1;
    endB -= 1;
  }

  const raw: WordOp[] = [];
  for (let i = 0; i < start; i += 1) raw.push({ op: 'keep', from: i, to: i });

  const rows = endA - start;
  const cols = endB - start;
  if (rows > 0 && cols > 0 && (rows + 1) * (cols + 1) <= MAX_CELLS) {
    // lcs[i * (cols + 1) + j]: the longest common run of before[start + i..endA] and after[start + j..endB].
    const width = cols + 1;
    const lcs = new Int32Array((rows + 1) * width);
    for (let i = rows - 1; i >= 0; i -= 1) {
      const a = before[start + i];
      for (let j = cols - 1; j >= 0; j -= 1) {
        lcs[i * width + j] = a === after[start + j] ? (lcs[(i + 1) * width + j + 1] ?? 0) + 1 : Math.max(lcs[(i + 1) * width + j] ?? 0, lcs[i * width + j + 1] ?? 0);
      }
    }
    let i = 0;
    let j = 0;
    while (i < rows && j < cols) {
      if (before[start + i] === after[start + j]) {
        raw.push({ op: 'keep', from: start + i, to: start + j });
        i += 1;
        j += 1;
      } else if ((lcs[(i + 1) * width + j] ?? 0) >= (lcs[i * width + j + 1] ?? 0)) {
        raw.push({ op: 'remove', from: start + i });
        i += 1;
      } else {
        raw.push({ op: 'add', to: start + j });
        j += 1;
      }
    }
    for (; i < rows; i += 1) raw.push({ op: 'remove', from: start + i });
    for (; j < cols; j += 1) raw.push({ op: 'add', to: start + j });
  } else {
    for (let i = start; i < endA; i += 1) raw.push({ op: 'remove', from: i });
    for (let j = start; j < endB; j += 1) raw.push({ op: 'add', to: j });
  }

  for (let k = 0; k < n - endA; k += 1) raw.push({ op: 'keep', from: endA + k, to: endB + k });
  work = start + (n - endA) + (rows > 0 && cols > 0 ? rows * cols : 0);
  return pairReplaces(preferEarlier(raw, before), before, after);
}

/**
 * One rule for repeats, wherever they are: the earlier copy stays and the
 * later one is struck. A struck word right before a kept copy of itself
 * trades places with it (same words, so the result is the same text).
 */
function preferEarlier(raw: WordOp[], before: readonly string[]): WordOp[] {
  for (let i = 0; i + 1 < raw.length; i += 1) {
    const a = raw[i] as WordOp;
    const b = raw[i + 1] as WordOp;
    if (a.op === 'remove' && b.op === 'keep' && before[a.from] === before[b.from]) {
      raw[i] = { op: 'keep', from: a.from, to: b.to };
      raw[i + 1] = { op: 'remove', from: b.from };
      // The moved strike may meet another copy before it.
      if (i > 0) i -= 2;
    }
  }
  return raw;
}

/** A word without letter case or punctuation, to pair "deck" with "deck?". */
function loose(word: string): string {
  return word.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
}

/** In order: replaces of the first words of both lists, then the rest removed, then the rest added. */
function pairInOrder(out: WordOp[], removed: readonly number[], added: readonly number[]): void {
  const pairs = Math.min(removed.length, added.length);
  for (let k = 0; k < pairs; k += 1) out.push({ op: 'replace', from: removed[k] as number, to: added[k] as number });
  for (let k = pairs; k < removed.length; k += 1) out.push({ op: 'remove', from: removed[k] as number });
  for (let k = pairs; k < added.length; k += 1) out.push({ op: 'add', to: added[k] as number });
}

/**
 * The removed and added words between two kept words. Words that differ only
 * in case or punctuation pair up first (in order, never crossing), and the
 * words between those pairs pair by position.
 */
function pairGap(out: WordOp[], removed: readonly number[], added: readonly number[], before: readonly string[], after: readonly string[]): void {
  const r = removed.length;
  const a = added.length;
  if (r === 0 || a === 0 || (r + 1) * (a + 1) > MAX_CELLS) {
    pairInOrder(out, removed, added);
    return;
  }
  const rk = removed.map((i) => loose(before[i] as string));
  const ak = added.map((j) => loose(after[j] as string));
  const width = a + 1;
  const lcs = new Int32Array((r + 1) * width);
  work += r * a;
  for (let i = r - 1; i >= 0; i -= 1) {
    for (let j = a - 1; j >= 0; j -= 1) {
      lcs[i * width + j] = rk[i] !== '' && rk[i] === ak[j] ? (lcs[(i + 1) * width + j + 1] ?? 0) + 1 : Math.max(lcs[(i + 1) * width + j] ?? 0, lcs[i * width + j + 1] ?? 0);
    }
  }
  let i = 0;
  let j = 0;
  let fromR = 0;
  let fromA = 0;
  while (i < r && j < a) {
    if (rk[i] !== '' && rk[i] === ak[j]) {
      pairInOrder(out, removed.slice(fromR, i), added.slice(fromA, j));
      out.push({ op: 'replace', from: removed[i] as number, to: added[j] as number });
      i += 1;
      j += 1;
      fromR = i;
      fromA = j;
    } else if ((lcs[(i + 1) * width + j] ?? 0) >= (lcs[i * width + j + 1] ?? 0)) i += 1;
    else j += 1;
  }
  pairInOrder(out, removed.slice(fromR), added.slice(fromA));
}

/** Pairs the removes and adds between two kept words into replaces. */
function pairReplaces(raw: WordOp[], before: readonly string[], after: readonly string[]): WordOp[] {
  const out: WordOp[] = [];
  let removed: number[] = [];
  let added: number[] = [];
  const flush = () => {
    pairGap(out, removed, added, before, after);
    removed = [];
    added = [];
  };
  for (const op of raw) {
    if (op.op === 'remove') removed.push(op.from);
    else if (op.op === 'add') added.push(op.to);
    else {
      flush();
      out.push(op);
    }
  }
  flush();
  return out;
}

/** The new words the steps keep or bring in, in order: always equal to `after`. */
export function survivingWords(after: readonly string[], ops: readonly WordOp[]): string[] {
  const out: string[] = [];
  for (const op of ops) {
    if (op.op === 'keep' || op.op === 'add' || op.op === 'replace') out.push(after[op.to] as string);
  }
  return out;
}
