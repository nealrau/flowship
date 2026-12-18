/*
 * The bridge for lessons (docs/lessons.md, src-tauri/src/lesson): the lesson
 * window's commands, and the `lesson` event that carries what Flow teaches.
 * The protocol itself is lesson/ops.ts.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { LessonBridge, LessonEvent, LessonOp, LessonSnapshot } from '@/lesson/ops';

export type { LessonBridge, LessonEvent, LessonSnapshot };

/** Events this area sends to the lesson window: name to payload. */
export interface LessonEvents {
  lesson: LessonEvent;
}

export const lessonTauri: LessonBridge = {
  ready: () => invoke('lesson_ready'),
  ask: (text, played) => invoke('lesson_ask', { text, played }),
  start: (topic) => invoke('lesson_start', { topic }),
  stop: () => invoke('lesson_stop'),
  say: (text) => invoke('lesson_say', { text }),
  quiet: () => invoke('lesson_quiet'),
  setVoice: (on) => invoke('lesson_set_voice', { on }),
  mark: (name, ms) => invoke('lesson_mark', { name, ms }),
  onEvent(cb) {
    let stop: (() => void) | undefined;
    let cancelled = false;
    void listen<LessonEvent>('lesson', (e) => cb(e.payload)).then((un) => {
      if (cancelled) un();
      else stop = un;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  },
};

const param = (name: string): string | null => (typeof location === 'undefined' ? null : new URLSearchParams(location.search || location.hash.split('?')[1]).get(name));

/** How much faster than life the preview runs (`&speed=4`). */
export const previewSpeed = (): number => {
  const speed = Number(param('speed') ?? 1);
  return Number.isFinite(speed) && speed > 0 ? Math.min(60, speed) : 1;
};

/** How long the preview "speaks" a line: silent, at a voice's pace. */
const spokenMs = (text: string) => Math.max(700, (text.split(/\s+/).length / 165) * 60_000);

/**
 * Browser preview: `?demo=ions`, `pythagoras`, `revolution` or `eclipse`
 * streams a written lesson line by line at a model's pace (lesson/demos.ts).
 * `?script=<url>` plays a recorded one ({ topic, title, ops: [{ at, op }] })
 * with its own timing. `&speed=` runs it faster, `&voice=0` without voice. Without `?demo` there is
 * no lesson until one is started.
 */
export function lessonMock(): LessonBridge {
  const listeners = new Set<(e: LessonEvent) => void>();
  let snapshot: LessonSnapshot | null = null;
  let turn = 0;
  let voice = param('voice') !== '0';
  let run = 0;
  let opening: Promise<void> | null = null;
  let cut: (() => void) | null = null;
  const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms / previewSpeed()));

  const send = (e: LessonEvent) => {
    snapshot?.events.push(e);
    listeners.forEach((cb) => cb(e));
  };

  /** Streams one turn the way a model writes it: a wait, then a line every so often. */
  async function stream(lines: readonly LessonOp[]) {
    const me = ++run;
    const lessonId = snapshot!.lessonId;
    await pause(700);
    let n = 0;
    for (const op of lines) {
      if (op.op === 'say') {
        // A line of speech arrives word by word before it is whole.
        const words = op.text.split(' ');
        for (let k = 3; k < words.length; k += 4) {
          await pause(60);
          if (me !== run) return;
          listeners.forEach((cb) => cb({ kind: 'partial', lessonId, turn, text: words.slice(0, k).join(' ') }));
        }
      }
      await pause(60 + JSON.stringify(op).length * 1.6);
      if (me !== run) return;
      send({ kind: 'op', lessonId, turn, n: n++, op });
    }
    await pause(80);
    if (me === run) send({ kind: 'turnEnd', lessonId, turn, ok: true, error: null });
  }

  /** A recorded lesson (`?script=<url>`), its lines at the times they came. Development only. */
  async function replay(url: string) {
    const recorded = (await (await fetch(url)).json()) as { topic: string; title: string; ops: { at: number; op: LessonOp }[] };
    const me = begin(recorded.topic, recorded.title);
    const lessonId = snapshot!.lessonId;
    const from = performance.now();
    for (const [n, { at, op }] of recorded.ops.entries()) {
      const left = () => at - (performance.now() - from) * previewSpeed();
      if (op.op === 'say') {
        await pause(left() * 0.6);
        if (me !== run) return;
        listeners.forEach((cb) => cb({ kind: 'partial', lessonId, turn, text: op.text.slice(0, op.text.length >> 1) }));
      }
      await pause(Math.max(0, left()));
      if (me !== run) return;
      send({ kind: 'op', lessonId, turn, n, op });
    }
    send({ kind: 'turnEnd', lessonId, turn, ok: true, error: null });
  }

  /** Opens the board. Returns the run its lines belong to. */
  function begin(topic: string, title: string): number {
    run += 1;
    turn = 0;
    snapshot = { lessonId: `preview-${Math.random().toString(36).slice(2, 8)}`, topic, title, events: [], voice };
    const { lessonId } = snapshot;
    send({ kind: 'open', lessonId, topic, title });
    send({ kind: 'turn', lessonId, turn, request: null });
    return run;
  }

  async function open(topic: string) {
    const { demoFor } = await import('@/lesson/demos');
    const demo = demoFor(topic);
    begin(topic, demo.title);
    void stream(demo.lines);
  }

  const quiet = () => {
    cut?.();
    cut = null;
  };

  return {
    async ready() {
      const demo = param('demo');
      const script = import.meta.env.DEV ? param('script') : null;
      if (!snapshot && script) {
        if (!opening) {
          opening = Promise.resolve();
          void replay(script);
        }
      } else if (!snapshot && demo) await (opening ??= open(demo));
      return snapshot && { ...snapshot, events: [...snapshot.events], voice };
    },
    async ask(text) {
      if (!snapshot) throw new Error('There is no lesson.');
      const { answerFor } = await import('@/lesson/demos');
      turn += 1;
      send({ kind: 'turn', lessonId: snapshot.lessonId, turn, request: text });
      void stream(answerFor(snapshot.topic, text));
    },
    start: open,
    async stop() {
      run += 1;
      quiet();
      if (snapshot) send({ kind: 'halt', lessonId: snapshot.lessonId, reason: 'stop' });
    },
    say(text) {
      quiet();
      if (!voice) return Promise.resolve(false);
      return new Promise((resolve) => {
        const id = setTimeout(() => {
          cut = null;
          resolve(true);
        }, spokenMs(text) / previewSpeed());
        cut = () => {
          clearTimeout(id);
          resolve(false);
        };
      });
    },
    quiet: async () => quiet(),
    async setVoice(on) {
      voice = on;
      if (!on) quiet();
    },
    async mark() {},
    onEvent(cb) {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
  };
}
