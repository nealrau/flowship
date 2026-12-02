#!/usr/bin/env node
// Builds every icon file the desktop app ships, from the hand-drawn sources.
//
//   node packages/ui/scripts/build-icons.mjs
//
// Sources:
//   packages/art/src/logo.ts          the ship mark (renderLogo), greys only
//   packages/art/src/badge.ts         the plate greys (PLATE_COLORS.day)
//   packages/ui/src/icons/app-icon.ts the plate and which drawing each size shows
//   packages/ui/src/icons/tray.ts     the 18 x 18 menu bar template icons
//
// Outputs, in apps/desktop/src-tauri/icons/ (everything tauri.conf.json,
// src/tray.rs, and the NSIS installer reference):
//   source/app-icon-1024.png   1024, the large plate at 16x, macOS margin
//   icon.png                   512, at 8x
//   128x128@2x.png             256, at 4x
//   128x128.png                128, at 2x
//   32x32.png                  32, the small plate at 1x
//   icon.icns                  16 (logo alone), 32, 64, 128, 256, 512, 1024
//   icon.ico                   16, 24, 32, 48, 64, 256 (the app, taskbar, installer)
//   tray/tray-<state>.png      18, template image
//   tray/tray-<state>@2x.png   36, template image
//
// Every raster is a whole-number scale of a pixel drawing, so nothing is ever
// resampled. The site favicon belongs to @flowship/art (scripts/logo.mjs).
// Node built-ins only.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { appIconPng, icnsFile, icoFile, trayPng } from './app-icon-raster.mjs';
import { tray, trayStates } from '../src/icons/tray.ts';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..', '..');
const icons = join(root, 'apps', 'desktop', 'src-tauri', 'icons');

const written = [];
function write(path, data) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, data);
  written.push(`${relative(root, path)} (${data.length} bytes)`);
}

write(join(icons, 'source', 'app-icon-1024.png'), appIconPng(1024));
write(join(icons, 'icon.png'), appIconPng(512));
write(join(icons, '128x128@2x.png'), appIconPng(256));
write(join(icons, '128x128.png'), appIconPng(128));
write(join(icons, '32x32.png'), appIconPng(32));
write(join(icons, 'icon.icns'), icnsFile());
write(join(icons, 'icon.ico'), icoFile());

for (const state of trayStates) {
  write(join(icons, 'tray', `tray-${state}.png`), trayPng(tray[state], 1));
  write(join(icons, 'tray', `tray-${state}@2x.png`), trayPng(tray[state], 2));
}

console.log(`wrote ${written.length} files:\n  ${written.join('\n  ')}`);
