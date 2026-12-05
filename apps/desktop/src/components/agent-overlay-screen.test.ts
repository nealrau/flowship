import { describe, expect, it } from 'vitest';
import type { AgentVisual } from '@/bridge/types';
import { meantFor, overlayScreen } from './agent-overlay';

describe('one overlay per monitor on Windows (W39)', () => {
  it('reads which monitor an overlay window covers from its route', () => {
    expect(overlayScreen('/overlay')).toBeNull();
    expect(overlayScreen('/overlay?screen=m0')).toBe('m0');
    expect(overlayScreen('/overlay?screen=m12&x=1')).toBe('m12');
    expect(overlayScreen('/overlay?other=1')).toBeNull();
  });

  it('keeps only the pictures meant for that window', () => {
    const main: AgentVisual = { active: true, mode: 'watch', cursor: { x: 10, y: 20, action: 'move' } };
    const second = { ...main, screen: 'm0' } as AgentVisual;
    // The main overlay (and macOS, where no picture has an id) takes the pictures without an id.
    expect(meantFor(main, null)).toBe(true);
    expect(meantFor(second, null)).toBe(false);
    // Another monitor's overlay takes only its own.
    expect(meantFor(second, 'm0')).toBe(true);
    expect(meantFor(second, 'm1')).toBe(false);
    expect(meantFor(main, 'm0')).toBe(false);
  });
});
