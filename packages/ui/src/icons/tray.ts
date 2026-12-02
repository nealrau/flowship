/**
 * Menu bar (tray) icons for macOS, drawn on an 18 x 18 grid.
 *
 * These ship as template images: black pixels plus transparency only, so
 * macOS tints them for light, dark, and highlighted menu bars. Because the
 * system decides the color, the listening state cannot rely on color. It
 * changes shape instead: the speech bubble sail fills in solid and a level
 * meter is cut out of it, while the idle sail is an outline with three
 * quiet dots.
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
    '..................',
    '......1...........',
    '......11111111....',
    '......1.......11..',
    '......1.........1.',
    '......1..1.1.1..1.',
    '......1.........1.',
    '......1.......11..',
    '......1.111111....',
    '......11..........',
    '......1...........',
    '......1...........',
    '.1111111111111111.',
    '..11111111111111..',
    '...111111111111...',
    '....1111111111....',
    '..................',
    '..................',
  ],
  listening: [
    '..................',
    '......1...........',
    '......11111111....',
    '......1111111111..',
    '......11111.11111.',
    '......111.1.1.111.',
    '......111.1.1.111.',
    '......11111.1111..',
    '......11111111....',
    '......11..........',
    '......1...........',
    '......1...........',
    '.1111111111111111.',
    '..11111111111111..',
    '...111111111111...',
    '....1111111111....',
    '..................',
    '..................',
  ],
} as const satisfies Record<string, TrayGrid>;

export type TrayState = keyof typeof grids;

export const tray: Readonly<Record<TrayState, TrayGrid>> = grids;

export const trayStates = Object.keys(grids) as TrayState[];
