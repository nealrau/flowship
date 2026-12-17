/*
 * /notch-preview (browser preview only): every state of the notch surface,
 * on the owner's 14-inch MacBook Pro screen (1512 points wide, a notch 185 by
 * 32) and on the same screen without a notch, each drawn at full width so the
 * shapes can be measured against the camera housing and the screen's edges.
 * The lines in the chat are samples for the preview; the app shows only what
 * Flow really said. /notch runs the live page on the mock bridge.
 *
 * At the top, the stress check: the hover turned on and off 12 times, 120 ms
 * apart, on the real notch view in its fixed window, with a readout of what
 * moved (stable data-testid names, for the lead's browser pane). It runs only
 * when its button is pressed. Under it, the click-away check: the real
 * controller typed into, then clicked away from in each way the owner hit
 * (components/notch/click-away-check.ts), also only on its button.
 */
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type NotchScreen } from '@/bridge/areas/ghost';
import { emptyFeed, type NotchFeed } from '@/components/notch/feed';
import { layoutFor, outlineOf, outlinePath, surfaceFrame, type NotchActivity, type NotchLayout } from '@/components/notch/geometry';
import { CLOSE_DELAY_MS, HoverMachine, OPEN_DELAY_MS, displayOf } from '@/components/notch/machine';
import type { MotionReport, ShapeMotion } from '@/components/notch/motion';
import { COMPANION_OFFSET, CompanionMark } from '@/components/notch/companion';
import { NotchView } from '@/components/notch/notch-view';
import { ghostRogueWarning } from '@/routes/main/agent/execution';
import { CLICK_AWAY_STEPS, runClickAwayCheck, type ClickAwayStep } from '@/components/notch/click-away-check';
import { BrowserScreen, regionOf } from './notch';

interface Case {
  name: string;
  activity: NotchActivity;
  open: boolean;
  feed: NotchFeed;
  warning?: string | null;
  /** The card shows how a task ended. */
  result?: boolean;
}

const working: NotchFeed = {
  ...emptyFeed,
  work: { active: true, mode: 'watch', since: 0, planId: 'preview' },
  tasks: [
    { planId: 'preview', title: 'Put my screenshots in a folder', status: 'running', done: 1, total: 3, words: 'Opening the Downloads folder' },
    { planId: 'earlier', title: 'Play some Christmas music', status: 'done', done: 1, total: 1 },
  ],
  label: 'Opening the Downloads folder',
  app: { app: 'Finder', appId: 'com.apple.finder' },
  planId: 'preview',
  chat: [
    { kind: 'you', key: 'y1', text: 'Put my screenshots in a folder' },
    { kind: 'flow', key: 'f1', text: "I'll make a Screenshots folder in Downloads and move your four screenshots into it." },
    { kind: 'step', key: 's1', text: 'List files in Downloads', status: 'done' },
    { kind: 'step', key: 's2', text: 'Opening the Downloads folder', status: 'running' },
  ],
};

const ghost: NotchFeed = {
  ...emptyFeed,
  work: { active: true, mode: 'ghost', since: 0, planId: 'preview', rogue: true },
  app: { app: 'Mail', appId: 'com.apple.mail' },
  wait: { active: true, app: 'Safari', appId: 'com.apple.Safari', planId: 'preview' },
  planId: 'preview',
};

const finished: NotchFeed = {
  ...emptyFeed,
  planId: 'preview',
  tasks: [{ planId: 'preview', title: 'Put my screenshots in a folder', status: 'done', done: 3, total: 3 }],
  result: { planId: 'preview', title: 'Put my screenshots in a folder', text: 'Moved your four screenshots into Downloads, Screenshots.', ok: true, at: 0 },
};

const chat: NotchFeed = {
  ...emptyFeed,
  planId: 'done',
  chat: [
    { kind: 'you', key: 'y1', text: 'Play some Christmas music' },
    { kind: 'flow', key: 'f1', text: 'Playing a Christmas playlist in Music.' },
    { kind: 'you', key: 'y2', text: 'Which songs are up next?' },
    { kind: 'done', key: 'd1', text: "**Up next** in *Christmas Classics*:\n\n1. Last Christmas\n2. `Jingle Bell Rock`\n3. It's Beginning to Look a Lot Like Christmas", ok: true },
  ],
};

/** Flow answered a question from the web and pointed at something on screen (agent/web.rs, agent/draw.rs). */
const answered: NotchFeed = {
  ...emptyFeed,
  planId: 'web',
  drawings: 3,
  chat: [
    { kind: 'you', key: 'y1', text: "What's the weather in Paris tomorrow?" },
    { kind: 'step', key: 's1', text: 'Searching the web for \u201cweather in Paris tomorrow\u201d', status: 'done' },
    { kind: 'step', key: 's2', text: 'Reading meteo.example', status: 'done' },
    {
      kind: 'done',
      key: 'd1',
      text: 'Sunny tomorrow in Paris, 21 degrees, with a light wind in the afternoon.',
      ok: true,
      sources: [
        { title: 'Paris weather', url: 'https://www.meteo.example/paris' },
        { title: 'BBC Weather', url: 'https://www.bbc.co.uk/weather/2988507' },
      ],
    },
  ],
};

const CASES: Case[] = [
  { name: 'Idle', activity: 'idle', open: false, feed: emptyFeed },
  { name: 'Listening', activity: 'listening', open: false, feed: { ...emptyFeed, bubble: 'listening' } },
  { name: 'Listening for Flow', activity: 'listening', open: false, feed: { ...emptyFeed, bubble: 'listening', voice: 'flow' } },
  { name: 'Editing by voice', activity: 'listening', open: false, feed: { ...emptyFeed, bubble: 'command', voice: 'editing' } },
  { name: 'Speaking', activity: 'speaking', open: false, feed: { ...emptyFeed, speaking: true } },
  { name: 'Working', activity: 'working', open: false, feed: working },
  { name: 'Working, Ghost mode waits for an app', activity: 'working', open: false, feed: ghost },
  { name: 'A task just ended: the result, then quiet', activity: 'idle', open: false, feed: finished, result: true },
  { name: 'Open, idle (the chat)', activity: 'idle', open: true, feed: chat },
  { name: 'Open, working', activity: 'working', open: true, feed: working },
  { name: 'Open, Ghost and Rogue', activity: 'working', open: true, feed: ghost, warning: ghostRogueWarning('ghost', 'rogue') },
  { name: 'Open, a web answer with its sources, and drawings to clear', activity: 'idle', open: true, feed: answered },
  { name: 'Open, working with drawings on screen', activity: 'working', open: true, feed: { ...working, drawings: 2 } },
  { name: 'Open, working and speaking with drawings on screen', activity: 'working', open: true, feed: { ...working, drawings: 2, speaking: true } },
];

function level(): number {
  const t = performance.now() / 1000;
  return Math.min(1, Math.abs(Math.sin(t * 7.3) * 0.5 + Math.sin(t * 3.1) * 0.35) + 0.08);
}

/**
 * Checks a drawn notch in the page: the shape is the outline path, the
 * content is clipped to the same path, and nothing outside the path paints
 * (no element in the window has a background, border or shadow unless the
 * path clips it), sampled every half point across the window against the
 * path itself. Returns what is wrong, or nothing.
 */
export function auditNotch(win: HTMLElement): string[] {
  const problems: string[] = [];
  const path = win.querySelector<SVGPathElement>('[data-notch-path]');
  const clip = win.querySelector<HTMLElement>('[data-notch-clip]');
  const d = path?.getAttribute('d') ?? '';
  if (!path || !/^M/.test(d) || !/C/.test(d) || !/Z$/.test(d)) problems.push('the shape is not drawn by the outline path');
  if (!clip || !getComputedStyle(clip).clipPath.startsWith('path(')) problems.push('the content is not clipped to the outline path');
  const painted = (el: Element) => {
    const cs = getComputedStyle(el);
    const alpha = (c: string) => (c === 'transparent' ? 0 : Number((/rgba?\(([^)]+)\)/.exec(c)?.[1] ?? '0,0,0,0').split(',')[3] ?? 1));
    return alpha(cs.backgroundColor) > 0 || (cs.borderStyle !== 'none' && parseFloat(cs.borderTopWidth) > 0 && alpha(cs.borderTopColor) > 0) || cs.boxShadow !== 'none' || cs.backgroundImage !== 'none';
  };
  for (const el of [win, ...win.querySelectorAll('*')]) {
    if (el === path || el.closest('svg')) continue;
    if (clip && clip.contains(el) && el !== clip) continue;
    if (painted(el)) problems.push(`${el.tagName.toLowerCase()}${el.className ? `.${String((el as HTMLElement).className).split(' ')[0]}` : ''} paints outside the path`);
  }
  // Every half point of the window: outside the path, nothing of the notch is there to paint.
  if (path) {
    const shape = new Path2D(d);
    const ctx = document.createElement('canvas').getContext('2d');
    const box = win.getBoundingClientRect();
    let outsideButHit = 0;
    for (let y = 0.25; y < box.height; y += 0.5)
      for (let x = 0.25; x < box.width; x += 0.5) {
        if (ctx?.isPointInPath(shape, x, y)) continue;
        const at = document.elementFromPoint(box.left + x, box.top + y);
        if (at && win.contains(at) && at !== win) outsideButHit++;
      }
    if (outsideButHit) problems.push(`${outsideButHit} points outside the path still reach the notch`);
  }
  return problems;
}

function Audit({ target }: { target: React.RefObject<HTMLDivElement | null> }) {
  const [result, setResult] = useState<string[] | null>(null);
  useEffect(() => {
    const id = window.setTimeout(() => {
      const win = target.current?.querySelector<HTMLElement>('[data-notch-window]');
      setResult(win ? auditNotch(win) : ['no notch window']);
    }, 300);
    return () => window.clearTimeout(id);
  }, [target]);
  if (!result) return null;
  return (
    <span className={result.length ? 'ml-2 text-live' : 'ml-2 text-moss'} data-notch-audit={result.length ? 'fail' : 'pass'} title={result.join('; ')}>
      {result.length ? `Check failed: ${result.join('; ')}` : 'Check passed: drawn by the path, nothing outside it'}
    </span>
  );
}

/** The closed notch's corners, eight times larger, over the camera housing drawn in grey: for a close look. */
function Corners({ screen, layout }: { screen: NotchScreen; layout: NotchLayout }) {
  const zoom = 8;
  const n = screen.notch;
  const d = outlinePath(layout.frame.width, outlineOf(layout.shape), layout.variant);
  const left = n ? n.x - layout.frame.x : 0;
  return (
    <figure className="flex flex-col gap-1 px-4" data-preview-corners={layout.variant}>
      <figcaption className="font-pixel text-[13px] text-ink">
        {layout.variant === 'notch' ? 'Notch' : 'No notch'}: the closed shape, 8 times larger. Grey line: the camera housing ({n ? `${n.width} by ${n.height}` : 'none'}). Ears {layout.shape.ear}, lower corners {layout.shape.radius}.
      </figcaption>
      <div className="overflow-hidden bg-[#e9e6e0]" style={{ width: Math.min(1480, (layout.frame.width + 8) * zoom), height: (layout.frame.height + 4) * zoom }}>
        <svg width={(layout.frame.width + 8) * zoom} height={(layout.frame.height + 4) * zoom} viewBox={`-4 0 ${layout.frame.width + 8} ${layout.frame.height + 4}`} shapeRendering="geometricPrecision">
          <path d={d} fill="#000" />
          {n && <rect x={left} y={-8} width={n.width} height={n.height + 8} rx={8} ry={8} fill="none" stroke="#9a9a9a" strokeWidth={0.15} strokeDasharray="0.6 0.4" />}
        </svg>
      </div>
    </figure>
  );
}

function Shot({ screen, c, variant }: { screen: NotchScreen; c: Case; variant: string }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const display = displayOf(c.activity, c.open, Boolean(c.result));
  const layout = layoutFor(screen, { activity: display === 'card' ? 'working' : c.activity, open: c.open });
  const compact = layoutFor(screen, { activity: display === 'card' ? 'working' : c.activity === 'speaking' ? 'speaking' : 'listening', open: false });
  const panel = layoutFor(screen, { activity: c.activity, open: true });
  const win = surfaceFrame(screen);
  const noop = () => {};
  return (
    <figure ref={ref} className="flex flex-col gap-1" data-preview-case={`${variant}: ${c.name}`}>
      <figcaption className="px-4 font-pixel text-[13px] text-ink">
        {variant}: {c.name}
        <span className="ml-2 text-ink-muted">
          shape {layout.shape.width} by {layout.shape.height}, ears {layout.shape.ear}, corners {layout.shape.radius}, window {win.width} by {win.height} at x {win.x} (the same in every state)
        </span>
        <Audit target={ref} />
      </figcaption>
      <BrowserScreen screen={screen} frame={win} label={`${variant}: ${c.name}`}>
        <NotchView
          layout={layout}
          box={{ width: win.width, height: win.height }}
          still
          compact={compact}
          panel={panel}
          feed={c.feed}
          activity={c.activity}
          open={c.open}
          micLevel={level}
          voiceLevel={level}
          warning={c.warning}
          display={display}
          result={c.result ? c.feed.result : null}
          onSettings={noop}
          onStop={noop}
          onUseNow={noop}
          onQuiet={noop}
          onClear={noop}
          onOpenSource={noop}
          field={{ mode: c.feed.work.active ? 'note' : 'ask', draft: '', onDraft: noop, onDown: noop, onSubmit: noop, onKeyDown: noop, onBlur: noop }}
        />
      </BrowserScreen>
    </figure>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-6">
      <h2 className="px-4 font-display text-[22px] text-ink">{title}</h2>
      {children}
    </section>
  );
}

/** The stress check's toggles. */
export const STRESS_TOGGLES = 12;
export const STRESS_EVERY_MS = 120;

interface StressResult {
  state: 'ready' | 'running' | 'done';
  transitions: number;
  maxInFlight: number;
  windowMoves: number;
  longestFrameMs: number;
  /** The shape came to rest exactly on the last state asked for. */
  settled: boolean;
  reports: MotionReport[];
}

const READY: StressResult = { state: 'ready', transitions: 0, maxInFlight: 0, windowMoves: 0, longestFrameMs: 0, settled: false, reports: [] };

export function stressPasses(r: StressResult): boolean {
  return r.state === 'done' && r.maxInFlight === 1 && r.windowMoves === 0 && r.settled && r.transitions > 0;
}

/**
 * The stress check: the real notch view in its fixed window on the 14-inch
 * screen, the hover turned on and off STRESS_TOGGLES times STRESS_EVERY_MS
 * apart. Straight (the default), each toggle opens or closes the panel at
 * once, so the shape turns back mid-way every time; through the hover timers
 * (OPEN_DELAY_MS to open, CLOSE_DELAY_MS to close) it plays what the app does. The readout:
 * transitions started, the most animations in flight at once (1 is right),
 * the window's moves (0 is right, measured from its box on every frame), the
 * longest frame, and PASS when those hold and the shape rests on the last
 * state asked for.
 */
function Stress() {
  const screen = SAMPLE_NOTCH_SCREEN;
  const win = surfaceFrame(screen);
  const [open, setOpen] = useState(false);
  const [timers, setTimers] = useState(false);
  const [result, setResult] = useState<StressResult>(READY);
  const motion = useRef<ShapeMotion | null>(null);
  const reports = useRef<MotionReport[]>([]);
  const screenRef = useRef<HTMLDivElement | null>(null);
  const hover = useRef<HoverMachine | null>(null);
  if (!hover.current) hover.current = new HoverMachine(setOpen);
  useEffect(() => () => hover.current?.dispose(), []);
  const layout = layoutFor(screen, { activity: 'idle', open });
  const noop = () => {};

  const run = () => {
    if (result.state === 'running') return;
    const m = motion.current;
    const box = screenRef.current?.querySelector<HTMLElement>('[data-notch-window]');
    if (!m || !box) return;
    if (!timers) hover.current!.close();
    m.resetStats();
    reports.current = [];
    setResult({ ...READY, state: 'running' });
    const outer = screenRef.current!;
    const where = () => {
      const a = box.getBoundingClientRect();
      const b = outer.getBoundingClientRect();
      return `${a.left - b.left} ${a.top - b.top} ${a.width} ${a.height}`;
    };
    const first = where();
    let moves = 0;
    let lastPlace = first;
    let longest = 0;
    let last = performance.now();
    let sampling = true;
    const sample = (at: number) => {
      longest = Math.max(longest, at - last);
      last = at;
      const now = where();
      if (now !== lastPlace) {
        moves++;
        lastPlace = now;
      }
      if (sampling) requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
    let k = 0;
    let wantOpen = false;
    const toggle = () => {
      wantOpen = k % 2 === 0;
      if (timers) {
        if (wantOpen) hover.current!.enter();
        else hover.current!.leave();
      } else setOpen(wantOpen);
      k++;
      if (k < STRESS_TOGGLES) window.setTimeout(toggle, STRESS_EVERY_MS);
      else window.setTimeout(finish, 60);
    };
    const finish = () => {
      // Wait for the hover timers and the shape to come to rest.
      if (m.moving || (timers && hover.current!.open !== wantOpen)) {
        window.setTimeout(finish, 50);
        return;
      }
      sampling = false;
      const target = outlineOf(layoutFor(screen, { activity: 'idle', open: wantOpen }).shape);
      const at = m.current;
      const settled = (['width', 'height', 'top', 'radius', 'ear'] as const).every((key) => Math.abs(at[key] - target[key]) < 0.01);
      setResult({ state: 'done', transitions: m.started + m.redirected, maxInFlight: m.maxInFlight, windowMoves: moves, longestFrameMs: Math.round(longest * 10) / 10, settled, reports: [...reports.current] });
    };
    toggle();
  };

  const pass = stressPasses(result);
  const cell = 'flex flex-col gap-0.5 border border-rule px-2 py-1';
  return (
    <section className="flex flex-col gap-3 px-4" data-notch-stress>
      <div className="flex flex-wrap items-center gap-4 text-[14px] text-ink">
        <button type="button" className="border border-ink px-3 py-1 font-pixel text-[13px] disabled:opacity-50" onClick={run} disabled={result.state === 'running'} data-testid="notch-stress">
          Run the stress check: {STRESS_TOGGLES} hover toggles, {STRESS_EVERY_MS} ms apart
        </button>
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={timers} onChange={(e) => setTimers(e.target.checked)} disabled={result.state === 'running'} data-testid="notch-stress-timers" />
          Through the hover timers ({OPEN_DELAY_MS} ms to open, {CLOSE_DELAY_MS} ms to close), as the app does
        </label>
      </div>
      <dl className="grid grid-cols-6 gap-2 text-[13px] text-ink" data-testid="notch-stress-readout" data-state={result.state}>
        <div className={cell}>
          <dt className="text-ink-muted">Transitions started</dt>
          <dd data-testid="notch-stress-transitions">{result.transitions}</dd>
        </div>
        <div className={cell}>
          <dt className="text-ink-muted">Animations in flight, most at once (1)</dt>
          <dd data-testid="notch-stress-inflight">{result.maxInFlight}</dd>
        </div>
        <div className={cell}>
          <dt className="text-ink-muted">Window moves (0)</dt>
          <dd data-testid="notch-stress-moves">{result.windowMoves}</dd>
        </div>
        <div className={cell}>
          <dt className="text-ink-muted">Longest frame</dt>
          <dd data-testid="notch-stress-longest">{result.longestFrameMs} ms</dd>
        </div>
        <div className={cell}>
          <dt className="text-ink-muted">At rest on the last state</dt>
          <dd data-testid="notch-stress-settled">{result.state === 'done' ? (result.settled ? 'yes' : 'no') : '-'}</dd>
        </div>
        <div className={cell}>
          <dt className="text-ink-muted">Result</dt>
          <dd className={result.state !== 'done' ? '' : pass ? 'text-moss' : 'text-live'} data-testid="notch-stress-result">
            {result.state === 'done' ? (pass ? 'PASS' : 'FAIL') : result.state === 'running' ? 'Running' : 'Not run'}
          </dd>
        </div>
      </dl>
      <p className="text-[13px] text-ink-muted" data-testid="notch-stress-log">
        {result.reports.length ? result.reports.map((r) => `${r.to} in ${r.ms} ms, ${r.frames} frames, longest ${Math.round(r.longestMs)} ms${r.retargets ? `, turned ${r.retargets} times` : ''}`).join('; ') : 'Each finished movement shows here, as the app writes it to its log.'}
      </p>
      <div ref={screenRef}>
        <BrowserScreen screen={screen} frame={win} region={regionOf(layout)} label="Stress">
          <NotchView
            layout={layout}
            box={{ width: win.width, height: win.height }}
            motionRef={motion}
            onMotion={(r) => reports.current.push(r)}
            compact={layoutFor(screen, { activity: 'listening', open: false })}
            panel={layoutFor(screen, { activity: 'idle', open: true })}
            feed={chat}
            activity="idle"
            open={open}
            micLevel={level}
            voiceLevel={level}
            display={open ? 'open' : 'idle'}
            onSettings={noop}
            onStop={noop}
            onUseNow={noop}
            onQuiet={noop}
            field={{ mode: 'ask', draft: '', onDraft: noop, onDown: noop, onSubmit: noop, onKeyDown: noop, onBlur: noop }}
          />
        </BrowserScreen>
      </div>
    </section>
  );
}

/**
 * The click-away check: the real NotchController on a stand-in for the app,
 * in real time (about 4 s). Each step, then PASS when all held.
 */
function ClickAway() {
  const [state, setState] = useState<'ready' | 'running' | 'done'>('ready');
  const [steps, setSteps] = useState<ClickAwayStep[]>([]);
  const run = async () => {
    if (state === 'running') return;
    setState('running');
    setSteps([]);
    const result = await runClickAwayCheck((ms) => new Promise((r) => window.setTimeout(r, ms)));
    setSteps(result);
    setState('done');
  };
  const pass = state === 'done' && steps.length === CLICK_AWAY_STEPS.length && steps.every((s) => s.ok);
  return (
    <section className="flex flex-col gap-3 px-4" data-notch-clickaway>
      <div className="flex flex-wrap items-center gap-4 text-[14px] text-ink">
        <button type="button" className="border border-ink px-3 py-1 font-pixel text-[13px] disabled:opacity-50" onClick={() => void run()} disabled={state === 'running'} data-testid="notch-clickaway">
          Run the click away while typing check
        </button>
        <span className={state !== 'done' ? '' : pass ? 'text-moss' : 'text-live'} data-testid="notch-clickaway-result" data-state={state}>
          {state === 'done' ? (pass ? 'PASS' : 'FAIL') : state === 'running' ? 'Running' : 'Not run'}
        </span>
      </div>
      <ol className="flex flex-col gap-1 text-[13px] text-ink">
        {CLICK_AWAY_STEPS.map((step) => {
          const done = steps.find((s) => s.id === step.id);
          return (
            <li key={step.id} className="flex gap-3" data-testid={`notch-clickaway-${step.id}`} data-ok={done ? String(done.ok) : undefined}>
              <span className={`w-10 font-pixel ${done ? (done.ok ? 'text-moss' : 'text-live') : 'text-ink-muted'}`}>{done ? (done.ok ? 'yes' : 'no') : '-'}</span>
              <span>{step.label}</span>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

export function NotchPreview() {
  return (
    <main className="flex min-h-screen flex-col gap-10 bg-paper py-6" style={{ width: Math.max(SAMPLE_NOTCH_SCREEN.width, 1512) }}>
      <header className="flex flex-col gap-1 px-4">
        <h1 className="font-display text-[28px] text-ink">The notch</h1>
        <p className="text-[14px] text-ink-muted">Each state at full size on a 1512 point wide screen. The live page, on the mock bridge, is at /notch (add ?notch=plain for a screen without a notch).</p>
      </header>
      <Group title="The stress check">
        <Stress />
      </Group>
      <Group title="Click away while typing">
        <ClickAway />
      </Group>
      <Group title="Flow beside the pointer">
        <p className="px-4 text-[14px] text-ink-muted">Drawn on the overlay, which never takes a click. At rest beside the pointer, with a line in its bubble, and pointing at a place with a label. The grey arrow stands for the pointer.</p>
        <div className="relative mx-4 h-[180px] overflow-hidden bg-[#c9c4bb]" style={{ width: 1480 }} data-preview-companion>
          {[
            { x: 120, label: 'Beside the pointer', bubble: null, pointing: false },
            { x: 520, label: 'With a line', bubble: 'Found 12 creators who post about pixel art.', pointing: false },
            { x: 1000, label: 'Pointing at the Search box', bubble: 'Search box', pointing: true },
          ].map((c) => (
            <div key={c.label}>
              <span className="absolute top-3 font-pixel text-[12px] text-[#1d1a16]" style={{ left: c.x }}>
                {c.label}
              </span>
              {c.pointing ? (
                <span className="absolute border border-dashed border-[#5b5246] px-2 py-1 text-[12px] text-[#1d1a16]" style={{ left: c.x - 20, top: 70, width: 140 }}>
                  Search
                </span>
              ) : (
                <svg className="absolute" style={{ left: c.x, top: 60 }} width="14" height="20" viewBox="0 0 14 20" aria-hidden>
                  <path d="M1 1 L1 16 L5 12 L8 19 L10 18 L7 11 L12 11 Z" fill="#fff" stroke="#1d1a16" />
                </svg>
              )}
              <CompanionMark at={c.pointing ? { x: c.x + 50 - 11, y: 70 + 13 - 11 } : { x: c.x + COMPANION_OFFSET.x, y: 60 + COMPANION_OFFSET.y }} bubble={c.bubble} pointing={c.pointing} flying={false} reduced fixed={false} />
            </div>
          ))}
        </div>
      </Group>
      <Group title="The corners, up close">
        <Corners screen={SAMPLE_NOTCH_SCREEN} layout={layoutFor(SAMPLE_NOTCH_SCREEN, { activity: 'idle', open: false })} />
        <Corners screen={SAMPLE_NOTCH_SCREEN} layout={layoutFor(SAMPLE_NOTCH_SCREEN, { activity: 'listening', open: false })} />
        <Corners screen={SAMPLE_PLAIN_SCREEN} layout={layoutFor(SAMPLE_PLAIN_SCREEN, { activity: 'listening', open: false })} />
      </Group>
      <Group title="On a Mac with a notch">
        {CASES.map((c) => (
          <Shot key={c.name} screen={SAMPLE_NOTCH_SCREEN} c={c} variant="Notch" />
        ))}
      </Group>
      <Group title="On a display without a notch">
        {CASES.map((c) => (
          <Shot key={c.name} screen={SAMPLE_PLAIN_SCREEN} c={c} variant="No notch" />
        ))}
      </Group>
    </main>
  );
}
