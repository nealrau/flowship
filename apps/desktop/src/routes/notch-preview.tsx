/*
 * /notch-preview (browser preview only): every state of the notch surface,
 * on the owner's 14-inch MacBook Pro screen (1512 points wide, a notch 185 by
 * 32) and on the same screen without a notch, each drawn at full width so the
 * shapes can be measured against the camera housing and the screen's edges.
 * The lines in the chat are samples for the preview; the app shows only what
 * Flow really said. /notch runs the live page on the mock bridge.
 */
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type NotchScreen } from '@/bridge/areas/ghost';
import { emptyFeed, type NotchFeed } from '@/components/notch/feed';
import { layoutFor, outlineOf, outlinePath, type NotchActivity, type NotchLayout } from '@/components/notch/geometry';
import { displayOf } from '@/components/notch/machine';
import { COMPANION_OFFSET, CompanionMark } from '@/components/notch/companion';
import { NotchView } from '@/components/notch/notch-view';
import { ghostRogueWarning } from '@/routes/main/agent/execution';
import { BrowserScreen } from './notch';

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
    { kind: 'done', key: 'd1', text: 'Done.', ok: true },
  ],
};

const CASES: Case[] = [
  { name: 'Idle', activity: 'idle', open: false, feed: emptyFeed },
  { name: 'Listening', activity: 'listening', open: false, feed: { ...emptyFeed, bubble: 'listening' } },
  { name: 'Speaking', activity: 'speaking', open: false, feed: { ...emptyFeed, speaking: true } },
  { name: 'Working', activity: 'working', open: false, feed: working },
  { name: 'Working, Ghost mode waits for an app', activity: 'working', open: false, feed: ghost },
  { name: 'A task just ended: the result, then quiet', activity: 'idle', open: false, feed: finished, result: true },
  { name: 'Open, idle (the chat)', activity: 'idle', open: true, feed: chat },
  { name: 'Open, working', activity: 'working', open: true, feed: working },
  { name: 'Open, Ghost and Rogue', activity: 'working', open: true, feed: ghost, warning: ghostRogueWarning('ghost', 'rogue') },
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
  const noop = () => {};
  return (
    <figure ref={ref} className="flex flex-col gap-1" data-preview-case={`${variant}: ${c.name}`}>
      <figcaption className="px-4 font-pixel text-[13px] text-ink">
        {variant}: {c.name}
        <span className="ml-2 text-ink-muted">
          shape {layout.shape.width} by {layout.shape.height}, ears {layout.shape.ear}, corners {layout.shape.radius}, window {layout.frame.width} by {layout.frame.height} at x {layout.frame.x}
        </span>
        <Audit target={ref} />
      </figcaption>
      <BrowserScreen screen={screen} frame={layout.frame} label={`${variant}: ${c.name}`}>
        <NotchView
          layout={layout}
          box={{ width: layout.frame.width, height: layout.frame.height }}
          motion="none"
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

export function NotchPreview() {
  return (
    <main className="flex min-h-screen flex-col gap-10 bg-paper py-6" style={{ width: Math.max(SAMPLE_NOTCH_SCREEN.width, 1512) }}>
      <header className="flex flex-col gap-1 px-4">
        <h1 className="font-display text-[28px] text-ink">The notch</h1>
        <p className="text-[14px] text-ink-muted">Each state at full size on a 1512 point wide screen. The live page, on the mock bridge, is at /notch (add ?notch=plain for a screen without a notch).</p>
      </header>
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
