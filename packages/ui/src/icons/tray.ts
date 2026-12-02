/**
 * Menu bar (tray) icons for macOS, drawn on an 18 x 18 grid.
 *
 * The ship is the logo's two-masted ship (@flowship/art, the 16 px drawing)
 * reduced to one bit: its spars, hull and shaded edges are black and its sail
 * panels are cut out, so it reads as the logo in the menu bar.
 *
 * These ship as template images: black pixels plus transparency only, so
 * macOS tints them for light, dark, and highlighted menu bars. Because the
 * system decides the color, the listening state cannot rely on color. It
 * changes shape instead: idle, the ship floats over a calm waterline;
 * listening, it rides a sound wave.
 *
 *   '.'  transparent
 *   '1'  opaque black (tinted by the system)
 *
 * packages/ui/scripts/build-icons.mjs writes tray-<state>.png (18 x 18) and
 * tray-<state>@2x.png (36 x 36, nearest neighbour) to
 * apps/desktop/src-tauri/icons/tray/. No imports, so Node can load this file.
 */

export type TrayGrid = readonly string[];

const grids = {
  idle: [
    '.......111........',
    '.......11...111...',
    '......1111..1.1...',
    '......1..1.11111..',
    '.....1111111..11..',
    '.....1....11..11..',
    '.....1....1111111.',
    '...1111111111..11.',
    '...1.......11..11.',
    '.111.......111111.',
    '...11111111.......',
    '...........11111..',
    '.....11111111111..',
    '......1111111111..',
    '.......11111111...',
    '..................',
    '..11111111111111..',
    '..................',
  ],
  listening: [
    '.......111........',
    '.......11...111...',
    '......1111..1.1...',
    '......1..1.11111..',
    '.....1111111..11..',
    '.....1....11..11..',
    '.....1....1111111.',
    '...1111111111..11.',
    '...1.......11..11.',
    '.111.......111111.',
    '...11111111.......',
    '...........11111..',
    '.....11111111111..',
    '......1111111111..',
    '.......11111111...',
    '..................',
    '..11..11..11..11..',
    '.1..11..11..11..1.',
  ],
} as const satisfies Record<string, TrayGrid>;

export type TrayState = keyof typeof grids;

export const tray: Readonly<Record<TrayState, TrayGrid>> = grids;

export const trayStates = Object.keys(grids) as TrayState[];
