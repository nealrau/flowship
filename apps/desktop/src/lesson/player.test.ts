import { describe, expect, it, vi } from 'vitest';
import type { LessonEvent, LessonOp } from './ops';
import { alreadySaid, Player, readingMs, type Action, type Clock, type PlayerOptions, type Stage } from './player';

/** Time that only moves when a test moves it. */
class TestClock implements Clock {
  t = 0;
  waiting = new Set<() => void>();
  now = () => this.t;
  frame = (cb: () => void) => {
    this.waiting.add(cb);
    return () => this.waiting.delete(cb);
  };
  /** Runs frames for `ms`, letting promises settle between them. */
  async run(ms: number, step = 16) {
    for (const end = this.t + ms; this.t < end; ) {
      this.t = Math.min(end, this.t + step);
      const due = [...this.waiting];
      this.waiting.clear();
      due.forEach((cb) => cb());
      await Promise.resolve();
      await Promise.resolve();
    }
  }
}

interface Drawn extends Action {
  at: number;
  finished: boolean;
}

function setup(options: { voice?: boolean; drawMs?: number; player?: PlayerOptions } = {}) {
  const clock = new TestClock();
  const log: string[] = [];
  const actions: Drawn[] = [];
  const says: { text: string; done: (spoken: boolean) => void }[] = [];
  const name = (op: LessonOp) => ('id' in op && op.id ? op.id : op.op);
  const draw = (): Drawn => {
    const a: Drawn = { ms: options.drawMs ?? 200, at: 0, finished: false, seek: (t) => (a.at = t), finish: () => (a.finished = true) };
    actions.push(a);
    return a;
  };
  const stage: Stage = {
    open: (title) => log.push(`open ${title}`),
    begin: (op) => {
      log.push(`draw ${name(op)} @${clock.t}`);
      return op.op === 'title' ? null : draw();
    },
    preload: () => {},
    request: (text) => log.push(`request ${text}`),
    answered: (_, picked) => {
      log.push(`answered ${picked}`);
      return draw();
    },
    idle: () => {},
    pause: () => log.push('pause'),
    resume: () => log.push('resume'),
    halt: () => log.push('halt'),
  };
  const voice = {
    say: (text: string) => {
      log.push(`say ${text} @${clock.t}`);
      if (options.voice === false) return Promise.resolve(false);
      return new Promise<boolean>((done) => says.push({ text, done }));
    },
    quiet: () => {
      log.push('quiet');
      says.splice(0).forEach((s) => s.done(false));
    },
  };
  const player = new Player(stage, voice, clock, options.player);
  let n = 0;
  const send = (e: Partial<LessonEvent> & { kind: LessonEvent['kind'] }) => player.onEvent({ lessonId: 'l', turn: 0, ...e } as LessonEvent);
  const op = (o: LessonOp, turn = 0) => send({ kind: 'op', turn, n: n++, op: o });
  const open = () => {
    send({ kind: 'open', topic: 't', title: 'Ions' });
    send({ kind: 'turn', request: null });
  };
  const end = (turn = 0) => send({ kind: 'turnEnd', turn, ok: true, error: null });
  return { clock, log, actions, says, player, send, op, open, end };
}

const say = (text: string): LessonOp => ({ op: 'say', text });
const write = (id: string): LessonOp => ({ op: 'write', id, text: id });
const ask: LessonOp = { op: 'ask', text: 'Which one?', choices: ['A', 'B'], answer: 1, why: 'Because.' };

describe('speech and pencil together', () => {
  it('starts drawing at the moment the words start', async () => {
    const t = setup();
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    await t.clock.run(50);
    expect(t.log).toContain('say One. @0');
    expect(t.log.find((l) => l.startsWith('draw w1'))).toMatch(/@(0|16)$/);
  });

  it('starts the next beat only when the words and the drawing are both done', async () => {
    const t = setup({ drawMs: 400 });
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    t.op(say('Two.'));
    t.says[0]!.done(true);
    await t.clock.run(200);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(false);
    await t.clock.run(400);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(true);
    // And the other way round: drawn, but still speaking.
    t.op(say('Three.'));
    await t.clock.run(1500);
    expect(t.log.some((l) => l.startsWith('say Three.'))).toBe(false);
  });

  it('speeds the pen up when the drawing would badly outlast the words, and drops nothing', async () => {
    const t = setup({ drawMs: 9000 });
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    t.op(say('Two.'));
    t.says[0]!.done(true);
    await t.clock.run(5000);
    expect(t.actions[0]!.at).toBe(9000);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(true);
  });

  it('says the first line at once when the title comes after it', async () => {
    const t = setup();
    t.open();
    t.op(say('One.'));
    t.op({ op: 'title', text: 'Polyatomic ions', plan: ['a'] });
    t.op(write('w1'));
    await t.clock.run(50);
    expect(t.log.filter((l) => l.startsWith('say'))).toEqual(['say One. @0']);
    expect(t.player.current.title).toBe('Polyatomic ions');
    expect(t.log.some((l) => l.startsWith('draw w1'))).toBe(true);
  });

  it('paces by reading time without voice', async () => {
    const t = setup({ voice: false, drawMs: 10 });
    const line = 'These are ten words that take a while to read.';
    t.open();
    t.op(say(line));
    t.op(say('Two.'));
    await t.clock.run(readingMs(line) - 100);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(false);
    await t.clock.run(200);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(true);
    expect(readingMs('Hi.')).toBeGreaterThanOrEqual(1400);
  });

  it('goes on when the voice never answers', async () => {
    const t = setup();
    t.open();
    t.op(say('One.'));
    t.op(say('Two.'));
    await t.clock.run(12_000);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(true);
  });

  it('shows the first words before their line is whole', () => {
    const t = setup();
    t.open();
    t.send({ kind: 'partial', text: 'A polyatomic' });
    expect(t.player.current).toMatchObject({ caption: 'A polyatomic', partial: true });
    t.op(say('A polyatomic ion.'));
    t.send({ kind: 'partial', text: 'The next' });
    expect(t.player.current).toMatchObject({ caption: 'A polyatomic ion.', partial: false });
  });

  it('is finished only when the turn has arrived and played', async () => {
    const marks: string[] = [];
    const t = setup({ voice: false, player: { onMark: (m) => marks.push(m) } });
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    await t.clock.run(4000);
    expect(t.player.current.state).toBe('teaching');
    t.end();
    await t.clock.run(100);
    expect(t.player.current.state).toBe('done');
    expect(marks).toEqual(['firstText', 'firstStroke', 'turnPlayed']);
    expect(t.clock.waiting.size).toBe(0);
  });
});

describe('pause', () => {
  it('holds everything still, then says the cut sentence again', async () => {
    const t = setup({ drawMs: 1000 });
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    await t.clock.run(300);
    t.player.pause();
    const at = t.actions[0]!.at;
    expect(t.clock.waiting.size).toBe(0);
    await t.clock.run(2000);
    expect(t.actions[0]!.at).toBe(at);
    t.player.resume();
    expect(t.log.filter((l) => l.startsWith('say One.'))).toHaveLength(2);
    await t.clock.run(200);
    expect(t.actions[0]!.at).toBeGreaterThan(at);
  });
});

describe('interrupting', () => {
  it('finishes the stroke, cuts the voice and drops what was not shown', async () => {
    const t = setup({ drawMs: 1000 });
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    t.op(say('Two.'));
    t.op(write('w2'));
    await t.clock.run(200);
    expect(t.player.lastPlayed).toBe(0);
    t.player.interrupt();
    expect(t.actions[0]!.finished).toBe(true);
    expect(t.log).toContain('quiet');
    expect(t.clock.waiting.size).toBe(0);
    // Lines of the old turn that were still on their way.
    t.op(say('Late.'));
    t.send({ kind: 'turn', turn: 1, request: 'Why?' });
    t.op(say('Because.'), 1);
    await t.clock.run(100);
    expect(t.log).toContain('request Why?');
    expect(t.log.some((l) => /say (Two|Late)/.test(l))).toBe(false);
    expect(t.log.some((l) => l.startsWith('say Because.'))).toBe(true);
  });
});

describe('halt', () => {
  it('stops at once and leaves nothing running', async () => {
    vi.useFakeTimers();
    const t = setup({ drawMs: 1000 });
    t.open();
    t.op(say('One.'));
    t.op(write('w1'));
    t.op(say('Two.'));
    await t.clock.run(100);
    const at = t.actions[0]!.at;
    t.player.halt('stop');
    expect(t.clock.waiting.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    expect(t.log.slice(-2)).toEqual(['quiet', 'halt']);
    expect(t.player.current).toMatchObject({ state: 'stopped', halted: 'stop' });
    // A late answer from the voice and late lines change nothing.
    const before = t.log.length;
    t.op(write('w3'));
    t.end();
    await t.clock.run(3000);
    expect(t.log).toHaveLength(before);
    expect(t.actions[0]!.at).toBe(at);
    vi.useRealTimers();
  });

  it('ignores a piece that gets ready after the stop', async () => {
    const clock = new TestClock();
    let ready: (a: Action) => void = () => {};
    const seek = vi.fn();
    const nothing = () => {};
    const stage: Stage = { open: nothing, begin: () => new Promise((r) => (ready = r)), preload: nothing, request: nothing, answered: () => null, idle: nothing, pause: nothing, resume: nothing, halt: nothing };
    const player = new Player(stage, { say: async () => true, quiet: nothing }, clock);
    player.onEvent({ kind: 'open', lessonId: 'l', topic: '', title: '' });
    player.onEvent({ kind: 'turn', lessonId: 'l', turn: 0, request: null });
    player.onEvent({ kind: 'op', lessonId: 'l', turn: 0, n: 0, op: { op: 'eq', tex: 'x' } });
    player.halt('emergency');
    ready({ ms: 100, seek, finish: nothing });
    await clock.run(500);
    expect(seek).not.toHaveBeenCalled();
    expect(clock.waiting.size).toBe(0);
  });
});

describe('a failure', () => {
  it('stays on the screen while late lines arrive, until something new is asked', async () => {
    const t = setup();
    t.open();
    t.op(say('One.'));
    t.player.fail('Flow could not be reached.');
    t.op(say('Late.'));
    await t.clock.run(200);
    expect(t.player.current).toMatchObject({ state: 'failed', problem: 'Flow could not be reached.' });
    t.player.interrupt();
    t.send({ kind: 'turn', turn: 1, request: 'Go on.' });
    t.op(say('Again.'), 1);
    expect(t.player.current).toMatchObject({ state: 'teaching', problem: null });
  });
});

describe('a question', () => {
  it('waits without running frames, and goes on by itself after a right answer', async () => {
    const onWrong = vi.fn();
    const t = setup({ voice: false, player: { onWrong } });
    t.open();
    t.op(say('Which one?'));
    t.op(ask);
    t.op(say('Next.'));
    await t.clock.run(6000);
    expect(t.player.current.state).toBe('waiting');
    expect(t.clock.waiting.size).toBe(0);
    t.player.choose(1);
    expect(t.player.current.caption).toBe('Right. Because.');
    await t.clock.run(4000);
    expect(t.log.some((l) => l.startsWith('say Next.'))).toBe(true);
    expect(onWrong).not.toHaveBeenCalled();
  });

  it('asks Flow to explain again after a wrong answer, and still says why', async () => {
    const onWrong = vi.fn();
    const t = setup({ voice: false, player: { onWrong } });
    t.open();
    t.op(ask);
    t.op(say('Next.'));
    await t.clock.run(6000);
    t.player.choose(0);
    expect(onWrong).toHaveBeenCalledWith(expect.stringContaining('I chose "A", and the answer is "B"'), 0);
    // The new turn comes at once; the answer is not cut off, and the note is not shown as the learner's words.
    t.send({ kind: 'turn', turn: 1, request: onWrong.mock.calls[0]![0] as string });
    expect(t.player.current.caption).toBe('Not quite. It is B. Because.');
    t.op(say('Look again.'), 1);
    await t.clock.run(6000);
    expect(t.log.some((l) => l.startsWith('say Next.'))).toBe(false);
    expect(t.log.some((l) => l.startsWith('request'))).toBe(false);
    expect(t.log.some((l) => l.startsWith('say Look again.'))).toBe(true);
  });

  it('is not asked aloud twice', () => {
    expect(alreadySaid('Which ion has two minus?', 'Quick check. Which of these ions has a charge of two minus?')).toBe(true);
    expect(alreadySaid('Which ion has two minus?', 'One more thing.')).toBe(false);
  });

  it('gives the voice words, and the caption small figures', async () => {
    const t = setup({ voice: false });
    t.open();
    t.op({ ...ask, why: 'Sulfate is SO_4^{2-}.' });
    await t.clock.run(6000);
    t.player.choose(1);
    expect(t.player.current.caption).toBe('Right. Sulfate is SO₄²⁻.');
    expect(t.log.some((l) => l.startsWith('say Right. Sulfate is SO 4 2 minus.'))).toBe(true);
  });
});

describe('a page that loads late or again', () => {
  const events: LessonEvent[] = [
    { kind: 'open', lessonId: 'l', topic: 't', title: 'Ions' },
    { kind: 'turn', lessonId: 'l', turn: 0, request: null },
    { kind: 'op', lessonId: 'l', turn: 0, n: 0, op: say('One.') },
    { kind: 'op', lessonId: 'l', turn: 0, n: 1, op: write('w1') },
    { kind: 'op', lessonId: 'l', turn: 0, n: 2, op: say('Two.') },
    { kind: 'op', lessonId: 'l', turn: 0, n: 3, op: write('w2') },
  ];

  it('shows what was seen at once and plays the rest', async () => {
    const t = setup();
    await t.player.replay(events, { turn: 0, n: 1 });
    expect(t.actions[0]!.finished).toBe(true);
    expect(t.log.some((l) => l.startsWith('say One.'))).toBe(false);
    expect(t.log.some((l) => l.startsWith('say Two.'))).toBe(true);
    await t.clock.run(50);
    expect(t.actions[1]!.finished).toBe(false);
  });

  it('plays everything when nothing was seen', async () => {
    const t = setup();
    await t.player.replay(events, null);
    expect(t.log.some((l) => l.startsWith('say One.'))).toBe(true);
  });
});
