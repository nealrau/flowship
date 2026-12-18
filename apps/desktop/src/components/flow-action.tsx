/*
 * Flow's action animations on the page: which action Flow is doing now, and
 * the player that steps an action sprite's frames (packages/ui/src/icons/
 * cursor-actions.ts, flow-actions.ts).
 *
 * The native side tags Flow's cursor events (`cursor.kind`) and a task's step
 * events (`action`) with the kind of action (src-tauri agent/types.rs
 * ActionKind). The overlay plays the action's sprite when the cursor lands,
 * the notch shows its icon beside Flow's step line, and the companion shows
 * it in its bubble. They all run beside the action: the task never waits for
 * an animation.
 *
 * Timing: a one-shot plays once (under 400 ms) and rests on its last frame; a
 * loop repeats while the action lasts and holds still after
 * FLOW_ACTION_LOOP_MS. Frames are swapped on timers (never a frame loop), so
 * nothing runs between actions or at rest. Reduce Motion shows the still.
 */
import { useEffect, useState, useSyncExternalStore, type CSSProperties } from 'react';
import { bridge } from '@/bridge';
import type { AgentTaskEvent } from '@/bridge/types';
import { Keycap } from '@ui/components/keycap';
import { FLOW_ACTION_LOOP_MS, flowActionSprites, type FlowActionSpriteName } from '@ui/icons/cursor-actions';
import { flowActionKind, flowActions, type FlowActionKind } from '@ui/icons/flow-actions';

/* ----------------------------------------------------------- the player */

/** The still a sprite shows when it does not move: a one-shot's last frame, a loop's first. */
export function stillFrame(sprite: FlowActionSpriteName): number {
  const s = flowActionSprites[sprite];
  return s.loop ? 0 : s.frames.length - 1;
}

/**
 * Plays `sprite` from its first frame, calling `onFrame` with each frame on a
 * timer: a one-shot once, a loop for whole cycles inside FLOW_ACTION_LOOP_MS.
 * Returns how to stop early. A still, or a one-frame sprite, starts no timer.
 * Every play ends on its own, so nothing keeps running when Flow is idle.
 */
export function playFrames(sprite: FlowActionSpriteName, still: boolean, onFrame: (frame: number) => void): () => void {
  const s = flowActionSprites[sprite];
  if (still || s.frames.length < 2) {
    onFrame(stillFrame(sprite));
    return () => {};
  }
  onFrame(0);
  const every = 1000 / s.fps;
  const steps = s.loop ? Math.max(1, Math.floor(FLOW_ACTION_LOOP_MS / (every * s.frames.length))) * s.frames.length : s.frames.length - 1;
  let k = 0;
  const id = setInterval(() => {
    k += 1;
    // A loop ends on its first frame, its still; a one-shot on its last.
    onFrame(s.loop ? k % s.frames.length : Math.min(k, s.frames.length - 1));
    if (k >= steps) clearInterval(id);
  }, every);
  return () => clearInterval(id);
}

/**
 * The frame to draw of `sprite`, played from its start each time `play`
 * changes. `still` (Reduce Motion, Ghost mode's calm cursor, a preview at
 * rest) shows the still frame with no timers at all.
 */
export function useActionFrame(sprite: FlowActionSpriteName, play: unknown, still: boolean): number {
  const [frame, setFrame] = useState(() => (still ? stillFrame(sprite) : 0));
  useEffect(() => playFrames(sprite, still, setFrame), [sprite, play, still]);
  return still ? stillFrame(sprite) : Math.min(frame, flowActionSprites[sprite].frames.length - 1);
}

/* ------------------------------------------------ what Flow is doing now */

export interface StepAction {
  planId: string | null;
  /** The action of the step that runs now, or how the last step or the task ended; null while Flow thinks. */
  kind: FlowActionKind | null;
  /** The step's own line ("Reading the screen"), while it runs. */
  title?: string;
  /** Bumped on every change, so the same kind twice plays twice. */
  seq: number;
}

/** How long a failed step's shake and a task's end mark show before Flow goes back to thinking. */
export const END_MARK_MS = 900;

let now: StepAction = { planId: null, kind: null, title: undefined, seq: 0 };
const listeners = new Set<() => void>();
let endTimer = 0;

function set(next: Omit<StepAction, 'seq'>) {
  if (next.kind === now.kind && next.planId === now.planId && next.title === now.title) return;
  now = { ...next, seq: now.seq + 1 };
  listeners.forEach((l) => l());
}

/** Folds one task event into what Flow is doing now. Exported for tests. */
export function stepActionOf(prev: Omit<StepAction, 'seq'>, e: AgentTaskEvent): Omit<StepAction, 'seq'> | null {
  switch (e.kind) {
    case 'step': {
      if (e.status === 'running') return { planId: e.planId, kind: flowActionKind(e.action), title: e.title };
      if (e.status === 'failed') return { planId: e.planId, kind: 'failed', title: e.title };
      // Done or denied: Flow thinks about what comes next.
      return prev.planId === e.planId ? { planId: e.planId, kind: null } : null;
    }
    case 'done':
      return { planId: e.planId, kind: e.ok ? 'done' : 'failed' };
    default:
      return null;
  }
}

/** Starts following task events, once per page. */
let following = false;
export function followStepActions() {
  if (following || typeof window === 'undefined') return;
  following = true;
  const off = bridge.on('agent-task', (e) => {
    const next = stepActionOf(now, e);
    if (!next) return;
    window.clearTimeout(endTimer);
    set(next);
    // An end mark shows for a moment, then the action is over.
    if (next.kind === 'failed' || next.kind === 'done') endTimer = window.setTimeout(() => set({ planId: next.planId, kind: null }), END_MARK_MS);
  });
  import.meta.hot?.dispose(() => {
    off();
    following = false;
  });
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

/** What Flow is doing now, from its task's step events. */
export function useStepAction(): StepAction {
  useEffect(followStepActions, []);
  return useSyncExternalStore(subscribe, () => now, () => now);
}

/** Sets what Flow is doing now: the preview route drives this; the app gets it from task events. */
export function setStepAction(planId: string | null, kind: FlowActionKind | null, title?: string) {
  set({ planId, kind, title });
}

/* ------------------------------------------------------- small effects */

/** "Pressing cmd+shift+s" (uia's label for a shortcut) to its keys, ["cmd", "shift", "s"]. */
export function comboOf(label: string | undefined): string[] {
  const m = label?.match(/Pressing\s+(\S+)/);
  if (!m?.[1]) return [];
  return m[1]
    .split('+')
    .map((k) => k.trim())
    .filter(Boolean)
    .slice(0, 5);
}

/** How long a shortcut's key caps show beside the cursor. */
export const COMBO_MS = 600;

/** The shortcut Flow pressed, as key caps beside its cursor, for COMBO_MS; the caps sink once as the keys go in. */
export function ComboBadge({ keys, play, style, reduced }: { keys: string[]; play: unknown; style: CSSProperties; reduced: boolean }) {
  const [on, setOn] = useState(true);
  const [down, setDown] = useState(!reduced);
  useEffect(() => {
    setOn(true);
    setDown(!reduced);
    const up = window.setTimeout(() => setDown(false), 160);
    const off = window.setTimeout(() => setOn(false), COMBO_MS);
    return () => {
      window.clearTimeout(up);
      window.clearTimeout(off);
    };
  }, [play, reduced]);
  if (!on || keys.length === 0) return null;
  return (
    <div aria-hidden className="fixed flex items-center gap-1" style={style} data-flow-combo={keys.join('+')}>
      {keys.map((k, i) => (
        <Keycap key={`${k}-${i}`} k={k} size="sm" pressed={down} />
      ))}
    </div>
  );
}

/** While Flow types into a field: a short mark bar under the field that flickers as keys land (opacity steps only). */
export function TypeFlicker({ box, play, reduced }: { box: { x: number; y: number; width: number; height: number }; play: unknown; reduced: boolean }) {
  const [on, setOn] = useState(true);
  useEffect(() => {
    setOn(true);
    const off = window.setTimeout(() => setOn(false), 1200);
    return () => window.clearTimeout(off);
  }, [play]);
  if (!on || reduced) return null;
  const width = Math.max(8, Math.min(48, Math.round(box.width / 4)));
  return (
    <div
      aria-hidden
      className="flow-type-flicker fixed bg-mark"
      style={{ left: Math.round(box.x + 4), top: Math.round(box.y + box.height - 3), width, height: 2 }}
      data-flow-flicker
    />
  );
}

/** Reading the screen: one subtle mark line sweeps down the screen (transform only), then it is gone. */
export function ReadSweep({ play, reduced, h }: { play: unknown; reduced: boolean; h: number }) {
  const [on, setOn] = useState(true);
  useEffect(() => setOn(true), [play]);
  if (!on || reduced) return null;
  return (
    <div
      aria-hidden
      className="flow-read-sweep pointer-events-none fixed inset-x-0 top-0 h-[2px] bg-mark opacity-35"
      style={{ ['--sweep-to' as string]: `${Math.max(0, h - 2)}px` }}
      onAnimationEnd={() => setOn(false)}
      data-flow-sweep
    />
  );
}

/** The kind's icon, for a step line or a bubble. */
export function actionIcon(kind: FlowActionKind) {
  return flowActions[kind].icon;
}
