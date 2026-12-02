'use client';

/**
 * <PixelScene scene="hero" theme="auto" />
 *
 * Draws a scene into a canvas at its native resolution and scales it with CSS
 * by the largest whole number of device pixels per art pixel that fits the
 * container, so every art pixel stays a crisp square. Animation is stepped
 * at the scene's fps and pauses when the canvas is off screen or the tab is
 * hidden. With prefers-reduced-motion it shows one still frame. Theme "auto"
 * follows data-theme on <html> first, then prefers-color-scheme.
 *
 * Width comes from the container. To bound the height too, give the
 * container (via className) a max-height. On small screens, where the next
 * whole step would overflow and the one below leaves a wide margin, pass
 * fit="fill" to fill the width at a fractional scale (edges stay hard).
 */
import { useEffect, useRef } from 'react';
import { play } from './player.ts';
import { Raster } from './raster.ts';
import { indexedToRgba } from './render.ts';
import { getScene } from './scenes/index.ts';
import type { SceneId } from './scenes/index.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';

export type PixelSceneTheme = ArtTheme;

/** "pixel": whole device pixels per art pixel (crisp, the default). "fill": exactly the container width. */
export type PixelSceneFit = 'pixel' | 'fill';

export interface PixelSceneProps {
  scene: SceneId;
  theme?: PixelSceneTheme;
  className?: string;
  /** Replaces the scene's built-in description. */
  alt?: string;
  /** How the scene scales into its container. Defaults to "pixel". */
  fit?: PixelSceneFit;
}

export function PixelScene({ scene, theme = 'auto', className, alt, fit = 'pixel' }: PixelSceneProps) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const def = getScene(scene);

  useEffect(() => {
    const wrap = wrapRef.current;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!wrap || !canvas || !ctx) return;
    const s = getScene(scene);
    const fb = new Raster(s.width, s.height);
    const image = ctx.createImageData(s.width, s.height);
    let palette = resolvePalette(theme);
    let drawn = -1;
    const paint = (frame: number): void => {
      if (frame !== drawn) {
        s.draw(fb, frame);
        drawn = frame;
      }
      indexedToRgba(fb.data, palette, image.data);
      ctx.putImageData(image, 0, 0);
    };

    // Size: whole device pixels per art pixel, as large as the container allows.
    const resizeCanvas = (): void => {
      const dpr = window.devicePixelRatio || 1;
      const cs = window.getComputedStyle(wrap);
      const width = wrap.clientWidth - (Number.parseFloat(cs.paddingLeft) || 0) - (Number.parseFloat(cs.paddingRight) || 0);
      if (width <= 0) return;
      const maxH = Number.parseFloat(cs.maxHeight);
      let cssScale: number;
      if (fit === 'fill') {
        cssScale = width / s.width;
        if (Number.isFinite(maxH)) cssScale = Math.min(cssScale, maxH / s.height);
      } else {
        let k = Math.floor((width * dpr) / s.width);
        if (Number.isFinite(maxH)) k = Math.min(k, Math.floor((maxH * dpr) / s.height));
        cssScale = k >= 1 ? k / dpr : width / s.width;
      }
      canvas.style.width = `${s.width * cssScale}px`;
      canvas.style.height = `${s.height * cssScale}px`;
    };
    let dprQuery: MediaQueryList | undefined;
    const onDpr = (): void => {
      resizeCanvas();
      watchDpr();
    };
    const watchDpr = (): void => {
      dprQuery?.removeEventListener('change', onDpr);
      dprQuery = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      dprQuery.addEventListener('change', onDpr);
    };

    const resize = new ResizeObserver(resizeCanvas);
    resize.observe(wrap);
    watchDpr();
    resizeCanvas();

    const player = play({ target: wrap, frames: s.frames, fps: s.fps, still: s.still, animate: true, paint });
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
      resize.disconnect();
      dprQuery?.removeEventListener('change', onDpr);
    };
  }, [scene, theme, fit]);

  return (
    <div ref={wrapRef} className={className} role="img" aria-label={alt ?? def.alt} style={{ display: 'block', width: '100%' }}>
      <canvas
        ref={canvasRef}
        width={def.width}
        height={def.height}
        aria-hidden="true"
        style={{
          display: 'block',
          marginInline: 'auto',
          width: '100%',
          height: 'auto',
          aspectRatio: `${def.width} / ${def.height}`,
          imageRendering: 'pixelated',
        }}
      />
    </div>
  );
}
