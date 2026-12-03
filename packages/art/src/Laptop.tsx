'use client';

/**
 * <Laptop scale={2} />: the specs section's laptop (laptop.ts), an original
 * thin silver laptop with FlowShip's speech bubble and a small waveform on
 * its screen. Drawn at its own size and shown at a whole-number CSS scale
 * with pixelated rendering. The waveform pulses in a slow stepped loop that
 * pauses off screen and rests when motion is off (html[data-motion="off"],
 * or reduced motion; see motion.ts). Transparent around the laptop.
 */
import { useEffect, useRef } from 'react';
import type { CSSProperties } from 'react';
import { LAPTOP_ALT, LAPTOP_FPS, LAPTOP_FRAMES, LAPTOP_HEIGHT, LAPTOP_STILL, LAPTOP_WIDTH, drawLaptop, laptopToRgba } from './laptop.ts';
import { play } from './player.ts';
import { CLEAR, Raster } from './raster.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';

export interface LaptopProps {
  /** CSS px per art pixel, a whole number. Defaults to 2 (316 x 276 CSS px). */
  scale?: number;
  theme?: ArtTheme;
  /** Pulse the waveform. Defaults to true; it still rests when motion is off. */
  animated?: boolean;
  className?: string;
  style?: CSSProperties;
  /** Accessible name. Defaults to a short description; pass "" when the text beside it already says it all. */
  title?: string;
}

export function Laptop({ scale = 2, theme = 'auto', animated = true, className, style, title }: LaptopProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const k = Math.max(1, Math.round(scale));
  const label = title ?? LAPTOP_ALT;
  const decorative = label === '';

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const fb = new Raster(LAPTOP_WIDTH, LAPTOP_HEIGHT, CLEAR);
    const image = ctx.createImageData(LAPTOP_WIDTH, LAPTOP_HEIGHT);
    let palette = resolvePalette(theme);
    const paint = (frame: number): void => {
      drawLaptop(fb, frame);
      laptopToRgba(fb.data, palette, image.data);
      ctx.putImageData(image, 0, 0);
    };
    const player = play({ target: canvas, frames: LAPTOP_FRAMES, fps: LAPTOP_FPS, still: LAPTOP_STILL, animate: animated, paint });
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
  }, [theme, animated]);

  return (
    <canvas
      ref={canvasRef}
      width={LAPTOP_WIDTH}
      height={LAPTOP_HEIGHT}
      className={className}
      role={decorative ? undefined : 'img'}
      aria-label={decorative ? undefined : label}
      aria-hidden={decorative ? true : undefined}
      style={{ display: 'block', maxWidth: 'none', width: LAPTOP_WIDTH * k, height: LAPTOP_HEIGHT * k, imageRendering: 'pixelated', ...style }}
    />
  );
}
