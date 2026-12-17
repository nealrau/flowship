/*
 * Flow's drawings on the screen (src-tauri agent/draw.rs): arrows, circles,
 * boxes, highlights, a spotlight, underlines, freehand lines, short notes and
 * numbered step markers, on the overlay. Only the close buttons and Clear all
 * take clicks; the app lets the window take clicks inside them alone.
 *
 * Look (color.md, the Watch ring's `mark`): clean anti-aliased vector lines,
 * a 3 px `mark` stroke over a thin `on-mark` edge so they read on light and
 * dark apps alike, round caps and joins, a filled arrowhead; a highlight is a
 * rounded box filled with `mark` at the app's `fillAlpha` (never more than a
 * quarter); a spotlight dims the rest of the screen at `spotDim` around a
 * rounded cut-out; numbers are `mark` circles with the number in the UI font;
 * notes are small rounded `mark` cards in the UI font.
 *
 * Motion (motion.md): each line draws in over 180 ms (stroke-dashoffset),
 * one after another; each drawing fades out over its last 200 ms of life, and
 * one taken away (its close button, Clear all, the task ending) fades over
 * 200 ms. Reduced motion: no draw-in; the fades stay (opacity only).
 */
import { memo, useEffect, useState, type CSSProperties, type ReactElement } from 'react';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { bridge } from '@/bridge';
import { noDrawings, type DrawPoint, type DrawRect, type Drawing, type DrawingsSnapshot } from '@/bridge/areas/abilities';

/** The draw-in of one line. */
export const DRAW_MS = 180;
/** Delay between one drawing and the next as a set draws in. */
export const STAGGER_MS = 60;
/** The fade-out (agent/draw.rs `FADE_OUT`). */
export const FADE_MS = 200;
/** The `mark` stroke, and the `on-mark` edge on each side of it. */
export const STROKE = 3;
export const EDGE = 1.25;
/** Corner radius of boxes, highlights and the spotlight's cut-out. */
export const RADIUS = 6;
/** A number marker's radius (agent/draw.rs `MARKER_R`). */
export const MARKER_R = 13;
/** The arrowhead: its length and half its width. */
const HEAD = 13;
const HEAD_HALF = 7;
/** The highest fill a highlight may have, whatever the snapshot says. */
const MAX_FILL = 0.25;
/** The most a spotlight may dim, whatever the snapshot says. */
const MAX_DIM = 0.35;

const r2 = (v: number) => Math.round(v * 100) / 100;

/** A rounded rectangle. */
export function roundRectPath(r: DrawRect, radius = RADIUS): string {
  const k = Math.max(0, Math.min(radius, r.width / 2, r.height / 2));
  const [x, y, w, h] = [r.x, r.y, r.width, r.height].map(r2) as [number, number, number, number];
  return `M${r2(x + k)} ${y}H${r2(x + w - k)}A${k} ${k} 0 0 1 ${r2(x + w)} ${r2(y + k)}V${r2(y + h - k)}A${k} ${k} 0 0 1 ${r2(x + w - k)} ${r2(y + h)}H${r2(x + k)}A${k} ${k} 0 0 1 ${x} ${r2(y + h - k)}V${r2(y + k)}A${k} ${k} 0 0 1 ${r2(x + k)} ${y}Z`;
}

/** An ellipse inside `r`, as two arcs from its left end (so it draws in from there). */
export function ellipsePath(r: DrawRect): string {
  const rx = r2(r.width / 2);
  const ry = r2(r.height / 2);
  const cy = r2(r.y + r.height / 2);
  return `M${r2(r.x)} ${cy}A${rx} ${ry} 0 1 0 ${r2(r.x + r.width)} ${cy}A${rx} ${ry} 0 1 0 ${r2(r.x)} ${cy}Z`;
}

/** A smooth line through the points (Catmull-Rom as cubic curves). */
export function smoothPath(points: DrawPoint[]): string {
  if (points.length === 0) return '';
  const p = points;
  let d = `M${r2(p[0]!.x)} ${r2(p[0]!.y)}`;
  if (p.length === 2) return `${d}L${r2(p[1]!.x)} ${r2(p[1]!.y)}`;
  for (let i = 0; i < p.length - 1; i++) {
    const a = p[Math.max(0, i - 1)]!;
    const b = p[i]!;
    const c = p[i + 1]!;
    const e = p[Math.min(p.length - 1, i + 2)]!;
    d += `C${r2(b.x + (c.x - a.x) / 6)} ${r2(b.y + (c.y - a.y) / 6)} ${r2(c.x - (e.x - b.x) / 6)} ${r2(c.y - (e.y - b.y) / 6)} ${r2(c.x)} ${r2(c.y)}`;
  }
  return d;
}

/** An arrow: the shaft up to the head's base, and the head as a filled triangle whose point is the tip. */
export function arrowParts(from: DrawPoint, to: DrawPoint): { shaft: string; head: string } {
  const len = Math.max(1, Math.hypot(to.x - from.x, to.y - from.y));
  const ux = (to.x - from.x) / len;
  const uy = (to.y - from.y) / len;
  const base = { x: to.x - ux * HEAD, y: to.y - uy * HEAD };
  const side = (s: number) => `${r2(base.x - uy * HEAD_HALF * s)} ${r2(base.y + ux * HEAD_HALF * s)}`;
  // The shaft stops just inside the head, so their joint never shows.
  const end = { x: base.x + ux * 2, y: base.y + uy * 2 };
  return { shaft: `M${r2(from.x)} ${r2(from.y)}L${r2(end.x)} ${r2(end.y)}`, head: `M${r2(to.x)} ${r2(to.y)}L${side(1)}L${side(-1)}Z` };
}

/** The stroked line of one drawing, or null for the ones drawn otherwise (notes, numbers, the spotlight's dim). */
export function linesOf(d: Drawing): string | null {
  switch (d.kind) {
    case 'arrow':
      return arrowParts(d.from, d.to).shaft;
    case 'circle':
      return ellipsePath(d.rect);
    case 'box':
    case 'highlight':
      return roundRectPath(d.rect);
    case 'spotlight':
      return roundRectPath(d.rect, RADIUS + 4);
    case 'underline':
      return smoothPath([d.from, d.to]);
    case 'path':
      return smoothPath(d.points);
    default:
      return null;
  }
}

/* ------------------------------------------------------------- the feed */

/** What the page shows: what is drawn, the drawings fading out after they went, and the one the pointer is near. */
let current: DrawingsSnapshot = noDrawings;
let leaving: Drawing[] = [];
let hover: string | null = null;
/** When each drawing came (ms), so one that leaves at the end of its own fade is not faded twice. */
const arrived = new Map<string, number>();
let view: DrawingsSnapshot = noDrawings;
const listeners = new Set<(s: DrawingsSnapshot) => void>();

function notify() {
  view = leaving.length || hover ? { ...current, drawings: [...current.drawings, ...leaving], leaving: leaving.map((d) => d.id), hover } : current;
  listeners.forEach((l) => l(view));
}

/** A new snapshot: drawings that went fade out for `FADE_MS` (unless they had already faded at the end of their life). */
export function receive(s: DrawingsSnapshot, now = Date.now()) {
  // An older snapshot arriving late never replaces a newer one.
  if (s.seq < current.seq) return;
  const ids = new Set(s.drawings.map((d) => d.id));
  const gone = current.drawings.filter((d) => !ids.has(d.id) && now - (arrived.get(d.id) ?? now) < d.lifeMs - FADE_MS);
  for (const d of current.drawings) if (!ids.has(d.id)) arrived.delete(d.id);
  for (const d of s.drawings) if (!arrived.has(d.id)) arrived.set(d.id, now);
  leaving = [...leaving.filter((d) => !ids.has(d.id)), ...gone];
  if (gone.length && typeof window !== 'undefined') {
    setTimeout(() => {
      leaving = leaving.filter((d) => !gone.includes(d));
      notify();
    }, FADE_MS);
  }
  if (hover && !ids.has(hover)) hover = null;
  current = s;
  notify();
}

if (typeof window !== 'undefined') {
  const off = bridge.on('agent-drawings', (s) => receive(s));
  const offHover = bridge.on('agent-drawings-hover', (h) => {
    hover = h.id;
    notify();
  });
  import.meta.hot?.dispose(() => {
    off();
    offHover();
  });
  // A page that loads while something is drawn gets it at once.
  void bridge.abilities
    ?.drawings()
    .then((s) => {
      if (s.seq >= current.seq) receive(s);
    })
    .catch(() => {});
}

/** What the page shows now (for tests and the overlay). */
export function drawingsNow(): DrawingsSnapshot {
  return view;
}

/** What Flow has drawn now, with what is fading out. */
export function useDrawings(): DrawingsSnapshot {
  const [snapshot, setSnapshot] = useState(view);
  useEffect(() => {
    listeners.add(setSnapshot);
    setSnapshot(view);
    return () => {
      listeners.delete(setSnapshot);
    };
  }, []);
  return snapshot;
}

/* ------------------------------------------------------------- drawing */

const INK = 'var(--on-mark)';
const MARK = 'var(--mark)';
const KEYFRAMES =
  '@keyframes flow-draw-in{from{stroke-dashoffset:1}to{stroke-dashoffset:0}}' +
  '@keyframes flow-appear{from{opacity:0}to{opacity:1}}' +
  '@keyframes flow-expire{from{opacity:1}to{opacity:0}}' +
  '@keyframes flow-leave{from{opacity:1}to{opacity:0}}';

/** A drawing's own fade: over its last `FADE_MS` of life, or now when it was taken away. */
function lifeStyle(d: Drawing, gone: boolean): CSSProperties {
  if (gone) return { animation: `flow-leave ${FADE_MS}ms linear forwards` };
  return { animation: `flow-expire ${FADE_MS}ms linear ${Math.max(0, d.lifeMs - FADE_MS)}ms forwards` };
}

function drawIn(index: number, reduced: boolean): CSSProperties | undefined {
  if (reduced) return undefined;
  return { strokeDasharray: 1, animation: `flow-draw-in ${DRAW_MS}ms cubic-bezier(0.2, 0, 0, 1) ${index * STAGGER_MS}ms both` };
}

function appear(index: number, reduced: boolean, after = 0): CSSProperties | undefined {
  if (reduced) return undefined;
  return { animation: `flow-appear ${DRAW_MS}ms ease-out ${index * STAGGER_MS + after}ms both` };
}

/** A line: the `on-mark` edge under the `mark` stroke, both drawn in together. */
function Stroke({ d, width = STROKE, style }: { d: string; width?: number; style?: CSSProperties }) {
  return (
    <>
      <path d={d} pathLength={1} fill="none" strokeWidth={width + 2 * EDGE} strokeLinecap="round" strokeLinejoin="round" style={{ stroke: INK, strokeOpacity: 0.85, ...style }} />
      <path d={d} pathLength={1} fill="none" strokeWidth={width} strokeLinecap="round" strokeLinejoin="round" style={{ stroke: MARK, ...style }} />
    </>
  );
}

const Lines = memo(function Lines({ d, index, reduced, fillAlpha, spotDim, gone, w, h }: { d: Drawing; index: number; reduced: boolean; fillAlpha: number; spotDim: number; gone: boolean; w: number; h: number }) {
  const lines = linesOf(d);
  if (!lines) return null;
  const style = drawIn(index, reduced);
  return (
    <g data-drawing={d.kind} data-drawing-id={d.id} style={lifeStyle(d, gone)}>
      {d.kind === 'spotlight' && (
        // The cap is on fill-opacity: the fade-in animates opacity, and can never raise the dim.
        <path d={`M0 0H${w}V${h}H0Z${lines}`} fillRule="evenodd" style={{ fill: '#000', fillOpacity: Math.min(spotDim, MAX_DIM), ...appear(0, reduced) }} data-spotlight-dim />
      )}
      {d.kind === 'highlight' && <path d={lines} style={{ fill: MARK, fillOpacity: Math.min(fillAlpha, MAX_FILL), ...appear(index, reduced) }} />}
      <Stroke d={lines} width={d.kind === 'highlight' || d.kind === 'spotlight' ? 2 : STROKE} style={style} />
      {d.kind === 'arrow' && (
        <path d={arrowParts(d.from, d.to).head} strokeWidth={2 * EDGE} strokeLinejoin="round" style={{ fill: MARK, stroke: INK, strokeOpacity: 0.85, paintOrder: 'stroke', ...appear(index, reduced, DRAW_MS * 0.7) }} />
      )}
    </g>
  );
});

function Tag({ d, index, reduced, gone }: { d: Extract<Drawing, { kind: 'note' | 'number' }>; index: number; reduced: boolean; gone: boolean }): ReactElement {
  const life = lifeStyle(d, gone);
  const base: CSSProperties = { background: MARK, color: INK, boxShadow: `0 0 0 ${EDGE}px color-mix(in srgb, ${INK} 85%, transparent), 0 2px 8px rgb(0 0 0 / 0.25)` };
  if (d.kind === 'number') {
    return (
      <div aria-hidden className="fixed" style={{ left: d.at.x - MARKER_R, top: d.at.y - MARKER_R, ...life }} data-drawing="number" data-drawing-id={d.id}>
        <div className="flex items-center justify-center rounded-full font-sans text-[13px] font-semibold leading-none tabular-nums" style={{ ...base, width: 2 * MARKER_R, height: 2 * MARKER_R, ...appear(index, reduced) }}>
          {d.n}
        </div>
      </div>
    );
  }
  return (
    <div aria-hidden className="fixed" style={{ left: d.rect.x, top: d.rect.y, width: d.rect.width, ...life }} data-drawing="note" data-drawing-id={d.id}>
      <div className="rounded-lg px-[10px] py-[6px] font-sans text-[13px] font-medium leading-[18px] [overflow-wrap:anywhere]" style={{ ...base, ...appear(index, reduced) }}>
        {d.text}
      </div>
    </div>
  );
}

/** A drawing's close button: a round dark button with the pixel X, at the place the app takes clicks for it. */
function CloseButton({ d, shown }: { d: Drawing; shown: boolean }) {
  return (
    <button
      type="button"
      aria-label="Close this drawing"
      tabIndex={-1}
      className="pointer-events-auto fixed flex items-center justify-center rounded-full p-0"
      // It fades with its drawing at the end of the drawing's life.
      style={{ left: d.close.x, top: d.close.y, width: d.close.width, height: d.close.height, background: INK, color: MARK, boxShadow: `0 0 0 1px ${MARK}`, opacity: shown ? 1 : 0, transition: 'opacity 120ms linear', ...lifeStyle(d, false) }}
      onClick={() => void bridge.abilities.removeDrawing(d.id).catch(() => undefined)}
      data-drawing-close={d.id}
      data-shown={shown ? 'true' : 'false'}
    >
      <PixelIcon name="close" size={16} />
    </button>
  );
}

function ClearAll({ at }: { at: DrawRect }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      className="pointer-events-auto fixed flex items-center justify-center gap-1 rounded-full pl-2 pr-3 font-sans text-[12px] font-medium leading-none"
      style={{ left: at.x, top: at.y, width: at.width, height: at.height, background: INK, color: MARK, boxShadow: `0 0 0 1px ${MARK}, 0 2px 8px rgb(0 0 0 / 0.25)` }}
      onClick={() => void bridge.abilities.clearDrawings().catch(() => undefined)}
      data-drawings-clear-all
    >
      <PixelIcon name="close" size={16} />
      Clear all
    </button>
  );
}

/** Flow's drawings, full screen; only their close buttons and Clear all take clicks. */
export function DrawingsLayer({ snapshot, reduced, w, h }: { snapshot: DrawingsSnapshot; reduced: boolean; w: number; h: number }) {
  if (snapshot.drawings.length === 0) return null;
  const leavingIds = new Set(snapshot.leaving ?? []);
  // The spotlight's dim goes under every other drawing.
  const ordered = [...snapshot.drawings].sort((a, b) => Number(b.kind === 'spotlight') - Number(a.kind === 'spotlight'));
  const live = snapshot.drawings.filter((d) => !leavingIds.has(d.id));
  return (
    <div aria-hidden={false} className="pointer-events-none fixed inset-0" data-agent-drawings={live.length}>
      <style>{KEYFRAMES}</style>
      <svg className="pointer-events-none fixed inset-0 block" width={w} height={h} viewBox={`0 0 ${w} ${h}`} shapeRendering="geometricPrecision">
        {ordered.map((d, i) => (
          <Lines key={d.id} d={d} index={i} reduced={reduced} fillAlpha={snapshot.fillAlpha} spotDim={snapshot.spotDim} gone={leavingIds.has(d.id)} w={w} h={h} />
        ))}
      </svg>
      {ordered.map((d, i) => (d.kind === 'note' || d.kind === 'number' ? <Tag key={d.id} d={d} index={i} reduced={reduced} gone={leavingIds.has(d.id)} /> : null))}
      {live.map((d) => (
        <CloseButton key={d.id} d={d} shown={d.kind === 'note' || snapshot.hover === d.id} />
      ))}
      {snapshot.clearAll && live.length > 1 && <ClearAll at={snapshot.clearAll} />}
    </div>
  );
}
