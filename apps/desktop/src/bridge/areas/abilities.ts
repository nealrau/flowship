/*
 * The bridge for what Flow may do beyond reading and acting in apps: draw on
 * the screen and search the web. Its settings mirror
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
}

export const abilityDefaults: AbilitySettings = { draw: true, webSearch: true };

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

/** One of Flow's drawings (`Drawing` in agent/draw.rs). */
export type Drawing = { id: string } & (
  | { kind: 'arrow'; from: DrawPoint; to: DrawPoint }
  | { kind: 'circle'; rect: DrawRect }
  | { kind: 'box'; rect: DrawRect }
  | { kind: 'highlight'; rect: DrawRect }
  | { kind: 'underline'; from: DrawPoint; to: DrawPoint }
  | { kind: 'path'; points: DrawPoint[] }
  | { kind: 'note'; at: DrawPoint; text: string }
  | { kind: 'number'; at: DrawPoint; n: number }
);

/** Everything drawn now. `fading`: on its way out. `fillAlpha`: the highlight's fill, set by the app. */
export interface DrawingsSnapshot {
  drawings: Drawing[];
  fading: boolean;
  seq: number;
  fillAlpha: number;
}

export const noDrawings: DrawingsSnapshot = { drawings: [], fading: false, seq: 0, fillAlpha: 0.18 };

/** A web page Flow used for an answer, shown under it. */
export interface WebSource {
  title: string;
  url: string;
}

/** Events this area sends to the webviews: name to payload. */
export interface AbilityEvents {
  /** What Flow has drawn on the screen, after every change. */
  'agent-drawings': DrawingsSnapshot;
}

/** Commands of this area, as `bridge.abilities`. */
export interface AbilityBridge {
  /** Takes every drawing off the screen (the notch's Clear). */
  clearDrawings(): Promise<void>;
  /** What is drawn now, for a page that just loaded. */
  drawings(): Promise<DrawingsSnapshot>;
  /** Opens a source under an answer in the default browser (public http and https pages only). */
  openSource(url: string): Promise<void>;
}

export const abilityTauri: AbilityBridge = {
  clearDrawings: () => invoke('agent_drawings_clear'),
  drawings: () => invoke('agent_drawings_now'),
  openSource: (url) => invoke('agent_open_source', { url }),
};

/** The demo set of `flowship --draw-demo`, for a screen of this size (agent/draw.rs `demo_shapes`). */
export function demoDrawings(w: number, h: number): Drawing[] {
  const cx = w / 2;
  const cy = h / 2;
  const p = (x: number, y: number) => ({ x, y });
  return [
    { id: 'd1', kind: 'circle', rect: { x: cx - 130, y: cy - 50, width: 260, height: 100 } },
    { id: 'd2', kind: 'arrow', from: p(cx - 340, cy + 150), to: p(cx - 140, cy + 20) },
    { id: 'd3', kind: 'note', at: p(cx - 420, cy + 160), text: 'Export is in this menu' },
    { id: 'd4', kind: 'number', at: p(cx + 200, cy - 90), n: 1 },
    { id: 'd5', kind: 'number', at: p(cx + 200, cy - 30), n: 2 },
    { id: 'd6', kind: 'number', at: p(cx + 200, cy + 30), n: 3 },
    { id: 'd7', kind: 'highlight', rect: { x: cx + 230, y: cy - 106, width: 180, height: 32 } },
    { id: 'd8', kind: 'box', rect: { x: cx + 230, y: cy - 46, width: 180, height: 32 } },
    { id: 'd9', kind: 'underline', from: p(cx + 230, cy + 46), to: p(cx + 410, cy + 46) },
    { id: 'd10', kind: 'path', points: [p(cx - 100, cy + 90), p(cx - 60, cy + 120), p(cx - 20, cy + 92), p(cx + 20, cy + 124), p(cx + 60, cy + 94)] },
  ];
}

/** Browser preview: drawings live in memory; `?draw` on the page shows the demo set. */
export function abilityMock(emit: <K extends keyof AbilityEvents>(event: K, payload: AbilityEvents[K]) => void): AbilityBridge {
  let now: DrawingsSnapshot = noDrawings;
  if (typeof location !== 'undefined' && new URLSearchParams(location.search).has('draw') && typeof window !== 'undefined') {
    now = { ...noDrawings, drawings: demoDrawings(window.innerWidth, window.innerHeight), seq: 1 };
    setTimeout(() => emit('agent-drawings', now), 50);
  }
  return {
    clearDrawings: async () => {
      now = { ...noDrawings, seq: now.seq + 1 };
      emit('agent-drawings', now);
    },
    drawings: async () => now,
    openSource: async (url) => {
      if (/^https?:\/\//.test(url)) window.open(url, '_blank', 'noopener');
    },
  };
}
