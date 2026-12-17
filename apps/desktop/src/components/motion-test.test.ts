import { describe, expect, it } from 'vitest';
import { glideReport } from './motion-test';

describe('the motion test on the overlay', () => {
  it('reports the frames, the longest gap between two, and where the cursor ended', () => {
    const stamps = [0, 8.3, 16.7, 25, 41.7, 50];
    const report = glideReport(stamps, { x: 700.25, y: 440.5 }, { x: 700.25, y: 440.5 });
    expect(report.frames).toBe(6);
    expect(report.worstMs).toBeCloseTo(16.7, 5);
    expect(report.durationMs).toBe(50);
    expect(report.ended).toEqual([700.25, 440.5]);
    expect(glideReport([5], { x: 0, y: 0 }, { x: 0, y: 0 }).worstMs).toBe(0);
  });
});
