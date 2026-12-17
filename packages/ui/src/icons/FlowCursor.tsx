import { useId, type CSSProperties, type Ref, type SVGProps } from 'react';
import {
  FLOW_CURSOR_FRAME_COUNTS,
  FLOW_CURSOR_HOTSPOT,
  FLOW_CURSOR_SIZE,
  flowCursorLegend,
  flowCursorSprites,
  type FlowCursorPixel,
  type FlowCursorState,
} from './cursor';
import { flowActionSprites, type FlowActionSpriteName } from './cursor-actions';
import { gridPath } from './paths';

export { FLOW_CURSOR_FRAME_COUNTS, FLOW_CURSOR_HOTSPOT, FLOW_CURSOR_SIZE, type FlowCursorState };

export interface FlowCursorProps
  extends Omit<SVGProps<SVGSVGElement>, 'children' | 'width' | 'height' | 'viewBox' | 'ref'> {
  /** What Flow is doing. Defaults to `move`. */
  state?: FlowCursorState;
  /** Animation frame. Wraps around the state's frame count, so a ticking counter works. */
  frame?: number;
  /** Whole-number render scale: 1 draws 24 x 24 CSS px, 2 draws 48 x 48. Other values are rounded. */
  scale?: number;
  /** Accessible name. Without it the cursor is decorative and hidden from assistive technology. */
  title?: string;
  className?: string;
  ref?: Ref<SVGSVGElement>;
}

type Ink = Exclude<FlowCursorPixel, '.'>;

/**
 * Each color reads its own custom property first, so an overlay can restyle
 * the cursor. The outline and body fall back to fixed light values in both
 * themes (a dark arrow with a light outline would look like the macOS
 * pointer); the accent and glint fall back to the theme tokens.
 */
const INK_STYLE: Record<Ink, CSSProperties> = {
  w: { fill: `var(${flowCursorLegend.w.cssVar}, ${flowCursorLegend.w.light})` },
  k: { fill: `var(${flowCursorLegend.k.cssVar}, ${flowCursorLegend.k.light})` },
  m: { fill: `var(${flowCursorLegend.m.cssVar}, var(${flowCursorLegend.m.token}, ${flowCursorLegend.m.light}))` },
  y: { fill: `var(${flowCursorLegend.y.cssVar}, var(${flowCursorLegend.y.token}, ${flowCursorLegend.y.light}))` },
};

const INKS: readonly Ink[] = ['w', 'm', 'y', 'k'];

const pathCache = new Map<string, readonly (readonly [Ink, string])[]>();

/** Wrap any frame number into the state's range. */
export function flowCursorFrameIndex(state: FlowCursorState, frame = 0): number {
  const count = FLOW_CURSOR_FRAME_COUNTS[state];
  const whole = Number.isFinite(frame) ? Math.trunc(frame) : 0;
  return ((whole % count) + count) % count;
}

/** Path data per color for one frame, merged into pixel runs and cached. */
export function flowCursorPaths(state: FlowCursorState, frame = 0): readonly (readonly [Ink, string])[] {
  const index = flowCursorFrameIndex(state, frame);
  const key = `${state}:${index}`;
  let paths = pathCache.get(key);
  if (!paths) {
    const grid = flowCursorSprites[state][index] ?? [];
    paths = INKS.map((ink) => [ink, gridPath(grid, ink)] as const).filter(([, d]) => d.length > 0);
    pathCache.set(key, paths);
  }
  return paths;
}

/** The hotspot in CSS pixels at a given scale: offset the sprite by this to put the tip on a point. */
export function flowCursorHotspot(scale = 1): { x: number; y: number } {
  const s = snapScale(scale, false);
  return { x: FLOW_CURSOR_HOTSPOT.x * s, y: FLOW_CURSOR_HOTSPOT.y * s };
}

const warnedScales = new Set<number>();

function snapScale(scale: number, warn = true): number {
  const snapped = Number.isFinite(scale) ? Math.max(1, Math.round(scale)) : 1;
  if (warn && snapped !== scale && !warnedScales.has(scale)) {
    warnedScales.add(scale);
    console.warn(`FlowCursor: scale ${scale} is not a whole number; rendering at ${snapped} so the pixels stay crisp.`);
  }
  return snapped;
}

/**
 * Flow's pixel mouse as an inline SVG sprite.
 *
 * Position it so the hotspot lands on the target: with the SVG's top left at
 * (left, top), the tip sits at (left + 6 * scale, top + 6 * scale). See
 * `flowCursorHotspot(scale)`. It ignores the pointer (`pointer-events: none`)
 * so it never steals the user's clicks.
 */
export function FlowCursor({ state = 'move', frame = 0, scale = 1, className, title, ref, ...rest }: FlowCursorProps) {
  const titleId = useId();
  const s = snapScale(scale);
  const px = FLOW_CURSOR_SIZE * s;
  const index = flowCursorFrameIndex(state, frame);
  const paths = flowCursorPaths(state, index);
  const labelled = typeof title === 'string' && title.length > 0;
  const a11y = labelled ? { role: 'img', 'aria-labelledby': titleId } : { 'aria-hidden': true as const };

  return (
    <svg
      ref={ref}
      xmlns="http://www.w3.org/2000/svg"
      viewBox={`0 0 ${FLOW_CURSOR_SIZE} ${FLOW_CURSOR_SIZE}`}
      width={px}
      height={px}
      shapeRendering="crispEdges"
      pointerEvents="none"
      className={className}
      data-flow-cursor={state}
      data-frame={index}
      {...a11y}
      {...rest}
    >
      {labelled ? <title id={titleId}>{title}</title> : null}
      {paths.map(([ink, d]) => (
        <path key={ink} d={d} style={INK_STYLE[ink]} />
      ))}
    </svg>
  );
}

const actionPathCache = new Map<string, readonly (readonly [Ink, string])[]>();

/** Wrap any frame number into an action sprite's range. */
export function flowActionFrameIndex(sprite: FlowActionSpriteName, frame = 0): number {
  const count = flowActionSprites[sprite].frames.length;
  const whole = Number.isFinite(frame) ? Math.trunc(frame) : 0;
  return ((whole % count) + count) % count;
}

/** Path data per color for one frame of an action sprite, merged into pixel runs and cached. */
export function flowActionPaths(sprite: FlowActionSpriteName, frame = 0): readonly (readonly [Ink, string])[] {
  const index = flowActionFrameIndex(sprite, frame);
  const key = `${sprite}:${index}`;
  let paths = actionPathCache.get(key);
  if (!paths) {
    const grid = flowActionSprites[sprite].frames[index] ?? [];
    paths = INKS.map((ink) => [ink, gridPath(grid, ink)] as const).filter(([, d]) => d.length > 0);
    actionPathCache.set(key, paths);
  }
  return paths;
}

/** An action sprite's hotspot in CSS pixels at a given scale. */
export function flowActionHotspot(sprite: FlowActionSpriteName, scale = 1): { x: number; y: number } {
  const s = snapScale(scale, false);
  const { x, y } = flowActionSprites[sprite].hotspot;
  return { x: x * s, y: y * s };
}

export interface FlowActionSpriteProps extends Omit<FlowCursorProps, 'state'> {
  /** Which action animation (cursor-actions.ts). */
  sprite: FlowActionSpriteName;
}

/**
 * One frame of one of Flow's action animations, drawn like `FlowCursor` (same
 * grid, inks and overrides). The caller picks the frame; swapping frames
 * changes only path data, never layout. Place it with `flowActionHotspot`.
 */
export function FlowActionSprite({ sprite, frame = 0, scale = 1, className, title, ref, ...rest }: FlowActionSpriteProps) {
  const titleId = useId();
  const s = snapScale(scale);
  const px = FLOW_CURSOR_SIZE * s;
  const index = flowActionFrameIndex(sprite, frame);
  const paths = flowActionPaths(sprite, index);
  const labelled = typeof title === 'string' && title.length > 0;
  const a11y = labelled ? { role: 'img', 'aria-labelledby': titleId } : { 'aria-hidden': true as const };
  return (
    <svg
      ref={ref}
      xmlns="http://www.w3.org/2000/svg"
      viewBox={`0 0 ${FLOW_CURSOR_SIZE} ${FLOW_CURSOR_SIZE}`}
      width={px}
      height={px}
      shapeRendering="crispEdges"
      pointerEvents="none"
      className={className}
      data-flow-action={sprite}
      data-frame={index}
      {...a11y}
      {...rest}
    >
      {labelled ? <title id={titleId}>{title}</title> : null}
      {paths.map(([ink, d]) => (
        <path key={ink} d={d} style={INK_STYLE[ink]} />
      ))}
    </svg>
  );
}
