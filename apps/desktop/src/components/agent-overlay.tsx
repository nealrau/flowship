/*
 * AgentOverlay: what Flow shows while it works on the Mac (decisions D66, D67;
 * color.md, Watch mode addendum; motion.md for the stepped clock).
 *
 * Watch mode: a ring in `mark` yellow frames the whole viewport (a solid band
 * that breathes between 2 and 4 px in 600 ms steps, a two-band dithered inner
 * edge, stepped inner corners); a framed banner at top centre says what Flow
 * is doing and offers Stop (Esc stops too); Flow's pixel cursor glides to each
 * position in whole-pixel 50 ms frames with a tag beside it, plays click and
 * think, and the target gets a stepped dotted outline. Ninja mode: only the
 * cursor and a smaller tag; no ring, no banner, no outline.
 *
 * Nothing takes clicks except Stop (pointer-events none everywhere else).
 * Reduced motion: the ring is still, the cursor jumps, the outline does not march.
 *
 * Native: a full-screen click-through window loads #/overlay, which renders
 * this on a transparent page. Browser preview: the Agent screen renders it over
 * the page while a plan runs, passing the plan and its Stop.
 */
import { useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { bridge } from '@/bridge';
import type { AgentVisual, SpeechState } from '@/bridge/types';
import { currentRoute } from '@/lib/router';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { useReducedMotion, useStepClock } from '@ui/components/hooks';
import { FrameLayer, PixelSpinner } from '@ui/components/pixel';
import { FlowCursor, flowCursorHotspot, type FlowCursorState } from '@ui/icons/FlowCursor';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from '@/routes/main/agent/flow';
import { splitAtRange, stopSpeaking, useSpeech } from '@/routes/main/agent/speech';

type CursorAction = NonNullable<AgentVisual['cursor']>['action'];

/* ------------------------------------------------------------- the feed */

// Kept outside React, so a screen that mounts mid-run (or the overlay window
// after a reload) starts from the latest picture instead of a blank one.
interface Feed {
  visual: AgentVisual;
  /** Bumped on every event, so repeated identical events still replay a click. */
  seq: number;
  /** The plan the events belong to, for Esc and Stop when no caller says. */
  planId: string | null;
}

let feed: Feed = { visual: { active: false, mode: 'watch' }, seq: 0, planId: null };
const listeners = new Set<() => void>();
const publish = (next: Partial<Feed>) => {
  feed = { ...feed, ...next };
  listeners.forEach((listener) => listener());
};
// A click is shown for a moment even when the next event (the next step, or
// the end of the run) arrives in the same instant: whatever follows a click
// waits until the click has played. A Stop hides the overlay at once anyway,
// from the overlay's own state.
const CLICK_HOLD_MS = 350;
let holdUntil = 0;
let held: AgentVisual | null = null;
let holdTimer = 0;

function show(visual: AgentVisual) {
  publish({ visual, seq: feed.seq + 1 });
  holdUntil = visual.active && visual.cursor?.action === 'click' ? Date.now() + CLICK_HOLD_MS : 0;
}

function receive(visual: AgentVisual) {
  const wait = holdUntil - Date.now();
  if (wait <= 0) {
    window.clearTimeout(holdTimer);
    holdTimer = 0;
    held = null;
    show(visual);
    return;
  }
  held = visual;
  if (!holdTimer)
    holdTimer = window.setTimeout(() => {
      holdTimer = 0;
      const next = held;
      held = null;
      if (next) show(next);
    }, wait);
}

const unlisten = [
  bridge.on('agent-visual', receive),
  // Flow's own plans only: another agent's "mcp-" questions are stopped through bridge.mcp.
  bridge.on('agent-plan', (plan) => {
    if (!plan.id.startsWith('mcp-')) publish({ planId: plan.id });
  }),
];
import.meta.hot?.dispose(() => {
  unlisten.forEach((off) => off());
  window.clearTimeout(holdTimer);
});

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const useFeed = () => useSyncExternalStore(subscribe, () => feed, () => feed);

/* ---------------------------------------------------------- the cursor */

/**
 * Flow's pixel mouse (FlowCursor, packages/ui). Think twinkles at 6 fps; a click
 * plays its two frames once (100 ms each) and then rests on point. Ninja mode
 * stays calm: no click ripple. Reduced motion: one still frame per state.
 */
function CursorSprite({ action, seq, scale, calm, reduced }: { action: CursorAction; seq: number; scale: number; calm: boolean; reduced: boolean }) {
  const twinkle = useStepClock(6, action === 'think' && !reduced);
  const [clickFrame, setClickFrame] = useState<number | null>(null);
  useEffect(() => {
    if (action !== 'click' || calm) {
      setClickFrame(null);
      return;
    }
    if (reduced) {
      setClickFrame(1);
      return;
    }
    setClickFrame(0);
    const second = window.setTimeout(() => setClickFrame(1), 100);
    const done = window.setTimeout(() => setClickFrame(null), 250);
    return () => {
      window.clearTimeout(second);
      window.clearTimeout(done);
    };
  }, [action, seq, calm, reduced]);
  const state: FlowCursorState = action === 'click' ? (clickFrame === null ? 'point' : 'click') : action;
  const frame = action === 'think' ? twinkle : (clickFrame ?? 0);
  return <FlowCursor state={state} frame={frame} scale={scale} />;
}

/** Walks to each new goal in whole pixels, one 50 ms frame at a time, easing out in steps. Jumps under reduced motion. */
function useStepGlide(goal: { x: number; y: number } | null, animate: boolean) {
  const [pos, setPos] = useState(goal);
  const at = useRef(goal);
  const gx = goal?.x;
  const gy = goal?.y;
  useEffect(() => {
    if (gx === undefined || gy === undefined) {
      // Hidden: the next run starts where its first step is, not where the last one ended.
      at.current = null;
      setPos(null);
      return;
    }
    const target = { x: Math.round(gx), y: Math.round(gy) };
    const from = at.current;
    const dx = from ? target.x - from.x : 0;
    const dy = from ? target.y - from.y : 0;
    if (!from || !animate || Math.hypot(dx, dy) < 2) {
      at.current = target;
      setPos(target);
      return;
    }
    // Longer trips take more frames: 3 to 8 frames (150 to 400 ms).
    const frames = Math.max(3, Math.min(8, Math.ceil(Math.hypot(dx, dy) / 90)));
    let k = 0;
    const id = window.setInterval(() => {
      k += 1;
      const t = k / frames;
      const eased = 1 - (1 - t) ** 3;
      const next = k >= frames ? target : { x: Math.round(from.x + dx * eased), y: Math.round(from.y + dy * eased) };
      at.current = next;
      setPos(next);
      if (k >= frames) window.clearInterval(id);
    }, 50);
    return () => window.clearInterval(id);
  }, [gx, gy, animate]);
  return pos;
}

/* ---------------------------------------------------------- the ring */

const BREATH = [2, 3, 4, 3];

function edges(inset: number, thick: number, w: number, h: number) {
  const span = w - inset * 2;
  const tall = h - inset * 2 - thick * 2;
  if (span <= 0 || tall <= 0) return null;
  return (
    <>
      <rect x={inset} y={inset} width={span} height={thick} />
      <rect x={inset} y={h - inset - thick} width={span} height={thick} />
      <rect x={inset} y={inset + thick} width={thick} height={tall} />
      <rect x={w - inset - thick} y={inset + thick} width={thick} height={tall} />
    </>
  );
}

/** A 3-step stair of 2 px steps inside each corner, so the ring's inner edge turns in steps. */
function corners(s: number, w: number, h: number) {
  const steps = [6, 4, 2];
  const out: { x: number; y: number; width: number }[] = [];
  steps.forEach((len, i) => {
    out.push({ x: s, y: s + i * 2, width: len });
    out.push({ x: w - s - len, y: s + i * 2, width: len });
    out.push({ x: s, y: h - s - 2 - i * 2, width: len });
    out.push({ x: w - s - len, y: h - s - 2 - i * 2, width: len });
  });
  return out.map((r) => <rect key={`${r.x}-${r.y}`} x={r.x} y={r.y} width={r.width} height={2} />);
}

function Ring({ w, h, reduced }: { w: number; h: number; reduced: boolean }) {
  const frame = useStepClock(1000 / 600, !reduced);
  const s = reduced ? 4 : (BREATH[frame % BREATH.length] ?? 4);
  const id = useId();
  const half = `${id}half`;
  const quarter = `${id}quarter`;
  return (
    <svg aria-hidden width={w} height={h} viewBox={`0 0 ${w} ${h}`} shapeRendering="crispEdges" className="pointer-events-none fixed inset-0 block">
      <defs>
        <pattern id={half} width={2} height={2} patternUnits="userSpaceOnUse">
          <rect width={1} height={1} className="fill-mark" />
          <rect x={1} y={1} width={1} height={1} className="fill-mark" />
        </pattern>
        <pattern id={quarter} width={2} height={2} patternUnits="userSpaceOnUse">
          <rect width={1} height={1} className="fill-mark" />
        </pattern>
      </defs>
      <g fill={`url(#${half})`}>{edges(s + 1, 2, w, h)}</g>
      <g fill={`url(#${quarter})`}>{edges(s + 3, 2, w, h)}</g>
      <g className="fill-mark">
        {edges(0, s, w, h)}
        {corners(s, w, h)}
      </g>
      {/* A 1 px ink line on the band's inner edge, so yellow still reads on light paper and white windows. */}
      <g className="fill-ink">{edges(s, 1, w, h)}</g>
    </svg>
  );
}

/* ------------------------------------------------------ target outline */

function TargetOutline({ target, reduced }: { target: NonNullable<AgentVisual['target']>; reduced: boolean }) {
  const pad = 4;
  const x = Math.round(target.x - pad);
  const y = Math.round(target.y - pad);
  const w = Math.max(8, Math.round(target.width + pad * 2));
  const h = Math.max(8, Math.round(target.height + pad * 2));
  // Marching dots for three cycles (2.4 s), then still: an attention cue, not a loop.
  const [step, setStep] = useState(0);
  useEffect(() => {
    setStep(0);
    if (reduced) return;
    let k = 0;
    const id = window.setInterval(() => {
      k += 1;
      setStep(k);
      if (k >= 12) window.clearInterval(id);
    }, 200);
    return () => window.clearInterval(id);
  }, [x, y, w, h, reduced]);
  // Four sides that stop short of the corners, so the corners are stepped.
  const d = `M2 1H${w - 2}M${w - 1} 2V${h - 2}M${w - 2} ${h - 1}H2M1 ${h - 2}V2`;
  return (
    <svg aria-hidden width={w} height={h} viewBox={`0 0 ${w} ${h}`} shapeRendering="crispEdges" className="pointer-events-none fixed block" style={{ left: x, top: y }}>
      <path d={d} fill="none" strokeWidth={2} strokeDasharray="2 2" strokeDashoffset={(step % 2) * 2} style={{ stroke: 'var(--ink)' }} />
      <path d={d} fill="none" strokeWidth={2} strokeDasharray="2 2" strokeDashoffset={(step % 2) * 2 + 2} style={{ stroke: 'var(--paper)' }} />
    </svg>
  );
}

/* --------------------------------------------------------- the caption */

/** Splits spoken text into pages of whole words that fit two caption lines. */
function pagesOf(text: string, max = 84): [number, number][] {
  const pages: [number, number][] = [];
  let start = -1;
  let end = 0;
  for (const m of text.matchAll(/\S+/g)) {
    const ws = m.index ?? 0;
    const we = ws + m[0].length;
    if (start < 0) start = ws;
    else if (we - start > max) {
      pages.push([start, end]);
      start = ws;
    }
    end = we;
  }
  if (start >= 0) pages.push([start, end]);
  return pages;
}

/**
 * Flow's reply beside its cursor: the page of words being spoken, at most two
 * lines, the current word on a mark highlight. Pages turn as the voice moves
 * on; nothing slides. Gone a moment after the reply finishes.
 */
function Caption({ speech, style, watch }: { speech: SpeechState; style: CSSProperties; watch: boolean }) {
  const pages = pagesOf(speech.text);
  const range = speech.range;
  const index = range ? Math.max(0, pages.findIndex(([a, b]) => range[0] >= a && range[0] < b)) : speech.state === 'speaking' ? 0 : pages.length - 1;
  const [a, b] = pages[index] ?? [0, speech.text.length];
  const text = speech.text.slice(a, b);
  const local: [number, number] | undefined = range && range[0] >= a && range[1] <= b ? [range[0] - a, range[1] - a] : undefined;
  const parts = splitAtRange(text, local);
  return (
    <div aria-hidden className="fixed" style={style}>
      <div className={cn('relative isolate px-2 py-1 text-[13px] leading-5 text-ink', watch ? 'w-[280px]' : 'w-[220px]')}>
        <FrameLayer shadow={watch} className="[--frame-fill:var(--paper)]" />
        <p className="line-clamp-2">
          {parts ? (
            <>
              {parts[0]}
              <span className="bg-mark text-on-mark">{parts[1]}</span>
              {parts[2]}
            </>
          ) : (
            text
          )}
        </p>
      </div>
    </div>
  );
}

/* --------------------------------------------------------- the overlay */

function useViewport() {
  const [size, setSize] = useState(() => ({ w: window.innerWidth, h: window.innerHeight }));
  useEffect(() => {
    const read = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', read);
    return () => window.removeEventListener('resize', read);
  }, []);
  return size;
}

export interface AgentOverlayProps {
  /** The running plan, when the caller knows it. Otherwise the last plan seen on the bridge. */
  planId?: string | null;
  /** Stop handler, when the caller keeps its own run state. Otherwise bridge.agent.stop(planId). */
  onStop?: () => void;
  /** The caller's own word on whether a run is in progress; the overlay hides when false. */
  when?: boolean;
}

export function AgentOverlay({ planId, onStop, when = true }: AgentOverlayProps = {}) {
  const { visual, seq, planId: lastPlanId } = useFeed();
  const reduced = useReducedMotion();
  const { w, h } = useViewport();
  // Stop hides the overlay at once; the next event shows it again.
  const [stoppedAt, setStoppedAt] = useState<number | null>(null);
  // Another agent driving Flow (D72) stays out of sight for the rest of its run once
  // stopped, not just for one step: its events are kept off screen until it has
  // been quiet for a few seconds (the stop itself also arrives as an event).
  const client = visual.client?.trim() || null;
  const [stoppedClient, setStoppedClient] = useState<string | null>(null);
  useEffect(() => {
    if (!stoppedClient) return;
    const id = window.setTimeout(() => setStoppedClient(null), 3000);
    return () => window.clearTimeout(id);
  }, [stoppedClient, seq]);
  // `when` is the Agent screen's word on its own plan; another agent's run shows regardless.
  const shown = (client ? true : when) && visual.active && stoppedAt !== seq && !(client && client === stoppedClient);
  const watch = visual.mode === 'watch';
  const scale = watch ? 2 : 1;

  // As its own page (the native overlay window), the page itself must be see-through.
  useEffect(() => {
    if (!currentRoute().startsWith('/overlay')) return;
    const html = document.documentElement;
    const body = document.body;
    const before = [html.style.background, body.style.background] as const;
    html.style.background = 'transparent';
    body.style.background = 'transparent';
    return () => {
      html.style.background = before[0];
      body.style.background = before[1];
    };
  }, []);

  const target = planId ?? lastPlanId;
  const stopRef = useRef<() => void>(() => {});
  stopRef.current = () => {
    setStoppedAt(seq);
    stopSpeaking();
    if (client) {
      // Esc or Stop while another agent drives stops every agent using Flow right now.
      setStoppedClient(client);
      void bridge.mcp.stop();
    } else if (onStop) onStop();
    else if (target) void bridge.agent.stop(target);
  };

  // Esc stops Flow, only while Watch mode is on screen. Captured first, so nothing else eats it.
  useEffect(() => {
    if (!shown || !watch) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.repeat) return;
      // A dialog on top (a question waiting for your answer) gets its own Esc first.
      if (document.querySelector('[aria-modal="true"]')) return;
      event.preventDefault();
      event.stopPropagation();
      stopRef.current();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [shown, watch]);

  const cursor = shown ? visual.cursor : undefined;
  const pos = useStepGlide(cursor ? { x: cursor.x, y: cursor.y } : null, !reduced);
  const arrived = Boolean(cursor && pos && pos.x === Math.round(cursor.x) && pos.y === Math.round(cursor.y));

  // The tag sits beside the cursor and flips to the left near the right edge.
  const tagRef = useRef<HTMLDivElement | null>(null);
  const [tagWidth, setTagWidth] = useState(0);
  // A client's label arrives as "Claude Code is using Flow: Pressing Export"; the tag shows what it is doing.
  const rawLabel = visual.label?.trim();
  const prefix = client ? `${client} is using ${FLOW}:` : null;
  const label = prefix && rawLabel?.toLowerCase().startsWith(prefix.toLowerCase()) ? rawLabel.slice(prefix.length).trim() || undefined : rawLabel;
  useLayoutEffect(() => {
    setTagWidth(tagRef.current ? Math.ceil(tagRef.current.getBoundingClientRect().width) : 0);
  }, [label, watch, shown, cursor?.action]);

  // The caption follows the plan's spoken reply. It sits by the cursor, or where
  // the cursor last was (the outcome is spoken after the run ends), and stays a
  // moment after the reply finishes. A Stop takes it away at once.
  const speech = useSpeech();
  const lastPos = useRef<{ x: number; y: number } | null>(null);
  const lastFor = useRef<string | null>(null);
  // A new plan has no cursor yet: its first reply is not captioned where the last run ended.
  if (lastFor.current !== (target ?? null)) {
    lastFor.current = target ?? null;
    lastPos.current = null;
  }
  if (pos) lastPos.current = pos;
  const ours = Boolean(speech && target && speech.id === target);
  const captionAt = pos ?? lastPos.current;
  const speakingHere = Boolean(speech && ours && captionAt && speech.state === 'speaking');
  // Only a caption that was on screen while Flow spoke stays for a moment after:
  // a reply that finished before the cursor appeared is not brought back.
  const seenSpeaking = useRef<SpeechState | null>(null);
  if (speakingHere) seenSpeaking.current = speech;
  const [lingering, setLingering] = useState(false);
  useEffect(() => {
    const seen = seenSpeaking.current;
    if (!speech || speech.state !== 'done' || !seen || seen.id !== speech.id || seen.text !== speech.text) {
      setLingering(false);
      return;
    }
    setLingering(true);
    const id = window.setTimeout(() => setLingering(false), 1200);
    return () => window.clearTimeout(id);
  }, [speech]);
  const captioned = Boolean(speech && ours && captionAt && (speech.state === 'speaking' || lingering));

  if (!shown && !captioned) return null;

  const action: CursorAction = cursor?.action ?? 'move';
  const thinking = action === 'think';
  const hotspot = flowCursorHotspot(scale);
  let tagStyle: CSSProperties | undefined;
  if (pos) {
    // Beside the star at the arrow's tail (16 grid px right of the tip), flipped left near the edge.
    const right = pos.x + 16 * scale + 4;
    const flip = right + tagWidth > w - 12;
    tagStyle = { left: flip ? Math.max(8, pos.x - tagWidth - 6) : right, top: pos.y + 8 * scale };
  }
  let captionStyle: CSSProperties | undefined;
  if (captioned && captionAt) {
    // Under the tag, kept on screen.
    const width = watch ? 280 : 220;
    const left = Math.max(8, Math.min(captionAt.x + 16 * scale + 4, w - width - 12));
    const top = Math.min(captionAt.y + 8 * scale + (watch ? 36 : 28), h - 72);
    captionStyle = { left, top };
  }

  const overlay = (
    <div className="pointer-events-none fixed inset-0 z-[1200]" data-agent-overlay={shown ? visual.mode : 'caption'}>
      {shown && watch && <Ring w={w} h={h} reduced={reduced} />}
      {shown && watch && visual.target && <TargetOutline target={visual.target} reduced={reduced} />}
      {captioned && speech && captionStyle && <Caption speech={speech} style={captionStyle} watch={watch} />}

      {shown && pos && (
        <>
          <div aria-hidden className="fixed" style={{ left: pos.x - hotspot.x, top: pos.y - hotspot.y }}>
            <CursorSprite action={action === 'click' && !arrived ? 'move' : action} seq={seq} scale={scale} calm={!watch} reduced={reduced} />
          </div>
          {(label || thinking) && (
            <div ref={tagRef} aria-hidden className="fixed" style={tagStyle}>
              <div
                className={cn(
                  'relative isolate flex items-center gap-1.5 text-ink',
                  watch ? 'max-w-[260px] px-2 py-1 text-[13px] leading-5' : 'max-w-[180px] px-1.5 py-0.5 text-[13px] leading-4',
                )}
              >
                <FrameLayer shadow={watch} className={watch ? undefined : '[--frame-color:var(--ink-muted)]'} />
                {thinking ? <PixelSpinner className="shrink-0" /> : <PixelIcon name="agent" className="shrink-0 text-moss" />}
                <span className="min-w-0 truncate">{label ?? 'Thinking'}</span>
              </div>
            </div>
          )}
        </>
      )}

      {shown && watch && (
        <div className="fixed inset-x-0 top-0 flex justify-center px-4 pt-[14px]">
          <div className="relative isolate flex max-w-[min(640px,100%)] items-center gap-3 py-1.5 pr-1.5 pl-3">
            <FrameLayer lg shadow />
            <PixelIcon name="agent" className="shrink-0 text-moss" />
            {/* A long step name gives way; the way out never does. */}
            <p className="flex min-w-0 gap-1 text-[14px] leading-5 text-ink" role={currentRoute().startsWith('/overlay') ? 'status' : undefined}>
              <span className="min-w-0 truncate">
                {client
                  ? label
                    ? `${client} is using ${FLOW}: ${label}.`
                    : `${client} is using ${FLOW}.`
                  : label
                    ? `${FLOW} is working: ${label}.`
                    : `${FLOW} is working.`}
              </span>
              <span className="shrink-0">Press Esc to stop</span>
            </p>
            <Button
              size="sm"
              variant="secondary"
              icon={<PixelIcon name="stop" />}
              className="pointer-events-auto shrink-0"
              aria-keyshortcuts="Escape"
              aria-label={client ? `Stop ${client}` : `Stop ${FLOW}`}
              onClick={() => stopRef.current()}
            >
              Stop
            </Button>
          </div>
        </div>
      )}
    </div>
  );

  return createPortal(overlay, document.body);
}
