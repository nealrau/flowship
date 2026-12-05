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
export { PremiumLogo, PREMIUM_LOGO_TEXT } from './PremiumLogo.tsx';
export type { PremiumLogoProps } from './PremiumLogo.tsx';
export { PREMIUM_BORDER, PREMIUM_COLORS, PREMIUM_FILL, PREMIUM_GREY, PREMIUM_NAME, PREMIUM_PLATE, PREMIUM_TEXT, PREMIUM_WORD, drawPremiumLogo, premiumColors, premiumLayout, spacedWordmark } from './premium.ts';
export type { PremiumImage, PremiumLayout, PremiumVariant } from './premium.ts';
export { BADGE, PLATE, PLATE_COLORS, badgeLayout, drawBadge, drawPlate } from './badge.ts';
export type { BadgeImage, BadgeLayout, BadgeSize, BadgeSpec, PlateColors, PlateImage, PlateSurface } from './badge.ts';
export { WORDMARK_CHARS, WORDMARK_DEPTH_GREYS, WORDMARK_INK, WORDMARK_ROWS, WORDMARK_TRACK, raisedWordmark, wordmark, wordmarkRgba, wordmarkText } from './wordmark.ts';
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
export { useParallax, useScrollParallax } from './useScrollParallax.ts';
export type { ParallaxOptions, ScrollParallaxOptions } from './useScrollParallax.ts';
export { DitherFade } from './DitherFade.tsx';
export type { DitherFadeProps } from './DitherFade.tsx';
export { FADE_ROWS, ditherFade, ditherFadeRgba, fadeCoverage, fadeHeights, raggedRows, resolveColor } from './fade.ts';
export type { FadeDirection, FadeZone, RaggedFade } from './fade.ts';
export { ORNAMENT_MAX_LAG, Ornament } from './Ornament.tsx';
export type { OrnamentProps } from './Ornament.tsx';
export { ORNAMENTS, ORNAMENT_NAMES, drawOrnament, getOrnament, ornamentToRgba, renderOrnament } from './ornaments.ts';
export { WordmarkBanner } from './WordmarkBanner.tsx';
export { Laptop } from './Laptop.tsx';
export type { LaptopProps } from './Laptop.tsx';
export { LAPTOP_ALT, LAPTOP_FPS, LAPTOP_FRAMES, LAPTOP_HEIGHT, LAPTOP_STILL, LAPTOP_WIDTH, drawLaptop, laptopToRgba, renderLaptop } from './laptop.ts';
export { BANNER_COLORS, BANNER_DEPTH, BANNER_ROWS, bannerMark, contrast, drawBanner } from './banner.ts';
export type { BannerColors, BannerMark } from './banner.ts';
export type { WordmarkBannerProps } from './WordmarkBanner.tsx';
export { SeaStrip } from './SeaStrip.tsx';
export type { SeaStripProps } from './SeaStrip.tsx';
export { STRIP_FPS, STRIP_ROWS, drawStrip, stripFrames } from './strip.ts';
export type { OrnamentDef, OrnamentName } from './ornaments.ts';
export { motionAllowed, watchMotion } from './motion.ts';

export { scenes, sceneIds, getScene } from './scenes/index.ts';
export type { SceneId } from './scenes/index.ts';
export type { Scene, Rect } from './scene.ts';

export { C, PALETTE, PALETTE_SIZE, UI_COLORS, palettes, paletteRgba } from './palette.ts';
export type { ColorName, PaletteEntry, PaletteName } from './palette.ts';

export { CLEAR, Raster, bayer2, bayer4, dither2, dither4, hash, layer, rng, sprite } from './raster.ts';
export type { Point, Sprite } from './raster.ts';
