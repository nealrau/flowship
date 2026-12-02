/*
 * VoiceOrb: the speech bubble's audio-reactive orb.
 *
 * Adapted from "Bloop Orb" by adrielzimbril on 21st.dev
 * (https://21st.dev/@adrielzimbril/components/orb-bloop). Kept from the original:
 * the four conversation states (idle, listen, think, speak), the 0.55 level
 * smoothing, the cumulative-audio phase that makes motion follow speech, and the
 * ambient sine when no audio is connected. Changed for FlowShip: the WebGPU
 * watercolor shader is replaced by a palette-quantized pixel field drawn on a
 * 2D canvas at native grid resolution and scaled by an integer factor; motion is
 * stepped (default 12 fps); the silhouette changes per mode (Scribe drop, Agent
 * star, Code cursor); color comes from FlowShip tokens, and `live` is used only
 * while listening. An error state was added. See docs/design/components.md.
 */
import { useEffect, useRef } from 'react';
import { cn } from '@ui/lib/utils';

export type VoiceOrbState = 'idle' | 'listen' | 'think' | 'speak' | 'error';
export type VoiceOrbShape = 'drop' | 'star' | 'cursor';

export interface VoiceOrbProps {
  state?: VoiceOrbState;
  shape?: VoiceOrbShape;
  /** Called once per frame. Return the live mic level in 0..1. Preferred for real audio. */
  getLevel?: () => number;
  /** Fixed level used when no getter is supplied (gallery, screenshots). */
  level?: number;
  /** Logical pixels per side. */
  grid?: number;
  /** CSS pixels per logical pixel. Must be an integer to stay crisp. */
  scale?: number;
  /** Stepped animation rate. */
  fps?: number;
  className?: string;
  /** Accessible label. Defaults to a description of the state. */
  label?: string;
}

type RGB = [number, number, number];

const BAYER4 = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

const PIGMENT: Record<VoiceOrbShape, string> = { drop: '--sepia', star: '--moss', cursor: '--slate' };

const STATE_LABEL: Record<VoiceOrbState, string> = {
  idle: 'Ready',
  listen: 'Listening',
  think: 'Working',
  speak: 'Speaking',
  error: 'Something went wrong',
};

function parseColor(value: string, fallback: RGB): RGB {
  const v = value.trim();
  const hex = /^#([0-9a-f]{6})$/i.exec(v);
  if (hex?.[1]) {
    const n = parseInt(hex[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }
  const rgb = /^rgba?\((\d+)[ ,]+(\d+)[ ,]+(\d+)/i.exec(v);
  if (rgb) return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])];
  return fallback;
}

interface Palette {
  ink: RGB;
  fill: RGB;
  shade: RGB;
  light: RGB;
}

function readPalette(el: Element, state: VoiceOrbState, shape: VoiceOrbShape): Palette {
  const cs = getComputedStyle(el);
  const get = (name: string, fb: RGB) => parseColor(cs.getPropertyValue(name), fb);
  const ink = get('--ink', [29, 26, 22]);
  const light = get('--paper-raised', [251, 248, 241]);
  const pigment = get(PIGMENT[shape], [135, 102, 63]);
  if (state === 'listen') {
    const live = get('--live', [196, 51, 27]);
    return { ink, fill: live, shade: mix(live, ink, 0.35), light };
  }
  if (state === 'error') {
    const mark = get('--mark', [242, 210, 87]);
    return { ink: [29, 26, 22], fill: mark, shade: mix(mark, [29, 26, 22], 0.3), light };
  }
  if (state === 'speak') {
    return { ink, fill: mix(ink, light, 0.15), shade: ink, light };
  }
  return { ink, fill: pigment, shade: mix(pigment, ink, 0.4), light };
}

function mix(a: RGB, b: RGB, t: number): RGB {
  // Used only to derive one fixed shade per state at mount, never per pixel per frame.
  return [Math.round(a[0] + (b[0] - a[0]) * t), Math.round(a[1] + (b[1] - a[1]) * t), Math.round(a[2] + (b[2] - a[2]) * t)];
}

/** Shape distance: 1.0 is the silhouette edge at radius r. */
function shapeDistance(shape: VoiceOrbShape, dx: number, dy: number): number {
  if (shape === 'star') {
    const p = 0.62;
    return (Math.abs(dx) ** p + Math.abs(dy) ** p) ** (1 / p);
  }
  if (shape === 'cursor') return Math.max(Math.abs(dx) * 1.35, Math.abs(dy));
  return Math.hypot(dx, dy);
}

export function VoiceOrb({
  state = 'idle',
  shape = 'drop',
  getLevel,
  level = 0,
  grid = 24,
  scale = 3,
  fps = 12,
  className,
  label,
}: VoiceOrbProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const live = useRef({ state, shape, getLevel, level, fps });
  live.current = { state, shape, getLevel, level, fps };

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const image = ctx.createImageData(grid, grid);
    const mask = new Uint8Array(grid * grid);
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)');
    const start = performance.now();
    let avg = 0;
    let cumulative = 0;
    let lastFrame = -1;
    let lastNow = start;
    let raf = 0;
    let palette = readPalette(canvas, state, shape);
    let paletteKey = `${state}:${shape}`;
    let themeTick = 0;

    const draw = (now: number) => {
      raf = requestAnimationFrame(draw);
      const p = live.current;
      const frame = Math.floor(((now - start) / 1000) * p.fps);
      if (frame === lastFrame) return;
      lastFrame = frame;
      const t = frame / p.fps;
      const dt = Math.min(now - lastNow, 100) / 1000;
      lastNow = now;

      const key = `${p.state}:${p.shape}`;
      // Re-read tokens when state changes, and every ~2 s so theme switches apply.
      if (key !== paletteKey || ++themeTick % (p.fps * 2) === 0) {
        palette = readPalette(canvas, p.state, p.shape);
        paletteKey = key;
      }

      let raw = p.getLevel ? p.getLevel() : p.level;
      if (!p.getLevel && p.state === 'idle' && p.level === 0) raw = Math.sin(t * 2) * 0.1 + 0.1;
      raw = Math.max(0, Math.min(1, raw));
      avg += (raw - avg) * 0.55;
      cumulative += avg * 60 * dt * 0.25;

      const still = reduce.matches;
      const c = (grid - 1) / 2;
      const base = grid * (p.state === 'listen' ? 0.26 : 0.3);
      const swell = p.state === 'listen' ? avg * grid * 0.16 : p.state === 'speak' ? Math.abs(Math.sin(t * 3)) * grid * 0.05 : 0;
      const wobble = still ? 0 : p.state === 'listen' ? 0.06 + avg * 0.22 : p.state === 'think' ? 0.05 : 0.025;
      const phase = cumulative + (still ? 0 : t * (p.state === 'think' ? 1.8 : 0.6));
      const shake = p.state === 'error' && !still ? (frame % 4 < 2 ? -1 : 1) : 0;

      // 1. Silhouette mask.
      for (let y = 0; y < grid; y++) {
        for (let x = 0; x < grid; x++) {
          const dx = x - c - shake;
          const dy = y - c;
          const theta = Math.atan2(dy, dx);
          const r = (base + swell) * (1 + wobble * (Math.sin(3 * theta + phase) * 0.6 + Math.sin(5 * theta - phase * 1.3) * 0.4));
          const d = shapeDistance(p.shape, dx, dy) / r;
          let inside = d <= 1 ? 1 : 0;
          // Dithered halo while listening: the louder, the wider.
          if (!inside && p.state === 'listen' && d <= 1 + 0.18 + avg * 0.35) {
            const threshold = BAYER4[(y & 3) * 4 + (x & 3)]! / 16;
            inside = threshold < 0.35 + avg * 0.4 ? 2 : 0;
          }
          mask[y * grid + x] = inside;
        }
      }

      // 2. Paint: outline, shade, fill, highlight.
      const { ink, fill, shade, light } = palette;
      const data = image.data;
      const think = p.state === 'think';
      const sweep = think ? ((frame % 16) / 16) * Math.PI * 2 - Math.PI : 0;
      for (let y = 0; y < grid; y++) {
        for (let x = 0; x < grid; x++) {
          const i = y * grid + x;
          const o = i * 4;
          const m = mask[i];
          if (!m) {
            data[o + 3] = 0;
            continue;
          }
          let col: RGB;
          if (m === 2) {
            col = fill;
          } else {
            const edge =
              x === 0 || y === 0 || x === grid - 1 || y === grid - 1 ||
              mask[i - 1] !== 1 || mask[i + 1] !== 1 || mask[i - grid] !== 1 || mask[i + grid] !== 1;
            if (edge) {
              col = ink;
            } else {
              const dx = x - c;
              const dy = y - c;
              const lit = dx + dy < -grid * 0.18 && dx + dy > -grid * 0.3 && BAYER4[(y & 3) * 4 + (x & 3)]! < 6;
              const shaded = dx + dy > grid * 0.16;
              col = lit ? light : shaded ? shade : fill;
              if (think) {
                const a = Math.atan2(dy, dx);
                let diff = Math.abs(a - sweep);
                if (diff > Math.PI) diff = Math.PI * 2 - diff;
                if (diff < 0.45 && Math.hypot(dx, dy) > grid * 0.12) col = light;
              }
            }
          }
          data[o] = col[0];
          data[o + 1] = col[1];
          data[o + 2] = col[2];
          data[o + 3] = 255;
        }
      }
      ctx.putImageData(image, 0, 0);
    };

    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
    // The loop reads props through `live`, so it only restarts when the grid changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [grid]);

  const px = grid * Math.max(1, Math.round(scale));
  return (
    <canvas
      ref={canvasRef}
      width={grid}
      height={grid}
      role="img"
      aria-label={label ?? STATE_LABEL[state]}
      className={cn('px-crisp block shrink-0', className)}
      style={{ width: px, height: px }}
    />
  );
}

export default VoiceOrb;
