// Flow draws on the screen (src-tauri agent/draw.rs): the overlay layer that draws it.
//   pnpm --filter @flowship/desktop exec vitest run agent-drawings
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { abilityDefaults, demoDrawings, noDrawings, type DrawingsSnapshot } from '@/bridge/areas/abilities';
import { DRAW_MS, DRAW_STEPS, DrawingsLayer, GRID, arrowPath, boxPath, linesOf, stairs, steppedEllipse } from './agent-drawings';
import drawRust from '../../src-tauri/src/agent/draw.rs?raw';
import abilitiesRust from '../../src-tauri/src/settings/abilities.rs?raw';

/** The moves of a path, as [command, value] pairs. */
const moves = (d: string) => [...d.matchAll(/([MHVZ])\s*(-?\d*\.?\d*)/g)].map((m) => [m[1], m[2]] as const);

describe('pixel lines', () => {
  it('go across and down in steps on the grid, never on a slant', () => {
    const d = stairs([
      { x: 10, y: 10 },
      { x: 61, y: 33 },
    ]);
    expect(d).not.toMatch(/[LCQA]/);
    for (const [cmd, value] of moves(d)) if (cmd !== 'Z') expect(Number(value) % GRID).toBe(0);
    expect(d.startsWith('M10 10')).toBe(true);
    expect(d.endsWith('H62V34')).toBe(true);
  });

  it('draw a circle as a closed stepped ellipse inside its box', () => {
    const d = steppedEllipse({ x: 100, y: 50, width: 200, height: 80 });
    expect(d.endsWith('Z')).toBe(true);
    const xs = moves(d).filter(([c]) => c === 'H').map(([, v]) => Number(v));
    const ys = moves(d).filter(([c]) => c === 'V').map(([, v]) => Number(v));
    expect(Math.min(...xs)).toBeGreaterThanOrEqual(100);
    expect(Math.max(...xs)).toBeLessThanOrEqual(300);
    expect(Math.min(...ys)).toBeGreaterThanOrEqual(50);
    expect(Math.max(...ys)).toBeLessThanOrEqual(130);
  });

  it('give an arrow a head at its tip and a box stepped corners', () => {
    expect(arrowPath({ x: 0, y: 100 }, { x: 200, y: 100 }).split('M')).toHaveLength(4);
    expect(boxPath({ x: 10, y: 10, width: 40, height: 20 })).toBe('M14 10H46V12H48V14H50V26H48V28H46V30H14V28H12V26H10V14H12V12H14Z');
    expect(linesOf({ id: 'd1', kind: 'note', at: { x: 1, y: 1 }, text: 'hi' })).toBeNull();
  });
});

describe('the drawings layer', () => {
  const snapshot: DrawingsSnapshot = { ...noDrawings, drawings: demoDrawings(1512, 982), seq: 1, fillAlpha: 0.9 };

  it('draws every kind, takes no clicks, and never fills more than the app allows', () => {
    const html = renderToStaticMarkup(<DrawingsLayer snapshot={snapshot} reduced={false} w={1512} h={982} />);
    for (const kind of ['arrow', 'circle', 'box', 'highlight', 'underline', 'path', 'note', 'number']) expect(html).toContain(`data-drawing="${kind}"`);
    expect(html).toContain('pointer-events-none');
    expect(html).not.toContain('pointer-events-auto');
    expect(html).toContain('Export is in this menu');
    // A highlight is at most a quarter opaque, whatever the snapshot says.
    expect(html).toMatch(/opacity:0\.25/);
    expect(html).toContain(`flow-draw-in ${DRAW_MS}ms steps(${DRAW_STEPS}, end)`);
    expect(html).toContain('var(--mark)');
  });

  it('appears and goes at once with reduced motion, and fades when the app says so', () => {
    const still = renderToStaticMarkup(<DrawingsLayer snapshot={snapshot} reduced w={1512} h={982} />);
    expect(still).not.toContain('animation:');
    const fading = renderToStaticMarkup(<DrawingsLayer snapshot={{ ...snapshot, fading: true }} reduced={false} w={1512} h={982} />);
    expect(fading).toContain('data-fading="true"');
    expect(fading).toContain('opacity:0;transition:opacity 600ms steps(4, end)');
    expect(renderToStaticMarkup(<DrawingsLayer snapshot={noDrawings} reduced={false} w={10} h={10} />)).toBe('');
  });

  it('matches the app: the demo set, the settings defaults', () => {
    expect(demoDrawings(1512, 982)).toHaveLength((drawRust.split('pub fn demo_shapes(')[1]!.split('\n}\n')[0]!.match(/Shape::/g) ?? []).length);
    expect(abilityDefaults).toEqual({ draw: true, webSearch: true });
    expect(abilitiesRust).toContain('AbilitySettings { draw: true, web_search: true }');
  });
});
