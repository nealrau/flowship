'use client';

/**
 * <WordmarkBanner />: the name in tall display capitals for the footer,
 * raised and colored like the hero's sunset (banner.ts): a gold to rose ramp
 * across the word, pale highlights along the top and left of each stroke,
 * an extrusion toward the lower right in deeper hues of each letter, a dark
 * outline and a teal cast shadow, with a brighter dusk variant. Only the
 * footer uses it; the logo and the badge stay grey.
 *
 * It fills the width it is given at the largest whole number of CSS px per
 * art pixel that fits, and its box clips, so it never makes the page wider.
 * One image named by the brand name as written.
 */
import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import brand from '../../../brand.json';
import { BANNER_DEPTH, drawBanner } from './banner.ts';
import type { PaletteName } from './palette.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';
import { wordmarkText } from './wordmark.ts';

export interface WordmarkBannerProps {
  /** Art pixels of extrusion. Defaults to 3. */
  depth?: number;
  /** The largest CSS px per art pixel. Defaults to 12. */
  maxScale?: number;
  theme?: ArtTheme;
  className?: string;
  style?: CSSProperties;
}

export function WordmarkBanner({ depth = BANNER_DEPTH, maxScale = 12, theme = 'auto', className, style }: WordmarkBannerProps) {
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const text = wordmarkText(brand.name);
  const [palette, setPalette] = useState<PaletteName>(theme === 'dusk' ? 'dusk' : 'day');
  const image = useMemo(() => drawBanner(text, palette, depth), [text, palette, depth]);
  const [k, setK] = useState(0);

  useLayoutEffect(() => {
    const update = (): void => setPalette(resolvePalette(theme));
    update();
    return watchPalette(theme, update);
  }, [theme]);

  useLayoutEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const measure = (): void => setK(Math.max(1, Math.min(maxScale, Math.floor(box.clientWidth / image.width))));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    return () => ro.disconnect();
  }, [image.width, maxScale]);

  useLayoutEffect(() => {
    const ctx = canvasRef.current?.getContext('2d');
    if (!ctx) return;
    const data = ctx.createImageData(image.width, image.height);
    data.data.set(image.rgba);
    ctx.putImageData(data, 0, 0);
  }, [image]);

  return (
    <div ref={boxRef} role="img" aria-label={brand.name} className={className} style={{ width: '100%', overflow: 'hidden', lineHeight: 0, ...style }}>
      <canvas
        ref={canvasRef}
        width={image.width}
        height={image.height}
        aria-hidden="true"
        style={{ display: 'block', maxWidth: 'none', width: image.width * k, height: image.height * k, imageRendering: 'pixelated', visibility: k > 0 ? 'visible' : 'hidden' }}
      />
    </div>
  );
}
