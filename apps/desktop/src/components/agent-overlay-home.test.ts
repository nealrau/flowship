import { describe, expect, it } from 'vitest';
import { EXIT_TOTAL } from './agent-fade';
import { HOME_MS, homeOf } from './agent-overlay';
import overlaySource from './agent-overlay.tsx?raw';

describe("Flow's cursor comes from the notch and goes back into it", () => {
  it('starts and ends at the middle of the notch, or the top middle of a screen without one', () => {
    expect(homeOf(1512, { x: 663.5, width: 185, height: 32 })).toEqual({ x: 756, y: 32 });
    expect(homeOf(1920, null)).toEqual({ x: 960, y: 0 });
  });

  it('glides home quickly, before the overlay leaves the screen (900 ms after the task, agent/overlay.rs ORDER_OUT_AFTER)', () => {
    expect(HOME_MS).toBeLessThanOrEqual(450);
    expect(HOME_MS + EXIT_TOTAL).toBeLessThan(900);
    // On while it glides home, and only then gone.
    expect(overlaySource).toContain('const cursorOn = Boolean((shown && parts.cursor && pos) || (homing && pos));');
    expect(overlaySource).toContain('origin: homeOf(w, notch),');
  });
});
