import { describe, expect, it } from 'vitest';
import { fittsMs, glideMs, glidePoint, motionPoint } from './cursor-motion';
import vectors from '../../../../crates/flowship-core/src/motion_vectors.json';

type Point = { x: number; y: number };

/** Every frame of a move at 60 fps, from start to end. */
function frames(from: Point, to: Point) {
  const duration = glideMs(Math.hypot(to.x - from.x, to.y - from.y));
  const out: Point[] = [];
  for (let ms = 0; ms <= duration + 1000 / 60; ms += 1000 / 60) out.push(glidePoint(from, to, Math.min(1, ms / duration)));
  return { duration, out };
}

/** The distance moved in each frame. */
function steps(points: readonly Point[]): number[] {
  const out: number[] = [];
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1] as Point;
    const b = points[i] as Point;
    out.push(Math.hypot(b.x - a.x, b.y - a.y));
  }
  return out;
}

describe('cursor motion', () => {
  it('takes longer for longer trips, within limits', () => {
    expect(glideMs(0)).toBe(220);
    expect(glideMs(100)).toBe(250);
    expect(glideMs(400)).toBe(340);
    expect(glideMs(3000)).toBe(650);
  });

  it('starts where it was and ends exactly on the target', () => {
    const from = { x: 100, y: 700 };
    const to = { x: 1300, y: 120 };
    expect(glidePoint(from, to, 0)).toEqual(from);
    expect(glidePoint(from, to, 1)).toEqual(to);
  });

  it('never jumps: steps stay small at 60 fps, even across a whole screen', () => {
    const trips: [Point, Point][] = [
      [{ x: 20, y: 20 }, { x: 1490, y: 960 }],
      [{ x: 756, y: 96 }, { x: 300, y: 500 }],
      [{ x: 400, y: 400 }, { x: 430, y: 410 }],
    ];
    for (const [from, to] of trips) {
      const { duration, out } = frames(from, to);
      const distance = Math.hypot(to.x - from.x, to.y - from.y);
      const average = distance / (duration / (1000 / 60));
      const moved = steps(out);
      // The fastest frame of a minimum-jerk move is under twice the average step.
      expect(Math.max(...moved)).toBeLessThanOrEqual(2 * average + 3);
      // It settles: the last frames move a pixel or two at most.
      expect(moved.slice(-3).every((s) => s <= 3)).toBe(true);
    }
  });

  it('bows a little to one side, never backtracking', () => {
    const from = { x: 0, y: 500 };
    const to = { x: 1000, y: 500 };
    const mid = glidePoint(from, to, 0.5);
    expect(mid.x).toBe(500);
    expect(Math.abs(mid.y - 500)).toBe(36);
    const xs = frames(from, to).out.map((p) => p.x);
    expect(xs.every((x, i) => i === 0 || x >= (xs[i - 1] ?? x))).toBe(true);
  });
});


describe('the shared motion model', () => {
  it('matches the vectors the Rust pointer is tested against', () => {
    expect(vectors.length).toBeGreaterThanOrEqual(4);
    for (const v of vectors as { name: string; from: number[]; to: number[]; width: number; carry: number[]; ms: number; samples: number[][] }[]) {
      const from = { x: v.from[0]!, y: v.from[1]! };
      const to = { x: v.to[0]!, y: v.to[1]! };
      expect(fittsMs(Math.hypot(to.x - from.x, to.y - from.y), v.width)).toBeCloseTo(v.ms, 6);
      for (const [t, x, y] of v.samples) {
        const p = motionPoint(from, to, t!, { x: v.carry[0]!, y: v.carry[1]! });
        expect(p.x).toBeCloseTo(x!, 6);
        expect(p.y).toBeCloseTo(y!, 6);
      }
    }
  });

  it('lands exactly on fractional targets, never rounded', () => {
    expect(motionPoint({ x: 0.25, y: 3.5 }, { x: 812.75, y: 40.125 }, 1)).toEqual({ x: 812.75, y: 40.125 });
    const mid = motionPoint({ x: 0, y: 0 }, { x: 101, y: 0 }, 0.37);
    expect(Number.isInteger(mid.x) && Number.isInteger(mid.y)).toBe(false);
  });
});
