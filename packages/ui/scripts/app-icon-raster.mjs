// Rasters and containers for the FlowShip app icon and menu bar icons.
//
// The icon is a white mark on a black plate, both described in
// packages/ui/src/icons/app-icon.ts on a unit grid; every size is a
// whole-number scale of one of its grids. Shared by build-icons.mjs,
// preview-icons.mjs and icons.test.mjs. Node built-ins only.
import { APP_ICON_ARTS, APP_ICON_COLORS, APP_ICON_SIZES, appIconGrid } from '../src/icons/app-icon.ts';
import { encodePng } from '../../../scripts/lib/png.mjs';

const rgba = (hex) => [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16), 255];
const COLOR = { k: rgba(APP_ICON_COLORS.plate), X: rgba(APP_ICON_COLORS.mark) };

/** Layout for one canvas size: its art, unit grid, and pixels per unit. */
export function appIconLayout(size) {
  const spec = APP_ICON_SIZES.find((s) => s.size === size);
  if (!spec) throw new Error(`no app icon size ${size}`);
  const art = APP_ICON_ARTS[spec.art];
  if (art.grid * spec.scale !== size) throw new Error(`app icon ${size}: grid ${art.grid} at ${spec.scale}x is not ${size} px`);
  const margin = (art.grid - art.face) / 2;
  if (!Number.isInteger(margin)) throw new Error(`app icon ${size}: plate margin ${margin} is not a whole unit`);
  return { spec, art, grid: appIconGrid(art), unit: spec.scale, plateOffset: margin * spec.scale };
}

/** The app icon at a canvas size, as RGBA (transparent outside the plate). */
export function renderAppIcon(size) {
  const { grid, unit } = appIconLayout(size);
  const out = new Uint8Array(size * size * 4);
  grid.forEach((row, gy) => {
    [...row].forEach((ch, gx) => {
      const color = COLOR[ch];
      if (!color) return;
      for (let y = 0; y < unit; y++) {
        for (let x = 0; x < unit; x++) out.set(color, ((gy * unit + y) * size + gx * unit + x) * 4);
      }
    });
  });
  return out;
}

export const appIconPng = (size) => encodePng(size, size, renderAppIcon(size));

// --- ICNS ----------------------------------------------------------------------------
// The same entry set the Tauri CLI writes: legacy RLE entries for 16 and 32
// (is32 + s8mk, il32 + l8mk) and PNG entries for everything else.
const ICNS_PNG = [
  ['ic11', 32], // 16 pt @2x
  ['ic12', 64], // 32 pt @2x
  ['ic07', 128],
  ['ic13', 256], // 128 pt @2x
  ['ic08', 256],
  ['ic14', 512], // 256 pt @2x
  ['ic09', 512],
  ['ic10', 1024], // 512 pt @2x
];

/** Apple's icns run-length encoding for one 8-bit channel. */
export function icnsRle(bytes) {
  const out = [];
  let i = 0;
  while (i < bytes.length) {
    let run = 1;
    while (i + run < bytes.length && run < 130 && bytes[i + run] === bytes[i]) run++;
    if (run >= 3) {
      out.push(0x80 + run - 3, bytes[i]);
      i += run;
      continue;
    }
    const lit = [];
    while (i < bytes.length && lit.length < 128) {
      if (i + 2 < bytes.length && bytes[i] === bytes[i + 1] && bytes[i] === bytes[i + 2]) break;
      lit.push(bytes[i]);
      i++;
    }
    out.push(lit.length - 1, ...lit);
  }
  return Buffer.from(out);
}

/** Decode one channel of icns RLE (used by the tests). */
export function icnsUnrle(buf, count, start = 0) {
  const out = [];
  let i = start;
  while (out.length < count) {
    const c = buf[i++];
    if (c >= 0x80) {
      const v = buf[i++];
      for (let n = 0; n < c - 0x80 + 3; n++) out.push(v);
    } else {
      for (let n = 0; n <= c; n++) out.push(buf[i++]);
    }
  }
  return { bytes: Uint8Array.from(out.slice(0, count)), next: i };
}

function legacyEntries(size, rgbaTag, maskTag) {
  const px = renderAppIcon(size);
  const n = size * size;
  const channel = (o) => Uint8Array.from({ length: n }, (_, i) => px[i * 4 + o]);
  const rgb = Buffer.concat([icnsRle(channel(0)), icnsRle(channel(1)), icnsRle(channel(2))]);
  return [[rgbaTag, rgb], [maskTag, Buffer.from(channel(3))]];
}

export function icnsFile() {
  const entries = [...legacyEntries(16, 'is32', 's8mk'), ...legacyEntries(32, 'il32', 'l8mk'), ...ICNS_PNG.map(([tag, size]) => [tag, appIconPng(size)])];
  const chunks = entries.map(([tag, data]) => {
    const head = Buffer.alloc(8);
    head.write(tag, 0, 'ascii');
    head.writeUInt32BE(8 + data.length, 4);
    return Buffer.concat([head, data]);
  });
  const body = Buffer.concat(chunks);
  const head = Buffer.alloc(8);
  head.write('icns', 0, 'ascii');
  head.writeUInt32BE(8 + body.length, 4);
  return Buffer.concat([head, body]);
}

export const ICNS_ENTRIES = ['is32', 's8mk', 'il32', 'l8mk', ...ICNS_PNG.map(([t]) => t)];
export const ICNS_PNG_SIZES = Object.fromEntries(ICNS_PNG);

// --- ICO ---------------------------------------------------------------------------------
// PNG-compressed entries, the same sizes the Tauri CLI writes. Windows uses
// them for the app, the taskbar, and the NSIS installer.
export const ICO_SIZES = [16, 24, 32, 48, 64, 256];

export function icoFile() {
  const pngs = ICO_SIZES.map((s) => appIconPng(s));
  const head = Buffer.alloc(6);
  head.writeUInt16LE(0, 0);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pngs.length, 4);
  let offset = 6 + 16 * pngs.length;
  const dir = pngs.map((png, i) => {
    const e = Buffer.alloc(16);
    const s = ICO_SIZES[i];
    e[0] = s >= 256 ? 0 : s;
    e[1] = s >= 256 ? 0 : s;
    e[2] = 0;
    e[3] = 0;
    e.writeUInt16LE(1, 4);
    e.writeUInt16LE(32, 6);
    e.writeUInt32LE(png.length, 8);
    e.writeUInt32LE(offset, 12);
    offset += png.length;
    return e;
  });
  return Buffer.concat([head, ...dir, ...pngs]);
}

// --- tray ---------------------------------------------------------------------------------
/** A menu bar template grid as a PNG: opaque black where '1', transparent elsewhere. */
export function trayPng(grid, scale) {
  const n = grid.length * scale;
  const out = new Uint8Array(n * n * 4);
  grid.forEach((row, gy) => {
    [...row].forEach((ch, gx) => {
      if (ch !== '1') return;
      for (let y = 0; y < scale; y++) for (let x = 0; x < scale; x++) out.set([0, 0, 0, 255], ((gy * scale + y) * n + gx * scale + x) * 4);
    });
  });
  return encodePng(n, n, out);
}
