/*
 * #/notch: the notch surface's page (src-tauri notch.rs makes its window).
 *
 * Everything it shows comes from the app's events (components/notch/feed.ts);
 * what state it is in, from components/notch/machine.ts; its sizes, from the
 * screen's own measurements (components/notch/geometry.ts). The window is
 * made once by the app at `surfaceFrame` and never moves or changes size on
 * a state change: only the shape inside it moves (components/notch/motion.ts).
 * The page tells the app where the shape is (`notchRegion`), and the app lets
 * clicks through everywhere else, from the pointer's real position.
 *
 * It never takes the keyboard by itself: only a click into its chat field
 * does (components/notch/controller.ts). It tells the app when its panel is
 * open (`notchOpen`), so the app watches for a click away from the shape
 * only then, and closes it on the app's word (`notch-dismiss`), not on the
 * field's blur, which a panel that never activates FlowShip may not get.
 *
 * In a plain browser (pnpm dev) the same page runs on the mock bridge inside
 * a drawn screen top, and the pointer over the window stands in for the
 * system's report. /notch-preview lays out every state side by side.
 */
import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { bridge, isNative } from '@/bridge';
import { SAMPLE_NOTCH_SCREEN, type NotchDemo, type NotchScreen, type NotchSurface } from '@/bridge/areas/ghost';
import { useReducedMotion } from '@ui/components/hooks';
import { NotchController, type WorkNow } from '@/components/notch/controller';
import { answeredAt, companionActivity, companionOf, emptyFeed, noticeAt, ownWork, reduce, signalsOf, type FeedEvent, type NotchFeed } from '@/components/notch/feed';
import { layoutFor, surfaceFrame, type NotchActivity, type NotchLayout } from '@/components/notch/geometry';
import { RESULT_MS, SETTLE_MS, activityOf, displayOf, resultShows } from '@/components/notch/machine';
import type { MotionReport } from '@/components/notch/motion';
import type { AskAnswer } from '@/bridge/areas/ask';
import { WindowClip } from '@/components/notch/window-clip';
import { NotchView } from '@/components/notch/notch-view';
import { WARNING_MS } from '@/components/ghost-indicator';
import { listenFadeTest, useFadeTest } from '@/components/fade-test';
import { ghostRogueWarning } from '@/routes/main/agent/execution';
import { createStore, useStore } from '@/routes/main/agent/store';
import { FLOW } from '@/routes/main/agent/flow';

/* ------------------------------------------------------------ the feed */

const feedStore = createStore<NotchFeed>(emptyFeed);
const dispatch = (event: FeedEvent) => feedStore.set((feed) => reduce(feed, { ...event, at: event.at ?? Date.now() }));

/** Levels change about 30 times a second: kept outside React, read by the meters as they draw. */
const levels = { mic: 0, voice: 0, voiceAt: 0, word: 0, listen: 0, hear: 0 };

/** Flow's voice level: the voice's own when it sends one, else a lift on each spoken word. */
export function voiceLevel(now: number, l: { voice: number; voiceAt: number; word: number }): number {
  if (now - l.voiceAt < 250) return l.voice;
  const sinceWord = now - l.word;
  const lift = sinceWord >= 0 && sinceWord < 600 ? Math.exp(-sinceWord / 160) : 0;
  return Math.min(1, 0.28 + 0.5 * lift + 0.06 * Math.sin(now / 90));
}

let subscribed = false;
function subscribe() {
  if (subscribed) return;
  subscribed = true;
  bridge.on('bubble', (s) => dispatch({ type: 'bubble', state: s.state, kind: s.kind }));
  bridge.on('level', (l) => {
    levels.mic = l;
  });
  bridge.on('speech', (s) => {
    if (s.range) levels.word = performance.now();
    dispatch({ type: 'speech', speech: s });
  });
  bridge.on('notch-voice', (l) => {
    levels.voice = l;
    levels.voiceAt = performance.now();
  });
  bridge.on('agent-working', (work) => dispatch({ type: 'working', work }));
  bridge.on('agent-visual', (visual) => dispatch({ type: 'visual', visual }));
  bridge.on('ghost-wait', (wait) => dispatch({ type: 'wait', wait }));
  bridge.on('agent-wake', ({ plan }) => dispatch({ type: 'wake', plan }));
  bridge.on('agent-plan', (plan) => dispatch({ type: 'plan', plan }));
  bridge.on('agent-task', (event) => dispatch({ type: 'task', event }));
  // A task the Kill Switch ended: the notch offers to continue it (src-tauri kill.rs; the record expires after 24 hours).
  void bridge.agent
    .continuation()
    .then((card) => card && dispatch({ type: 'continuation', card }))
    .catch(() => undefined);
  // A task that had to stop can go on (a controlled session is over, a permission is back; src-tauri restricted.rs).
  bridge.on('continuation-offer', (card) => dispatch({ type: 'continuation', card }));
  // A short line from the app: everything stopped, a permission went away, Flow is back.
  bridge.on('notch-notice', (notice) => dispatch({ type: 'notice', notice }));
  // Flow listening to the person during a task, its pauses, and the Esc hint (src-tauri converse.rs).
  bridge.on('converse', (state) => dispatch({ type: 'converse', state }));
  bridge.on('listen-level', (l) => {
    levels.listen = l;
  });
  bridge.on('notch-hint', (hint) => dispatch({ type: 'hint', hint }));
  // The question on top of the approval queue (Tab allows, Esc denies), and how the person answered (src-tauri approvals.rs).
  bridge.on('approvals', (cards) => dispatch({ type: 'approvals', cards }));
  bridge.on('approval-answered', (answered) => dispatch({ type: 'answered', answered }));
  if (isNative) {
    void bridge.ghost
      .approvals()
      .then((cards) => dispatch({ type: 'approvals', cards }))
      .catch(() => undefined);
  }
  // A question Flow asks the person mid-task, with choices A to D (src-tauri agent/ask.rs).
  bridge.on('agent-ask', (card) => dispatch({ type: 'ask', card }));
  void bridge.ask
    .now()
    .then((card) => card && dispatch({ type: 'ask', card }))
    .catch(() => undefined);
  // Flow listening to the Mac's own sound (the hear tool, src-tauri agent/hear.rs).
  bridge.on('hear', (state) => dispatch({ type: 'hear', state }));
  bridge.on('hear-level', (l) => {
    levels.hear = l;
  });
  void bridge.converse
    .state()
    .then((state) => dispatch({ type: 'converse', state }))
    .catch(() => undefined);
  // Flow's drawings on the screen: the panel offers Clear while there are any.
  bridge.on('agent-drawings', (s) => dispatch({ type: 'drawings', count: s.drawings.length }));
  void bridge.abilities
    .drawings()
    .then((s) => dispatch({ type: 'drawings', count: s.drawings.length }))
    .catch(() => undefined);
}

/* ------------------------------------------------------------ the demo */

/** What a demo state puts on the notch: the live feed with that state's signals. */
export function demoFeed(feed: NotchFeed, state: NotchDemo['state']): NotchFeed {
  switch (state) {
    case 'listening':
      return { ...feed, bubble: 'listening', speaking: false };
    case 'speaking':
      return { ...feed, bubble: 'hidden', speaking: true };
    case 'working':
      return feed.work.active || feed.client
        ? feed
        : { ...feed, bubble: 'hidden', speaking: false, work: { active: true, mode: 'watch', since: Date.now(), planId: 'notch-demo' }, label: 'Opening Safari', app: { app: 'Safari', appId: 'com.apple.Safari' } };
    case 'idle':
      return { ...feed, bubble: 'hidden', speaking: false, work: { active: false, mode: 'watch', since: 0 }, client: undefined, wait: { active: false }, label: undefined };
    default:
      return feed;
  }
}

/** A level that moves like a voice, for the demo's listening and speaking meters. */
function demoLevel(): number {
  const t = performance.now() / 1000;
  return Math.min(1, Math.abs(Math.sin(t * 7.3) * 0.5 + Math.sin(t * 3.1) * 0.35) + 0.08);
}

/* ------------------------------------------------------------ the frame */

/** Where the pointer counts as on the notch: the shape's own bounds (not the transparent rest of the window), in points from the screen's top-left, with its lower corners' radius. */
export function regionOf(target: NotchLayout): { x: number; y: number; width: number; height: number; radius: number } {
  return { x: target.frame.x + target.shape.ear, y: target.shape.top, width: target.shape.width, height: target.shape.height, radius: target.shape.radius };
}

/** A finished movement of the shape, for the app's log (src-tauri notch.rs `notch_motion`). */
export function sendMotion(report: MotionReport): void {
  void bridge.ghost.notchMotion(report).catch(() => undefined);
}

/* ------------------------------------------------------------ the page */

function useSurface(): NotchSurface | null {
  const [surface, setSurface] = useState<NotchSurface | null>(null);
  useEffect(() => {
    let live = true;
    void bridge.ghost
      .notchSurface()
      .then((s) => live && s && setSurface(s))
      .catch(() => undefined);
    const off = bridge.on('notch-screen', (s) => setSurface(s));
    return () => {
      live = false;
      off();
    };
  }, []);
  return surface;
}

export function NotchRoute() {
  const surface = useSurface();
  useEffect(() => {
    subscribe();
    listenFadeTest('notch');
    // The window is see-through: only the shape is drawn (main.tsx sets this before the first paint too).
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';
  }, []);
  // The app shows the window only once the page has rendered its shape, so it never flashes empty or square.
  // A timer, not animation frames: a window that is not on screen yet gets no frames.
  useEffect(() => {
    if (!surface) return;
    const id = window.setTimeout(() => void bridge.ghost.notchReady().catch(() => undefined), 30);
    return () => window.clearTimeout(id);
  }, [surface]);
  if (!surface) return null;
  return <NotchSurfacePage surface={surface} />;
}

function NotchSurfacePage({ surface }: { surface: NotchSurface }) {
  const live = useStore(feedStore);
  const reduced = useReducedMotion();
  const [demo, setDemo] = useState<NotchDemo | undefined>(surface.demo);
  useEffect(() => bridge.on('notch-demo', (d) => setDemo(d.state || d.bubble ? d : undefined)), []);
  // `flowship --fade-test N` (Step 4): Agent mode on and off as the listening wings, the real entrance and exit.
  const test = useFadeTest();
  const demoState = test.active ? (test.on ? 'listening' : 'idle') : demo?.state;
  const feed = demoState ? demoFeed(live, demoState) : live;
  const now = useClockUntil(feed.result ? feed.result.at + RESULT_MS : null);
  // The Esc hint goes by itself after its moment.
  const hintNow = useClockUntil(feed.hint ? feed.hint.until : null);
  // "Allowed" or "Denied" after a question, for a moment.
  const answered = answeredAt(feed, useClockUntil(feed.answered ? feed.answered.until : null));
  // The app's own line, for its moment.
  const notice = noticeAt(feed, useClockUntil(feed.notice ? feed.notice.until : null));
  // A quick hand-over (you stop talking, Flow answers) keeps the shape instead of collapsing between the two.
  const rawActivity: NotchActivity = activityOf(signalsOf(feed));
  const activity: NotchActivity = useSettled(rawActivity);
  const result = resultShows(feed.result, now) && activity !== 'working' ? feed.result : null;

  const [open, setOpen] = useState(false);
  const controller = useMemo(
    () =>
      new NotchController(
        {
          typing: (on, why) => bridge.ghost.notchTyping(on, why),
          noteBegin: () => bridge.agent.noteBegin(),
          noteEnd: (why) => bridge.agent.noteEnd(why),
          ask: (text) => bridge.ghost.notchAsk(text),
          note: (planId, text) => bridge.agent.taskNote(planId, text),
          open: (open) => bridge.ghost.notchOpen(open),
        },
        setOpen,
      ),
    [],
  );
  useEffect(() => () => controller.dispose(), [controller]);
  // The app decides from the pointer's real position (src-tauri notch.rs hover_step); the browser preview uses the pointer over the window.
  useEffect(() => bridge.on('notch-hover', (inside) => controller.pointer(inside)), [controller]);
  // Esc in the app, or Flow going on without a note, closes Tell Flow here too.
  const inputRef = useRef<HTMLInputElement | null>(null);
  useEffect(
    () =>
      bridge.on('agent-note-close', () => {
        controller.noteClosed();
        inputRef.current?.blur();
      }),
    [controller],
  );
  // A click away from the shape, another app, another Space, the screen asleep or locked: the panel closes, the field too.
  // Esc while Flow's question has the keyboard (the app catches Esc while Flow acts) skips the question.
  useEffect(
    () =>
      bridge.on('notch-dismiss', (why) => {
        const skip = why === 'Esc' && askKeysRef.current;
        controller.dismiss();
        inputRef.current?.blur();
        if (skip) void answerAskRef.current({ skip: true });
      }),
    [controller],
  );
  // The panel lost the keyboard (another window became key): typing ends; the panel closes once the pointer is gone.
  useEffect(
    () =>
      bridge.on('notch-release', () => {
        controller.released();
        inputRef.current?.blur();
        setAskKeys(false);
      }),
    [controller],
  );

  // Flow's question to the person (src-tauri agent/ask.rs): Tab opens its card with the keyboard; an answer gives the keyboard back first, so Flow's own keys reach the app.
  const ask = feed.ask;
  const [askKeys, setAskKeysState] = useState(false);
  const askKeysRef = useRef(false);
  const setAskKeys = (on: boolean) => {
    askKeysRef.current = on;
    setAskKeysState(on);
  };
  const [askDraft, setAskDraft] = useState('');
  const askBoxRef = useRef<HTMLDivElement | null>(null);
  const askInputRef = useRef<HTMLInputElement | null>(null);
  const askRef = useRef(ask);
  askRef.current = ask;
  const answerAsk = async (answer: AskAnswer) => {
    const card = askRef.current;
    if (!card) return;
    if (askKeysRef.current) {
      setAskKeys(false);
      await controller.fieldDone('sent');
    }
    setAskDraft('');
    await bridge.ask.answer(card.id, answer).catch(() => undefined);
  };
  const answerAskRef = useRef(answerAsk);
  answerAskRef.current = answerAsk;
  useEffect(
    () =>
      bridge.on('agent-ask-keys', (id) => {
        if (askRef.current?.id !== id) return;
        void controller.questionKeys().then((ok) => {
          if (!ok) return;
          setAskKeys(true);
          // The panel becomes key a moment after; focus once it has.
          const focus = () => (askInputRef.current ?? askBoxRef.current)?.focus();
          focus();
          window.setTimeout(focus, 60);
        });
      }),
    [controller],
  );
  // A new question starts clean; one answered elsewhere (the Agent screen, by voice, timed out) gives the keyboard back.
  const askId = ask?.id ?? null;
  useEffect(() => {
    setAskDraft('');
    if (askKeysRef.current) {
      setAskKeys(false);
      void controller.fieldDone('sent');
    }
  }, [askId, controller]);

  // The Ghost and Rogue warning holds the panel open for its first moments, so it is read.
  const warning = useStartWarning(feed);
  // Flow's question opens the panel on its card too (a click away closes it; the closed card still says Tab to answer).
  const pinned = demo?.state === 'open' || Boolean(warning) || askId !== null;
  useEffect(() => controller.hover.setPinned(pinned), [controller, pinned, askId]);

  const bubble = demo?.bubble ?? false;
  const screen = surface.screen;
  // A task the Kill Switch ended keeps the card up until the person continues or discards it.
  // At idle the app shrinks the window to the camera housing; anything else is drawn only once it is whole again.
  const display = useWholeWindow(displayOf(activity, open, result !== null || answered !== null || feed.continuation !== null || notice !== null));
  // The card is the working shape; a result shows on it too.
  const shapeActivity: NotchActivity = display === 'card' ? 'working' : display === 'idle' ? 'idle' : activity;
  const target = layoutFor(screen, { activity: shapeActivity, open: display === 'open', bubble });
  const compact = layoutFor(screen, { activity: display === 'card' ? 'working' : activity === 'speaking' ? 'speaking' : 'listening', open: false, bubble });
  const panel = layoutFor(screen, { activity, open: true, bubble });
  // The pointer companion shows the same state (src-tauri companion.rs), so the two never disagree.
  // It leaves with the overlay when a task ends; only the notch keeps the result card.
  const companion = companionOf(companionActivity(rawActivity, activity), feed);
  useEffect(() => {
    void bridge.ghost.companionState(companion.shown, companion.line).catch(() => undefined);
  }, [companion.shown, companion.line]);
  // The question's card is on screen (the open panel or the closed card): Tab waits out its guard from now.
  const askDrawn = askId !== null && (display === 'open' || display === 'card');
  useEffect(() => {
    if (askDrawn && askId) void bridge.ask.seen(askId).catch(() => undefined);
  }, [askDrawn, askId]);
  // Every change of what the notch shows goes to the log once, with its time (src-tauri notch.rs notch_trace).
  const trace = `${display}${display === 'wings' ? ` (${activity})` : ''}${result ? (result.ok ? ' (result)' : ' (result, stopped)') : ''}${feed.question ? ' (question)' : feed.ask ? ' (ask)' : answered ? ` (${answered.text.toLowerCase()})` : ''}`;
  useEffect(() => {
    void bridge.ghost.notchTrace(trace).catch(() => undefined);
  }, [trace]);
  // The window: made once by the app at this frame, never moved or resized on a state change.
  const frame = useMemo(() => surfaceFrame(screen), [screen]);
  // Where the pointer counts as on the notch, and where the window takes clicks: the visible shape.
  const region = regionOf(target);
  const regionKey = `${region.x} ${region.y} ${region.width} ${region.height} ${region.radius}`;
  useEffect(() => {
    void bridge.ghost.notchRegion(region).catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [regionKey]);
  // The app watches for a click away only while the panel is open (or the field has the keyboard). After the shape, so the open panel's shape is known first.
  useEffect(() => {
    void bridge.ghost.notchOpen(open).catch(() => undefined);
  }, [open]);

  // The draft lives in the controller, so a click away or a close loses no text; this only redraws the field.
  const [draft, setDraftShown] = useState(() => controller.draft);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const work: WorkNow = { own: ownWork(feed) && feed.work.planId !== 'notch-demo', client: Boolean(feed.client), planId: feed.work.planId ?? feed.planId };
  const mode = work.client ? 'off' : work.own ? 'note' : 'ask';

  const send = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    const words = draft.trim();
    try {
      dispatch({ type: 'asked', text: words, note: work.own });
      await controller.send(words, work);
      setDraftShown(controller.draft);
      inputRef.current?.blur();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const view = (
    <NotchView
      layout={target}
      box={{ width: frame.width, height: frame.height }}
      onMotion={sendMotion}
      compact={compact}
      panel={panel}
      feed={feed}
      activity={activity}
      open={open}
      micLevel={demoState === 'listening' ? demoLevel : () => levels.mic}
      voiceLevel={demo?.state === 'speaking' ? demoLevel : () => voiceLevel(performance.now(), levels)}
      warning={warning}
      display={display}
      result={result}
      answered={answered}
      notice={notice}
      onNotice={() => {
        dispatch({ type: 'notice', notice: null });
        if (notice?.pane) void bridge.system.openSettingsPane(notice.pane).catch(() => undefined);
      }}
      onAnswer={(card, choice) => void bridge.ghost.answer(card.id, choice).catch(() => undefined)}
      onSettings={() => void bridge.ghost.notchSettings().catch(() => undefined)}
      ask={{ keysOpen: askKeys, draft: askDraft, onDraft: setAskDraft, onAnswer: (a) => void answerAsk(a), boxRef: askBoxRef, inputRef: askInputRef }}
      reduced={reduced}
      onStop={() => {
        if (feed.speaking) void bridge.voice.stop().catch(() => undefined);
        if (feed.client) void bridge.mcp.stop().catch(() => undefined);
        else if (work.planId) void bridge.agent.stop(work.planId).catch(() => undefined);
      }}
      onContinue={() => {
        dispatch({ type: 'continuation', card: null });
        void bridge.agent.continueTask().catch(() => undefined);
      }}
      onDiscard={() => {
        dispatch({ type: 'continuation', card: null });
        void bridge.agent.discardContinuation().catch(() => undefined);
      }}
      onUseNow={() => void bridge.ghost.useAppNow(feed.wait.planId ?? '').catch(() => undefined)}
      onQuiet={() => void bridge.voice.stop().catch(() => undefined)}
      listenLevel={() => levels.listen}
      hearLevel={() => levels.hear}
      onResume={() => void bridge.converse.resume().catch(() => undefined)}
      onMute={(muted) => void bridge.converse.mute(muted).catch(() => undefined)}
      now={hintNow}
      onClear={() => void bridge.abilities.clearDrawings().catch(() => undefined)}
      onOpenSource={(url) => void bridge.abilities.openSource(url).catch(() => undefined)}
      field={{
        mode,
        draft,
        onDraft: (text) => setDraftShown(controller.setDraft(text)),
        inputRef,
        busy,
        error,
        onDown: () => {
          void controller.fieldDown(work).then((ok) => {
            // The panel becomes key a moment after the click; focus once it has.
            if (!ok) return;
            inputRef.current?.focus();
            window.setTimeout(() => inputRef.current?.focus(), 60);
          });
        },
        onSubmit: () => void send(),
        onKeyDown: (e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            controller.escape();
            inputRef.current?.blur();
          }
        },
        onBlur: () => {
          // Focus left the field inside the panel (a button in it). A click away and the panel losing the keyboard are the app's word, above. A send blurs too, after its own hand-back.
          if (!busy) void controller.fieldDone('closed');
        },
      }}
    />
  );

  if (isNative) return <div className="fixed inset-0 overflow-hidden">{view}</div>;
  return (
    <BrowserScreen screen={screen} frame={frame} region={region} onPointer={(inside) => controller.pointer(inside)}>
      {view}
    </BrowserScreen>
  );
}

/** Now, kept fresh until `until` (one timer to that moment, none otherwise): what makes a result go away by itself. */
function useClockUntil(until: number | null): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    setNow(Date.now());
    if (until === null) return;
    const left = until - Date.now();
    if (left <= 0) return;
    const id = window.setTimeout(() => setNow(Date.now()), left + 20);
    return () => window.clearTimeout(id);
  }, [until]);
  return now;
}

/** The display the page may draw now: more than the idle shape only once the window is whole (components/notch/window-clip.ts). */
function useWholeWindow(wanted: ReturnType<typeof displayOf>): ReturnType<typeof displayOf> {
  const [, redraw] = useState(0);
  const clip = useMemo(
    () =>
      new WindowClip({
        idle: (idle) => bridge.ghost.notchIdle(idle),
        set: (fn, ms) => window.setTimeout(fn, ms),
        clear: (id) => window.clearTimeout(id as number),
        changed: () => redraw((n) => n + 1),
      }),
    [],
  );
  useEffect(() => () => clip.dispose(), [clip]);
  useEffect(() => bridge.on('notch-clip', (clipped) => clip.clipped(clipped)), [clip]);
  const idle = wanted === 'idle';
  useEffect(() => clip.want(idle), [clip, idle]);
  return clip.shows(wanted, 'idle');
}

/** The activity, with a change to idle held for SETTLE_MS (a change to anything else is at once). */
function useSettled(activity: NotchActivity): NotchActivity {
  const [shown, setShown] = useState(activity);
  useEffect(() => {
    if (activity !== 'idle') {
      setShown(activity);
      return;
    }
    const id = window.setTimeout(() => setShown('idle'), SETTLE_MS);
    return () => window.clearTimeout(id);
  }, [activity]);
  return activity === 'idle' ? shown : activity;
}

/** The Ghost and Rogue warning while a run that has both is in its first moments (as the overlay's indicator showed it). */
function useStartWarning(feed: NotchFeed): string | null {
  const work = feed.work;
  const text = work.active && work.rogue ? ghostRogueWarning(work.mode, 'rogue') : null;
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!text) return;
    setNow(Date.now());
    const left = work.since + WARNING_MS - Date.now();
    if (left <= 0) return;
    const id = window.setTimeout(() => setNow(Date.now()), left + 50);
    return () => window.clearTimeout(id);
  }, [text, work.since]);
  return text && now - work.since < WARNING_MS ? text : null;
}

/* ------------------------------------------------------- the browser preview */

/**
 * A screen's top drawn in the page, with its camera housing, and the notch
 * window placed on it where the app would place it. The pointer over the
 * visible shape (`region`) stands in for the system's report.
 */
export function BrowserScreen({
  screen,
  frame,
  region,
  onPointer,
  children,
  label,
}: {
  screen: NotchScreen;
  frame: NotchLayout['frame'];
  region?: { x: number; y: number; width: number; height: number };
  onPointer?: (inside: boolean) => void;
  children: React.ReactNode;
  label?: string;
}) {
  const height = Math.max(96, frame.y + frame.height + 40);
  const on = useRef(false);
  const tell = (inside: boolean) => {
    if (inside === on.current) return;
    on.current = inside;
    onPointer?.(inside);
  };
  const style: CSSProperties = { width: screen.width, height };
  return (
    <div className="relative overflow-hidden bg-[#c9c4bb]" style={style} data-preview-screen={label ?? (screen.notch ? 'notch' : 'plain')}>
      {/* The menu bar. */}
      <div className="absolute inset-x-0 top-0 flex items-center justify-between bg-[#e9e6e0]/80 px-4 text-[13px] text-[#1d1a16]" style={{ height: screen.menuBar }}>
        <span className="font-semibold">FlowShip</span>
        <span className="text-[#5b5246]">{label}</span>
      </div>
      {screen.notch && (
        <div
          aria-hidden
          className="absolute top-0 bg-black"
          style={{ left: screen.notch.x, width: screen.notch.width, height: screen.notch.height, borderBottomLeftRadius: 8, borderBottomRightRadius: 8 }}
          data-hardware-notch
        />
      )}
      <div
        className="absolute"
        style={{ left: frame.x, top: frame.y, width: frame.width, height: frame.height }}
        onPointerMove={(e) => {
          if (!region) return;
          const box = e.currentTarget.getBoundingClientRect();
          const x = e.clientX - box.left + frame.x;
          const y = e.clientY - box.top + frame.y;
          tell(x >= region.x - 4 && x <= region.x + region.width + 4 && y >= region.y - 4 && y <= region.y + region.height + 4);
        }}
        onPointerLeave={() => tell(false)}
        data-notch-window
      >
        {children}
      </div>
    </div>
  );
}

/** The preview's screen when the mock bridge has none (it always has one; kept for type safety). */
export const PREVIEW_SCREEN = SAMPLE_NOTCH_SCREEN;
export const PREVIEW_TITLE = `${FLOW} notch`;
