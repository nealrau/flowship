/*
 * #/notch: the notch surface's page (src-tauri notch.rs makes its window).
 *
 * Everything it shows comes from the app's events (components/notch/feed.ts);
 * what state it is in, from components/notch/machine.ts; its sizes, from the
 * screen's own measurements (components/notch/geometry.ts). It tells the app
 * the frame it is about to draw (grow: the window first, then the shape;
 * shrink: the shape first, then the window), so the window takes clicks only
 * where the shape is.
 *
 * It never takes the keyboard by itself: only a click into its chat field
 * does (components/notch/controller.ts).
 *
 * In a plain browser (pnpm dev) the same page runs on the mock bridge inside
 * a drawn screen top, and the pointer over the window stands in for the
 * system's report. /notch-preview lays out every state side by side.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { bridge, isNative } from '@/bridge';
import { SAMPLE_NOTCH_SCREEN, type NotchDemo, type NotchScreen, type NotchSurface } from '@/bridge/areas/ghost';
import { useReducedMotion } from '@ui/components/hooks';
import { NotchController, type WorkNow } from '@/components/notch/controller';
import { companionOf, emptyFeed, ownWork, reduce, signalsOf, type FeedEvent, type NotchFeed } from '@/components/notch/feed';
import { GROW_MS, SHRINK_MS, holds, layoutFor, unionFrame, type NotchActivity, type NotchLayout } from '@/components/notch/geometry';
import { RESULT_MS, SETTLE_MS, activityOf, displayOf, resultShows } from '@/components/notch/machine';
import { NotchView, type NotchMotion } from '@/components/notch/notch-view';
import { WARNING_MS } from '@/components/ghost-indicator';
import { listenFadeTest, useFadeTest } from '@/components/fade-test';
import { ghostRogueWarning } from '@/routes/main/agent/execution';
import { createStore, useStore } from '@/routes/main/agent/store';
import { FLOW } from '@/routes/main/agent/flow';

/* ------------------------------------------------------------ the feed */

const feedStore = createStore<NotchFeed>(emptyFeed);
const dispatch = (event: FeedEvent) => feedStore.set((feed) => reduce(feed, { ...event, at: event.at ?? Date.now() }));

/** Levels change about 30 times a second: kept outside React, read by the meters as they draw. */
const levels = { mic: 0, voice: 0, voiceAt: 0, word: 0 };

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
  bridge.on('bubble', (s) => dispatch({ type: 'bubble', state: s.state }));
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

interface Morph {
  /** The window's frame now. */
  frame: NotchLayout['frame'];
  /** What the shape shows. */
  shown: NotchLayout;
  motion: NotchMotion;
}

/** After the next paint: two animation frames, or 50 ms where frames are held back (a page out of sight). */
function nextPaint(): Promise<void> {
  return new Promise((done) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      done();
    };
    requestAnimationFrame(() => requestAnimationFrame(finish));
    window.setTimeout(finish, 50);
  });
}

/**
 * Turns one layout into the next. Growing: the window takes the larger frame
 * first (the old shape stays where it was, centred), then the shape springs
 * out. Shrinking: the shape springs in, then the window follows.
 */
function useMorph(screen: NotchScreen, target: NotchLayout, place: (frame: NotchLayout['frame']) => Promise<void>): Morph {
  const [morph, setMorph] = useState<Morph>({ frame: target.frame, shown: target, motion: 'none' });
  const current = useRef(morph);
  current.current = morph;
  const latest = useRef(target);
  latest.current = target;
  const key = JSON.stringify([target.frame, target.shape, target.variant, target.activity, target.open]);
  const first = useRef(true);
  useEffect(() => {
    let live = true;
    const next = latest.current;
    const placed = (frame: NotchLayout['frame']) => place(frame).catch(() => undefined);
    void (async () => {
      const now = current.current;
      if (first.current || next.shape.top !== now.shown.shape.top) {
        // The first frame, or the shape moved to another row (the demo's box): no spring.
        first.current = false;
        await placed(next.frame);
        if (live) setMorph({ frame: next.frame, shown: next, motion: 'none' });
        return;
      }
      const grows = next.shape.width > now.shown.shape.width || next.shape.height > now.shown.shape.height;
      if (!holds(now.frame, next.frame)) {
        const union = unionFrame(screen, now.frame, next.frame);
        await placed(union);
        if (!live) return;
        setMorph((m) => ({ ...m, frame: union, motion: 'none' }));
        // Two frames: the larger window is painted with the old shape before the spring starts.
        await nextPaint();
        if (!live) return;
        setMorph({ frame: union, shown: next, motion: 'grow' });
      } else {
        setMorph((m) => ({ ...m, shown: next, motion: grows ? 'grow' : 'shrink' }));
      }
      await new Promise((done) => window.setTimeout(done, (grows ? GROW_MS : SHRINK_MS) + 40));
      if (!live) return;
      const after = current.current.frame;
      if (after.x === next.frame.x && after.width === next.frame.width && after.height === next.frame.height) {
        setMorph((m) => ({ ...m, motion: 'none' }));
        return;
      }
      // The spring is done: the window shrinks to the shape, so nothing around it takes clicks.
      await placed(next.frame);
      if (live) setMorph({ frame: next.frame, shown: next, motion: 'none' });
    })();
    return () => {
      live = false;
    };
  }, [key, place, screen]);
  return morph;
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
  // A quick hand-over (you stop talking, Flow answers) keeps the shape instead of collapsing between the two.
  const activity: NotchActivity = useSettled(activityOf(signalsOf(feed)));
  const result = resultShows(feed.result, now) && activity !== 'working' ? feed.result : null;

  const [open, setOpen] = useState(false);
  const controller = useMemo(
    () =>
      new NotchController(
        {
          typing: (on) => bridge.ghost.notchTyping(on),
          noteBegin: () => bridge.agent.noteBegin(),
          noteEnd: () => bridge.agent.noteEnd(),
          ask: (text) => bridge.ghost.notchAsk(text),
          note: (planId, text) => bridge.agent.taskNote(planId, text),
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
  // Another app, another Space, the screen asleep or locked: the panel closes, the field too.
  useEffect(
    () =>
      bridge.on('notch-dismiss', () => {
        inputRef.current?.blur();
        controller.dismiss();
      }),
    [controller],
  );

  // The Ghost and Rogue warning holds the panel open for its first moments, so it is read.
  const warning = useStartWarning(feed);
  const pinned = demo?.state === 'open' || Boolean(warning);
  useEffect(() => controller.hover.setPinned(pinned), [controller, pinned]);

  const bubble = demo?.bubble ?? false;
  const screen = surface.screen;
  const display = displayOf(activity, open, result !== null);
  // The card is the working shape; a result shows on it too.
  const shapeActivity: NotchActivity = display === 'card' ? 'working' : display === 'idle' ? 'idle' : activity;
  const target = layoutFor(screen, { activity: shapeActivity, open: display === 'open', bubble });
  const compact = layoutFor(screen, { activity: display === 'card' ? 'working' : activity === 'speaking' ? 'speaking' : 'listening', open: false, bubble });
  const panel = layoutFor(screen, { activity, open: true, bubble });
  // The pointer companion shows the same state (src-tauri companion.rs), so the two never disagree.
  const companion = companionOf(activity, feed, result);
  useEffect(() => {
    void bridge.ghost.companionState(companion.shown, companion.line).catch(() => undefined);
  }, [companion.shown, companion.line]);
  // Every change of what the notch shows goes to the log once, with its time (src-tauri notch.rs notch_trace).
  const trace = `${display}${display === 'wings' ? ` (${activity})` : ''}${result ? ' (result)' : ''}`;
  useEffect(() => {
    void bridge.ghost.notchTrace(trace).catch(() => undefined);
  }, [trace]);
  const place = useCallback((frame: NotchLayout['frame']) => bridge.ghost.notchPlace(frame), []);
  const morph = useMorph(screen, target, place);
  // Where the pointer counts as on the notch: the visible shape, not the transparent rest of the window.
  const region = { x: target.frame.x + target.shape.ear, y: target.shape.top, width: target.shape.width, height: target.shape.height };
  const regionKey = `${region.x} ${region.y} ${region.width} ${region.height}`;
  useEffect(() => {
    void bridge.ghost.notchRegion(region).catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [regionKey]);

  const [draft, setDraft] = useState('');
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
      setDraft('');
      inputRef.current?.blur();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const view = (
    <NotchView
      layout={morph.shown}
      box={{ width: morph.frame.width, height: morph.frame.height }}
      motion={morph.motion}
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
      onSettings={() => void bridge.ghost.notchSettings().catch(() => undefined)}
      reduced={reduced}
      onStop={() => {
        if (feed.speaking) void bridge.voice.stop().catch(() => undefined);
        if (feed.client) void bridge.mcp.stop().catch(() => undefined);
        else if (work.planId) void bridge.agent.stop(work.planId).catch(() => undefined);
      }}
      onUseNow={() => void bridge.ghost.useAppNow(feed.wait.planId ?? '').catch(() => undefined)}
      onQuiet={() => void bridge.voice.stop().catch(() => undefined)}
      field={{
        mode,
        draft,
        onDraft: setDraft,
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
            inputRef.current?.blur();
            void controller.fieldDone();
          }
        },
        onBlur: () => {
          // A click elsewhere: the panel lost the keyboard. A send blurs too, after its own hand-back.
          if (!busy) void controller.fieldDone();
        },
      }}
    />
  );

  if (isNative) return <div className="fixed inset-0 overflow-hidden">{view}</div>;
  return <BrowserScreen screen={screen} frame={morph.frame} onPointer={(inside) => controller.pointer(inside)}>{view}</BrowserScreen>;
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
 * window stands in for the system's report.
 */
export function BrowserScreen({ screen, frame, onPointer, children, label }: { screen: NotchScreen; frame: NotchLayout['frame']; onPointer?: (inside: boolean) => void; children: React.ReactNode; label?: string }) {
  const height = Math.max(96, frame.y + frame.height + 40);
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
      <div className="absolute" style={{ left: frame.x, top: frame.y, width: frame.width, height: frame.height }} onPointerEnter={() => onPointer?.(true)} onPointerLeave={() => onPointer?.(false)} data-notch-window>
        {children}
      </div>
    </div>
  );
}

/** The preview's screen when the mock bridge has none (it always has one; kept for type safety). */
export const PREVIEW_SCREEN = SAMPLE_NOTCH_SCREEN;
export const PREVIEW_TITLE = `${FLOW} notch`;
