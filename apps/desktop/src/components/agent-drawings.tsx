/*
 * Flow's drawings on the screen (src-tauri agent/draw.rs): arrows, circles,
 * boxes, highlights, underlines, freehand lines, short notes and numbered
 * step markers, on the click-through overlay. Everything here has
 * pointer-events none; nothing takes a click.
 *
 * Look (color.md, the Watch ring's `mark`): strokes are `mark` yellow on a
 * wider `on-mark` ink edge, so they read on light and dark apps alike; curves
 * and lines are drawn on a 2 px grid in stair steps, like the ring's corners;
 * a highlight is `mark` at the app's `fillAlpha` (never more), so what is
 * under it stays readable; notes and numbers are `mark` tags with ink text in
 * the pixel font. Nothing else is filled.
 *
 * Motion (motion.md): each drawing draws in over 360 ms in six steps, one
 * after another, and the set fades out in four steps when the app says it is
 * fading. Reduced motion: they appear and go at once.
 */
import { memo, useEffect, useState, type CSSProperties, type ReactElement } from 'react';
import { bridge } from '@/bridge';
import { noDrawings, type DrawPoint, type DrawRect, type Drawing, type DrawingsSnapshot } from '@/bridge/areas/abilities';

/** The grid every line snaps to, in points. */
export const GRID = 2;
/** The draw-in, in steps. */
export const DRAW_MS = 360;
export const DRAW_STEPS = 6;
/** Delay between one drawing and the next as a set draws in. */
export const STAGGER_MS = 90;
export const FADE_MS = 600;

const snap = (v: number) => Math.round(v / GRID) * GRID;

/** A stair-step path through the points: each step goes across, then down (pixel art, no diagonal edges). */
export function stairs(points: DrawPoint[], close = false): string {
  if (points.length === 0) return '';
  const pts = points.map((p) => ({ x: snap(p.x), y: snap(p.y) }));
  let d = `M${pts[0]!.x} ${pts[0]!.y}`;
  const step = (a: DrawPoint, b: DrawPoint) => {
    if (a.x === b.x && a.y === b.y) return;
    // Long runs are broken into 2 px steps so a slope reads as stairs, not one corner.
    const n = Math.max(1, Math.round(Math.min(Math.abs(b.x - a.x), Math.abs(b.y - a.y)) / GRID));
    for (let i = 1; i <= n; i++) {
      const x = snap(a.x + ((b.x - a.x) * i) / n);
      const y = snap(a.y + ((b.y - a.y) * i) / n);
      d += `H${x}V${y}`;
    }
  };
  for (let i = 1; i < pts.length; i++) step(pts[i - 1]!, pts[i]!);
  if (close && pts.length > 2) {
    step(pts[pts.length - 1]!, pts[0]!);
    d += 'Z';
  }
  return d;
}

/** An ellipse inside `r`, as stair steps on the grid. */
export function steppedEllipse(r: DrawRect): string {
  const cx = r.x + r.width / 2;
  const cy = r.y + r.height / 2;
  const rx = Math.max(GRID, r.width / 2);
  const ry = Math.max(GRID, r.height / 2);
  // Enough points that neighbours are about a grid step or two apart.
  const n = Math.min(240, Math.max(24, Math.round((Math.PI * (rx + ry)) / (GRID * 3))));
  const points = Array.from({ length: n }, (_, i) => {
    const a = (i / n) * Math.PI * 2;
    return { x: cx + rx * Math.cos(a), y: cy + ry * Math.sin(a) };
  });
  return stairs(points, true);
}

/** An arrow: the shaft in stairs, and a head of two short strokes at the tip. */
export function arrowPath(from: DrawPoint, to: DrawPoint): string {
  const angle = Math.atan2(to.y - from.y, to.x - from.x);
  const head = 14;
  const wing = (turn: number) => ({ x: to.x - head * Math.cos(angle + turn), y: to.y - head * Math.sin(angle + turn) });
  const tip = { x: snap(to.x), y: snap(to.y) };
  return `${stairs([from, to])} ${stairs([wing(Math.PI / 5), tip])} ${stairs([wing(-Math.PI / 5), tip])}`;
}

/** A box outline with stepped corners, as the target outline draws. */
export function boxPath(r: DrawRect): string {
  const x = snap(r.x);
  const y = snap(r.y);
  const w = Math.max(GRID * 4, snap(r.width));
  const h = Math.max(GRID * 4, snap(r.height));
  return `M${x + 4} ${y}H${x + w - 4}V${y + 2}H${x + w - 2}V${y + 4}H${x + w}V${y + h - 4}H${x + w - 2}V${y + h - 2}H${x + w - 4}V${y + h}H${x + 4}V${y + h - 2}H${x + 2}V${y + h - 4}H${x}V${y + 4}H${x + 2}V${y + 2}H${x + 4}Z`;
}

/** The lines of one drawing, or null for the ones drawn as tags. */
export function linesOf(d: Drawing): string | null {
  switch (d.kind) {
    case 'arrow':
      return arrowPath(d.from, d.to);
    case 'circle':
      return steppedEllipse(d.rect);
    case 'box':
      return boxPath(d.rect);
    case 'underline':
      return stairs([d.from, d.to]);
    case 'path':
      return stairs(d.points);
    case 'highlight':
      return boxPath(d.rect);
    default:
      return null;
  }
}

/* ------------------------------------------------------------- the feed */

let current: DrawingsSnapshot = noDrawings;
const listeners = new Set<(s: DrawingsSnapshot) => void>();
const receive = (s: DrawingsSnapshot) => {
  // An older snapshot arriving late never replaces a newer one.
  if (s.seq < current.seq && s.drawings.length === 0 && current.drawings.length === 0) return;
  current = s;
  listeners.forEach((l) => l(s));
};
if (typeof window !== 'undefined') {
  const off = bridge.on('agent-drawings', receive);
  import.meta.hot?.dispose(off);
  // A page that loads while something is drawn gets it at once.
  void bridge.abilities
    ?.drawings()
    .then((s) => {
      if (s.seq >= current.seq) receive(s);
    })
    .catch(() => {});
}

/** What Flow has drawn now. */
export function useDrawings(): DrawingsSnapshot {
  const [snapshot, setSnapshot] = useState(current);
  useEffect(() => {
    listeners.add(setSnapshot);
    setSnapshot(current);
    return () => {
      listeners.delete(setSnapshot);
    };
  }, []);
  return snapshot;
}

/* ------------------------------------------------------------- drawing */

const INK = 'var(--on-mark)';
const MARK = 'var(--mark)';

function drawIn(index: number, reduced: boolean): CSSProperties | undefined {
  if (reduced) return undefined;
  return { animation: `flow-draw-in ${DRAW_MS}ms steps(${DRAW_STEPS}, end) ${index * STAGGER_MS}ms both` };
}

function popIn(index: number, reduced: boolean): CSSProperties | undefined {
  if (reduced) return undefined;
  return { animation: `flow-pop-in ${DRAW_MS}ms steps(3, end) ${index * STAGGER_MS}ms both` };
}

const Lines = memo(function Lines({ d, index, reduced, fillAlpha }: { d: Drawing; index: number; reduced: boolean; fillAlpha: number }) {
  const lines = linesOf(d);
  if (!lines) return null;
  const style = drawIn(index, reduced);
  return (
    <g data-drawing={d.kind} data-drawing-id={d.id}>
      {d.kind === 'highlight' && (
        <rect x={snap(d.rect.x)} y={snap(d.rect.y)} width={snap(d.rect.width)} height={snap(d.rect.height)} style={{ fill: MARK, opacity: Math.min(fillAlpha, 0.25) }} />
      )}
      {d.kind !== 'highlight' && <path d={lines} pathLength={100} fill="none" strokeWidth={6} strokeLinejoin="miter" strokeLinecap="square" style={{ stroke: INK, ...style }} />}
      <path d={lines} pathLength={100} fill="none" strokeWidth={d.kind === 'highlight' ? 2 : 3} strokeLinejoin="miter" strokeLinecap="square" style={{ stroke: MARK, ...style }} />
    </g>
  );
});

function Tag({ d, index, reduced }: { d: Extract<Drawing, { kind: 'note' | 'number' }>; index: number; reduced: boolean }): ReactElement {
  const base: CSSProperties = { background: MARK, color: INK, boxShadow: `0 0 0 2px ${INK}, 2px 2px 0 2px ${INK}`, ...popIn(index, reduced) };
  if (d.kind === 'number') {
    return (
      <div aria-hidden className="fixed flex h-7 w-7 items-center justify-center font-pixel text-[16px] leading-none" style={{ ...base, left: Math.round(d.at.x) - 14, top: Math.round(d.at.y) - 14 }} data-drawing="number" data-drawing-id={d.id}>
        {d.n}
      </div>
    );
  }
  return (
    <div aria-hidden className="fixed max-w-[280px] px-2 py-1 font-pixel text-[15px] leading-5" style={{ ...base, left: Math.round(d.at.x), top: Math.round(d.at.y) }} data-drawing="note" data-drawing-id={d.id}>
      {d.text}
    </div>
  );
}

/** Flow's drawings, full screen, click-through. */
export function DrawingsLayer({ snapshot, reduced, w, h }: { snapshot: DrawingsSnapshot; reduced: boolean; w: number; h: number }) {
  if (snapshot.drawings.length === 0) return null;
  const fading: CSSProperties = snapshot.fading ? { opacity: 0, transition: reduced ? 'none' : `opacity ${FADE_MS}ms steps(4, end)` } : { opacity: 1 };
  return (
    <div aria-hidden className="pointer-events-none fixed inset-0" style={fading} data-agent-drawings={snapshot.drawings.length} data-fading={snapshot.fading ? 'true' : 'false'}>
      <style>{'@keyframes flow-draw-in{from{stroke-dasharray:100;stroke-dashoffset:100}to{stroke-dasharray:100;stroke-dashoffset:0}}@keyframes flow-pop-in{from{opacity:0;transform:scale(0.5)}to{opacity:1;transform:scale(1)}}'}</style>
      <svg className="pointer-events-none fixed inset-0 block" width={w} height={h} viewBox={`0 0 ${w} ${h}`} shapeRendering="crispEdges">
        {snapshot.drawings.map((d, i) => (
          <Lines key={d.id} d={d} index={i} reduced={reduced} fillAlpha={snapshot.fillAlpha} />
        ))}
      </svg>
      {snapshot.drawings.map((d, i) => (d.kind === 'note' || d.kind === 'number' ? <Tag key={d.id} d={d} index={i} reduced={reduced} /> : null))}
    </div>
  );
}
