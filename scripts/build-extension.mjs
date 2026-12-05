#!/usr/bin/env node
// Packs the Chrome extension (extensions/chrome) as the zip the Chrome Web Store takes, and
// draws its icons from the app's ship mark with the existing icon scripts.
//
//   node scripts/build-extension.mjs [output folder]   the zip, default dist/extension
//   node scripts/build-extension.mjs --icons          rewrites extensions/chrome/icons
//
// The zip holds the manifest at its root, without the development `key` (the store gives the
// extension its own key and id), and only the files the extension runs: no tests, no ids file.
// Node built-ins and the system zip only.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const extensionDir = join(repo, 'extensions', 'chrome');
export const ICON_SIZES = [16, 32, 48, 128];

/** Files and folders of the extension that go into the zip. */
export const PACKED = ['manifest.json', 'background.js', 'popup.html', 'popup.css', 'popup.js', 'src', 'icons'];

export function appVersion() {
  return JSON.parse(readFileSync(join(repo, 'apps/desktop/package.json'), 'utf8')).version;
}

export async function writeIcons() {
  const { appIconPng } = await import('../packages/ui/scripts/app-icon-raster.mjs');
  mkdirSync(join(extensionDir, 'icons'), { recursive: true });
  for (const size of ICON_SIZES) writeFileSync(join(extensionDir, 'icons', `icon-${size}.png`), appIconPng(size));
  return ICON_SIZES.map((s) => `extensions/chrome/icons/icon-${s}.png`);
}

/** Copies what ships into `stage` and returns the manifest that ships. */
export function stageFiles(stage) {
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  for (const name of PACKED) {
    const from = join(extensionDir, name);
    if (!existsSync(from)) throw new Error(`extensions/chrome/${name} is missing`);
    cpSync(from, join(stage, name), { recursive: true });
  }
  const manifest = JSON.parse(readFileSync(join(stage, 'manifest.json'), 'utf8'));
  // The store assigns its own key, and with it the extension's id.
  delete manifest.key;
  writeFileSync(join(stage, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  return manifest;
}

/** Every file under a folder, relative to it, sorted. */
export function listFiles(dir) {
  const out = [];
  const walk = (d) => {
    for (const entry of readdirSync(d).sort()) {
      const path = join(d, entry);
      if (statSync(path).isDirectory()) walk(path);
      else out.push(relative(dir, path));
    }
  };
  walk(dir);
  return out;
}

/** Builds the zip into `outDir` and returns its path. */
export function buildZip(outDir) {
  const out = resolve(outDir);
  const stage = join(out, 'stage');
  const manifest = stageFiles(stage);
  const zip = join(out, `flowship-chrome-${manifest.version}.zip`);
  rmSync(zip, { force: true });
  // -X leaves out file times and owners; the manifest is at the zip's root.
  execFileSync('zip', ['-X', '-q', '-r', zip, ...listFiles(stage)], { cwd: stage });
  rmSync(stage, { recursive: true, force: true });
  return zip;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const arg = process.argv[2];
  if (arg === '--icons') {
    console.log((await writeIcons()).join('\n'));
  } else {
    const zip = buildZip(arg ?? join(repo, 'dist', 'extension'));
    console.log(`${relative(repo, zip)} (${statSync(zip).size} bytes)`);
  }
}
