'use client';

/**
 * <SeaStrip scale={3} />: a band of calm sea as wide as its container, with
 * the FlowShip ship sailing slowly across, gulls drifting over, a buoy and a
 * bottle bobbing and a small lighthouse at the far end (strip.ts). Whole art
 * pixels at a whole-number CSS scale. The loop is stepped and slow, pauses
 * off screen, and rests on its first frame when motion is off. Decorative.
 */
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import { play } from './player.ts';
import { STRIP_FPS, STRIP_ROWS, drawStrip, stripFrames } from './strip.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';

export interface SeaStripProps {
  /** CSS px per art pixel, a whole number. Defaults to 3. */
  scale?: number;
  theme?: ArtTheme;
  /** Play the loop. Defaults to true; it still rests when motion is off. */
  animated?: boolean;
  className?: string;
  style?: CSSProperties;
}

export function SeaStrip({ scale = 3, theme = 'auto', animated = true, className, style }: SeaStripProps) {
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const k = Math.max(1, Math.round(scale));
  const [cols, setCols] = useState(0);

  useLayoutEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const measure = (): void => setCols(Math.max(48, Math.ceil(box.clientWidth / k)));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    return () => ro.disconnect();
  }, [k]);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx || cols <= 0) return;
    let palette = resolvePalette(theme);
    const image = ctx.createImageData(cols, STRIP_ROWS);
    const paint = (frame: number): void => {
      image.data.set(drawStrip(cols, frame, palette).rgba);
      ctx.putImageData(image, 0, 0);
    };
    const player = play({ target: canvas, frames: stripFrames(cols), fps: STRIP_FPS, still: 0, animate: animated, paint });
    const unwatch = watchPalette(theme, () => {
      const next = resolvePalette(theme);
      if (next !== palette) {
        palette = next;
        player.repaint();
      }
    });
    return () => {
      player.stop();
      unwatch();
    };
  }, [cols, theme, animated]);

  return (
    <div ref={boxRef} aria-hidden="true" className={className} style={{ position: 'relative', overflow: 'hidden', height: STRIP_ROWS * k, lineHeight: 0, ...style }}>
      <canvas
        ref={canvasRef}
        width={Math.max(1, cols)}
        height={STRIP_ROWS}
        style={{ position: 'absolute', left: 0, top: 0, width: cols * k, height: STRIP_ROWS * k, imageRendering: 'pixelated' }}
      />
    </div>
  );
}
