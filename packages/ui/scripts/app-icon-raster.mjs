// Rasters and containers for the FlowShip app icon and menu bar icons.
//
// The ship comes straight from @flowship/art (`renderLogo`), the plate from
// packages/ui/src/icons/app-icon.ts in the badge's day greys (`PLATE_COLORS`),
// so the icon always matches the logo. Shared by build-icons.mjs,
// preview-icons.mjs and icons.test.mjs. Node built-ins only.
import { renderLogo, LOGO_SCALE } from '../../art/src/logo.ts';
import { PLATE_COLORS } from '../../art/src/badge.ts';
import { APP_ICON_PLATES, APP_ICON_SIZES, appIconPlate } from '../src/icons/app-icon.ts';
import { encodePng } from '../../../scripts/lib/png.mjs';

const rgba = (hex) => [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16), 255];

const greys = PLATE_COLORS.day;
/** Plate role to color: the badge's day greys. */
export const PLATE_ROLE_COLORS = {
  k: greys.border,
  f: greys.face,
  h: greys.highlight,
  d: greys.shade,
  s: greys.side,
  u: greys.under,
  x: greys.shadow,
};

/** A logo drawing at one pixel per logo pixel, taken from renderLogo at a size that shows it. */
export function logoDrawing(drawing) {
  const entry = Object.entries(LOGO_SCALE).find(([, s]) => s.drawing === drawing);
  if (!entry) throw new Error(`no logo size shows the ${drawing} px drawing`);
  const [size, { px }] = entry;
  const big = renderLogo(Number(size), 0, 'day');
  const out = new Uint8Array(drawing * drawing * 4);
  for (let y = 0; y < drawing; y++) {
    for (let x = 0; x < drawing; x++) {
      const s = (y * px * big.width + x * px) * 4;
      out.set(big.rgba.subarray(s, s + 4), (y * drawing + x) * 4);
    }
  }
  return out;
}

const drawings = new Map();
const drawingOf = (d) => {
  if (!drawings.has(d)) drawings.set(d, logoDrawing(d));
  return drawings.get(d);
};

/** Paint `src` (n x n RGBA) into `dst` (size x size) at (ox, oy), each pixel k x k, skipping clear pixels. */
function paint(dst, size, src, n, k, ox, oy) {
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const s = (y * n + x) * 4;
      if (!src[s + 3]) continue;
      for (let yy = 0; yy < k; yy++) {
        for (let xx = 0; xx < k; xx++) dst.set(src.subarray(s, s + 4), ((oy + y * k + yy) * size + ox + x * k + xx) * 4);
      }
    }
  }
}

/** Layout for one canvas size: where the plate and the ship land, in device pixels. */
export function appIconLayout(size) {
  const spec = APP_ICON_SIZES.find((s) => s.size === size);
  if (!spec) throw new Error(`no app icon size ${size}`);
  if (spec.art === 'bare') {
    const off = (size - 16 * spec.scale) / 2;
    return { spec, plate: null, plateOffset: null, ship: { drawing: 16, x: off, y: off, scale: spec.scale } };
  }
  const plate = APP_ICON_PLATES[spec.art];
  const rows = appIconPlate(plate);
  const k = plate.unit * spec.scale;
  const off = (size - rows.length * k) / 2;
  const margin = (plate.face * plate.unit - plate.drawing) / 2;
  for (const [what, v] of [['plate offset', off], ['ship margin', margin]]) {
    if (!Number.isInteger(v)) throw new Error(`app icon ${size}: ${what} ${v} is not a whole pixel`);
  }
  return {
    spec,
    plate: { rows, k },
    plateOffset: off,
    ship: { drawing: plate.drawing, x: off + margin * spec.scale, y: off + margin * spec.scale, scale: spec.scale },
  };
}

/** The app icon at a canvas size, as RGBA (transparent outside the plate). */
export function renderAppIcon(size) {
  const { plate, plateOffset, ship } = appIconLayout(size);
  const out = new Uint8Array(size * size * 4);
  if (plate) {
    plate.rows.forEach((row, py) => {
      [...row].forEach((role, px) => {
        if (role === '.') return;
        const color = rgba(PLATE_ROLE_COLORS[role]);
        for (let y = 0; y < plate.k; y++) {
          for (let x = 0; x < plate.k; x++) out.set(color, ((plateOffset + py * plate.k + y) * size + plateOffset + px * plate.k + x) * 4);
        }
      });
    });
  }
  paint(out, size, drawingOf(ship.drawing), ship.drawing, ship.scale, ship.x, ship.y);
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
