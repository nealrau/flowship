/* Which parts a word means: "N", "o2", "the oxygens", "Valence shell". */

export interface Named {
  id: string;
  label: string;
  /** Other words for it, shared ones too: every oxygen answers to "O" and "oxygen". */
  names?: readonly string[];
}

const tidy = (s: string) => s.toLowerCase().replace(/[_]+/g, ' ').replace(/^(the|all|every|each)\s+/, '').replace(/\s+/g, ' ').trim();

/** Exact names first, then the same word without "atom" or a plural s. Empty when nothing is called that. */
export function matchParts<P extends Named>(parts: readonly P[], word: string): P[] {
  const wanted = tidy(word);
  if (!wanted) return [];
  const called = (p: P) => [p.id, p.label, ...(p.names ?? [])];
  // Case tells an element from a word ("Co" the metal), so the exact spelling wins.
  for (const test of [word.trim(), null]) {
    const hit = parts.filter((p) => called(p).some((n) => (test === null ? tidy(n) === wanted : n === test)));
    if (hit.length) return hit;
  }
  const loose = (s: string) => tidy(s).replace(/\s+(atoms?|ions?|parts?)$/, '').replace(/(?<=[a-z]{3})s$/, '').replace(/ces$/, 'x').replace(/ice$/, 'ex');
  const stem = loose(word);
  const hit = parts.filter((p) => called(p).some((n) => loose(n) === stem));
  if (hit.length) return hit;
  return stem.length < 4 ? [] : parts.filter((p) => loose(p.label).split(' ').includes(stem)).slice(0, 12);
}
