'use client';

/**
 * <ShipLogo size={32} />: the FlowShip ship, drawn into a canvas at its
 * native size and shown at a whole-number CSS scale with pixelated rendering.
 * Static by default; `animated` plays a quiet 12-frame loop (the ship bobs a
 * pixel, the pennant flutters, the crest rolls) that pauses off screen and
 * stays still for readers who prefer reduced motion. Transparent background.
 *
 * <LogoLockup />: the ship plus the brand name set in Inkstep Display, for
 * the nav and the footer. The name comes from brand.json.
 */
import { useEffect, useRef } from 'react';
import brand from '../../../brand.json';
import { LOGO_FPS, LOGO_FRAMES, LOGO_STILL, drawLogo, logoToRgba } from './logo.ts';
import type { LogoSize } from './logo.ts';
import { play } from './player.ts';
import { CLEAR, Raster } from './raster.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';

export interface ShipLogoProps {
  /** Which hand-drawn size to show. Defaults to 32. */
  size?: LogoSize;
  /** CSS pixels per art pixel, a whole number. Defaults to 1. */
  scale?: number;
  theme?: ArtTheme;
  animated?: boolean;
  className?: string;
  /** Accessible name. Defaults to the brand name; pass "" when text beside it already names it. */
  title?: string;
}

export function ShipLogo({ size = 32, scale = 1, theme = 'auto', animated = false, className, title }: ShipLogoProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const k = Math.max(1, Math.round(scale));
  const label = title ?? brand.name;
  const decorative = label === '';

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const fb = new Raster(size, size, CLEAR);
    const image = ctx.createImageData(size, size);
    let palette = resolvePalette(theme);
    const paint = (frame: number): void => {
      drawLogo(fb, size, frame);
      logoToRgba(fb.data, palette, image.data);
      ctx.putImageData(image, 0, 0);
    };
    const player = play({ target: canvas, frames: LOGO_FRAMES, fps: LOGO_FPS, still: LOGO_STILL, animate: animated, paint });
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
  }, [size, theme, animated]);

  return (
    <canvas
      ref={canvasRef}
      width={size}
      height={size}
      className={className}
      role={decorative ? undefined : 'img'}
      aria-label={decorative ? undefined : label}
      aria-hidden={decorative ? true : undefined}
      style={{ display: 'inline-block', verticalAlign: 'middle', width: size * k, height: size * k, imageRendering: 'pixelated' }}
    />
  );
}

export interface LogoLockupProps {
  /** Ship size. Defaults to 32. */
  size?: LogoSize;
  /** CSS pixels per art pixel for the ship. Defaults to 1. */
  scale?: number;
  theme?: ArtTheme;
  animated?: boolean;
  className?: string;
}

/**
 * Ship and name side by side. The name is real text in "Inkstep Display"
 * (serif fallback) at a pixel-exact size: 20 px beside a 32 px ship, 40 px
 * beside a 64 px one. It inherits the surrounding text color, so it follows
 * the site's theme; the ship is decorative here because the text names it.
 */
export function LogoLockup({ size = 32, scale = 1, theme = 'auto', animated = false, className }: LogoLockupProps) {
  const k = Math.max(1, Math.round(scale));
  const shown = size * k;
  const fontSize = 20 * Math.max(1, Math.round(shown / 32));
  return (
    <span className={className} style={{ display: 'inline-flex', alignItems: 'center', gap: Math.round(shown / 4) }}>
      <ShipLogo size={size} scale={k} theme={theme} animated={animated} title="" />
      <span style={{ fontFamily: '"Inkstep Display", serif', fontSize, lineHeight: 1, whiteSpace: 'nowrap' }}>{brand.name}</span>
    </span>
  );
}
