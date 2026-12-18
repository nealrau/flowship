/*
 * What a mark points at: "m1" a piece, "m1.N" or "s1.a" a part of one, and
 * "w1:nitrate" words in handwriting. A part that is not there falls back to
 * its whole piece; a piece that is not there is null, and the mark is skipped.
 */
import { union, type Box } from './geometry';

export interface Target {
  piece: string;
  /** The part or words asked for, when they were found. */
  part: string | null;
  box: Box;
  /** Words that wrap are underlined and highlighted line by line. */
  lines: Box[];
  /** The part is round (an atom, a circle), so a circle fits it better than its box. */
  round: boolean;
  /** The frame of the 3D model it is in. */
  frame?: Box;
}

export interface Targetable {
  id: string;
  box: Box;
  /** What is drawn of it, without the space around. */
  ink?: Box;
  part(name: string): { box: Box; round?: boolean; frame?: Box } | null;
  words(text: string): Box[] | null;
}

/** Splits "m1.N" and "w1:nitrate". Ids may hold dots themselves, so known pieces are tried first. */
export function splitTarget(on: string, known: (id: string) => boolean): { id: string; part?: string; words?: string } {
  const text = on.trim();
  if (known(text)) return { id: text };
  for (let i = text.length - 1; i > 0; i--) {
    const ch = text[i];
    if ((ch !== '.' && ch !== ':') || !known(text.slice(0, i))) continue;
    const rest = text.slice(i + 1).trim();
    return ch === '.' ? { id: text.slice(0, i), part: rest } : { id: text.slice(0, i), words: rest };
  }
  const cut = text.search(/[.:]/);
  return { id: cut > 0 ? text.slice(0, cut) : text };
}

export function resolveTarget(on: unknown, find: (id: string) => Targetable | undefined): Target | null {
  if (typeof on !== 'string' || !on.trim()) return null;
  const want = splitTarget(on, (id) => find(id) !== undefined);
  const piece = find(want.id);
  if (!piece) return null;
  const name = want.part ?? want.words;
  if (name) {
    // Either way of writing it may be meant: try the one that was used first.
    const words = piece.words(name);
    const part = piece.part(name);
    if (words?.length && (want.words !== undefined || !part)) return { piece: piece.id, part: name, box: union(words), lines: words, round: false };
    if (part) return { piece: piece.id, part: name, box: part.box, lines: [part.box], round: part.round === true, frame: part.frame };
  }
  const all = piece.ink ?? piece.box;
  return { piece: piece.id, part: null, box: all, lines: [all], round: false };
}
