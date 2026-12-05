// FlowShip pixel icons: hand-drawn 16 x 16 grids, the React component that
// renders them, and the brand artwork (app icon, favicon, menu bar icons).
// See docs/design/icons.md.
export {
  PixelIcon,
  PIXEL_ICON_GRID,
  pixelIconColorPaths,
  pixelIconPaths,
  snapPixelIconSize,
  type PixelIconColorPath,
  type PixelIconProps,
} from './PixelIcon';
export { FLAME_NAME, FireIcon, flameTier, nextFlame, type FireIconProps, type FlameTier } from './FireIcon';
export { icons, iconNames, iconPalettes, type IconName, type PixelGrid } from './icons';
export { appIconFor, appIconNames, type AppIconName } from './apps';
export { gridPath, gridRects, type PixelRect } from './paths';
export { tray, trayStates, type TrayGrid, type TrayState } from './tray';
export {
  APP_ICON_ARTS,
  APP_ICON_COLORS,
  APP_ICON_MARKS,
  APP_ICON_SIZES,
  appIconGrid,
  steppedSquare,
  type AppIconArt,
  type AppIconArtName,
  type AppIconMark,
  type AppIconSize,
  type MarkRows,
} from './app-icon';
export {
  FlowCursor,
  flowCursorFrameIndex,
  flowCursorHotspot,
  flowCursorPaths,
  type FlowCursorProps,
} from './FlowCursor';
export {
  FLOW_CURSOR_FRAME_COUNTS,
  FLOW_CURSOR_HOTSPOT,
  FLOW_CURSOR_SIZE,
  flowCursorLegend,
  flowCursorSprites,
  flowCursorStates,
  type FlowCursorGrid,
  type FlowCursorInk,
  type FlowCursorPixel,
  type FlowCursorState,
} from './cursor';
