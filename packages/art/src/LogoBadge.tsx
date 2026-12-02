'use client';

/**
 * <LogoBadge size="md" />: the ship and the name in capitals on a raised
 * pixel plate, in greys.
 *
 * The plate and the name are one pixel-art image drawn by badge.ts at one
 * image pixel per CSS pixel (3 CSS px per plate and letter pixel at `md`,
 * 4 at `lg`); the ship is a live ShipLogo laid over it, so it can animate
 * and follow the theme. The name is the brand name from brand.json in
 * capitals; the badge is one image named by the brand name as written.
 *
 * md: the 32 px ship (the 16 px drawing at 2x), for the nav and the sidebar.
 * lg: the 64 px ship (the 32 px drawing at 2x), for the footer and larger
 * placements. Fixed size, inline-block, so it can sit inside a link.
 */
import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import brand from '../../../brand.json';
import { badgeLayout, drawBadge } from './badge.ts';
import type { BadgeSize } from './badge.ts';
import type { PaletteName } from './palette.ts';
import { ShipLogo } from './ShipLogo.tsx';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';
import { wordmarkText } from './wordmark.ts';

export interface LogoBadgeProps {
  size?: BadgeSize;
  theme?: ArtTheme;
  animated?: boolean;
  className?: string;
}

export function LogoBadge({ size = 'md', theme = 'auto', animated = false, className }: LogoBadgeProps) {
  const text = wordmarkText(brand.name);
  const layout = useMemo(() => badgeLayout(size, text), [size, text]);
  const plateRef = useRef<HTMLCanvasElement>(null);
  const [palette, setPalette] = useState<PaletteName>(theme === 'dusk' ? 'dusk' : 'day');

  // Follow the theme (auto watches data-theme and the color scheme).
  useLayoutEffect(() => {
    const update = (): void => setPalette(resolvePalette(theme));
    update();
    return watchPalette(theme, update);
  }, [theme]);

  // Draw the plate and the name before the browser paints.
  useLayoutEffect(() => {
    const ctx = plateRef.current?.getContext('2d');
    if (!ctx) return;
    const img = drawBadge(size, palette, text, null);
    const data = ctx.createImageData(img.width, img.height);
    data.data.set(img.rgba);
    ctx.putImageData(data, 0, 0);
  }, [size, palette, text]);

  return (
    <span
      role="img"
      aria-label={brand.name}
      className={className}
      style={{ display: 'inline-block', position: 'relative', verticalAlign: 'middle', width: layout.width, height: layout.height, lineHeight: 0 }}
    >
      <canvas
        ref={plateRef}
        aria-hidden="true"
        width={layout.width}
        height={layout.height}
        style={{ position: 'absolute', left: 0, top: 0, width: layout.width, height: layout.height, imageRendering: 'pixelated', pointerEvents: 'none' }}
      />
      <span aria-hidden="true" style={{ position: 'absolute', left: layout.ship.x, top: layout.ship.y, lineHeight: 0 }}>
        <ShipLogo size={layout.ship.size} theme={palette} animated={animated} title="" />
      </span>
    </span>
  );
}
