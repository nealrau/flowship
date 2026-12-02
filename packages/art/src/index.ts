/**
 * @flowship/art: original pixel scenes for the FlowShip site, authored as
 * palette-indexed code. Import the React component from here, or the pure
 * renderer from "@flowship/art/render" when React is not around.
 */
export { PixelScene } from './PixelScene.tsx';
export type { PixelSceneFit, PixelSceneProps, PixelSceneTheme } from './PixelScene.tsx';
export { LogoLockup, ShipLogo, ShipLogo as LogoIcon } from './ShipLogo.tsx';
export type { LogoLockupProps, ShipLogoProps } from './ShipLogo.tsx';
export { LogoBadge } from './LogoBadge.tsx';
export type { LogoBadgeProps } from './LogoBadge.tsx';
export { BADGE, PLATE, PLATE_COLORS, badgeLayout, drawBadge, drawPlate } from './badge.ts';
export type { BadgeImage, BadgeLayout, BadgeSize, BadgeSpec, PlateColors, PlateImage } from './badge.ts';
export { WORDMARK_CHARS, WORDMARK_INK, WORDMARK_ROWS, WORDMARK_TRACK, wordmark, wordmarkRgba, wordmarkText } from './wordmark.ts';
export type { Wordmark } from './wordmark.ts';
export type { ArtTheme } from './theme.ts';

export {
  LOGO_DRAWINGS,
  LOGO_FPS,
  LOGO_FRAMES,
  LOGO_GREYS,
  LOGO_LEGEND,
  LOGO_ROLES,
  LOGO_SCALE,
  LOGO_SIZES,
  LOGO_STILL,
  drawLogo,
  logoPose,
  logoToRgba,
  renderLogo,
} from './logo.ts';
export type { LogoDrawing, LogoImage, LogoSize } from './logo.ts';

export { renderScene, renderIndexed, indexedToRgba } from './render.ts';
export type { RenderedFrame } from './render.ts';

export { DISPERSE_SPAN, LAYER_PAD, MAX_LEAN, ParallaxTracker, parallaxLayers, parallaxOffsets, renderLayers, scrollTravel } from './layers.ts';
export type { LayerFrame, LayerImage, LayerOffset, ParallaxInput, ParallaxLayer } from './layers.ts';
export { useScrollParallax } from './useScrollParallax.ts';
export type { ScrollParallaxOptions } from './useScrollParallax.ts';
export { motionAllowed, watchMotion } from './motion.ts';

export { scenes, sceneIds, getScene } from './scenes/index.ts';
export type { SceneId } from './scenes/index.ts';
export type { Scene, Rect } from './scene.ts';

export { C, PALETTE, PALETTE_SIZE, UI_COLORS, palettes, paletteRgba } from './palette.ts';
export type { ColorName, PaletteEntry, PaletteName } from './palette.ts';

export { CLEAR, Raster, bayer2, bayer4, dither2, dither4, hash, layer, rng, sprite } from './raster.ts';
export type { Point, Sprite } from './raster.ts';
