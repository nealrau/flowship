import type { LessonEvent, LessonSnapshot } from './ops';

/** What came while the snapshot was on its way and is not in it: the rest of its lesson, or a newer lesson. */
export function since(snapshot: LessonSnapshot, held: readonly LessonEvent[]): LessonEvent[] {
  const opened = held.findLastIndex((e) => e.kind === 'open');
  if (opened >= 0 && held[opened]!.lessonId !== snapshot.lessonId) return held.slice(opened);
  const key = (e: LessonEvent) => (e.kind === 'op' ? `op ${e.turn}:${e.n}` : e.kind === 'turn' || e.kind === 'turnEnd' ? `${e.kind} ${e.turn}` : e.kind);
  const have = new Set(snapshot.events.map(key));
  return held.filter((e) => e.lessonId === snapshot.lessonId && e.kind !== 'open' && (e.kind === 'partial' || !have.has(key(e))));
}
