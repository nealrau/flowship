import { useId, type CSSProperties, type Ref, type SVGProps } from 'react';
import { iconPalettes, icons, type IconName } from './icons';
import { gridPath } from './paths';

export type { IconName };

/** The design grid. Pixel art only stays crisp at whole multiples of it. */
export const PIXEL_ICON_GRID = 16;

export interface PixelIconProps
  extends Omit<SVGProps<SVGSVGElement>, 'name' | 'children' | 'width' | 'height' | 'viewBox' | 'ref'> {
  /** Which icon to draw. */
  name: IconName;
  /**
   * Rendered width and height in CSS pixels. Must be a multiple of 16
   * (16, 32, 48, ...). Any other value is rounded to the nearest multiple,
   * with a console warning, so the pixels never blur.
   */
  size?: number;
  /**
   * Accessible name. Without a title the icon is decorative and hidden from
   * assistive technology; with one it is exposed as an image.
   */
  title?: string;
  className?: string;
  ref?: Ref<SVGSVGElement>;
}

/** Tone 2 can be recolored from CSS, for example the live vermilion. */
const TONE_2_STYLE: CSSProperties = { fill: 'var(--pixel-icon-2, currentColor)' };

const pathCache = new Map<IconName, readonly [tone1: string, tone2: string]>();

/** Path data for both tones of an icon, computed once per icon. */
export function pixelIconPaths(name: IconName): readonly [tone1: string, tone2: string] {
  let paths = pathCache.get(name);
  if (!paths) {
    const grid = icons[name];
    paths = [gridPath(grid, '1'), gridPath(grid, '2')];
    pathCache.set(name, paths);
  }
  return paths;
}

/** The letters an app icon's grid uses for its own colors, in palette order. */
const PALETTE_KEYS = ['a', 'b', 'c', 'd'] as const;

export interface PixelIconColorPath {
  /** The fixed color from the icon's palette. */
  readonly fill: string;
  readonly d: string;
}

const colorPathCache = new Map<IconName, readonly PixelIconColorPath[]>();

/** Path data for an app icon's own colors, one path per color. Empty for every icon without a palette. */
export function pixelIconColorPaths(name: IconName): readonly PixelIconColorPath[] {
  let paths = colorPathCache.get(name);
  if (!paths) {
    const grid = icons[name];
    paths = (iconPalettes[name] ?? [])
      .map((fill, i) => ({ fill, d: gridPath(grid, PALETTE_KEYS[i] ?? '') }))
      .filter((path) => path.d !== '');
    colorPathCache.set(name, paths);
  }
  return paths;
}

const warnedSizes = new Set<number>();

/** Snap a requested size to a whole multiple of the 16 px grid (minimum 16). */
export function snapPixelIconSize(size: number): number {
  const snapped = Number.isFinite(size) ? Math.max(PIXEL_ICON_GRID, Math.round(size / PIXEL_ICON_GRID) * PIXEL_ICON_GRID) : PIXEL_ICON_GRID;
  if (snapped !== size && !warnedSizes.has(size)) {
    warnedSizes.add(size);
    console.warn(`PixelIcon: size ${size} is not a multiple of ${PIXEL_ICON_GRID}; rendering at ${snapped} so the pixels stay crisp.`);
  }
  return snapped;
}

/**
 * A FlowShip pixel icon as an inline SVG.
 *
 * Tone 1 pixels use currentColor. Tone 2 pixels use
 * var(--pixel-icon-2, currentColor), so a parent can set
 * `--pixel-icon-2: var(--live)` to light up a recording dot while the rest of
 * the icon follows the text color. App icons also carry their own fixed
 * colors (`iconPalettes`), drawn over the ink.
 */
export function PixelIcon({ name, size = PIXEL_ICON_GRID, title, className, ref, ...rest }: PixelIconProps) {
  const titleId = useId();
  const px = snapPixelIconSize(size);
  const [tone1, tone2] = pixelIconPaths(name);
  const colors = pixelIconColorPaths(name);
  const labelled = typeof title === 'string' && title.length > 0;
  const a11y = labelled ? { role: 'img', 'aria-labelledby': titleId } : { 'aria-hidden': true as const };

  return (
    <svg
      ref={ref}
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 16 16"
      width={px}
      height={px}
      shapeRendering="crispEdges"
      className={className}
      data-pixel-icon={name}
      {...a11y}
      {...rest}
    >
      {labelled ? <title id={titleId}>{title}</title> : null}
      {tone1 ? <path d={tone1} fill="currentColor" /> : null}
      {tone2 ? <path d={tone2} style={TONE_2_STYLE} /> : null}
      {colors.map(({ fill, d }) => (
        <path key={fill} d={d} fill={fill} />
      ))}
    </svg>
  );
}
