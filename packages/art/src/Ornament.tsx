'use client';

/**
 * <Ornament name="buoy" scale={2} />: one of the small pixel sprites from
 * FlowShip's world (ornaments.ts), drawn at its own size and shown at a
 * whole-number CSS scale with pixelated rendering. Its idle loop (a bob, a
 * blink, a drift) is stepped and slow, pauses off screen, and rests on its
 * still frame when motion is off (html[data-motion="off"], or reduced
 * motion; see motion.ts).
 *
 * `depth` lets it lag the scroll like a far parallax layer, by translating
 * (never by moving the layout), at most ORNAMENT_MAX_LAG art pixels.
 * Ornaments are decorative and hidden from assistive technology unless given
 * a `title`. Place them absolutely in margins so they never cover text or
 * shift the layout; hide them on narrow screens where space is tight.
 */
import { useEffect, useMemo, useRef } from 'react';
import type { CSSProperties } from 'react';
import type { ParallaxLayer } from './layers.ts';
import { drawOrnament, getOrnament, ornamentToRgba } from './ornaments.ts';
import type { OrnamentName } from './ornaments.ts';
import { play } from './player.ts';
import { CLEAR, Raster } from './raster.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';
import { useParallax } from './useScrollParallax.ts';

/** The most an ornament lags the scroll, in art pixels. */
export const ORNAMENT_MAX_LAG = 8;

export interface OrnamentProps {
  name: OrnamentName;
  /** CSS px per art pixel, a whole number. Defaults to 2. */
  scale?: number;
  theme?: ArtTheme;
  /** Play the idle loop. Defaults to true; it still rests when motion is off. */
  animated?: boolean;
  /** Parallax depth: art pixels of lag per art pixel of scroll (try 0.02 to 0.06). Defaults to 0, no lag. */
  depth?: number;
  className?: string;
  style?: CSSProperties;
  /** Accessible name. Ornaments are decorative unless given one. */
  title?: string;
}

export function Ornament({ name, scale = 2, theme = 'auto', animated = true, depth = 0, className, style, title }: OrnamentProps) {
  const boxRef = useRef<HTMLSpanElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const def = getOrnament(name);
  const k = Math.max(1, Math.round(scale));
  const layers = useMemo<readonly ParallaxLayer[]>(
    () => [{ id: name, depth: Math.max(0, depth), disperse: 0, side: 0, lean: 0, source: 0, split: 0 }],
    [name, depth],
  );
  const [offset] = useParallax(boxRef, layers, k, { enabled: depth > 0, fps: def.fps });
  const lag = Math.min(ORNAMENT_MAX_LAG, offset?.y ?? 0);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const o = getOrnament(name);
    const fb = new Raster(o.width, o.height, CLEAR);
    const image = ctx.createImageData(o.width, o.height);
    let palette = resolvePalette(theme);
    const paint = (frame: number): void => {
      drawOrnament(fb, name, frame);
      ornamentToRgba(fb.data, palette, image.data);
      ctx.putImageData(image, 0, 0);
    };
    const player = play({ target: canvas, frames: o.frames, fps: o.fps, still: o.still, animate: animated && o.frames > 1, paint });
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
  }, [name, theme, animated]);

  const named = typeof title === 'string' && title !== '';
  return (
    <span
      ref={boxRef}
      className={className}
      role={named ? 'img' : undefined}
      aria-label={named ? title : undefined}
      aria-hidden={named ? undefined : true}
      style={{ display: 'inline-block', lineHeight: 0, width: def.width * k, height: def.height * k, ...style }}
    >
      <canvas
        ref={canvasRef}
        width={def.width}
        height={def.height}
        style={{ display: 'block', width: def.width * k, height: def.height * k, imageRendering: 'pixelated', transform: lag ? `translateY(${lag * k}px)` : undefined }}
      />
    </span>
  );
}
