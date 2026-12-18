/*
 * A plot's geometry: ranges that show the curve, round ticks, and the curves
 * themselves cut where they leave the frame or jump.
 */
import type { Line, Pt } from './geometry';

export interface PlotSpec {
  fns: ((x: number) => number)[];
  x: unknown;
  y: unknown;
  points: { x: number; y: number }[];
  w: number;
  h: number;
}

export interface PlotTick {
  axis: 'x' | 'y';
  from: Pt;
  to: Pt;
  /** Top centre of an x label; right middle of a y label. */
  at: Pt;
  text: string;
}

export interface PlotLayout {
  h: number;
  x: [number, number];
  y: [number, number];
  xAxis: [Pt, Pt];
  yAxis: [Pt, Pt];
  ticks: PlotTick[];
  /** Each function's visible runs. */
  curves: Line[][];
  points: Pt[];
}

/** Round steps (1, 2, 5 times a power of ten) that give about `count` ticks. */
export function niceTicks(from: number, to: number, count: number): number[] {
  const span = to - from;
  if (!(span > 0) || !Number.isFinite(span)) return [from];
  const raw = span / Math.max(1, count);
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((k) => k * power).find((s) => s >= raw * 0.999)!;
  const out: number[] = [];
  for (let k = Math.ceil(from / step - 1e-9); k * step <= to + step * 1e-9; k++) out.push(Number((k * step).toPrecision(12)));
  return out;
}

export function tickText(v: number): string {
  if (v === 0) return '0';
  const a = Math.abs(v);
  if (a >= 1e6 || a < 1e-3) {
    const e = Math.floor(Math.log10(a));
    const m = Number((v / 10 ** e).toPrecision(3));
    return `${m === 1 ? '' : `${m}×`}10^{${e}}`.replace('-', '−');
  }
  return String(Number(v.toPrecision(6))).replace('-', '−');
}

function range(v: unknown): [number, number] | null {
  if (!Array.isArray(v) || !Number.isFinite(v[0]) || !Number.isFinite(v[1]) || v[0] === v[1]) return null;
  return v[0] < v[1] ? [v[0], v[1]] : [v[1], v[0]];
}

const SAMPLES = 320;

export function layoutPlot(spec: PlotSpec): PlotLayout {
  const x = range(spec.x) ?? (spec.points.length > 1 ? widen([Math.min(...spec.points.map((p) => p.x)), Math.max(...spec.points.map((p) => p.x))]) : [-5, 5]);
  const samples = spec.fns.map((fn) =>
    Array.from({ length: SAMPLES + 1 }, (_, i) => {
      const at = x[0] + ((x[1] - x[0]) * i) / SAMPLES;
      let v: number;
      try {
        v = fn(at);
      } catch {
        v = NaN;
      }
      return { x: at, y: v };
    }),
  );
  const y = range(spec.y) ?? fitY(samples.flat().map((p) => p.y), spec.points.map((p) => p.y));

  const left = y[0] <= 0 && x[0] <= 0 && x[1] >= 0 && -x[0] / (x[1] - x[0]) > 0.12 ? 10 : 38;
  const top = 12;
  const bottom = 26;
  const w = spec.w - left - 12;
  const h = spec.h - top - bottom;
  const px = (v: number) => left + ((v - x[0]) / (x[1] - x[0])) * w;
  const py = (v: number) => top + h - ((v - y[0]) / (y[1] - y[0])) * h;
  // The axes cross at zero when zero is in view, at the edge when it is not.
  const ax = px(Math.min(x[1], Math.max(x[0], 0)));
  const ay = py(Math.min(y[1], Math.max(y[0], 0)));

  const ticks: PlotTick[] = [];
  for (const v of niceTicks(x[0], x[1], Math.max(3, Math.min(8, w / 62)))) {
    const at = px(v);
    if (Math.abs(at - ax) < 9) continue;
    ticks.push({ axis: 'x', from: { x: at, y: ay - 3.5 }, to: { x: at, y: ay + 3.5 }, at: { x: at, y: ay + 9 }, text: tickText(v) });
  }
  for (const v of niceTicks(y[0], y[1], Math.max(3, Math.min(6, h / 46)))) {
    const at = py(v);
    if (Math.abs(at - ay) < 9) continue;
    ticks.push({ axis: 'y', from: { x: ax - 3.5, y: at }, to: { x: ax + 3.5, y: at }, at: { x: ax - 9, y: at }, text: tickText(v) });
  }

  const curves = samples.map((list) => {
    const runs: Line[] = [];
    let run: Line = [];
    const stop = () => {
      if (run.length >= 4) runs.push(run);
      run = [];
    };
    for (let i = 0; i < list.length; i++) {
      const p = list[i]!;
      const q = list[i - 1];
      const inside = p.y >= y[0] && p.y <= y[1];
      const was = q !== undefined && q.y >= y[0] && q.y <= y[1];
      // A leap across most of the frame within one step is a break, not a line (tan x, 1/x).
      if (!Number.isFinite(p.y) || (q && Number.isFinite(q.y) && Math.abs(p.y - q.y) > (y[1] - y[0]) * 1.2)) {
        stop();
        if (inside) run.push(px(p.x), py(p.y));
        continue;
      }
      if (q && Number.isFinite(q.y) && inside !== was) {
        const edge = (inside ? q.y : p.y) > y[1] ? y[1] : y[0];
        const t = (edge - q.y) / (p.y - q.y || 1);
        run.push(px(q.x + (p.x - q.x) * t), py(edge));
        if (!inside) {
          stop();
          continue;
        }
      }
      if (inside) run.push(px(p.x), py(p.y));
    }
    stop();
    return runs;
  });

  return {
    h: spec.h,
    x,
    y,
    xAxis: [{ x: left - 4, y: ay }, { x: left + w + 10, y: ay }],
    yAxis: [{ x: ax, y: top + h + 4 }, { x: ax, y: top - 10 }],
    ticks,
    curves,
    points: spec.points.map((p) => ({ x: px(p.x), y: py(Math.max(y[0], Math.min(y[1], p.y))) })),
  };
}

function widen([a, b]: [number, number]): [number, number] {
  const by = (b - a || Math.abs(a) || 1) * 0.12;
  return [a - by, b + by];
}

/** A range that shows the curves. One that shoots off to infinity does not flatten the rest. */
function fitY(values: number[], points: number[]): [number, number] {
  const v = values.filter(Number.isFinite).sort((a, b) => a - b);
  if (v.length === 0) return points.length ? widen([Math.min(...points), Math.max(...points)]) : [-5, 5];
  const at = (q: number) => v[Math.round((v.length - 1) * q)]!;
  const middle = at(0.9) - at(0.1);
  let [lo, hi] = [v[0]!, v.at(-1)!];
  if (middle > 0 && hi - lo > middle * 6) [lo, hi] = [Math.max(lo, at(0.1) - middle), Math.min(hi, at(0.9) + middle)];
  lo = Math.min(lo, ...points);
  hi = Math.max(hi, ...points);
  // Zero belongs in the picture when it is close.
  if (lo > 0 && lo < (hi - lo) * 0.6) lo = 0;
  if (hi < 0 && -hi < (hi - lo) * 0.6) hi = 0;
  const by = (hi - lo || Math.abs(hi) || 1) * 0.07;
  return [lo === 0 ? 0 : lo - by, hi === 0 ? 0 : hi + by];
}
