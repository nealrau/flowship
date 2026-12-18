/*
 * The bridge for what Flow may do beyond reading and acting in apps: draw on
 * the screen, search the web, and use the pointer for a moment when an app
 * takes no other clicks. Its settings mirror
 * src-tauri/src/settings/abilities.rs (camelCase JSON, same defaults), its
 * events carry Flow's drawings to the overlay (src-tauri agent/draw.rs), and
 * its commands clear them.
 */
import { invoke } from '@tauri-apps/api/core';

export interface AbilitySettings {
  /** Flow can draw on the screen: arrows, circles, boxes, notes and step numbers that point at things. */
  draw: boolean;
  /** Flow can search the web and read pages to answer a question. */
  webSearch: boolean;
  /** In Watch mode, Flow may use the real pointer for a moment when an app ignores every other way (a drawing in a web page). */
  realPointer: boolean;
}

export const abilityDefaults: AbilitySettings = { draw: true, webSearch: true, realPointer: true };

/** A point on the overlay, in points from the main display's top-left. */
export interface DrawPoint {
  x: number;
  y: number;
}

export interface DrawRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** What one of Flow's drawings is (`Shape` in agent/draw.rs), in overlay points. */
export type DrawShape =
  | { kind: 'arrow'; from: DrawPoint; to: DrawPoint }
  | { kind: 'circle'; rect: DrawRect }
  | { kind: 'box'; rect: DrawRect }
  | { kind: 'highlight'; rect: DrawRect }
  | { kind: 'spotlight'; rect: DrawRect }
  | { kind: 'underline'; from: DrawPoint; to: DrawPoint }
  | { kind: 'path'; points: DrawPoint[] }
  | { kind: 'note'; rect: DrawRect; text: string }
  | { kind: 'number'; at: DrawPoint; n: number };

/**
 * One of Flow's drawings (`Drawing` in agent/draw.rs): where it is, its close
 * button (the app lets the overlay take clicks there only), and how long it
 * stays, its fade included.
 */
export type Drawing = { id: string; bounds: DrawRect; close: DrawRect; lifeMs: number } & DrawShape;

/**
 * Everything drawn now. `fillAlpha`: the highlight's fill, `spotDim`: how much
 * a spotlight dims the rest, both set by the app. `clearAll`: the Clear all
 * button while several are up. `leaving` and `hover` are the page's own: the
 * drawings fading out after they went, and the one the pointer is near.
 */
export interface DrawingsSnapshot {
  drawings: Drawing[];
  seq: number;
  fillAlpha: number;
  spotDim: number;
  clearAll: DrawRect | null;
  leaving?: string[];
  hover?: string | null;
}

export const noDrawings: DrawingsSnapshot = { drawings: [], seq: 0, fillAlpha: 0.18, spotDim: 0.28, clearAll: null };

/** A web page Flow used for an answer, shown under it. */
export interface WebSource {
  title: string;
  url: string;
}

/** Events this area sends to the webviews: name to payload. */
export interface AbilityEvents {
  /** What Flow has drawn on the screen, after every change. */
  'agent-drawings': DrawingsSnapshot;
  /** The drawing the pointer is near (its close button shows), or none. */
  'agent-drawings-hover': { id: string | null };
}

/** Commands of this area, as `bridge.abilities`. */
export interface AbilityBridge {
  /** Takes every drawing off the screen (the notch's Clear, Clear all). */
  clearDrawings(): Promise<void>;
  /** Takes one drawing off the screen (its close button). */
  removeDrawing(id: string): Promise<void>;
  /** What is drawn now, for a page that just loaded. */
  drawings(): Promise<DrawingsSnapshot>;
  /** Opens a source under an answer in the default browser (public http and https pages only). */
  openSource(url: string): Promise<void>;
}

export const abilityTauri: AbilityBridge = {
  clearDrawings: () => invoke('agent_drawings_clear'),
  removeDrawing: (id) => invoke('agent_drawings_remove', { id }),
  drawings: () => invoke('agent_drawings_now'),
  openSource: (url) => invoke('agent_open_source', { url }),
};

/** A shape with its place and close button, as agent/draw.rs gives them (the close button at the top-right; an arrow's by its tail). */
export function placed(id: string, shape: DrawShape, lifeMs = 10_000, w = 1512, h = 982): Drawing {
  const box = (xs: number[], ys: number[]): DrawRect => ({ x: Math.min(...xs), y: Math.min(...ys), width: Math.max(...xs) - Math.min(...xs), height: Math.max(...ys) - Math.min(...ys) });
  let bounds: DrawRect;
  let corner: DrawPoint;
  switch (shape.kind) {
    case 'arrow': {
      bounds = box([shape.from.x, shape.to.x], [shape.from.y, shape.to.y]);
      const len = Math.max(1, Math.hypot(shape.to.x - shape.from.x, shape.to.y - shape.from.y));
      corner = { x: shape.from.x - ((shape.to.x - shape.from.x) * 16) / len, y: shape.from.y - ((shape.to.y - shape.from.y) * 16) / len };
      break;
    }
    case 'underline':
      bounds = box([shape.from.x, shape.to.x], [shape.from.y, shape.to.y]);
      corner = { x: Math.max(shape.from.x, shape.to.x) + 14, y: shape.from.y };
      break;
    case 'path':
      bounds = box(
        shape.points.map((p) => p.x),
        shape.points.map((p) => p.y),
      );
      corner = { x: bounds.x + bounds.width, y: bounds.y };
      break;
    case 'number':
      bounds = { x: shape.at.x - 13, y: shape.at.y - 13, width: 26, height: 26 };
      corner = { x: shape.at.x + 13, y: shape.at.y - 13 };
      break;
    default:
      bounds = shape.rect;
      corner = { x: bounds.x + bounds.width, y: bounds.y };
  }
  const close = { x: Math.min(Math.max(2, corner.x - 11), w - 24), y: Math.min(Math.max(2, corner.y - 11), h - 24), width: 22, height: 22 };
  return { id, bounds, close, lifeMs, ...shape } as Drawing;
}

/** The demo set of `flowship --draw-demo` (agent/draw.rs `demo_shapes`): every kind once, around the middle of a screen of this size. */
export function demoDrawings(w: number, h: number): Drawing[] {
  const cx = w / 2;
  const cy = h / 2;
  const p = (x: number, y: number) => ({ x: cx + x, y: cy + y });
  const shapes: DrawShape[] = [
    { kind: 'circle', rect: { x: cx - 102, y: cy - 31, width: 204, height: 62 } },
    { kind: 'arrow', from: p(-125, 75), to: p(-56, 22) },
    { kind: 'note', rect: { x: cx - 380, y: cy + 50, width: 170, height: 30 }, text: 'Export is in this menu' },
    { kind: 'spotlight', rect: { x: cx - 66, y: cy - 22, width: 132, height: 44 } },
    { kind: 'highlight', rect: { x: cx + 228, y: cy - 102, width: 184, height: 24 } },
    { kind: 'box', rect: { x: cx + 224, y: cy - 46, width: 192, height: 36 } },
    { kind: 'underline', from: p(230, 41), to: p(410, 41) },
    { kind: 'number', at: p(203, -90), n: 1 },
    { kind: 'number', at: p(203, -28), n: 2 },
    { kind: 'number', at: p(203, 29), n: 3 },
    { kind: 'path', points: [p(-300, 120), p(-260, 150), p(-220, 122), p(-180, 154), p(-140, 124)] },
  ];
  return shapes.map((s, i) => placed(`d${i + 1}`, s, 10_000, w, h));
}

/** Browser preview: drawings live in memory; `?draw` on the page shows the demo set, and the pointer near a drawing shows its close button. */
/** Sends one of this area's events (one overload per event, so the app's own typed emitter fits). */
export interface AbilityEmit {
  (event: 'agent-drawings', payload: AbilityEvents['agent-drawings']): void;
  (event: 'agent-drawings-hover', payload: AbilityEvents['agent-drawings-hover']): void;
}

export function abilityMock(emit: AbilityEmit): AbilityBridge {
  let now: DrawingsSnapshot = noDrawings;
  const send = (drawings: Drawing[]) => {
    now = { ...noDrawings, drawings, seq: now.seq + 1, clearAll: drawings.length >= 2 ? { x: window.innerWidth / 2 - 48, y: window.innerHeight - 124, width: 96, height: 28 } : null };
    emit('agent-drawings', now);
  };
  if (typeof location !== 'undefined' && new URLSearchParams(location.search).has('draw') && typeof window !== 'undefined') {
    setTimeout(() => send(demoDrawings(window.innerWidth, window.innerHeight)), 50);
    let hover: string | null = null;
    window.addEventListener('pointermove', (e) => {
      const near = now.drawings.find((d) => e.clientX >= d.bounds.x - 28 && e.clientX <= d.bounds.x + d.bounds.width + 28 && e.clientY >= d.bounds.y - 28 && e.clientY <= d.bounds.y + d.bounds.height + 28);
      const id = near?.id ?? null;
      if (id !== hover) emit('agent-drawings-hover', { id: (hover = id) });
    });
  }
  return {
    clearDrawings: async () => send([]),
    removeDrawing: async (id) => send(now.drawings.filter((d) => d.id !== id)),
    drawings: async () => now,
    openSource: async (url) => {
      if (/^https?:\/\//.test(url)) window.open(url, '_blank', 'noopener');
    },
  };
}
