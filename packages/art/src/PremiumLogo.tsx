'use client';

/**
 * <PremiumLogo variant="A" size="md" />: FLOWSHIP PREMIUM, for members of the
 * Premium plan. It takes the place of <LogoBadge /> and only for Premium
 * members; a Free user keeps the normal badge. See docs/design/premium-logo.md.
 *
 * Same sizing props as LogoBadge. The plates and the letters are one
 * pixel-art image drawn by premium.ts at one image pixel per CSS pixel; the
 * ship is a live ShipLogo laid over it. Nothing moves unless `animated` is
 * set, and the ship then follows the reduced motion setting like the badge.
 *
 * A: PREMIUM beside the badge in a rainbow plate (wide places). B: PREMIUM
 * below FLOWSHIP in a rainbow strip (narrow places, the sidebar). C: all grey.
 */
import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import brand from '../../../brand.json';
import type { BadgeSize } from './badge.ts';
import type { PaletteName } from './palette.ts';
import { drawPremiumLogo, premiumLayout, PREMIUM_TEXT } from './premium.ts';
import type { PremiumVariant } from './premium.ts';
import { ShipLogo } from './ShipLogo.tsx';
import { resolvePalette, watchPalette } from './theme.ts';
import type { ArtTheme } from './theme.ts';

export interface PremiumLogoProps {
  /** A is the default: the badge with PREMIUM to its right. */
  variant?: PremiumVariant;
  size?: BadgeSize;
  theme?: ArtTheme;
  animated?: boolean;
  className?: string;
}

export function PremiumLogo({ variant = 'A', size = 'md', theme = 'auto', animated = false, className }: PremiumLogoProps) {
  const layout = useMemo(() => premiumLayout(variant, size), [variant, size]);
  const plateRef = useRef<HTMLCanvasElement>(null);
  const [palette, setPalette] = useState<PaletteName>(theme === 'dusk' ? 'dusk' : 'day');

  useLayoutEffect(() => {
    const update = (): void => setPalette(resolvePalette(theme));
    update();
    return watchPalette(theme, update);
  }, [theme]);

  useLayoutEffect(() => {
    const ctx = plateRef.current?.getContext('2d');
    if (!ctx) return;
    const img = drawPremiumLogo(variant, size, palette, null);
    const data = ctx.createImageData(img.width, img.height);
    data.data.set(img.rgba);
    ctx.putImageData(data, 0, 0);
  }, [variant, size, palette]);

  return (
    <span
      role="img"
      aria-label={`${brand.name} Premium`}
      data-premium-logo={variant}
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

/** The words the logo spells, for callers that need plain text. */
export const PREMIUM_LOGO_TEXT = PREMIUM_TEXT;
