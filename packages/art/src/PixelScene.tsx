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
import type { PaletteName } from './palette.ts';
import { Raster } from './raster.ts';
import { indexedToRgba } from './render.ts';
import { getScene } from './scenes/index.ts';
import type { SceneId } from './scenes/index.ts';

export type PixelSceneTheme = 'auto' | 'day' | 'dusk';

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

function resolvePalette(theme: PixelSceneTheme): PaletteName {
  if (theme !== 'auto') return theme;
  const attr = document.documentElement.getAttribute('data-theme');
  if (attr === 'dark' || attr === 'dusk') return 'dusk';
  if (attr === 'light' || attr === 'day') return 'day';
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dusk' : 'day';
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
    const motionQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
    const colorQuery = window.matchMedia('(prefers-color-scheme: dark)');

    let palette = resolvePalette(theme);
    let reduced = motionQuery.matches;
    let onScreen = true;
    let tabHidden = document.visibilityState === 'hidden';
    let frame = reduced ? s.still : 0;
    let raf = 0;
    let last = 0;
    let carry = 0;

    const blit = (): void => {
      indexedToRgba(fb.data, palette, image.data);
      ctx.putImageData(image, 0, 0);
    };
    const paint = (): void => {
      s.draw(fb, frame);
      blit();
    };

    const step = 1000 / s.fps;
    const tick = (now: number): void => {
      raf = 0;
      if (reduced || !onScreen || tabHidden) return;
      if (last !== 0) carry += Math.min(now - last, 250);
      last = now;
      let advanced = false;
      while (carry >= step) {
        carry -= step;
        frame = (frame + 1) % s.frames;
        advanced = true;
      }
      if (advanced) paint();
      raf = window.requestAnimationFrame(tick);
    };
    const sync = (): void => {
      const run = !reduced && onScreen && !tabHidden;
      if (run && raf === 0) {
        last = 0;
        carry = 0;
        raf = window.requestAnimationFrame(tick);
      } else if (!run && raf !== 0) {
        window.cancelAnimationFrame(raf);
        raf = 0;
      }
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

    const onMotion = (): void => {
      reduced = motionQuery.matches;
      if (reduced) {
        frame = s.still;
        paint();
      }
      sync();
    };
    const onPalette = (): void => {
      const next = resolvePalette(theme);
      if (next !== palette) {
        palette = next;
        blit();
      }
    };
    const onVisibility = (): void => {
      tabHidden = document.visibilityState === 'hidden';
      sync();
    };

    const resize = new ResizeObserver(resizeCanvas);
    resize.observe(wrap);
    const intersect = new IntersectionObserver(
      (entries) => {
        const entry = entries[entries.length - 1];
        if (!entry) return;
        onScreen = entry.isIntersecting;
        sync();
      },
      { rootMargin: '64px' },
    );
    intersect.observe(wrap);
    const themeAttr = new MutationObserver(onPalette);
    if (theme === 'auto') {
      themeAttr.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
      colorQuery.addEventListener('change', onPalette);
    }
    motionQuery.addEventListener('change', onMotion);
    document.addEventListener('visibilitychange', onVisibility);
    watchDpr();

    resizeCanvas();
    paint();
    sync();

    return () => {
      if (raf !== 0) window.cancelAnimationFrame(raf);
      resize.disconnect();
      intersect.disconnect();
      themeAttr.disconnect();
      colorQuery.removeEventListener('change', onPalette);
      motionQuery.removeEventListener('change', onMotion);
      document.removeEventListener('visibilitychange', onVisibility);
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
