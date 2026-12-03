'use client';

/**
 * <WordmarkBanner />: the name in capitals as large raised pixel letters
 * that fill the width they are given, at the largest whole number of CSS px
 * per letter pixel that fits (never wider than the container, so no
 * horizontal scroll). Greys only, like the logo: an ink face and a one step
 * grey extrusion down and to the right (raisedWordmark in wordmark.ts). One
 * image named by the brand name as written.
 */
import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import brand from '../../../brand.json';
import type { PaletteName } from './palette.ts';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';
import { raisedWordmark, wordmark, wordmarkText } from './wordmark.ts';

export interface WordmarkBannerProps {
  /** Letter pixels of depth. Defaults to 1. */
  depth?: number;
  /** The largest CSS px per letter pixel. Defaults to 24. */
  maxScale?: number;
  theme?: ArtTheme;
  className?: string;
  style?: CSSProperties;
}

export function WordmarkBanner({ depth = 1, maxScale = 24, theme = 'auto', className, style }: WordmarkBannerProps) {
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const mark = useMemo(() => wordmark(wordmarkText(brand.name)), []);
  const w = mark.width + depth;
  const h = mark.height + depth;
  const [k, setK] = useState(0);
  const [palette, setPalette] = useState<PaletteName>(theme === 'dusk' ? 'dusk' : 'day');

  useLayoutEffect(() => {
    const update = (): void => setPalette(resolvePalette(theme));
    update();
    return watchPalette(theme, update);
  }, [theme]);

  useLayoutEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const measure = (): void => setK(Math.max(1, Math.min(maxScale, Math.floor(box.clientWidth / w))));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    return () => ro.disconnect();
  }, [w, maxScale]);

  useLayoutEffect(() => {
    const ctx = canvasRef.current?.getContext('2d');
    if (!ctx) return;
    const img = raisedWordmark(mark, depth, palette);
    const data = ctx.createImageData(img.width, img.height);
    data.data.set(img.rgba);
    ctx.putImageData(data, 0, 0);
  }, [mark, depth, palette]);

  return (
    <div ref={boxRef} role="img" aria-label={brand.name} className={className} style={{ width: '100%', lineHeight: 0, ...style }}>
      <canvas
        ref={canvasRef}
        width={w}
        height={h}
        aria-hidden="true"
        style={{ display: 'block', width: w * k, height: h * k, imageRendering: 'pixelated', visibility: k > 0 ? 'visible' : 'hidden' }}
      />
    </div>
  );
}
