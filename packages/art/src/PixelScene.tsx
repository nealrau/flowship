'use client';

/**
 * <PixelScene scene="hero" theme="auto" />
 *
 * Draws a scene into a canvas at its native resolution and scales it with CSS
 * by the largest whole number of device pixels per art pixel that fits the
 * container, so every art pixel stays a crisp square. Animation is stepped
 * at the scene's fps and pauses when the canvas is off screen or the tab is
 * hidden. When motion is not allowed it shows one still frame: the page's
 * Motion switch (html[data-motion="off"]) or prefers-reduced-motion (which a
 * page can override with data-motion="on"); see motion.ts. Theme "auto"
 * follows data-theme on <html> first, then prefers-color-scheme.
 *
 * Width comes from the container. To bound the height too, give the
 * container (via className) a max-height. On small screens, where the next
 * whole step would overflow and the one below leaves a wide margin, pass
 * fit="fill" to fill the width at a fractional scale (edges stay hard).
 *
 * `parallax` draws the scene as its depth layers (layers.ts), one canvas
 * each, and moves them in whole art pixels as the page scrolls: far layers
 * lag, clouds part, and with a mouse a few layers lean toward the pointer
 * (useScrollParallax.ts). With motion off the layers rest, which looks
 * exactly like the plain scene.
 */
import { useEffect, useRef, useState } from 'react';
import { LAYER_PAD, parallaxLayers, renderLayers } from './layers.ts';
import type { LayerFrame } from './layers.ts';
import { play } from './player.ts';
import { Raster } from './raster.ts';
import { indexedToRgba } from './render.ts';
import { getScene } from './scenes/index.ts';
import type { SceneId } from './scenes/index.ts';
import type { Scene } from './scene.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';
import { useScrollParallax } from './useScrollParallax.ts';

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
  /** Move the scene's depth layers as the page scrolls. Defaults to false. */
  parallax?: boolean;
}

/** CSS px per art pixel for a scene in a container, by the component's fit rule; 0 when the container has no width yet. */
function fitScale(wrap: HTMLElement, s: Scene, fit: PixelSceneFit): number {
  const dpr = window.devicePixelRatio || 1;
  const cs = window.getComputedStyle(wrap);
  const width = wrap.clientWidth - (Number.parseFloat(cs.paddingLeft) || 0) - (Number.parseFloat(cs.paddingRight) || 0);
  if (width <= 0) return 0;
  const maxH = Number.parseFloat(cs.maxHeight);
  if (fit === 'fill') {
    let scale = width / s.width;
    if (Number.isFinite(maxH)) scale = Math.min(scale, maxH / s.height);
    return scale;
  }
  let k = Math.floor((width * dpr) / s.width);
  if (Number.isFinite(maxH)) k = Math.min(k, Math.floor((maxH * dpr) / s.height));
  return k >= 1 ? k / dpr : width / s.width;
}

/** Call `measure` now, whenever the element resizes, and whenever the screen density changes. Returns a cleanup. */
function watchSize(el: HTMLElement, measure: () => void): () => void {
  const resize = new ResizeObserver(measure);
  resize.observe(el);
  let dprQuery: MediaQueryList | undefined;
  const onDpr = (): void => {
    measure();
    watchDpr();
  };
  const watchDpr = (): void => {
    dprQuery?.removeEventListener('change', onDpr);
    dprQuery = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
    dprQuery.addEventListener('change', onDpr);
  };
  watchDpr();
  measure();
  return () => {
    resize.disconnect();
    dprQuery?.removeEventListener('change', onDpr);
  };
}

export function PixelScene(props: PixelSceneProps) {
  return props.parallax ? <LayeredScene {...props} /> : <FlatScene {...props} />;
}

function FlatScene({ scene, theme = 'auto', className, alt, fit = 'pixel' }: PixelSceneProps) {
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
    const unsize = watchSize(wrap, () => {
      const scale = fitScale(wrap, s, fit);
      if (scale <= 0) return;
      canvas.style.width = `${s.width * scale}px`;
      canvas.style.height = `${s.height * scale}px`;
    });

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
      unsize();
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

function LayeredScene({ scene, theme = 'auto', className, alt, fit = 'pixel' }: PixelSceneProps) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const canvasRefs = useRef<Array<HTMLCanvasElement | null>>([]);
  const def = getScene(scene);
  const plan = parallaxLayers(scene);
  const pad = LAYER_PAD;
  const padW = def.width + 2 * pad;
  const padH = def.height + 2 * pad;
  const [scale, setScale] = useState(0);
  const offsets = useScrollParallax(stageRef, scene, scale);

  // Size, by the same rule as the plain scene.
  useEffect(() => {
    const wrap = wrapRef.current;
    if (!wrap) return;
    const s = getScene(scene);
    return watchSize(wrap, () => {
      const next = fitScale(wrap, s, fit);
      if (next > 0) setScale(next);
    });
  }, [scene, fit]);

  // Paint each layer on the stepped player; layers that did not change are left alone.
  useEffect(() => {
    const wrap = wrapRef.current;
    if (!wrap) return;
    const s = getScene(scene);
    const layers = parallaxLayers(scene);
    const ctxs = layers.map((_, i) => canvasRefs.current[i]?.getContext('2d') ?? null);
    const images = ctxs.map((ctx) => ctx?.createImageData(s.width + 2 * LAYER_PAD, s.height + 2 * LAYER_PAD) ?? null);
    let palette = resolvePalette(theme);
    let last: LayerFrame | undefined;
    const paint = (frame: number): void => {
      const lf = renderLayers(scene, frame, palette, last);
      last = lf;
      lf.layers.forEach((l, i) => {
        const ctx = ctxs[i];
        const image = images[i];
        if (!l.changed || !ctx || !image) return;
        image.data.set(l.rgba);
        ctx.putImageData(image, 0, 0);
      });
    };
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
    };
  }, [scene, theme]);

  return (
    <div ref={wrapRef} className={className} role="img" aria-label={alt ?? def.alt} style={{ display: 'block', width: '100%' }}>
      <div
        ref={stageRef}
        style={{
          position: 'relative',
          overflow: 'hidden',
          marginInline: 'auto',
          width: scale > 0 ? def.width * scale : '100%',
          height: scale > 0 ? def.height * scale : undefined,
          aspectRatio: scale > 0 ? undefined : `${def.width} / ${def.height}`,
        }}
      >
        {plan.map((l, i) => {
          const o = offsets[i] ?? { x: 0, y: 0 };
          return (
            <canvas
              key={l.id}
              ref={(el) => {
                canvasRefs.current[i] = el;
              }}
              width={padW}
              height={padH}
              aria-hidden="true"
              style={{
                position: 'absolute',
                left: (o.x - pad) * scale,
                top: (o.y - pad) * scale,
                width: padW * scale,
                height: padH * scale,
                imageRendering: 'pixelated',
                visibility: scale > 0 ? 'visible' : 'hidden',
              }}
            />
          );
        })}
      </div>
    </div>
  );
}
