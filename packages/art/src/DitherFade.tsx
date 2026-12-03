'use client';

/**
 * <DitherFade scale={layout.scale} offsetX={layout.left} />: a band that
 * dissolves into the page through an ordered Bayer dither, in whole art
 * pixels (see fade.ts).
 *
 * Laid over the bottom of a scene (absolutely positioned, the band's bottom
 * on the scene's bottom), it melts the scene into the page color with no hard
 * edge; give it the scene's scale (CSS px per art pixel) and the CSS x of the
 * scene's left edge relative to the band, so its pixels line up with the
 * scene's. With `from`, it is an opaque band from one color to the other.
 * Colors are palette names (relit for day and dusk), #RRGGBB, or the page's
 * own tokens as var(--paper), read for the current theme. Static, so
 * motion settings do not apply. Decorative: hidden from assistive technology.
 */
import { useLayoutEffect, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import { FADE_ROWS, ditherFadeRgba, fadeHeights, raggedRows, resolveColor } from './fade.ts';
import type { FadeDirection, RaggedFade } from './fade.ts';
import type { ColorName, PaletteName } from './palette.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';

export interface DitherFadeProps {
  /** Art pixels tall. Defaults to 32, or the tallest column of a ragged fade. */
  rows?: number;
  /**
   * Fade each column over its own height: higher toward the visible edges,
   * wavering with smooth seeded noise, kept low over zones that must stay
   * clear (see RaggedFade in fade.ts). Zones are in the scene's art columns.
   */
  ragged?: RaggedFade;
  /** CSS px per art pixel: the scene's scale. Defaults to 2. */
  scale?: number;
  /** CSS px from the band's left edge to the scene's x = 0, to line the pattern up with the scene. Defaults to 0. */
  offsetX?: number;
  /** The color it dissolves into: a palette color name, #RRGGBB, or a CSS custom property as var(--name). Defaults to "paper", the page. */
  to?: ColorName | string;
  /** The color it dissolves from, in the same forms. Leave it out to let what lies beneath show through. */
  from?: ColorName | string;
  /** "down" (the default): from at the top, to at the bottom. "up": the reverse. */
  direction?: FadeDirection;
  theme?: ArtTheme;
  className?: string;
  style?: CSSProperties;
}

export function DitherFade({ rows: rowsProp, ragged, scale = 2, offsetX = 0, to = 'paper', from, direction = 'down', theme = 'auto', className, style }: DitherFadeProps) {
  const rows = rowsProp ?? (ragged ? raggedRows(ragged) : FADE_ROWS);
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const [palette, setPalette] = useState<PaletteName>(theme === 'dusk' ? 'dusk' : 'day');
  const s = scale > 0 ? scale : 1;
  // the art column at the band's left edge, and where its canvas starts
  const x0 = Math.floor(-offsetX / s);
  const left = offsetX + x0 * s;
  const cols = Math.max(1, Math.ceil((width - left) / s));

  useLayoutEffect(() => {
    const update = (): void => setPalette(resolvePalette(theme));
    update();
    return watchPalette(theme, update);
  }, [theme]);

  useLayoutEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const measure = (): void => setWidth(box.clientWidth);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    return () => ro.disconnect();
  }, []);

  useLayoutEffect(() => {
    const ctx = canvasRef.current?.getContext('2d');
    if (!ctx || width <= 0) return;
    // var(--token) reads the page's own color for the current theme
    const box = boxRef.current;
    const css = (c: string): string => {
      const m = /^var\((--[\w-]+)\)$/.exec(c.trim());
      return m && box ? window.getComputedStyle(box).getPropertyValue(m[1] as string).trim() : c;
    };
    // a ragged fade's edge bias follows the scene columns actually on screen
    const heights = ragged ? fadeHeights(cols, x0, ragged, [-offsetX / s, (width - offsetX) / s]) : undefined;
    const rgba = ditherFadeRgba(cols, rows, x0, direction, from === undefined ? null : resolveColor(css(from), palette), resolveColor(css(to), palette), heights);
    const image = ctx.createImageData(cols, rows);
    image.data.set(rgba);
    ctx.putImageData(image, 0, 0);
  }, [cols, rows, x0, direction, from, to, palette, width, ragged, offsetX, s]);

  return (
    <div ref={boxRef} aria-hidden="true" className={className} style={{ position: 'relative', overflow: 'hidden', height: rows * s, pointerEvents: 'none', ...style }}>
      <canvas
        ref={canvasRef}
        width={cols}
        height={rows}
        style={{ position: 'absolute', top: 0, left, width: cols * s, height: rows * s, imageRendering: 'pixelated', display: 'block' }}
      />
    </div>
  );
}
