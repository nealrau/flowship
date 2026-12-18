import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LessonEvent, LessonOp } from '@/lesson/ops';
import { demoFor } from '@/lesson/demos';
import { since } from '@/lesson/since';
import { lessonMock } from './lesson';

afterEach(() => vi.useRealTimers());

describe('the preview bridge', () => {
  it('has no lesson until one is started, then streams it in order', async () => {
    const b = lessonMock();
    expect(await b.ready()).toBeNull();
    const got: LessonEvent[] = [];
    b.onEvent((e) => got.push(e));
    vi.useFakeTimers();
    await b.start('polyatomic ions');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(got.slice(0, 2).map((e) => e.kind)).toEqual(['open', 'turn']);
    const ops = got.filter((e) => e.kind === 'op');
    expect(ops.map((e) => e.n)).toEqual(ops.map((_, i) => i));
    expect(ops).toHaveLength(demoFor('ions').lines.length);
    expect(got.at(-1)).toMatchObject({ kind: 'turnEnd', ok: true });
    expect((await b.ready())!.events.some((e) => e.kind === 'partial')).toBe(false);
  });

  it('drops the rest of a turn when the learner asks', async () => {
    const b = lessonMock();
    const got: LessonEvent[] = [];
    b.onEvent((e) => got.push(e));
    vi.useFakeTimers();
    await b.start('french revolution');
    await vi.advanceTimersByTimeAsync(2000);
    await b.ask('Why?', 2);
    await vi.advanceTimersByTimeAsync(60_000);
    const at = got.findIndex((e) => e.kind === 'turn' && e.turn === 1);
    expect(got[at]).toMatchObject({ request: 'Why?' });
    expect(got.slice(at).every((e) => !('turn' in e) || e.turn === 1)).toBe(true);
  });

  it('says a line in its own time, and stops when it is cut or off', async () => {
    const b = lessonMock();
    vi.useFakeTimers();
    const said = b.say('One two three four five six.');
    await b.quiet();
    expect(await said).toBe(false);
    const whole = b.say('One two three four five six.');
    await vi.advanceTimersByTimeAsync(5000);
    expect(await whole).toBe(true);
    await b.setVoice(false);
    expect(await b.say('Quiet.')).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('opens every preview lesson with words, and then its title', () => {
    for (const name of ['ions', 'pythagoras', 'revolution', 'eclipse']) expect(demoFor(name).lines.slice(0, 2).map((o: LessonOp) => o.op), name).toEqual(['say', 'title']);
  });
});

describe('what came while the snapshot was on its way', () => {
  const op = (n: number, lessonId = 'a'): LessonEvent => ({ kind: 'op', lessonId, turn: 0, n, op: { op: 'say', text: `${n}` } });
  const open = (lessonId: string): LessonEvent => ({ kind: 'open', lessonId, topic: '', title: '' });
  const snapshot = { lessonId: 'a', topic: '', title: '', voice: true, events: [open('a'), op(0), op(1)] };

  it('leaves out what the snapshot has', () => {
    expect(since(snapshot, [open('a'), op(1), op(2)])).toEqual([op(2)]);
  });

  it('keeps a newer lesson whole and drops an older one', () => {
    expect(since(snapshot, [op(2), open('b'), op(0, 'b')])).toEqual([open('b'), op(0, 'b')]);
    expect(since(snapshot, [open('z'), op(0, 'z'), open('a'), op(2)])).toEqual([op(2)]);
  });
});
