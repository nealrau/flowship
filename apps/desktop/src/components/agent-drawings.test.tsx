// Flow draws on the screen (src-tauri agent/draw.rs): the overlay layer that draws it.
//   pnpm --filter @flowship/desktop exec vitest run agent-drawings
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { abilityDefaults, demoDrawings, noDrawings, placed, type DrawingsSnapshot } from '@/bridge/areas/abilities';
import { DRAW_MS, DrawingsLayer, FADE_MS, MARKER_R, STROKE, arrowParts, drawingsNow, ellipsePath, linesOf, receive, roundRectPath, smoothPath } from './agent-drawings';
import drawRust from '../../src-tauri/src/agent/draw.rs?raw';
import abilitiesRust from '../../src-tauri/src/settings/abilities.rs?raw';

describe('vector lines', () => {
  it('are smooth curves, not stair steps', () => {
    const d = smoothPath([
      { x: 10, y: 10 },
      { x: 60, y: 40 },
      { x: 110, y: 12 },
    ]);
    expect(d.startsWith('M10 10C')).toBe(true);
    expect(d).not.toMatch(/[HV]/);
    expect(smoothPath([{ x: 0, y: 0 }, { x: 5.5, y: 3 }])).toBe('M0 0L5.5 3');
  });

  it('round the corners of boxes and draw circles as true ellipses', () => {
    const box = roundRectPath({ x: 10, y: 20, width: 100, height: 40 });
    expect(box).toBe('M16 20H104A6 6 0 0 1 110 26V54A6 6 0 0 1 104 60H16A6 6 0 0 1 10 54V26A6 6 0 0 1 16 20Z');
    expect(ellipsePath({ x: 100, y: 50, width: 200, height: 80 })).toBe('M100 90A100 40 0 1 0 300 90A100 40 0 1 0 100 90Z');
  });

  it('give an arrow a filled head whose point is the tip, and a shaft that ends inside it', () => {
    const { shaft, head } = arrowParts({ x: 0, y: 100 }, { x: 200, y: 100 });
    expect(head.startsWith('M200 100L187 107L187 93Z')).toBe(true);
    expect(shaft).toBe('M0 100L189 100');
    expect(linesOf(placed('d1', { kind: 'note', rect: { x: 1, y: 1, width: 50, height: 30 }, text: 'hi' }))).toBeNull();
  });
});

describe('the drawings layer', () => {
  const snapshot: DrawingsSnapshot = { ...noDrawings, drawings: demoDrawings(1512, 982), seq: 1, fillAlpha: 0.9, spotDim: 0.9, clearAll: { x: 708, y: 858, width: 96, height: 28 } };
  const html = renderToStaticMarkup(<DrawingsLayer snapshot={snapshot} reduced={false} w={1512} h={982} />);

  it('draws every kind with clean anti-aliased strokes in mark over a thin dark edge', () => {
    for (const kind of ['arrow', 'circle', 'box', 'highlight', 'spotlight', 'underline', 'path', 'note', 'number']) expect(html).toContain(`data-drawing="${kind}"`);
    // The lines are anti-aliased; only the pixel X icon keeps its crisp pixels.
    const lines = html.split('</svg>')[0]!;
    expect(lines).not.toContain('crispEdges');
    expect(lines).toContain('shape-rendering="geometricPrecision"');
    expect(html).toContain('stroke-linecap="round"');
    expect(html).toContain('stroke-linejoin="round"');
    expect(html).toContain(`stroke-width="${STROKE}"`);
    expect(html).toContain('stroke:var(--mark)');
    expect(html).toContain('stroke:var(--on-mark)');
    expect(html).toContain('Export is in this menu');
    // Numbers and notes are in the UI font, never the pixel font.
    expect(html).not.toContain('font-pixel');
    expect(html).toContain(`width:${2 * MARKER_R}px`);
  });

  it('never fills or dims more than allowed, whatever the snapshot says', () => {
    // A highlight is at most a quarter opaque; a spotlight's dim at most 0.35, with a cut-out (even-odd).
    // The caps are on fill-opacity, which the fade-in (an opacity animation) never raises.
    expect(html).toMatch(/fill:var\(--mark\);fill-opacity:0\.25;animation:flow-appear/);
    expect(html).toMatch(/fill-rule="evenodd" style="fill:#000;fill-opacity:0\.35;animation:flow-appear/);
  });

  it('draws in over 180 ms, fades each drawing in its last 200 ms, and has no draw-in with reduced motion', () => {
    expect(DRAW_MS).toBe(180);
    expect(FADE_MS).toBe(200);
    expect(html).toContain(`flow-draw-in ${DRAW_MS}ms`);
    expect(html).toContain('stroke-dasharray:1');
    expect(html).toContain(`flow-expire ${FADE_MS}ms linear ${10_000 - FADE_MS}ms forwards`);
    const still = renderToStaticMarkup(<DrawingsLayer snapshot={snapshot} reduced w={1512} h={982} />);
    expect(still).not.toContain('flow-draw-in ');
    expect(still).not.toContain('flow-appear ');
    expect(renderToStaticMarkup(<DrawingsLayer snapshot={noDrawings} reduced={false} w={10} h={10} />)).toBe('');
  });

  it('gives each drawing a close button where the app takes clicks, shown near it and always on notes, and Clear all with several', () => {
    const buttons = [...html.matchAll(/data-drawing-close="(d\d+)" data-shown="(true|false)"/g)];
    expect(buttons).toHaveLength(snapshot.drawings.length);
    const note = snapshot.drawings.find((d) => d.kind === 'note')!;
    for (const [, id, shown] of buttons) expect(shown).toBe(id === note.id ? 'true' : 'false');
    // Only the buttons take clicks.
    expect(html.match(/pointer-events-auto/g)).toHaveLength(snapshot.drawings.length + 1);
    expect(html).toContain(`left:${note.close.x}px;top:${note.close.y}px;width:22px;height:22px`);
    // A close button fades with its drawing at the end of its life.
    expect(html).toMatch(new RegExp(`transition:opacity 120ms linear;animation:flow-expire ${FADE_MS}ms linear ${10_000 - FADE_MS}ms forwards" data-drawing-close="${note.id}"`));
    expect(html).toContain('data-drawings-clear-all');
    expect(html).toContain('Clear all');
    // The X is the pixel close icon (an svg path), not a letter or an emoji.
    expect(html).toMatch(/aria-label="Close this drawing"[^>]*><svg/);
    const hovered = renderToStaticMarkup(<DrawingsLayer snapshot={{ ...snapshot, hover: 'd1' }} reduced={false} w={1512} h={982} />);
    expect(hovered).toContain('data-drawing-close="d1" data-shown="true"');
    const one = renderToStaticMarkup(<DrawingsLayer snapshot={{ ...snapshot, drawings: snapshot.drawings.slice(0, 1) }} reduced={false} w={1512} h={982} />);
    expect(one).not.toContain('Clear all');
  });

  it('fades a drawing that was taken away for 200 ms, without a close button', () => {
    const leaving = renderToStaticMarkup(<DrawingsLayer snapshot={{ ...snapshot, leaving: ['d2'] }} reduced={false} w={1512} h={982} />);
    expect(leaving).toMatch(/data-drawing-id="d2" style="animation:flow-leave 200ms linear forwards"/);
    expect(leaving).not.toContain('data-drawing-close="d2"');
  });

  it('matches the app: every kind in the demo, the settings defaults, the limits', () => {
    expect(new Set(demoDrawings(1512, 982).map((d) => d.kind)).size).toBe(9);
    expect(drawRust).toContain('pub const MARKER_R: f64 = 13.0;');
    expect(drawRust).toContain('pub const FADE_OUT: Duration = Duration::from_millis(200);');
    expect(abilityDefaults).toEqual({ draw: true, webSearch: true, realPointer: true });
    expect(abilitiesRust).toContain('AbilitySettings { draw: true, web_search: true, real_pointer: true }');
  });
});

describe('the feed', () => {
  it('keeps a drawing that was taken away for its fade, but not one that had already faded at the end of its life', () => {
    const a = placed('a1', { kind: 'box', rect: { x: 10, y: 10, width: 50, height: 20 } }, 5000);
    const b = placed('b1', { kind: 'box', rect: { x: 100, y: 10, width: 50, height: 20 } }, 5000);
    receive({ ...noDrawings, drawings: [a, b], seq: 100 }, 1_000);
    expect(drawingsNow().drawings.map((d) => d.id)).toEqual(['a1', 'b1']);
    // a1's close button after one second: it stays for its fade, marked leaving.
    receive({ ...noDrawings, drawings: [b], seq: 101 }, 2_000);
    expect(drawingsNow().drawings.map((d) => d.id)).toEqual(['b1', 'a1']);
    expect(drawingsNow().leaving).toEqual(['a1']);
    // b1 left at the end of its life: it had faded already, so it is not kept.
    receive({ ...noDrawings, drawings: [], seq: 102 }, 6_000);
    expect(drawingsNow().leaving).toEqual(['a1']);
    // An older snapshot never replaces a newer one.
    receive({ ...noDrawings, drawings: [b], seq: 50 }, 6_100);
    expect(drawingsNow().drawings.map((d) => d.id)).not.toContain('b1');
  });
});
