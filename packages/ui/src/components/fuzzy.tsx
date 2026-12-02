/*
 * Fuzzy matching for short labels (command names, history titles).
 *
 * Behavior follows the matcher described in chatcn's Thread List and used by
 * lumesec's px-command (both on 21st.dev): the query's letters must appear in
 * order, and matches at word starts and in runs score higher, so "nwc" finds
 * "New chat". Written from that description; no code copied.
 */
import { Fragment } from 'react';
import { cn } from './cn';

export interface FuzzyMatch {
  score: number;
  /** Matched character positions in the text, ascending. */
  indices: number[];
}

const BOUNDARY = /[\s\-_/.:,()]/;

function isWordStart(text: string, i: number): boolean {
  if (i === 0) return true;
  const prev = text[i - 1] ?? '';
  const ch = text[i] ?? '';
  if (BOUNDARY.test(prev)) return true;
  return prev === prev.toLowerCase() && ch !== ch.toLowerCase();
}

/** Null when the text does not contain the query's letters in order. An empty query matches everything. */
export function fuzzyMatch(query: string, text: string): FuzzyMatch | null {
  const q = query.trim().toLowerCase();
  if (!q) return { score: 0, indices: [] };
  const t = text.toLowerCase();

  // Forward pass: where does the earliest complete match end?
  let qi = 0;
  let end = -1;
  for (let i = 0; i < t.length && qi < q.length; i++) {
    if (t[i] === q[qi]) {
      qi++;
      if (qi === q.length) end = i;
    }
  }
  if (end < 0) return null;

  // Backward pass: the tightest window that still holds the whole query.
  qi = q.length - 1;
  let start = end;
  for (let i = end; i >= 0 && qi >= 0; i--) {
    if (t[i] === q[qi]) {
      start = i;
      qi--;
    }
  }

  // Inside the window, prefer a word start when the same letter appears at one.
  const indices: number[] = [];
  qi = 0;
  for (let i = start; i <= end && qi < q.length; i++) {
    if (t[i] !== q[qi]) continue;
    const next = q[qi + 1];
    let pick = i;
    if (!isWordStart(text, i)) {
      for (let j = i + 1; j <= end; j++) {
        if (t[j] === q[qi] && isWordStart(text, j)) {
          // Only jump if the rest of the query still fits after j.
          let k = qi + 1;
          for (let m = j + 1; m <= end && k < q.length; m++) if (t[m] === q[k]) k++;
          if (k === q.length) pick = j;
          break;
        }
        if (next !== undefined && t[j] === next) break;
      }
    }
    indices.push(pick);
    i = pick;
    qi++;
  }

  let score = 0;
  let prev = -2;
  for (const i of indices) {
    score += 1;
    if (i === prev + 1) score += 5;
    if (isWordStart(text, i)) score += 8;
    prev = i;
  }
  if (indices[0] === 0) score += 6;
  const first = indices[0] ?? 0;
  const last = indices[indices.length - 1] ?? 0;
  score -= (last - first + 1 - indices.length) * 0.5;
  score -= text.length * 0.01;
  return { score, indices };
}

/** Consecutive indices merged into half-open [start, end) ranges. */
export function toRanges(indices: readonly number[]): [number, number][] {
  const ranges: [number, number][] = [];
  for (const i of indices) {
    const last = ranges[ranges.length - 1];
    if (last && last[1] === i) last[1] = i + 1;
    else ranges.push([i, i + 1]);
  }
  return ranges;
}

export interface HighlightedProps {
  text: string;
  indices?: readonly number[];
  /** Classes for matched runs. */
  matchClassName?: string;
  /** Classes for the rest. */
  restClassName?: string;
}

/** Renders text with its matched runs wrapped in <mark>. */
export function Highlighted({ text, indices, matchClassName, restClassName }: HighlightedProps) {
  if (!indices?.length) return <span className={restClassName}>{text}</span>;
  const parts: { text: string; match: boolean }[] = [];
  let at = 0;
  for (const [s, e] of toRanges(indices)) {
    if (s > at) parts.push({ text: text.slice(at, s), match: false });
    parts.push({ text: text.slice(s, e), match: true });
    at = e;
  }
  if (at < text.length) parts.push({ text: text.slice(at), match: false });
  return (
    <>
      {parts.map((p, i) => (
        <Fragment key={i}>
          {p.match ? (
            <mark className={cn('bg-transparent text-inherit underline decoration-1 underline-offset-[3px]', matchClassName)}>{p.text}</mark>
          ) : (
            <span className={restClassName}>{p.text}</span>
          )}
        </Fragment>
      ))}
    </>
  );
}
