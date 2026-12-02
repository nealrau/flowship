'use client';

/**
 * <ShipLogo size={32} />: the FlowShip ship at 16, 32, 64 or 96 px. Each
 * size shows one of the two drawings (16 or 32 px grid) at a whole-number
 * scale (see LOGO_SCALE in logo.ts): the canvas holds the drawing at its own
 * size and CSS shows it bigger with pixelated rendering, so every pixel is a
 * crisp square. Monochrome: the theme's grey ramp. Static by default;
 * `animated` plays a quiet 12-frame loop (the ship bobs a pixel, the pennant
 * flutters, the foam shimmers) that pauses off screen and stays still for
 * readers who prefer reduced motion. Transparent background.
 *
 * <LogoLockup />: the ship plus the name in capitals, drawn from the
 * wordmark's pixel alphabet, with no plate: 2 CSS px per letter pixel beside
 * a 16 or 32 px ship (the same pixel size as the 32 px ship, and narrow
 * enough for a 192 px side column), 4 beside a 64 or 96 px one, times the
 * scale. The badge (LogoBadge) is the logo for the nav and the footer. The
 * name comes from brand.json.
 */
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import brand from '../../../brand.json';
import { LOGO_FPS, LOGO_FRAMES, LOGO_SCALE, LOGO_STILL, drawLogo, logoToRgba } from './logo.ts';
import type { LogoSize } from './logo.ts';
import type { PaletteName } from './palette.ts';
import { play } from './player.ts';
import { CLEAR, Raster } from './raster.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';
import { wordmark, wordmarkRgba, wordmarkText } from './wordmark.ts';

export interface ShipLogoProps {
  /** Size in CSS px before `scale`: 16, 32, 64 or 96. Defaults to 32. */
  size?: LogoSize;
  /** A further whole-number CSS scale. Defaults to 1. */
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
  const { drawing } = LOGO_SCALE[size] ?? LOGO_SCALE[32];
  const shown = size * k;
  const label = title ?? brand.name;
  const decorative = label === '';

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const fb = new Raster(drawing, drawing, CLEAR);
    const image = ctx.createImageData(drawing, drawing);
    let palette = resolvePalette(theme);
    const paint = (frame: number): void => {
      drawLogo(fb, drawing, frame);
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
  }, [drawing, theme, animated]);

  return (
    <canvas
      ref={canvasRef}
      width={drawing}
      height={drawing}
      className={className}
      role={decorative ? undefined : 'img'}
      aria-label={decorative ? undefined : label}
      aria-hidden={decorative ? true : undefined}
      style={{ display: 'inline-block', verticalAlign: 'middle', width: shown, height: shown, imageRendering: 'pixelated' }}
    />
  );
}

export interface LogoLockupProps {
  /** Ship size. Defaults to 32. */
  size?: LogoSize;
  /** A further whole-number CSS scale for the ship and the name. Defaults to 1. */
  scale?: number;
  theme?: ArtTheme;
  animated?: boolean;
  className?: string;
}

/**
 * Ship and name side by side, with no plate. The name is the wordmark (the
 * brand name in capitals) at 2 or 4 CSS px per letter pixel, in the theme's
 * ink; the whole lockup is one image named by the brand name.
 */
export function LogoLockup({ size = 32, scale = 1, theme = 'auto', animated = false, className }: LogoLockupProps) {
  const k = Math.max(1, Math.round(scale));
  const unit = (size >= 64 ? 4 : 2) * k;
  const mark = useMemo(() => wordmark(wordmarkText(brand.name)), []);
  const nameRef = useRef<HTMLCanvasElement>(null);
  const [palette, setPalette] = useState<PaletteName>(theme === 'dusk' ? 'dusk' : 'day');

  useLayoutEffect(() => {
    const update = (): void => setPalette(resolvePalette(theme));
    update();
    return watchPalette(theme, update);
  }, [theme]);

  useLayoutEffect(() => {
    const ctx = nameRef.current?.getContext('2d');
    if (!ctx) return;
    const img = wordmarkRgba(mark, 1, palette);
    const data = ctx.createImageData(img.width, img.height);
    data.data.set(img.rgba);
    ctx.putImageData(data, 0, 0);
  }, [mark, palette]);

  return (
    <span role="img" aria-label={brand.name} className={className} style={{ display: 'inline-flex', alignItems: 'center', gap: unit * 3, lineHeight: 0 }}>
      <ShipLogo size={size} scale={k} theme={palette} animated={animated} title="" />
      <canvas
        ref={nameRef}
        aria-hidden="true"
        width={mark.width}
        height={mark.height}
        style={{ display: 'inline-block', width: mark.width * unit, height: mark.height * unit, imageRendering: 'pixelated' }}
      />
    </span>
  );
}
