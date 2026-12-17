/*
 * AgentOverlay: what Flow shows while it works on the Mac (decisions D66, D67;
 * color.md, Watch mode addendum; motion.md for the stepped clock).
 *
 * The ring: a band in `mark` yellow frames the whole screen (a solid band that
 * breathes between 2 and 4 px in 600 ms steps, a two-band dithered inner edge,
 * stepped inner corners). It stays up for as long as Flow works on a task, in
 * Watch and Ghost mode (user request: "ALL while Flow is working, the borders
 * should be there"); Ghost's band holds still at 3 px. After five minutes on
 * one task it turns rainbow, the hues stepping around the screen. On a display
 * with a notch the band bends down around the notch, with stepped corners.
 *
 * On a Mac the banner and Ghost mode's indicator are part of the notch surface
 * (components/notch, route #/notch) instead: the overlay is told so by its
 * route (?surface=notch) and draws only the ring, the cursor, the outline and
 * the caption. Elsewhere (Windows until Step 10):
 *
 * Watch mode: a framed banner under the top edge (under the notch, when there
 * is one) says what Flow is doing and offers Tell Flow and Stop (Esc stops
 * too); Flow's pixel cursor moves like a hand on a mouse (user request:
 * "Make the mouse movements smooth"): it speeds up and settles on a gentle
 * curve at the display's frame rate, waits where it last acted while Flow
 * thinks, and its first move comes out from the banner, so it never jumps
 * across the screen. A tag sits beside it; it plays click and think, and the
 * target gets a stepped dotted outline. Ghost mode (idea 3): one sign only, the
 * indicator under the notch (ghost-indicator.tsx) with the app Flow is using and
 * Stop; no ring, no banner, no cursor, no outline, no caption. When Flow waits
 * to use the app the user is in, the indicator says so and offers Use it now.
 *
 * Nothing takes clicks except the banner (pointer-events none everywhere else;
 * the native window takes clicks only while the pointer is over the banner,
 * whose box it is sent). Tell Flow opens a note box right in the banner (user
 * request: Tell Flow should have a text input instead of going back to the app
 * window, which interrupted Flow): the overlay takes the keyboard without
 * bringing FlowShip forward, so the app Flow works in stays in front. Flow
 * holds its next action until the note is sent (Return) or the box closes
 * (Esc or Cancel), then reads the note and carries on. Where the overlay cannot
 * take typing, Tell Flow brings up the Agent screen with its note box ready.
 * Reduced motion: the ring is still, the cursor jumps, the outline does not march.
 *
 * Native: a full-screen click-through window loads #/overlay, which renders
 * this on a transparent page. Browser preview: the Agent screen renders it over
 * the page while a plan runs, passing the plan and its Stop.
 */
import { memo, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type CSSProperties, type ReactElement } from 'react';
import { createPortal } from 'react-dom';
import { bridge, isNative } from '@/bridge';
import type { AgentVisual, AgentWorking, ScreenNotch, SpeechState } from '@/bridge/types';
import { currentRoute } from '@/lib/router';
import { Button } from '@ui/components/button';
import { Input } from '@ui/components/input';
import { cn } from '@ui/components/cn';
import { useReducedMotion, useStepClock } from '@ui/components/hooks';
import { FrameLayer, PixelSpinner } from '@ui/components/pixel';
import { FlowActionSprite, FlowCursor, flowActionHotspot, flowCursorHotspot } from '@ui/icons/FlowCursor';
import type { FlowActionSpriteName } from '@ui/icons/cursor-actions';
import { flowActionKind, flowActionOfCursor, flowActions, type FlowActionKind } from '@ui/icons/flow-actions';
import { ComboBadge, ReadSweep, TypeFlicker, comboOf, useActionFrame, useStepAction } from './flow-action';
import { fittsMs, motionPoint } from './cursor-motion';
import type { CursorGlide } from '@/bridge/types';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { FLOW } from '@/routes/main/agent/flow';
import type { GhostApp, GhostWait } from '@/bridge/areas/ghost';
import { GhostIndicator, WARNING_MS, indicatorPlace, overlayParts } from './ghost-indicator';
import { KillSwitchButton } from './kill-switch';
import { Companion } from './notch/companion';
import { DrawingsLayer, useDrawings } from './agent-drawings';
import { FadeBox, useFade } from './fade';
import { listenFadeTest, useFadeTest } from './fade-test';
import { glideEnded, listenMotionTest } from './motion-test';
import { ghostRogueWarning } from '@/routes/main/agent/execution';
import { splitAtRange, stopSpeaking, useSpeech } from '@/routes/main/agent/speech';

type CursorAction = NonNullable<AgentVisual['cursor']>['action'];

/* ------------------------------------------------------------- the feed */

/**
 * Windows covers each monitor with an overlay window of its own (builder-windows, W39): the main one loads
 * #/overlay, every other one #/overlay?screen=<id>, and each picture Windows sends for another monitor carries
 * that monitor's id, in that monitor's own pixels. A page keeps only its own pictures. Only the main overlay has
 * the banner and takes clicks. macOS has one overlay and sends no id, so nothing changes there.
 */
export function overlayScreen(route: string): string | null {
  const query = route.split('?')[1];
  return query ? new URLSearchParams(query).get('screen') : null;
}

/** "?surface=notch": the notch surface shows the banner and Ghost mode's indicator (src-tauri agent/overlay.rs). */
export function overlaySurface(route: string): 'notch' | null {
  const query = route.split('?')[1];
  return query && new URLSearchParams(query).get('surface') === 'notch' ? 'notch' : null;
}

/** The picture is meant for the overlay of `screen` (null: the main one). */
export function meantFor(visual: AgentVisual, screen: string | null): boolean {
  return ((visual as AgentVisual & { screen?: string }).screen ?? null) === screen;
}

const OWN_SCREEN = typeof window === 'undefined' ? null : overlayScreen(currentRoute());
const SURFACE = typeof window === 'undefined' ? null : overlaySurface(currentRoute());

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
/** Where the cursor last went while Flow works, so a click waits for the move to it. */
let lastSpot: { x: number; y: number } | null = null;

function show(visual: AgentVisual) {
  publish({ visual, seq: feed.seq + 1 });
  const spot = visual.active ? visual.cursor : undefined;
  // A click plays once the cursor is there: its hold covers the move first
  // (a task's first move comes from under the banner).
  const from = lastSpot ?? (typeof window === 'undefined' ? null : { x: window.innerWidth / 2, y: 64 });
  const travel = spot && from && !prefersReducedMotion() ? (spot.glide?.ms ?? fittsMs(Math.hypot(spot.x - from.x, spot.y - from.y), visual.target?.width)) : 0;
  holdUntil = spot?.action === 'click' ? Date.now() + travel + CLICK_HOLD_MS : 0;
  if (spot) lastSpot = { x: spot.x, y: spot.y };
}

function prefersReducedMotion(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function receive(visual: AgentVisual) {
  if (!meantFor(visual, OWN_SCREEN)) return;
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

// Flow working on a task, from start to end: the ring stays up between actions.
let working: AgentWorking = { active: false, mode: 'watch', since: 0 };
const workingListeners = new Set<() => void>();
// Ghost mode's indicator: the app Flow last used while it works, and what it waits for.
let ghost: { app: GhostApp; wait: GhostWait } = { app: {}, wait: { active: false } };
// Browser preview only: "?ghost=Safari" shows Ghost mode's indicator working in that app, "&wait" waiting for it.
if (!isNative && typeof location !== 'undefined') {
  const q = new URLSearchParams(location.search);
  const app = q.get('ghost');
  if (app !== null) {
    const name = app || 'Safari';
    working = { active: true, mode: 'ghost', since: Date.now(), planId: 'preview' };
    ghost = { app: { app: name, appId: 'com.apple.Safari' }, wait: q.has('wait') ? { active: true, app: name, appId: 'com.apple.Safari' } : { active: false } };
  }
}
const setGhost = (next: Partial<typeof ghost>) => {
  ghost = { ...ghost, ...next };
  workingListeners.forEach((listener) => listener());
};

const unlisten = [
  bridge.on('agent-visual', (visual) => {
    const named = visual as AgentVisual & GhostApp;
    if (visual.active && named.app) setGhost({ app: { app: named.app, appId: named.appId } });
    receive(visual);
  }),
  bridge.on('agent-working', (next) => {
    working = next;
    if (!next.active) {
      lastSpot = null;
      ghost = { app: {}, wait: { active: false } };
    }
    workingListeners.forEach((listener) => listener());
  }),
  bridge.on('ghost-wait', (wait) => setGhost({ wait })),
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
const subscribeWorking = (listener: () => void) => {
  workingListeners.add(listener);
  return () => workingListeners.delete(listener);
};
const useWorking = () => useSyncExternalStore(subscribeWorking, () => working, () => working);
const useGhost = () => useSyncExternalStore(subscribeWorking, () => ghost, () => ghost);

/** The Ghost and Rogue warning while a run that has both is in its first moments. */
function useStartWarning(work: AgentWorking): string | null {
  const rogue = (work as AgentWorking & { rogue?: boolean }).rogue === true;
  const text = work.active && rogue ? ghostRogueWarning(work.mode, 'rogue') : null;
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

/** True once Flow has worked on the current task for five minutes. */
function useRainbow(work: AgentWorking): boolean {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!work.active || !work.since) return;
    const left = work.since + RAINBOW_AFTER_MS - Date.now();
    setNow(Date.now());
    if (left <= 0) return;
    const id = window.setTimeout(() => setNow(Date.now()), left + 50);
    return () => window.clearTimeout(id);
  }, [work.active, work.since]);
  return work.active && work.since > 0 && now - work.since >= RAINBOW_AFTER_MS;
}

/** The main display's notch, read once (and again when the screen changes). */
function useNotch(wanted: boolean): ScreenNotch | null {
  const [notch, setNotch] = useState<ScreenNotch | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    const read = () => {
      bridge.agent
        .overlayNotch()
        .then((n) => live && setNotch(n))
        .catch(() => live && setNotch(null));
    };
    read();
    window.addEventListener('resize', read);
    return () => {
      live = false;
      window.removeEventListener('resize', read);
    };
  }, [wanted]);
  return wanted ? notch : null;
}

/* ---------------------------------------------------------- the cursor */

/** Steps Flow takes without moving its cursor: while one runs, the waiting cursor shows it instead of thinking. */
const IN_PLACE: ReadonlySet<FlowActionKind> = new Set<FlowActionKind>(['read', 'zoom', 'search', 'web-read', 'hear', 'draw', 'wait', 'paused', 'done', 'failed']);

/** What Flow's cursor shows: its plain arrow (null), or an action sprite, still or played from its start. */
export interface CursorLook {
  sprite: FlowActionSpriteName | null;
  /** Which frame a still shows; null plays the sprite. */
  still: number | null;
}

/**
 * Picks the cursor's look. On the way to an action it shows that action's
 * hint, a still (the key caps before typing, the open hand before a drag);
 * when it lands the action's own animation plays. While it waits between
 * actions it thinks, or shows the step it is doing in place (reading,
 * searching the web, waiting, ...). Exported for tests.
 */
export function cursorLook(cursor: { action: CursorAction; kind?: unknown } | undefined, arrived: boolean, parkedKind: FlowActionKind | null): CursorLook {
  if (!cursor) {
    if (parkedKind && IN_PLACE.has(parkedKind)) return { sprite: flowActions[parkedKind].sprite, still: null };
    return { sprite: null, still: null };
  }
  const kind = flowActionKind(cursor.kind) ?? flowActionOfCursor(cursor.action);
  if (!kind || kind === 'think') return { sprite: null, still: null };
  if (kind === 'drag') {
    // Reaching for the start with an open hand; holding while it moves (Rust sends the move as a click); letting go with a puff.
    if (cursor.action !== 'click') return { sprite: 'drag-reach', still: 0 };
    return arrived ? { sprite: 'drag-drop', still: null } : { sprite: 'drag-hold', still: 0 };
  }
  const action = flowActions[kind];
  return arrived ? { sprite: action.sprite, still: null } : { sprite: action.glide.sprite, still: action.glide.frame };
}

/**
 * Flow's pixel mouse (FlowCursor, packages/ui) and its action animations
 * (cursor-actions.ts). Think twinkles at 6 fps while Flow thinks. An action
 * plays when the cursor lands (one-shots under 400 ms, loops held still after
 * a few cycles), on timers beside the action, never awaited. Ghost mode stays
 * calm and Reduce Motion shows stills: the same look, no motion.
 */
function CursorSprite({ look, seq, scale, calm, reduced }: { look: CursorLook; seq: number; scale: number; calm: boolean; reduced: boolean }) {
  const thinking = look.sprite === null;
  const twinkle = useStepClock(6, thinking && !reduced);
  const sprite = look.sprite ?? 'think';
  const played = useActionFrame(sprite, `${seq}:${sprite}`, look.still !== null || reduced || calm || thinking);
  if (thinking) return <FlowCursor state="think" frame={twinkle} scale={scale} />;
  return <FlowActionSprite sprite={sprite} frame={look.still ?? played} scale={scale} />;
}

/** Flow's home on screen: the middle of the notch's lower edge, or the top middle of a screen without one. */
export function homeOf(w: number, notch: { x: number; width: number; height: number } | null): { x: number; y: number } {
  return notch ? { x: Math.round(notch.x + notch.width / 2), y: Math.round(notch.height) } : { x: Math.round(w / 2), y: 0 };
}

interface GlideOptions {
  animate: boolean;
  /** While Flow works, keep the last position between actions, so the next move starts there. */
  remember: boolean;
  /** Show the cursor where it waits between actions. */
  showParked: boolean;
  /** Where Flow's cursor comes from and goes back to: the notch (the top middle of a screen without one). */
  origin: { x: number; y: number };
}

/** The glide home into the notch when a task ends: quick, and over before the overlay leaves the screen. */
export const HOME_MS = 420;

/**
 * Moves the cursor to each new goal at the display's frame rate, on the shared
 * motion model (`motionPoint`, timed by `fittsMs` for a target `width` wide),
 * to fractions of a pixel. A new goal mid-move starts from where the cursor is
 * at the speed it has, so it neither stops nor jumps. When Flow moves the real
 * pointer, `glide` is that move's plan and the cursor follows it in lockstep.
 * Jumps under reduced motion.
 */
function useGlide(goal: { x: number; y: number } | null, { animate, remember, showParked, origin }: GlideOptions, glide?: CursorGlide, width?: number): { pos: { x: number; y: number } | null; homing: boolean } {
  const [pos, setPos] = useState(goal);
  const [homing, setHoming] = useState(false);
  const at = useRef(goal);
  // The cursor's speed, in points a millisecond, for a new goal mid-move.
  const speed = useRef({ x: 0, y: 0, at: 0 });
  const start = useRef(origin);
  start.current = origin;
  const gx = goal?.x;
  const gy = goal?.y;
  useEffect(() => {
    if (gx === undefined || gy === undefined) {
      if (!remember) {
        // Done: Flow's cursor glides back into the notch it came from, then goes; the next task starts there too.
        const from = at.current;
        const home = start.current;
        at.current = null;
        if (!from || !animate || Math.hypot(home.x - from.x, home.y - from.y) < 0.5) {
          setPos(null);
          return;
        }
        const began = performance.now();
        const duration = Math.min(HOME_MS, fittsMs(Math.hypot(home.x - from.x, home.y - from.y), 24));
        let frame = 0;
        setHoming(true);
        const step = (now: number) => {
          const t = Math.min(1, Math.max(0, (now - began) / duration));
          setPos(motionPoint(from, home, t, { x: 0, y: 0 }));
          if (t < 1) frame = requestAnimationFrame(step);
          else {
            setPos(null);
            setHoming(false);
          }
        };
        frame = requestAnimationFrame(step);
        return () => {
          cancelAnimationFrame(frame);
          setHoming(false);
        };
      }
      setPos(showParked ? at.current : null);
      return;
    }
    const target = { x: gx, y: gy };
    const planned = glide && animate ? glide : undefined;
    const from = planned ? { x: planned.fromX, y: planned.fromY } : (at.current ?? (animate ? start.current : null));
    if (!from || !animate || Math.hypot(target.x - from.x, target.y - from.y) < 0.5) {
      at.current = target;
      speed.current = { x: 0, y: 0, at: performance.now() };
      setPos(target);
      return;
    }
    // The real pointer's own plan, or a move of the cursor's own that keeps the speed it has now.
    const duration = planned ? planned.ms : fittsMs(Math.hypot(target.x - from.x, target.y - from.y), width);
    const moving = performance.now() - speed.current.at < 50;
    const carry = planned ? { x: planned.carryX, y: planned.carryY } : moving ? { x: speed.current.x * duration, y: speed.current.y * duration } : { x: 0, y: 0 };
    const began = planned ? performance.now() - Math.max(0, Date.now() - planned.startedAt) : performance.now();
    let frame = 0;
    let last = { ...from, at: began };
    const stamps: number[] = [];
    const step = (now: number) => {
      if (planned) stamps.push(now);
      const t = duration > 0 ? Math.min(1, Math.max(0, (now - began) / duration)) : 1;
      const next = motionPoint(from, target, t, carry);
      const dt = Math.max(1, now - last.at);
      speed.current = t < 1 ? { x: (next.x - last.x) / dt, y: (next.y - last.y) / dt, at: now } : { x: 0, y: 0, at: now };
      last = { ...next, at: now };
      at.current = next;
      setPos(next);
      if (t < 1) frame = requestAnimationFrame(step);
      else if (planned) glideEnded(stamps, target, next);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
    // The plan is read when the goal changes; a new plan always comes with a new goal.
  }, [gx, gy, animate, remember, showParked]);
  return { pos, homing };
}

/* ---------------------------------------------------------- the ring */

const BREATH = [2, 3, 4, 3];
/** The ring turns rainbow after Flow has worked on one task this long (user request). */
export const RAINBOW_AFTER_MS = 5 * 60_000;
/** The notch's own corner radius, roughly, in points. */
const NOTCH_RADIUS = 8;
/** Hues around the rainbow ring, and how often they step on. */
const RAINBOW_HUES = 24;
const RAINBOW_FPS = 4;

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A notch in whole points. */
function wholeNotch(n: ScreenNotch | null): ScreenNotch | null {
  if (!n || n.width <= 0 || n.height <= 0) return null;
  return { x: Math.round(n.x), width: Math.round(n.width), height: Math.round(n.height) };
}

/**
 * The four sides of a band `thick` px wide, `inset` px in from the screen's
 * edges. With a notch the top side stops where the band turns down around it.
 */
function sides(inset: number, thick: number, w: number, h: number, notch: ScreenNotch | null): Box[] {
  const span = w - inset * 2;
  const tall = h - inset * 2 - thick * 2;
  if (span <= 0 || tall <= 0) return [];
  const top: Box[] = notch
    ? [
        { x: inset, y: inset, width: notch.x - inset * 2, height: thick },
        { x: notch.x + notch.width + inset, y: inset, width: w - inset * 2 - notch.x - notch.width, height: thick },
      ]
    : [{ x: inset, y: inset, width: span, height: thick }];
  return [
    ...top,
    { x: inset, y: h - inset - thick, width: span, height: thick },
    { x: inset, y: inset + thick, width: thick, height: tall },
    { x: w - inset - thick, y: inset + thick, width: thick, height: tall },
  ].filter((b) => b.width > 0 && b.height > 0);
}

type Pt = [number, number];

/** A quarter turn as whole-pixel steps around the outside of the curve (y grows down). */
function steps(cx: number, cy: number, r: number, from: number, to: number): Pt[] {
  const at = (a: number): Pt => [Math.round(cx + r * Math.cos(a)), Math.round(cy + r * Math.sin(a))];
  if (r < 2) return [at(to)];
  const count = Math.max(2, Math.round(r / 2));
  const out: Pt[] = [];
  let prev = at(from);
  for (let k = 1; k <= count; k++) {
    const p = at(from + ((to - from) * k) / count);
    if (p[0] === prev[0] && p[1] === prev[1]) continue;
    const a: Pt = [prev[0], p[1]];
    const b: Pt = [p[0], prev[1]];
    out.push(Math.hypot(a[0] - cx, a[1] - cy) >= Math.hypot(b[0] - cx, b[1] - cy) ? a : b, p);
    prev = p;
  }
  return out;
}

/** The notch grown by `grow` px at its sides and bottom, from the line `top` down, its bottom corners stepped round. */
function notchShape(n: ScreenNotch, grow: number, top: number): string {
  const left = n.x - grow;
  const right = n.x + n.width + grow;
  const bottom = n.height + grow;
  const r = Math.max(0, Math.min(NOTCH_RADIUS + grow, (right - left) / 2, bottom - top));
  const pts: Pt[] = [
    [left, top],
    [right, top],
    [right, bottom - r],
    ...steps(right - r, bottom - r, r, 0, Math.PI / 2),
    [left + r, bottom],
    ...steps(left + r, bottom - r, r, Math.PI / 2, Math.PI),
  ];
  return `M${pts.map(([x, y]) => `${x} ${y}`).join('L')}Z`;
}

/** A band `thick` px wide, `inset` px out from the notch: down one side, along the bottom, and up the other. */
function notchBand(n: ScreenNotch, inset: number, thick: number): ReactElement {
  return <path key={`notch-${inset}-${thick}`} d={notchShape(n, inset + thick, inset) + notchShape(n, inset, inset)} fillRule="evenodd" />;
}

function band(inset: number, thick: number, w: number, h: number, notch: ScreenNotch | null) {
  return (
    <>
      {sides(inset, thick, w, h, notch).map((b) => (
        <rect key={`${b.x}-${b.y}-${b.width}`} x={b.x} y={b.y} width={b.width} height={b.height} />
      ))}
      {notch && notchBand(notch, inset, thick)}
    </>
  );
}

/** A 3-step stair of 2 px steps inside each screen corner, so the ring's inner edge turns in steps. */
function corners(s: number, w: number, h: number) {
  const stairs = [6, 4, 2];
  const out: { x: number; y: number; width: number }[] = [];
  stairs.forEach((len, i) => {
    out.push({ x: s, y: s + i * 2, width: len });
    out.push({ x: w - s - len, y: s + i * 2, width: len });
    out.push({ x: s, y: h - s - 2 - i * 2, width: len });
    out.push({ x: w - s - len, y: h - s - 2 - i * 2, width: len });
  });
  return out.map((r) => <rect key={`${r.x}-${r.y}`} x={r.x} y={r.y} width={r.width} height={2} />);
}

/** Wedges of colour from the screen's centre; the ring shows them where it is drawn. */
function RainbowWedges({ w, h, turn }: { w: number; h: number; turn: number }) {
  const cx = w / 2;
  const cy = h / 2;
  const far = Math.hypot(w, h);
  const wedge = (2 * Math.PI) / RAINBOW_HUES;
  return (
    <g transform={`rotate(${(turn * 360) / RAINBOW_HUES} ${cx} ${cy})`}>
      {Array.from({ length: RAINBOW_HUES }, (_, k) => {
        const a = k * wedge;
        const b = a + wedge + 0.004;
        const d = `M${cx} ${cy}L${cx + far * Math.cos(a)} ${cy + far * Math.sin(a)}L${cx + far * Math.cos(b)} ${cy + far * Math.sin(b)}Z`;
        return <path key={k} d={d} fill={`hsl(${Math.round((k * 360) / RAINBOW_HUES)} 92% 58%)`} />;
      })}
    </g>
  );
}

// Memoized, like TargetOutline: the cursor re-renders the overlay every frame while it moves.
// The ring stays on the overlay page at opacity 0 between runs (Step 4), so it never changes while it fades:
// it breathes only once the entrance is over, and holds its last band (`hold`) while it fades out and while it is off.
export const Ring = memo(function Ring({ w, h, reduced, notch: rawNotch, rainbow, calm, breathe = !calm, hold = false }: { w: number; h: number; reduced: boolean; notch: ScreenNotch | null; rainbow: boolean; calm: boolean; breathe?: boolean; hold?: boolean }) {
  const frame = useStepClock(1000 / 600, !reduced && breathe && !hold);
  const turn = useStepClock(RAINBOW_FPS, rainbow && !reduced && !hold);
  const last = useRef(3);
  const s = hold ? last.current : reduced || calm || !breathe ? (reduced || calm ? 3 : last.current) : (BREATH[frame % BREATH.length] ?? 4);
  last.current = s;
  const notch = wholeNotch(rawNotch);
  const id = useId();
  const half = `${id}half`;
  const quarter = `${id}quarter`;
  const mask = `${id}mask`;
  // In the rainbow the dither patterns cut a mask (white), otherwise they are the band's yellow.
  const paint = rainbow ? { fill: 'white' } : { className: 'fill-mark' };
  const shape = (
    <>
      {band(0, s, w, h, notch)}
      {corners(s, w, h)}
    </>
  );
  return (
    <svg aria-hidden width={w} height={h} viewBox={`0 0 ${w} ${h}`} shapeRendering="crispEdges" className="pointer-events-none fixed inset-0 block" data-ring={rainbow ? 'rainbow' : 'mark'}>
      <defs>
        <pattern id={half} width={2} height={2} patternUnits="userSpaceOnUse">
          <rect width={1} height={1} {...paint} />
          <rect x={1} y={1} width={1} height={1} {...paint} />
        </pattern>
        <pattern id={quarter} width={2} height={2} patternUnits="userSpaceOnUse">
          <rect width={1} height={1} {...paint} />
        </pattern>
        {rainbow && (
          <mask id={mask} maskUnits="userSpaceOnUse" x={0} y={0} width={w} height={h}>
            <g fill={`url(#${half})`}>{band(s + 1, 2, w, h, notch)}</g>
            <g fill={`url(#${quarter})`}>{band(s + 3, 2, w, h, notch)}</g>
            <g fill="white">{shape}</g>
          </mask>
        )}
      </defs>
      {rainbow ? (
        <g mask={`url(#${mask})`}>
          <RainbowWedges w={w} h={h} turn={turn % RAINBOW_HUES} />
        </g>
      ) : (
        <>
          <g fill={`url(#${half})`}>{band(s + 1, 2, w, h, notch)}</g>
          <g fill={`url(#${quarter})`}>{band(s + 3, 2, w, h, notch)}</g>
          <g className="fill-mark">{shape}</g>
        </>
      )}
      {/* A 1 px ink line on the band's inner edge, so the band still reads on light paper and white windows. */}
      <g className="fill-ink">{band(s, 1, w, h, notch)}</g>
    </svg>
  );
});

/* ------------------------------------------------------ target outline */

const TargetOutline = memo(function TargetOutline({ target, reduced }: { target: NonNullable<AgentVisual['target']>; reduced: boolean }) {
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
});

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

/* ------------------------------------------------------- the note box */

/**
 * Tell Flow, typed on the overlay: one line, Return sends, Esc or Cancel
 * closes. The task holds while the box is open and reads the note at once.
 */
function NoteBox({ planId, onClose }: { planId: string | null; onClose: () => void }) {
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    // The panel becomes key a moment after the click; focus once it has.
    inputRef.current?.focus();
    const id = window.setTimeout(() => inputRef.current?.focus(), 60);
    return () => window.clearTimeout(id);
  }, []);
  const send = async () => {
    const text = draft.trim();
    if (!text || sending) return;
    setSending(true);
    setError(null);
    try {
      await bridge.agent.taskNote(planId, text);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSending(false);
    }
  };
  return (
    <form
      className="flex w-full min-w-0 items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
    >
      <Input
        ref={inputRef}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            onClose();
          }
        }}
        placeholder={`Tell ${FLOW} what to do, like "pick Large from the size menu"`}
        aria-label={`Note for ${FLOW}`}
        aria-invalid={error ? true : undefined}
        title={error ?? undefined}
        maxLength={2000}
        disabled={sending}
        wrapperClassName="flex-1"
        className="text-[14px]"
      />
      <Button type="submit" size="sm" variant="primary" icon={<PixelIcon name="return-key" />} className="shrink-0" disabled={!draft.trim() || sending}>
        Send
      </Button>
      <Button type="button" size="sm" variant="secondary" className="shrink-0" onClick={onClose}>
        Cancel
      </Button>
    </form>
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
  const work = useWorking();
  const ghostState = useGhost();
  const reduced = useReducedMotion();
  const { w, h } = useViewport();
  // Flow's drawings (agent-drawings.tsx): on the main overlay, whether or not Flow is working, until they are cleared.
  const drawn = useDrawings();
  const drawingsOn = drawn.drawings.length > 0 && OWN_SCREEN === null;
  const onOverlayPage = currentRoute().startsWith('/overlay');
  // The native overlay covers the main display, so its notch is the page's notch; the preview fakes one with ?notch.
  const notch = useNotch(onOverlayPage || !isNative);
  const longWork = useRainbow(work);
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
  // A Stop hides this task only: the next task shows from its start, before its first action.
  useEffect(() => {
    if (work.active) setStoppedAt(null);
  }, [work.active, work.planId, work.since]);
  // Flow's own task keeps the overlay up from start to finish, between actions too.
  const ownWork = work.active && !client;
  // `when` is the Agent screen's word on its own plan; another agent's run shows regardless.
  const waiting = ghostState.wait.active;
  const shown = (client ? true : when) && (visual.active || ownWork || waiting) && stoppedAt !== seq && !(client && client === stoppedClient);
  const mode = visual.active ? visual.mode : work.active ? work.mode : waiting ? 'ghost' : visual.mode;
  const watch = mode === 'watch';
  // Ghost mode: the indicator and nothing else (idea 3).
  const parts = overlayParts(mode, SURFACE);
  // Ghost and Rogue for this run (a request may ask for Ghost): the warning shows on the indicator as the run starts.
  const ghostWarning = useStartWarning(work);
  const scale = watch ? 2 : 1;
  const rainbow = longWork && ownWork;
  // The banner is on the main overlay only (Windows has one overlay per monitor). In Ghost mode it is the indicator.
  const bannerUp = shown && (parts.indicator || watch || ownWork) && OWN_SCREEN === null;
  const bannerRef = useRef<HTMLDivElement | null>(null);
  // Tell Flow's note box in the banner, while it is open.
  const [noteOpen, setNoteOpen] = useState(false);
  const closeNote = useRef(() => {});
  closeNote.current = () => {
    setNoteOpen(false);
    void bridge.agent.noteEnd().catch(() => {});
  };
  // Esc on the native side, or Flow going on without a note, closes the box here too.
  useEffect(() => bridge.on('agent-note-close', () => setNoteOpen(false)), []);
  // The box goes with the task.
  useEffect(() => {
    if (!ownWork && noteOpen) closeNote.current();
  }, [ownWork, noteOpen]);
  const tellFlow = async () => {
    try {
      if (await bridge.agent.noteBegin()) setNoteOpen(true);
      else await bridge.agent.openNote();
    } catch {
      // Flow finished meanwhile: nothing to tell it.
    }
  };

  // The native window takes clicks only over the banner; tell it where the banner is.
  useLayoutEffect(() => {
    // Another monitor's overlay never takes clicks, and must not clear the main one's.
    if (!onOverlayPage || OWN_SCREEN !== null) return;
    const node = bannerRef.current;
    const clear = () => void bridge.agent.overlayHits([]).catch(() => {});
    if (!bannerUp || !node) {
      clear();
      return;
    }
    const send = () => {
      const r = node.getBoundingClientRect();
      void bridge.agent.overlayHits([{ x: r.left, y: r.top, width: r.width, height: r.height }]).catch(() => {});
    };
    send();
    const observer = new ResizeObserver(send);
    observer.observe(node);
    return () => {
      observer.disconnect();
      clear();
    };
  }, [bannerUp, onOverlayPage, notch?.height, parts.indicator, waiting, noteOpen]);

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

  const cursor = shown && parts.cursor ? visual.cursor : undefined;
  // Between actions the cursor waits where it last acted (in Watch mode it shows,
  // thinking), so the next move starts there instead of jumping across the screen.
  const parked = shown && ownWork && !cursor;
  const { pos, homing } = useGlide(
    cursor ? { x: cursor.x, y: cursor.y } : null,
    {
      animate: !reduced,
      remember: shown && ownWork,
      showParked: watch,
      origin: homeOf(w, notch),
    },
    cursor?.glide,
    visual.target?.width,
  );
  const arrived = Boolean(cursor && pos && Math.abs(pos.x - cursor.x) < 0.01 && Math.abs(pos.y - cursor.y) < 0.01);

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
  // The step Flow is on, from its task's events: what the waiting cursor shows, and the read sweep.
  const stepNow = useStepAction();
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
  const captioned = parts.caption && Boolean(speech && ours && captionAt && (speech.state === 'speaking' || lingering));

  // The Agent-mode fade (Step 4, components/agent-fade.ts): the ring, Flow's cursor and the companion fade in
  // staggered and out quicker. On the overlay page the ring stays mounted at opacity 0 between runs, painted.
  const test = useFadeTest();
  useEffect(() => {
    if (onOverlayPage) listenFadeTest('overlay');
    if (onOverlayPage) listenMotionTest();
  }, [onOverlayPage]);
  const testOn = onOverlayPage && test.active && test.on;
  const ringOn = (shown && parts.ring && (watch || ownWork)) || testOn;
  const ringFade = useFade('ring', ringOn, reduced);
  const lastRainbow = useRef(false);
  if (ringOn) lastRainbow.current = rainbow;
  const ringHeld = !ringOn && ringFade.present;
  const ringLayer =
    ringFade.present || onOverlayPage ? (
      <div ref={ringFade.ref} aria-hidden className="pointer-events-none fixed inset-0" style={{ willChange: 'opacity' }} data-fade="ring" data-fade-on={ringOn ? 'true' : 'false'}>
        <Ring w={w} h={h} reduced={reduced} notch={notch} rainbow={ringOn ? rainbow : ringHeld ? lastRainbow.current : false} calm={!watch || !ringOn} breathe={ringFade.entered} hold={ringHeld} />
      </div>
    ) : null;

  // Flow's pointer companion (components/notch/companion.tsx) is drawn here on a Mac; it stands aside while Flow's own cursor is on screen.
  const companion = SURFACE === 'notch' && onOverlayPage ? <Companion hidden={Boolean(shown && parts.cursor && pos)} reduced={reduced} /> : null;
  // On through the glide home into the notch at the end of a task, then it fades.
  const cursorOn = Boolean((shown && parts.cursor && pos) || (homing && pos));
  // One tree whatever shows, so the fading layers keep their place (and their fade) between runs.
  if (!shown && !homing && !captioned && !ringLayer && !companion && !drawingsOn) return null;

  const action: CursorAction = cursor?.action ?? (parked ? 'think' : 'move');
  const look = cursorLook(cursor, arrived, parked ? stepNow.kind : null);
  // Moving with nothing to do yet: the plain arrow.
  const plain = !look.sprite && action === 'move';
  const thinking = !look.sprite && !plain;
  const lookKind: FlowActionKind | null = cursor ? (flowActionKind(cursor.kind) ?? flowActionOfCursor(cursor.action)) : look.sprite ? stepNow.kind : null;
  const hotspot = look.sprite ? flowActionHotspot(look.sprite, scale) : flowCursorHotspot(scale);
  // Waiting in place on a step (reading, searching the web, ...): the tag says the step.
  const tagText = label ?? (look.sprite && !cursor ? stepNow.title : undefined);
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
    <div className="pointer-events-none fixed inset-0 z-[1200]" data-agent-overlay={shown ? visual.mode : captioned ? 'caption' : 'idle'}>
      {ringLayer}
      {drawingsOn && <DrawingsLayer snapshot={drawn} reduced={reduced} w={w} h={h} />}
      {shown && parts.outline && watch && visual.target && <TargetOutline target={visual.target} reduced={reduced} />}
      {captioned && speech && captionStyle && <Caption speech={speech} style={captionStyle} watch={watch} />}

      {shown && watch && ownWork && stepNow.kind === 'read' && <ReadSweep key={stepNow.seq} play={stepNow.seq} reduced={reduced} h={h} />}
      {shown && watch && arrived && lookKind === 'type' && visual.target && <TypeFlicker key={seq} box={visual.target} play={seq} reduced={reduced} />}
      {shown && watch && arrived && pos && lookKind === 'keys' && (
        <ComboBadge key={seq} keys={comboOf(label)} play={seq} reduced={reduced} style={{ left: Math.min(pos.x + 18 * scale, w - 160), top: Math.max(8, pos.y - 18 - 8 * scale) }} />
      )}
      <FadeBox part="cursor" on={cursorOn} reduced={reduced}>
        {pos && (
          <>
            <div aria-hidden className="fixed top-0 left-0 will-change-transform" style={{ transform: `translate3d(${pos.x - hotspot.x}px, ${pos.y - hotspot.y}px, 0)` }}>
              {plain ? <FlowCursor state="move" scale={scale} /> : <CursorSprite look={look} seq={look.sprite && !cursor ? stepNow.seq : seq} scale={scale} calm={!watch} reduced={reduced} />}
            </div>
            {(tagText || thinking) && (
              <div ref={tagRef} aria-hidden className="fixed" style={tagStyle}>
                <div
                  className={cn(
                    'relative isolate flex items-center gap-1.5 text-ink',
                    watch ? 'max-w-[260px] px-2 py-1 text-[13px] leading-5' : 'max-w-[180px] px-1.5 py-0.5 text-[13px] leading-4',
                  )}
                >
                  <FrameLayer shadow={watch} className={watch ? undefined : '[--frame-color:var(--ink-muted)]'} />
                  {thinking ? <PixelSpinner className="shrink-0" /> : <PixelIcon name={lookKind ? flowActions[lookKind].icon : 'agent'} className="shrink-0 text-moss" data-flow-tag-action={lookKind ?? undefined} />}
                  <span className="min-w-0 truncate">{tagText ?? 'Thinking'}</span>
                </div>
              </div>
            )}
          </>
        )}
      </FadeBox>

      {bannerUp && parts.indicator && (
        <GhostIndicator
          ref={bannerRef}
          app={ghostState.app.app}
          appId={ghostState.app.appId}
          client={client}
          waitingFor={waiting ? (ghostState.wait.app ?? null) : null}
          waitingForId={waiting ? (ghostState.wait.appId ?? null) : null}
          style={indicatorPlace(w, notch)}
          onStop={() => stopRef.current()}
          warning={ghostWarning}
          onUseNow={() => void bridge.ghost.useAppNow(ghostState.wait.planId ?? '').catch(() => {})}
        />
      )}

      {companion}
      {bannerUp && parts.banner && (
        <div className="fixed inset-x-0 top-0 flex justify-center px-4" style={{ paddingTop: notch ? Math.round(notch.height) + 10 : 14 }}>
          <div
            ref={bannerRef}
            className={cn('pointer-events-auto relative isolate flex flex-wrap items-center gap-x-3 gap-y-1.5 py-1.5 pr-1.5 pl-3', noteOpen ? 'w-[min(680px,100%)]' : 'max-w-[min(680px,100%)]')}
            data-overlay-banner
          >
            <FrameLayer lg shadow />
            <PixelIcon name="agent" className="shrink-0 text-moss" />
            {/* A long step name gives way; the way out never does. */}
            <p className={cn('flex min-w-0 gap-1 text-[14px] leading-5 text-ink', noteOpen && 'flex-1')} role={onOverlayPage ? 'status' : undefined}>
              <span className="min-w-0 truncate">
                {client
                  ? label
                    ? `${client} is using ${FLOW}: ${label}.`
                    : `${client} is using ${FLOW}.`
                  : !watch
                    ? `${FLOW} is working in the background.`
                    : label
                      ? `${FLOW} is working: ${label}.`
                      : `${FLOW} is working.`}
              </span>
              {watch && <span className="shrink-0">Press Esc twice to stop</span>}
            </p>
            {ownWork && !noteOpen && (
              <Button
                size="sm"
                variant="secondary"
                icon={<PixelIcon name="bubble" />}
                className="shrink-0"
                aria-label={`Tell ${FLOW} something without stopping it`}
                onClick={() => void tellFlow()}
              >
                Tell {FLOW}
              </Button>
            )}
            <Button
              size="sm"
              variant="secondary"
              icon={<PixelIcon name="stop" />}
              className="shrink-0"
              aria-keyshortcuts={watch ? 'Escape' : undefined}
              aria-label={client ? `Stop ${client}` : `Stop ${FLOW}`}
              onClick={() => stopRef.current()}
            >
              Stop
            </Button>
            <KillSwitchButton tone="notch" className="h-8" />
            {ownWork && noteOpen && (
              <div className="basis-full pb-0.5">
                <NoteBox planId={work.planId ?? null} onClose={() => closeNote.current()} />
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );

  return createPortal(overlay, document.body);
}
