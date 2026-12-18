/**
 * What Flow can be doing on screen, and how each is shown: the cursor sprite
 * that plays when the action lands (cursor-actions.ts), the still the cursor
 * shows on its way there (a subtle hint of what comes next), and the 16 px
 * icon beside Flow's step line in the notch and in the companion's bubble.
 *
 * The kinds match `ActionKind` in apps/desktop/src-tauri/src/agent/types.rs,
 * which tags Flow's cursor events and task steps; `done` and `failed` come
 * from the task's own end and step events. Only type imports and the sprite
 * table, so Node can load this file directly.
 */
import type { IconName } from './icons.ts';
import { flowActionSprites, type FlowActionSpriteName } from './cursor-actions.ts';

export const FLOW_ACTION_KINDS = [
  'click',
  'double-click',
  'right-click',
  'type',
  'keys',
  'choose',
  'drag',
  'scroll-up',
  'scroll-down',
  'scroll-left',
  'scroll-right',
  'hover',
  'read',
  'think',
  'zoom',
  'search',
  'web-read',
  'hear',
  'draw',
  'wait',
  'paused',
  'done',
  'failed',
] as const;

export type FlowActionKind = (typeof FLOW_ACTION_KINDS)[number];

export interface FlowAction {
  /** The sprite that plays when the action lands. */
  readonly sprite: FlowActionSpriteName;
  /** The still the cursor shows while it glides toward the action: a frame of `glide.sprite`. */
  readonly glide: { readonly sprite: FlowActionSpriteName; readonly frame: number };
  /** The 16 px icon beside the step line. */
  readonly icon: IconName;
  /** A short word for the action, for a preview or a step with no title of its own. */
  readonly word: string;
}

/** The last frame of a sprite: where a one-shot rests. */
const rest = (sprite: FlowActionSpriteName) => ({ sprite, frame: flowActionSprites[sprite].frames.length - 1 });
const first = (sprite: FlowActionSpriteName) => ({ sprite, frame: 0 });

export const flowActions: Readonly<Record<FlowActionKind, FlowAction>> = {
  click: { sprite: 'click', glide: rest('hover'), icon: 'act-click', word: 'Clicking' },
  'double-click': { sprite: 'double-click', glide: rest('hover'), icon: 'act-double-click', word: 'Double-clicking' },
  'right-click': { sprite: 'right-click', glide: rest('right-click'), icon: 'act-right-click', word: 'Right-clicking' },
  type: { sprite: 'type', glide: first('type-hint'), icon: 'text-cursor', word: 'Typing' },
  keys: { sprite: 'keys', glide: rest('keys'), icon: 'command-key', word: 'Pressing keys' },
  choose: { sprite: 'choose', glide: first('choose'), icon: 'act-choose', word: 'Choosing' },
  drag: { sprite: 'drag-drop', glide: first('drag-reach'), icon: 'act-drag', word: 'Dragging' },
  'scroll-up': { sprite: 'scroll-up', glide: first('scroll-up'), icon: 'act-scroll', word: 'Scrolling' },
  'scroll-down': { sprite: 'scroll-down', glide: first('scroll-down'), icon: 'act-scroll', word: 'Scrolling' },
  'scroll-left': { sprite: 'scroll-left', glide: first('scroll-left'), icon: 'act-scroll', word: 'Scrolling' },
  'scroll-right': { sprite: 'scroll-right', glide: first('scroll-right'), icon: 'act-scroll', word: 'Scrolling' },
  hover: { sprite: 'hover', glide: rest('hover'), icon: 'act-hover', word: 'Pointing' },
  read: { sprite: 'read', glide: first('read'), icon: 'eye', word: 'Reading the screen' },
  think: { sprite: 'think', glide: first('think'), icon: 'agent', word: 'Thinking' },
  zoom: { sprite: 'zoom', glide: first('zoom'), icon: 'search', word: 'Looking closely' },
  search: { sprite: 'search', glide: first('search'), icon: 'act-web-search', word: 'Searching the web' },
  'web-read': { sprite: 'web-read', glide: first('web-read'), icon: 'globe', word: 'Reading a page' },
  hear: { sprite: 'hear', glide: first('hear'), icon: 'act-hear', word: 'Listening to the Mac' },
  draw: { sprite: 'draw', glide: first('draw'), icon: 'edit', word: 'Drawing' },
  wait: { sprite: 'wait', glide: first('wait'), icon: 'act-wait', word: 'Waiting' },
  paused: { sprite: 'paused', glide: first('paused'), icon: 'act-paused', word: 'After you' },
  done: { sprite: 'done', glide: rest('done'), icon: 'check', word: 'Done' },
  failed: { sprite: 'failed', glide: rest('failed'), icon: 'warning', word: 'Trying again' },
};

/** A kind from the bridge, or null for anything this build does not know (an older or newer app). */
export function flowActionKind(value: unknown): FlowActionKind | null {
  return typeof value === 'string' && (FLOW_ACTION_KINDS as readonly string[]).includes(value) ? (value as FlowActionKind) : null;
}

/** The kind a plain cursor action shows when an event names no kind (an older native side, a plan step). */
export function flowActionOfCursor(action: 'move' | 'point' | 'click' | 'think'): FlowActionKind | null {
  return action === 'click' ? 'click' : action === 'point' ? 'hover' : action === 'think' ? 'think' : null;
}
