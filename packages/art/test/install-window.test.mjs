// node --test test/
// The install window (docs/design/install-window.md): the two background images
// of the Mac disk image have the right sizes, use only the allowed greys, keep
// the two icon spots and the two name areas clear, and the 2x image is the 1x
// image doubled exactly. The files on disk are what the code draws.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import {
  INSTALL_COLORS, INSTALL_LINE, INSTALL_LINE_WIDTH, INSTALL_BADGE_SIZE, INSTALL_NAME, INSTALL_UNIT, INSTALL_WINDOW, iconArea, installBadge, nameArea, renderInstallWindow,
} from '../src/install-window.ts';
import { drawBadge } from '../src/badge.ts';

const inBadge = (x, y, scale) => {
  const b = installBadge();
  return x >= b.x * scale && x < (b.x + b.width) * scale && y >= b.y * scale && y < (b.y + b.height) * scale;
};

const here = dirname(fileURLToPath(import.meta.url));
const dmg = join(here, '..', '..', '..', 'apps', 'desktop', 'src-tauri', 'dmg');

/** Decode the PNGs this repo writes: 8-bit RGBA, no interlace, filter none. */
function decodePng(buf) {
  assert.deepEqual([...buf.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  let off = 8;
  let width = 0;
  let height = 0;
  const idat = [];
  while (off < buf.length) {
    const len = buf.readUInt32BE(off);
    const type = buf.subarray(off + 4, off + 8).toString('ascii');
    const data = buf.subarray(off + 8, off + 8 + len);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      assert.equal(data[8], 8);
      assert.equal(data[9], 6);
    }
    if (type === 'IDAT') idat.push(data);
    off += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * 4;
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    assert.equal(raw[y * (stride + 1)], 0, 'filter none');
    rgba.set(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)), y * stride);
  }
  return { width, height, rgba };
}

const files = {
  1: decodePng(readFileSync(join(dmg, 'background.png'))),
  2: decodePng(readFileSync(join(dmg, 'background@2x.png'))),
};
const hexAt = (img, x, y) => {
  const o = (y * img.width + x) * 4;
  assert.equal(img.rgba[o + 3], 255, `opaque at ${x},${y}`);
  return `#${((img.rgba[o] << 16) | (img.rgba[o + 1] << 8) | img.rgba[o + 2]).toString(16).padStart(6, '0').toUpperCase()}`;
};
const allowed = new Set(Object.values(INSTALL_COLORS));

test('the window is 660 by 400 points, as 660 by 400 and 1320 by 800 pixels', () => {
  assert.equal(INSTALL_WINDOW.width, 660);
  assert.equal(INSTALL_WINDOW.height, 400);
  assert.deepEqual([files[1].width, files[1].height], [660, 400]);
  assert.deepEqual([files[2].width, files[2].height], [1320, 800]);
});

test('the images on disk are what the code draws (run packages/art/scripts/install-window.mjs)', () => {
  for (const scale of [1, 2]) {
    const drawn = renderInstallWindow(scale);
    assert.deepEqual([drawn.width, drawn.height], [files[scale].width, files[scale].height]);
    assert.ok(Buffer.from(drawn.rgba).equals(Buffer.from(files[scale].rgba)), `${scale}x differs from the code`);
  }
});

test('the 2x image is the 1x image doubled exactly', () => {
  const one = files[1];
  const two = files[2];
  for (let y = 0; y < two.height; y++) {
    for (let x = 0; x < two.width; x++) {
      const a = (Math.floor(y / 2) * one.width + Math.floor(x / 2)) * 4;
      const b = (y * two.width + x) * 4;
      if (one.rgba[a] !== two.rgba[b] || one.rgba[a + 1] !== two.rgba[b + 1] || one.rgba[a + 2] !== two.rgba[b + 2] || one.rgba[a + 3] !== two.rgba[b + 3]) {
        assert.fail(`pixel ${x},${y} of the 2x image is not the 1x pixel doubled`);
      }
    }
  }
});

test('every art pixel is a whole block of device pixels, 4 at 1x and 8 at 2x', () => {
  for (const [scale, img] of [[1, files[1]], [2, files[2]]]) {
    const k = INSTALL_UNIT * scale;
    assert.equal(img.width % k, 0);
    assert.equal(img.height % k, 0);
    for (let by = 0; by < img.height / k; by++) {
      for (let bx = 0; bx < img.width / k; bx++) {
        if (inBadge(bx * k, by * k, scale)) continue; // the badge is the product's own drawing (its ship has 2 point detail)
        const first = hexAt(img, bx * k, by * k);
        for (const [dx, dy] of [[k - 1, 0], [0, k - 1], [k - 1, k - 1], [k >> 1, k >> 1]]) {
          assert.equal(hexAt(img, bx * k + dx, by * k + dy), first, `block ${bx},${by} at ${scale}x`);
        }
      }
    }
  }
});

test('only the five allowed greys are used outside the badge, the badge is greys too, and nothing is transparent', () => {
  for (const hex of allowed) {
    const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16));
    assert.ok(r === g && g === b, `${hex} is not a grey`);
  }
  assert.equal(allowed.size, 5);
  for (const img of [files[1], files[2]]) {
    const seen = new Set();
    const scale = img.width / INSTALL_WINDOW.width;
    for (let i = 0; i < img.width * img.height; i++) {
      const o = i * 4;
      assert.equal(img.rgba[o + 3], 255);
      if (inBadge(i % img.width, Math.floor(i / img.width), scale)) {
        assert.ok(img.rgba[o] === img.rgba[o + 1] && img.rgba[o + 1] === img.rgba[o + 2], 'a grey in the badge');
        continue;
      }
      seen.add(`#${((img.rgba[o] << 16) | (img.rgba[o + 1] << 8) | img.rgba[o + 2]).toString(16).padStart(6, '0').toUpperCase()}`);
    }
    for (const hex of seen) assert.ok(allowed.has(hex), `${hex} is not an allowed grey`);
    // Every grey is used, so none is dead weight in the palette.
    assert.equal(seen.size, allowed.size);
  }
});

test('the two icon spots are 128 points, centered at (180, 220) and (480, 220), and left in the page grey', () => {
  assert.equal(INSTALL_WINDOW.iconSize, 128);
  assert.deepEqual(INSTALL_WINDOW.app, { x: 180, y: 220 });
  assert.deepEqual(INSTALL_WINDOW.folder, { x: 480, y: 220 });
  for (const scale of [1, 2]) {
    for (const which of ['app', 'folder']) {
      const a = iconArea(which);
      assert.deepEqual([a.width, a.height], [128, 128]);
      for (let y = a.y * scale; y < (a.y + a.height) * scale; y++) {
        for (let x = a.x * scale; x < (a.x + a.width) * scale; x++) assert.equal(hexAt(files[scale], x, y), INSTALL_COLORS.page, `${which} ${scale}x at ${x},${y}`);
      }
    }
  }
});

test('the two name areas sit under the icons and are one plain grey, with a ring of page grey or border around them', () => {
  for (const scale of [1, 2]) {
    for (const which of ['app', 'folder']) {
      const icon = iconArea(which);
      const n = nameArea(which);
      // Under the icon, centered on it, with room between.
      assert.equal(n.x + n.width / 2, INSTALL_WINDOW[which].x);
      assert.ok(n.y >= icon.y + icon.height + 4, 'room under the icon');
      assert.ok(n.width >= 160 && n.height >= 40);
      for (let y = n.y * scale; y < (n.y + n.height) * scale; y++) {
        for (let x = n.x * scale; x < (n.x + n.width) * scale; x++) assert.equal(hexAt(files[scale], x, y), INSTALL_COLORS.plate, `${which} ${scale}x at ${x},${y}`);
      }
      // The plate's border is the ink, one art pixel wide, all round.
      const k = INSTALL_UNIT * scale;
      for (let x = n.x * scale - k; x < (n.x + n.width) * scale + k; x++) assert.equal(hexAt(files[scale], x, n.y * scale - 1), INSTALL_COLORS.ink);
    }
  }
});

test('text and art stay out of the two icon spots and name areas; the name areas are the only grey', () => {
  const img = files[1];
  const inside = (area, x, y, margin) => x >= area.x - margin && x < area.x + area.width + margin && y >= area.y - margin && y < area.y + area.height + margin;
  const icons = [iconArea('app'), iconArea('folder')];
  const names = [nameArea('app'), nameArea('folder')];
  for (let y = 0; y < img.height; y++) {
    for (let x = 0; x < img.width; x++) {
      const hex = hexAt(img, x, y);
      if (hex === INSTALL_COLORS.plate) assert.ok(names.some((a) => inside(a, x, y, 0)), `plate grey outside a name area at ${x},${y}`);
      // Ink (text, arrow, plate borders) is never inside an icon spot, and keeps 8 points of room from it.
      // (The name plates themselves, with their border and shadow, are meant to sit under the icons.)
      if (hex !== INSTALL_COLORS.page && !names.some((a) => inside(a, x, y, 8))) assert.ok(!icons.some((a) => inside(a, x, y, 8)), `art ${hex} within 8 points of an icon spot at ${x},${y}`);
    }
  }
});

test('the title is the real FLOWSHIP badge, pixel for pixel, centered on whole art pixels, and the line fits', () => {
  assert.equal(INSTALL_NAME, 'FLOWSHIP');
  assert.equal(INSTALL_BADGE_SIZE, 'lg');
  assert.equal(INSTALL_LINE, 'DRAG FLOWSHIP TO APPLICATIONS');
  const cols = INSTALL_WINDOW.width / INSTALL_UNIT;
  assert.ok(INSTALL_LINE_WIDTH <= cols - 10, `the line is ${INSTALL_LINE_WIDTH} of ${cols} art pixels`);
  const badge = drawBadge('lg', 'day', INSTALL_NAME);
  const at = installBadge();
  assert.deepEqual([at.width, at.height], [badge.width, badge.height]);
  assert.equal(at.x % INSTALL_UNIT, 0);
  assert.equal(at.y % INSTALL_UNIT, 0);
  // The face (without the extrusion and the shadow) is centered across the window, within one art pixel.
  const faceW = badge.layout.face.w * badge.layout.unit;
  assert.ok(Math.abs(at.x + faceW / 2 - INSTALL_WINDOW.width / 2) <= INSTALL_UNIT);
  // Room above the icons: the badge, then the line, both end well above y 156.
  assert.ok(at.y + at.height <= 100 && at.y >= 8);
  for (const scale of [1, 2]) {
    for (let y = 0; y < badge.height; y++) {
      for (let x = 0; x < badge.width; x++) {
        const s = (y * badge.width + x) * 4;
        if (!badge.rgba[s + 3]) continue;
        for (const [dx, dy] of [[0, 0], [scale - 1, scale - 1]]) {
          const o = ((at.y + y) * scale + dy) * files[scale].width * 4 + ((at.x + x) * scale + dx) * 4;
          assert.deepEqual([...files[scale].rgba.subarray(o, o + 4)], [...badge.rgba.subarray(s, s + 4)], `badge pixel ${x},${y} at ${scale}x`);
        }
      }
    }
  }
});

test('the arrow runs from the left spot to the right spot, centered on both and on the gap, and points right', () => {
  const img = files[1];
  const midY = INSTALL_WINDOW.app.y; // 220
  const gapLeft = iconArea('app').x + 128; // 244
  const gapRight = iconArea('folder').x; // 416
  const inkRow = (y) => {
    const xs = [];
    for (let x = gapLeft; x < gapRight; x++) if (hexAt(img, x, y) === INSTALL_COLORS.ink) xs.push(x);
    return xs;
  };
  const row = inkRow(midY - 2);
  assert.ok(row.length >= 80, 'a long shaft');
  const first = row[0];
  const last = row[row.length - 1];
  assert.ok(first > gapLeft + 8 && last < gapRight - 8, 'room to both icons');
  assert.equal((first + last + 1) / 2, (gapLeft + gapRight) / 2, 'centered in the gap');
  // The head is taller than the shaft and sits at the right end.
  const column = (x) => {
    let n = 0;
    for (let y = 156; y < 284; y++) if (hexAt(img, x, y) === INSTALL_COLORS.ink) n++;
    return n;
  };
  assert.ok(column(last - 20) > column(first + 4) * 2, 'a head, not just a line');
  // The shaft is 16 points (4 art pixels) tall, centered on the icons' middle line: y 212 to 227.
  assert.equal(column(first + 4), 16);
  assert.equal(hexAt(img, first + 4, midY - 9), INSTALL_COLORS.page);
  assert.equal(hexAt(img, first + 4, midY - 8), INSTALL_COLORS.ink);
  assert.equal(hexAt(img, first + 4, midY + 7), INSTALL_COLORS.ink);
});
