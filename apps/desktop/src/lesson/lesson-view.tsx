/*
 * The lesson window (docs/lessons.md): the board, one line of what Flow is
 * saying, and one field to ask in. The board and the player run outside
 * React, at the display's own rate; React draws the words and the buttons.
 */
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { bridge } from '@/bridge';
import { previewSpeed } from '@/bridge/areas/lesson';
import { Button } from '@ui/components/button';
import { motionAllowed } from '@ui/components/hooks';
import { Input } from '@ui/components/input';
import { PixelIcon, pixelIconPaths } from '@ui/icons/PixelIcon';
import { Board } from './board/board';
import { handwrite } from './board/hand';
import { pathOf, svg } from './board/pen';
import type { LessonEvent, LessonSnapshot, LessonState } from './ops';
import { Player, type Clock, type PlayerView } from './player';
import './lesson.css';

/** The display's frames. When the window is covered and frames stop, a slow timer keeps the words going. */
function pageClock(speed: number): Clock {
  return {
    now: () => performance.now() * speed,
    frame(cb) {
      let done = false;
      const run = () => {
        if (done) return;
        cancel();
        cb();
      };
      const raf = requestAnimationFrame(run);
      const timer = window.setTimeout(run, 250);
      const cancel = () => {
        done = true;
        cancelAnimationFrame(raf);
        clearTimeout(timer);
      };
      return cancel;
    },
  };
}

const isDark = () => {
  const pinned = document.documentElement.dataset.theme;
  return pinned ? pinned === 'dark' : window.matchMedia('(prefers-color-scheme: dark)').matches;
};

function resetIcon(): SVGElement {
  const el = svg('svg', { viewBox: '0 0 16 16', width: 16, height: 16, 'shape-rendering': 'crispEdges', 'aria-hidden': 'true' });
  for (const d of pixelIconPaths('refresh')) if (d) el.append(svg('path', { d, fill: 'currentColor' }));
  return el;
}

/* How far this lesson was shown, so a window that loads again does not start over. */
const SEEN_KEY = 'flowship.lesson.seen';
interface Seen {
  lessonId: string;
  turn: number;
  n: number;
}
function readSeen(lessonId: string): Seen | null {
  try {
    const seen = JSON.parse(localStorage.getItem(SEEN_KEY) ?? 'null') as Seen | null;
    return seen?.lessonId === lessonId ? seen : null;
  } catch {
    return null;
  }
}
function writeSeen(seen: Seen): void {
  try {
    localStorage.setItem(SEEN_KEY, JSON.stringify(seen));
  } catch {
    // Without storage a reloaded window plays the lesson again.
  }
}

/** What came while the snapshot was on its way and is not in it: the rest of its lesson, or a newer lesson. */
export function since(snapshot: LessonSnapshot, held: readonly LessonEvent[]): LessonEvent[] {
  const opened = held.findLastIndex((e) => e.kind === 'open');
  if (opened >= 0 && held[opened]!.lessonId !== snapshot.lessonId) return held.slice(opened);
  const key = (e: LessonEvent) => (e.kind === 'op' ? `op ${e.turn}:${e.n}` : e.kind === 'turn' || e.kind === 'turnEnd' ? `${e.kind} ${e.turn}` : e.kind);
  const have = new Set(snapshot.events.map(key));
  return held.filter((e) => e.lessonId === snapshot.lessonId && e.kind !== 'open' && (e.kind === 'partial' || !have.has(key(e))));
}

const EXAMPLES = ['What polyatomic ions are', 'The French Revolution', 'How a solar eclipse works'];

const HALTED: Record<NonNullable<PlayerView['halted']>, string> = {
  stop: 'Stopped. The board stays here. Ask something to go on.',
  emergency: 'You stopped everything Flow was doing. Ask something to go on.',
  suspended: 'The lesson stopped because FlowShip lost a permission it needs.',
  closed: 'This lesson has ended.',
};

const words = (state: LessonState, first: boolean): string => {
  switch (state) {
    case 'preparing':
      return first ? 'Getting ready' : 'Thinking';
    case 'teaching':
      return 'Teaching';
    case 'paused':
      return 'Paused';
    case 'waiting':
      return 'Your turn';
    case 'done':
      return 'Finished';
    case 'stopped':
      return 'Stopped';
    case 'failed':
      return 'Interrupted';
  }
};

export function LessonView() {
  const scroller = useRef<HTMLDivElement>(null);
  const page = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const player = useRef<Player | null>(null);
  const board = useRef<Board | null>(null);
  /** The lesson on the board: its id, its topic and whether anything was shown. */
  const lesson = useRef<{ id: string; topic: string } | null>(null);
  const [view, setView] = useState<PlayerView | null>(null);
  /** Undefined until the app has said whether there is a lesson. */
  const [has, setHas] = useState<boolean | undefined>(undefined);
  const [voice, setVoice] = useState(true);
  const [following, setFollowing] = useState(true);
  const [titleGone, setTitleGone] = useState(false);
  const [draft, setDraft] = useState('');
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    const clock = pageClock(bridge.native ? 1 : previewSpeed());
    const onMark = (name: Parameters<typeof bridge.lesson.mark>[0], ms: number) => void bridge.lesson.mark(name, ms).catch(() => undefined);
    const b = new Board({
      scroller: scroller.current!,
      page: page.current!,
      clock,
      still: () => !motionAllowed(),
      dark: isDark,
      resetIcon,
      onChoose: (i) => p.choose(i),
      onModel: () => p.mark('firstModel'),
      onFollow: setFollowing,
      covered: () => 0,
    });
    const p: Player = new Player(b, { say: (text) => bridge.lesson.say(text), quiet: () => void bridge.lesson.quiet().catch(() => undefined) }, clock, {
      onChange: (next) => {
        setView(next);
        if (next.state === 'done' || next.state === 'failed') b.rest();
      },
      onMark,
      onPlayed: (turn, n) => lesson.current && writeSeen({ lessonId: lesson.current.id, turn, n }),
      onWrong: (note, played) => void bridge.lesson.ask(note, played).catch(() => p.fail('Flow could not be reached.')),
    });
    board.current = b;
    player.current = p;

    let live = true;
    // Until the snapshot has been shown, what arrives waits.
    let held: LessonEvent[] | null = [];
    const take = (e: LessonEvent) => {
      if (e.kind === 'open') {
        lesson.current = { id: e.lessonId, topic: e.topic };
        setHas(true);
        setProblem(null);
      } else if (e.lessonId !== lesson.current?.id) return;
      p.onEvent(e);
    };
    const off = bridge.lesson.onEvent((e) => (held ? held.push(e) : take(e)));
    onMark('window', Math.round(performance.now()));
    void bridge.lesson
      .ready()
      .then(async (snapshot) => {
        if (!live) return;
        let rest = held ?? [];
        if (snapshot) {
          lesson.current = { id: snapshot.lessonId, topic: snapshot.topic };
          setVoice(snapshot.voice);
          setHas(true);
          const seen = readSeen(snapshot.lessonId);
          const events = snapshot.events.some((e) => e.kind === 'open') ? snapshot.events : [{ kind: 'open' as const, lessonId: snapshot.lessonId, topic: snapshot.topic, title: snapshot.title }, ...snapshot.events];
          await p.replay(events, seen);
          if (!live) return;
          rest = since(snapshot, held ?? []);
        } else setHas(rest.some((e) => e.kind === 'open'));
        held = null;
        rest.forEach(take);
      })
      .catch(() => {
        if (!live) return;
        held = null;
        setHas(false);
        setProblem('This window could not reach FlowShip. Close it and ask again.');
      });

    const s = scroller.current!;
    const onScroll = () => setTitleGone(b.titleGone());
    s.addEventListener('scroll', onScroll, { passive: true });
    for (const name of ['pointermove', 'wheel', 'keydown'] as const) s.addEventListener(name, b.wake, { passive: true });
    if (import.meta.env.DEV) (window as unknown as { lesson?: unknown }).lesson = { player: p, board: b };
    return () => {
      live = false;
      off();
      s.removeEventListener('scroll', onScroll);
      for (const name of ['pointermove', 'wheel', 'keydown'] as const) s.removeEventListener(name, b.wake);
      p.dispose();
      b.dispose();
      player.current = null;
      board.current = null;
    };
  }, []);

  const state = view?.state ?? 'preparing';
  const busy = has === true && (state === 'preparing' || state === 'teaching' || state === 'waiting' || state === 'paused');

  const start = useCallback((topic: string) => {
    setProblem(null);
    bridge.lesson.start(topic).catch(() => setProblem('Flow could not start. Try again in a moment.'));
  }, []);

  const send = useCallback(
    (text: string) => {
      const said = text.trim();
      if (!said) return;
      setDraft('');
      board.current?.follow();
      const p = player.current;
      if (!p || !lesson.current) {
        start(said);
        return;
      }
      p.interrupt();
      bridge.lesson.ask(said, p.lastPlayed).catch(() => p.fail('Flow could not be reached.'));
    },
    [start],
  );

  const stop = useCallback(() => {
    player.current?.halt('stop');
    void bridge.lesson.stop().catch(() => undefined);
  }, []);

  const toggle = useCallback(() => {
    const p = player.current;
    if (p?.current.state === 'paused') p.resume();
    else p?.pause();
  }, []);

  const again = useCallback(() => {
    if (!lesson.current) return;
    if ((player.current?.lastPlayed ?? -1) < 0) start(lesson.current.topic);
    else send('Go on from where you stopped.');
  }, [send, start]);

  useEffect(() => {
    if (has === false) field.current?.focus();
  }, [has]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const at = e.target as HTMLElement | null;
      const typing = at === field.current;
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === 'Escape') {
        if (busy) {
          e.preventDefault();
          stop();
        }
        return;
      }
      if (typing || at?.closest('button, canvas, a')) return;
      if (e.key === ' ' && has) {
        e.preventDefault();
        toggle();
      } else if (view?.ask && view.ask.picked === null && /^[1-9]$/.test(e.key)) board.current?.press(Number(e.key) - 1);
      // Any other letter starts a question.
      else if (e.key.length === 1) field.current?.focus();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [busy, has, stop, toggle, view]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    send(draft);
  };

  const trouble = problem ?? (view?.halted ? HALTED[view.halted] : (view?.problem ?? null));
  const retry = view !== null && (view.state === 'failed' || view.halted === 'suspended');

  return (
    <main className="flex h-screen flex-col overflow-hidden bg-paper text-ink">
      <header data-tauri-drag-region className={has ? 'flex h-11 shrink-0 items-center gap-3 px-5 text-[13px] leading-5' : 'h-11 shrink-0'}>
        {has && (
          <>
            <span className={titleGone ? 'min-w-0 truncate text-ink' : 'sr-only'}>{view?.title}</span>
            <span className="shrink-0 text-ink-muted" data-lesson-state={state}>
              {words(state, view === null || (player.current?.lastPlayed ?? -1) < 0)}
            </span>
          </>
        )}
      </header>

      <div className="relative min-h-0 flex-1">
        <div ref={scroller} tabIndex={-1} className="absolute inset-0 overflow-y-auto overflow-x-hidden outline-none" hidden={has === false}>
          <div ref={page} className="lesson-page" role="region" aria-label="Lesson board" />
        </div>
        {has === false && (
          <Start problem={problem} onPick={start}>
            <AskField ref_={field} draft={draft} onDraft={setDraft} onSubmit={submit} label="What do you want to learn?" />
          </Start>
        )}
        {has && !following && busy && (
          <div className="absolute inset-x-0 bottom-3 flex justify-center">
            <Button size="sm" icon={<PixelIcon name="arrow-down" />} onClick={() => board.current?.follow()}>
              Back to Flow
            </Button>
          </div>
        )}
      </div>

      {has && (
        <footer className="shrink-0 border-t border-rule bg-paper px-6 pb-4 pt-3">
          <div className="mx-auto flex w-full max-w-[900px] flex-col gap-3">
            {/* Two lines are always kept, so the board does not move when a sentence is longer. */}
            <div className="flex min-h-[48px] items-end gap-3">
              {trouble ? (
                <p role="status" className="min-w-0 flex-1 text-[15px] leading-6 text-ink-muted">
                  {trouble}
                </p>
              ) : (
                <p aria-hidden className="min-w-0 flex-1 text-[16px] leading-6 text-ink" data-lesson-caption>
                  {view?.caption}
                </p>
              )}
              {retry && (
                <Button size="sm" onClick={again}>
                  Try again
                </Button>
              )}
            </div>
            <p aria-live="polite" className="sr-only">
              {view && !view.partial ? view.caption : ''}
            </p>
            {view !== null && view.ideas.length > 0 && (
              <div className="flex flex-wrap gap-x-6 gap-y-1">
                {view.ideas.slice(0, 4).map((idea) => (
                  <TextButton key={idea} onClick={() => send(idea)}>
                    {idea}
                  </TextButton>
                ))}
              </div>
            )}
            <div className="flex items-center gap-2">
              <AskField ref_={field} draft={draft} onDraft={setDraft} onSubmit={submit} label={busy ? 'Ask anything, any time' : 'Ask something else'} />
              {busy && (
                <Button variant="ghost" size="icon" aria-label={state === 'paused' ? 'Go on' : 'Pause'} title={state === 'paused' ? 'Go on (Space)' : 'Pause (Space)'} onClick={toggle}>
                  <PixelIcon name={state === 'paused' ? 'play' : 'pause'} />
                </Button>
              )}
              <Button
                variant="ghost"
                size="icon"
                aria-pressed={voice}
                aria-label={voice ? 'Turn the voice off' : 'Turn the voice on'}
                title={voice ? 'Turn the voice off' : 'Turn the voice on'}
                onClick={() => {
                  setVoice(!voice);
                  void bridge.lesson.setVoice(!voice).catch(() => setVoice(voice));
                }}
              >
                <PixelIcon name={voice ? 'sound-on' : 'sound-off'} />
              </Button>
              {busy && (
                <Button variant="ghost" size="icon" aria-label="Stop the lesson" title="Stop (Esc)" onClick={stop}>
                  <PixelIcon name="stop" />
                </Button>
              )}
            </div>
          </div>
        </footer>
      )}
    </main>
  );
}

function AskField({ ref_, draft, onDraft, onSubmit, label }: { ref_: React.RefObject<HTMLInputElement | null>; draft: string; onDraft: (text: string) => void; onSubmit: (e: FormEvent) => void; label: string }) {
  return (
    <form onSubmit={onSubmit} className="min-w-0 flex-1">
      <Input
        ref={ref_}
        value={draft}
        maxLength={2000}
        onChange={(e) => onDraft(e.target.value)}
        aria-label={label}
        placeholder={label}
        autoComplete="off"
        wrapperClassName="h-10 px-3"
        className="text-[15px]"
        trailing={
          <button type="submit" aria-label="Send" disabled={!draft.trim()} className="grid size-8 place-items-center text-ink disabled:text-ink-faint">
            <PixelIcon name="send" />
          </button>
        }
      />
    </form>
  );
}

function TextButton({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="cursor-pointer py-0.5 text-left text-[14px] leading-6 text-ink underline decoration-ink-faint decoration-1 underline-offset-4 hover:decoration-ink">
      {children}
    </button>
  );
}

/** No lesson yet: one question, one field, three ways in. */
function Start({ children, onPick, problem }: { children: ReactNode; onPick: (topic: string) => void; problem: string | null }) {
  const title = handwrite('What do you want to learn?', { cap: 32, maxWidth: 560 });
  const d = title.ink.map((i) => ('line' in i ? pathOf(i.line) : '')).join('');
  return (
    <div className="absolute inset-0 flex items-center justify-center overflow-y-auto px-6 pb-16">
      <div className="flex w-full max-w-[560px] flex-col gap-5">
        <h1 aria-label="What do you want to learn?">
          <svg aria-hidden width={title.w} height={title.h} viewBox={`0 0 ${title.w} ${title.h}`} className="max-w-full overflow-visible">
            <path d={d} fill="none" stroke="var(--ink)" strokeWidth={2.7} strokeLinecap="round" strokeLinejoin="round" />
          </svg>
        </h1>
        {children}
        <div className="flex flex-col items-start gap-1.5">
          {EXAMPLES.map((topic) => (
            <TextButton key={topic} onClick={() => onPick(topic)}>
              {topic}
            </TextButton>
          ))}
        </div>
        {problem && (
          <p role="status" className="text-[15px] leading-6 text-ink-muted">
            {problem}
          </p>
        )}
      </div>
    </div>
  );
}
