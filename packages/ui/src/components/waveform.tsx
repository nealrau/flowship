/*
 * Waveform: live input levels as a scrolling history of pixel bars, or a
 * recorded waveform with a played portion.
 *
 * Adapted from "Waveform" by aadixc0de on 21st.dev (from chatcn,
 * https://21st.dev/@aadixc0de/components/waveform, https://chatcn.dev). Kept:
 * the level-or-getter source model, the 16 samples per second history, peak
 * hold between samples, the gentle 0.75 response curve for quiet syllables,
 * peak resampling for recordings, the sleeping animation loop that pauses off
 * screen and in hidden tabs, theme re-reads on attribute changes, and the
 * reduced-motion "centred hump" that never travels. Changed for FlowShip:
 * square bars on whole device pixels with heights snapped to 2px steps, the
 * history moves one whole bar per sample (stepped, no sub-pixel scroll), the
 * gradient fade is replaced by two stepped tones at the oldest end, the curved
 * "line" variant is dropped, and the chatcn CSS variable injection is replaced
 * by FlowShip tokens (bars use currentColor; the faint tone uses --rule).
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentProps } from 'react';
import { cn } from '@ui/lib/utils';

type Level = number | (() => number);

export interface WaveformProps extends Omit<ComponentProps<'div'>, 'children'> {
  level?: Level;
  active?: boolean;
  peaks?: number[];
  progress?: number;
  /** Bar width in CSS px. Default 2. */
  barWidth?: number;
  /** Gap in CSS px. Default 1. */
  gap?: number;
  reducedMotion?: boolean;
  label?: string;
}

const RATE = 16;
const clamp01 = (v: number) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);
const shape = (v: number) => clamp01(v) ** 0.75;
const readLevel = (l: Level | undefined) => clamp01(l === undefined ? 0 : typeof l === 'function' ? l() : l);

function resamplePeaks(peaks: number[], count: number): number[] {
  if (count <= 0 || peaks.length === 0) return [];
  let max = 0;
  for (const p of peaks) max = Math.max(max, Math.abs(p));
  const scale = max > 0 ? 1 / max : 0;
  return Array.from({ length: count }, (_, i) => {
    const from = Math.floor((i * peaks.length) / count);
    const to = Math.max(from + 1, Math.floor(((i + 1) * peaks.length) / count));
    let m = 0;
    for (let j = from; j < to; j++) m = Math.max(m, Math.abs(peaks[j] ?? 0));
    return m * scale;
  });
}

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const q = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => setReduced(q.matches);
    update();
    q.addEventListener('change', update);
    return () => q.removeEventListener('change', update);
  }, []);
  return reduced;
}

export function Waveform({
  level,
  active = true,
  peaks,
  progress,
  barWidth = 2,
  gap = 1,
  reducedMotion: reducedProp,
  label,
  className,
  ...props
}: WaveformProps) {
  const prefersReduced = usePrefersReducedMotion();
  const reduced = reducedProp ?? prefersReduced;
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const live = useRef({ level, active, peaks, progress, barWidth, gap, reduced });
  live.current = { level, active, peaks, progress, barWidth, gap, reduced };
  const state = useRef({ history: [] as number[], hold: 0, since: 0, last: 0, t: 0, raf: 0, visible: true, colors: null as null | { fg: string; faint: string; mid: string } });

  const draw = useCallback((now: number) => {
    const st = state.current;
    st.raf = 0;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const p = live.current;
    const dt = st.last ? Math.min(0.05, (now - st.last) / 1000) : 1 / 60;
    st.last = now;
    st.t += dt;

    const dpr = Math.max(1, Math.round(window.devicePixelRatio || 1));
    const width = Math.floor(canvas.clientWidth);
    const height = Math.floor(canvas.clientHeight);
    if (canvas.width !== width * dpr || canvas.height !== height * dpr) {
      canvas.width = width * dpr;
      canvas.height = height * dpr;
    }
    if (!st.colors) {
      const cs = getComputedStyle(canvas);
      st.colors = { fg: cs.color, faint: cs.getPropertyValue('--rule').trim() || cs.color, mid: cs.getPropertyValue('--ink-faint').trim() || cs.color };
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.imageSmoothingEnabled = false;

    const step = p.barWidth + p.gap;
    const count = Math.max(1, Math.floor((width + p.gap) / step));
    const x0 = Math.floor((width - (count * step - p.gap)) / 2);
    const mid = Math.floor(height / 2);
    const bar = (i: number, v: number, color: string) => {
      // Heights snap to 2px so the meter moves in visible pixel steps.
      const h = Math.max(2, Math.round((shape(v) * height) / 2) * 2);
      ctx.fillStyle = color;
      ctx.fillRect(x0 + i * step, mid - h / 2, p.barWidth, h);
    };
    const colors = st.colors;

    if (p.peaks) {
      const values = resamplePeaks(p.peaks, count);
      const played = Math.floor(clamp01(p.progress ?? 0) * count);
      values.forEach((v, i) => bar(i, v, i < played ? colors.fg : colors.mid));
      return;
    }

    if (!p.active) {
      st.history = [];
      st.hold = 0;
      for (let i = 0; i < count; i++) bar(i, 0, colors.faint);
      return;
    }

    const nowLevel = readLevel(p.level);
    if (p.reduced) {
      for (let i = 0; i < count; i++) {
        const x = count === 1 ? 0 : (i / (count - 1)) * 2 - 1;
        bar(i, nowLevel * (0.35 + 0.65 * Math.cos((x * Math.PI) / 2) ** 2), colors.fg);
      }
    } else {
      st.hold = Math.max(st.hold, nowLevel);
      st.since += dt;
      const interval = 1 / RATE;
      while (st.since >= interval) {
        st.since -= interval;
        st.history.push(st.hold);
        st.hold = nowLevel;
      }
      if (st.history.length > count) st.history.splice(0, st.history.length - count);
      const pad = count - st.history.length;
      for (let i = 0; i < count; i++) {
        const v = i < pad ? 0 : (st.history[i - pad] ?? 0);
        // Oldest end steps down in two tones instead of a gradient.
        const color = i < 2 ? colors.faint : i < 4 ? colors.mid : colors.fg;
        bar(i, v, color);
      }
    }
    if (st.visible) st.raf = requestAnimationFrame(drawRef.current);
  }, []);
  const drawRef = useRef(draw);
  drawRef.current = draw;

  const invalidate = useCallback(() => {
    const st = state.current;
    if (!st.raf) st.raf = requestAnimationFrame(drawRef.current);
  }, []);

  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const st = state.current;
    const refresh = () => {
      st.colors = null;
      invalidate();
    };
    const ro = new ResizeObserver(invalidate);
    ro.observe(canvas);
    const io = new IntersectionObserver((entries) => {
      const e = entries[entries.length - 1];
      st.visible = e ? e.isIntersecting && !document.hidden : true;
      if (st.visible) invalidate();
    });
    io.observe(canvas);
    const onVis = () => {
      st.visible = !document.hidden;
      if (st.visible) invalidate();
    };
    document.addEventListener('visibilitychange', onVis);
    const mo = new MutationObserver(refresh);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] });
    const dark = window.matchMedia('(prefers-color-scheme: dark)');
    dark.addEventListener('change', refresh);
    invalidate();
    return () => {
      ro.disconnect();
      io.disconnect();
      mo.disconnect();
      dark.removeEventListener('change', refresh);
      document.removeEventListener('visibilitychange', onVis);
      if (st.raf) cancelAnimationFrame(st.raf);
      st.raf = 0;
    };
  }, [invalidate]);

  useEffect(() => {
    invalidate();
  }, [level, active, peaks, progress, barWidth, gap, reduced, invalidate]);

  const played = Math.round(clamp01(progress ?? 0) * 100);
  return (
    <div
      ref={wrapRef}
      role="img"
      aria-label={label ?? (peaks ? `Waveform, ${played} percent played` : active ? 'Input level' : 'Idle')}
      className={cn('relative h-8 w-full min-w-0', className)}
      {...props}
    >
      <canvas ref={canvasRef} className="px-crisp absolute inset-0 size-full" />
    </div>
  );
}

export default Waveform;
