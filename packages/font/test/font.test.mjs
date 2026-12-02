import { test, before } from 'node:test';
import assert from 'node:assert/strict';
import { brotliDecompressSync } from 'node:zlib';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { buildFonts } from '../scripts/build.mjs';
import { REQUIRED } from '../scripts/lib/coverage.mjs';
import { bbox, layout, PACKAGE_DIR } from '../scripts/lib/font.mjs';
import { signedArea, windingAt } from '../scripts/lib/outline.mjs';
import { KNOWN_TAGS } from '../scripts/lib/woff2.mjs';
import { readSfnt, readUIntBase128, sfntChecksum } from './sfnt-reader.mjs';

const cps = (...parts) => parts.map(p => (typeof p === 'number' ? String.fromCodePoint(p) : p)).join('');
const hex = cp => `U+${cp.toString(16).toUpperCase().padStart(4, '0')}`;

let built;
const fonts = {};
before(() => {
  built = buildFonts();
  for (const cut of built.cuts) {
    const ttf = built.outputs.get(`${cut.fileName}.ttf`);
    fonts[cut.id] = { cut, ttf, woff2: built.outputs.get(`${cut.fileName}.woff2`), sfnt: readSfnt(ttf) };
  }
});

const cutIds = ['display', 'mono'];

test('every required codepoint is mapped by both cmap subtables', () => {
  assert.equal(REQUIRED.length, 404);
  for (const id of cutIds) {
    const { sfnt } = fonts[id];
    assert.deepEqual(REQUIRED.filter(cp => !sfnt.cmap.format4.has(cp)).map(hex), [], `${id} format 4`);
    assert.deepEqual(REQUIRED.filter(cp => !sfnt.cmap.format12.has(cp)).map(hex), [], `${id} format 12`);
    for (const [cp, gid] of sfnt.cmap.format12) assert.equal(sfnt.cmap.format4.get(cp), gid, `${id} ${hex(cp)}`);
    assert.deepEqual(sfnt.cmap.records.map(r => `${r.platform}/${r.encoding}/${r.format}`), ['0/3/4', '0/4/12', '3/1/4', '3/10/12']);
  }
});

test('Inkstep Mono advances are all 8 pixels', () => {
  const { sfnt, cut } = fonts.mono;
  assert.equal(cut.unit, 64);
  const odd = sfnt.hmtx.map((m, gid) => [cut.glyphs[gid].name, m.advance]).filter(([, a]) => a !== 8 * 64);
  assert.deepEqual(odd, []);
  assert.equal(sfnt.hhea.advanceWidthMax, 512);
  assert.equal(sfnt.post.isFixedPitch, 1);
});

test('glyph bitmaps and outlines stay within the ascent and descent', () => {
  for (const id of cutIds) {
    const { sfnt, cut } = fonts[id];
    for (const g of cut.glyphs) {
      const box = bbox(g.pixels);
      if (!box) continue;
      assert.ok(box.y1 <= cut.ascent - 1 && box.y0 >= -cut.descent, `${id} ${g.name} rows ${box.y0}..${box.y1}`);
    }
    for (const [gid, glyph] of sfnt.glyphs.entries()) {
      if (!glyph.bbox) continue;
      assert.ok(glyph.bbox.yMax <= sfnt.hhea.ascender && glyph.bbox.yMin >= sfnt.hhea.descender, `${id} glyph ${gid}`);
    }
  }
});

test('outlines rasterise back to the exact source bitmaps, with clean contours', () => {
  for (const id of cutIds) {
    const { sfnt, cut } = fonts[id];
    assert.equal(sfnt.numGlyphs, cut.glyphs.length);
    for (const [gid, glyph] of sfnt.glyphs.entries()) {
      const source = cut.glyphs[gid];
      const label = `${id} ${source.name}`;
      assert.equal(glyph.onCurve, true, `${label}: off-curve point`);
      assert.equal(sfnt.hmtx[gid].advance, source.advance * cut.unit, `${label}: advance`);
      if (!glyph.bbox) {
        assert.equal(source.pixels.length, 0, `${label}: lost its ink`);
        continue;
      }
      assert.equal(glyph.instructionLength, 0, `${label}: instructions`);
      const contours = glyph.contours.map(c => c.map(([x, y]) => {
        assert.ok(x % cut.unit === 0 && y % cut.unit === 0, `${label}: point off the pixel grid`);
        return [x / cut.unit, y / cut.unit];
      }));
      const xs = glyph.contours.flat().map(p => p[0]);
      const ys = glyph.contours.flat().map(p => p[1]);
      assert.deepEqual(glyph.bbox, { xMin: Math.min(...xs), yMin: Math.min(...ys), xMax: Math.max(...xs), yMax: Math.max(...ys) }, `${label}: bbox`);
      assert.equal(sfnt.hmtx[gid].lsb, glyph.bbox.xMin, `${label}: lsb`);
      for (const contour of contours) {
        // Rectilinear with collinear points dropped: segments alternate H and V.
        assert.ok(contour.length >= 4 && contour.length % 2 === 0, `${label}: contour of ${contour.length} points`);
        for (let i = 0; i < contour.length; i++) {
          const [a, b, c] = [contour[i], contour[(i + 1) % contour.length], contour[(i + 2) % contour.length]];
          const first = a[0] === b[0] ? 'v' : a[1] === b[1] ? 'h' : 'diagonal';
          const second = b[0] === c[0] ? 'v' : b[1] === c[1] ? 'h' : 'diagonal';
          assert.ok(first !== 'diagonal' && first !== second, `${label}: collinear or diagonal segment`);
        }
      }
      // Nonzero winding: ink is covered exactly once (clockwise outers), paper never.
      const ink = new Set(source.pixels.map(([x, y]) => `${x},${y}`));
      const box = bbox(contours.flat());
      for (let y = box.y0; y < box.y1; y++) {
        for (let x = box.x0; x < box.x1; x++) {
          const w = windingAt(contours, x + 0.5, y + 0.5);
          assert.equal(w, ink.has(`${x},${y}`) ? -1 : 0, `${label}: winding ${w} at ${x},${y}`);
        }
      }
      const area = contours.reduce((s, c) => s + signedArea(c), 0);
      assert.equal(area, -ink.size, `${label}: area`);
    }
  }
});

test('table checksums, alignment and checkSumAdjustment are correct', () => {
  for (const id of cutIds) {
    const { sfnt, ttf } = fonts[id];
    const tags = [...sfnt.tables.keys()];
    assert.deepEqual(tags, [...tags].sort(), `${id}: directory sorted`);
    for (const t of sfnt.tables.values()) {
      assert.equal(t.offset % 4, 0, `${id} ${t.tag} alignment`);
      let data = t.data;
      if (t.tag === 'head') { data = Buffer.from(data); data.writeUInt32BE(0, 8); }
      assert.equal(t.checksum, sfntChecksum(data), `${id} ${t.tag} checksum`);
    }
    assert.equal(sfntChecksum(ttf), 0xb1b0afba, `${id}: whole-font checksum`);
    assert.equal(sfnt.head.magic, 0x5f0f3cf5);
    assert.ok(['OS/2', 'cmap', 'glyf', 'head', 'hhea', 'hmtx', 'loca', 'maxp', 'name', 'post'].every(t => sfnt.tables.has(t)));
  }
});

test('vertical metrics agree across hhea, OS/2 typo and win, and fill one em', () => {
  const expected = { display: { upm: 1000, ascent: 800, descent: 200, cap: 650, x: 450 }, mono: { upm: 1024, ascent: 832, descent: 192, cap: 640, x: 448 } };
  for (const id of cutIds) {
    const { sfnt } = fonts[id];
    const e = expected[id];
    assert.equal(sfnt.head.unitsPerEm, e.upm);
    assert.deepEqual(
      [sfnt.hhea.ascender, sfnt.os2.typoAscender, sfnt.os2.winAscent, -sfnt.hhea.descender, -sfnt.os2.typoDescender, sfnt.os2.winDescent, sfnt.hhea.lineGap, sfnt.os2.typoLineGap],
      [e.ascent, e.ascent, e.ascent, e.descent, e.descent, e.descent, 0, 0],
      id);
    assert.equal(e.ascent + e.descent, e.upm);
    assert.ok(sfnt.os2.fsSelection & 0x80, `${id}: USE_TYPO_METRICS`);
    assert.deepEqual([sfnt.os2.capHeight, sfnt.os2.xHeight], [e.cap, e.x]);
  }
});

test('display cut keeps its drawing rules: caps 13, x-height 9, ascenders 14, descenders 4', () => {
  const { cut } = fonts.display;
  const rows = name => bbox(cut.byName.get(name).pixels);
  for (const c of 'HIEOT') assert.deepEqual([rows(c).y0, rows(c).y1], [0, 12], c);
  for (const c of 'nxuz') assert.deepEqual([rows(c).y0, rows(c).y1], [0, 8], c);
  for (const c of 'bdhkl') assert.equal(rows(c).y1, 13, c);
  for (const c of 'pqgy') assert.equal(rows(c).y0, -4, c);
  for (const c of ['zero', 'one', 'five', 'eight']) assert.deepEqual([rows(c).y0, rows(c).y1], [0, 12], c);
});

test('WOFF2 header, directory and Brotli stream are sane and round-trip to the TTF', () => {
  for (const id of cutIds) {
    const { woff2: w, ttf, sfnt } = fonts[id];
    assert.equal(w.toString('latin1', 0, 4), 'wOF2');
    assert.equal(w.readUInt32BE(4), 0x00010000, 'flavor');
    assert.equal(w.readUInt32BE(8), w.length, 'length');
    assert.equal(w.length % 4, 0, 'padded to 4 bytes');
    const numTables = w.readUInt16BE(12);
    assert.equal(numTables, sfnt.tables.size);
    assert.equal(w.readUInt16BE(14), 0, 'reserved');
    assert.equal(w.readUInt32BE(16), ttf.length, 'totalSfntSize');
    const compressedLength = w.readUInt32BE(20);
    assert.deepEqual([w.readUInt16BE(24), w.readUInt16BE(26)], [1, 0], 'font version');
    assert.ok(w.subarray(28, 48).every(b => b === 0), 'no metadata or private block');
    let pos = 48;
    const dir = [];
    for (let i = 0; i < numTables; i++) {
      const flags = w[pos++];
      let tag = KNOWN_TAGS[flags & 0x3f];
      if ((flags & 0x3f) === 63) { tag = w.toString('latin1', pos, pos + 4); pos += 4; }
      const version = flags >> 6;
      const orig = readUIntBase128(w, pos);
      pos = orig.next;
      // Null transform everywhere: version 3 for glyf and loca, 0 for the rest,
      // and therefore no transformLength field.
      assert.equal(version, tag === 'glyf' || tag === 'loca' ? 3 : 0, `${id} ${tag} transform`);
      dir.push({ tag, length: orig.value });
    }
    const order = dir.map(d => d.tag);
    assert.equal(order.indexOf('loca'), order.indexOf('glyf') + 1, 'loca follows glyf');
    const stream = brotliDecompressSync(w.subarray(pos, pos + compressedLength));
    assert.equal(stream.length, dir.reduce((s, d) => s + d.length, 0));
    assert.ok(w.length - (pos + compressedLength) < 4, 'only padding after the stream');
    let at = 0;
    for (const d of dir) {
      assert.ok(stream.subarray(at, at + d.length).equals(sfnt.tables.get(d.tag).data), `${id} ${d.tag} bytes`);
      at += d.length;
    }
  }
});

test('the build is deterministic', () => {
  const again = buildFonts();
  assert.deepEqual([...again.outputs.keys()], [...built.outputs.keys()]);
  for (const [name, data] of built.outputs) assert.ok(again.outputs.get(name).equals(data), name);
});

test('display kerning covers the requested pairs, sorted, on the pixel grid', () => {
  const { sfnt, cut } = fonts.display;
  const gid = new Map(cut.glyphs.map((g, i) => [g.name, i]));
  const kern = sfnt.kern;
  assert.ok(kern, 'kern table present');
  assert.deepEqual([kern.version, kern.nTables, kern.coverage], [0, 1, 1]);
  assert.equal(kern.searchRange, 2 ** Math.floor(Math.log2(kern.pairs.length)) * 6);
  const keys = kern.pairs.map(p => p.left * 65536 + p.right);
  assert.deepEqual(keys, [...keys].sort((a, b) => a - b));
  const value = new Map(kern.pairs.map(p => [`${p.left} ${p.right}`, p.value]));
  const requested = ['A V', 'A W', 'A T', 'A Y', 'L T', 'L V', 'L Y', 'T A', 'T o', 'T e', 'T a', 'Y o', 'Y e', 'V a', 'V e', 'r period', 'r comma', 'f period'];
  for (const pair of requested) {
    const [l, r] = pair.split(' ');
    const v = value.get(`${gid.get(l)} ${gid.get(r)}`);
    assert.ok(v < 0 && v % cut.unit === 0, `${pair}: ${v}`);
  }
  assert.ok(kern.pairs.every(p => p.value % cut.unit === 0));
  assert.equal(fonts.mono.sfnt.kern, null, 'mono has no kerning');
});

test('box drawing and block elements fill the whole cell so they tile', () => {
  for (const id of cutIds) {
    const { cut } = fonts[id];
    const cell = cut.monospace ?? 10;
    const g = cp => cut.cmap.get(cp);
    const top = cut.ascent - 1;
    const bottom = -cut.descent;
    assert.equal(g(0x2588).pixels.length, cell * cut.em, `${id} full block`);
    assert.deepEqual(bbox(g(0x2588).pixels), { x0: 0, x1: cell - 1, y0: bottom, y1: top });
    const vertical = bbox(g(0x2502).pixels);
    assert.deepEqual([vertical.y0, vertical.y1, vertical.x1 - vertical.x0], [bottom, top, 0], `${id} light vertical`);
    const horizontal = bbox(g(0x2500).pixels);
    assert.deepEqual([horizontal.x0, horizontal.x1, horizontal.y1 - horizontal.y0], [0, cell - 1, 0], `${id} light horizontal`);
    for (const cp of [0x253c, 0x254b, 0x256c]) assert.deepEqual(bbox(g(cp).pixels), { x0: 0, x1: cell - 1, y0: bottom, y1: top }, `${id} ${hex(cp)}`);
    // Lines meet the edges at the same place in every glyph, so neighbours join.
    for (let cp = 0x2500; cp <= 0x257f; cp++) {
      for (const [x, y] of g(cp).pixels) assert.ok(x >= 0 && x < cell && y >= bottom && y <= top, `${id} ${hex(cp)}`);
    }
  }
});

test('letters, figures and common punctuation never touch their neighbours', () => {
  const set = [...'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,;:!?()\'"-'];
  for (const id of cutIds) {
    const { cut } = fonts[id];
    const kern = new Map(cut.kerning.map(p => [`${p.left} ${p.right}`, p.value]));
    const touching = [];
    for (const a of set) {
      const left = cut.cmap.get(a.codePointAt(0));
      const ink = new Set(left.pixels.map(([x, y]) => `${x},${y}`));
      for (const b of set) {
        const right = cut.cmap.get(b.codePointAt(0));
        const shift = left.advance + (kern.get(`${left.name} ${right.name}`) ?? 0);
        const hit = right.pixels.some(([x, y]) => [-1, 0, 1].some(dx => [-1, 0, 1].some(dy => ink.has(`${x + shift + dx},${y + dy}`))));
        if (hit) touching.push(a + b);
      }
    }
    assert.deepEqual(touching, [], `${id}: these pairs touch`);
  }
});

test('Inkstep Mono keeps l, 1, I, | and 0, O apart', () => {
  const { cut } = fonts.mono;
  const shape = ch => JSON.stringify([...cut.cmap.get(ch.codePointAt(0)).pixels].sort());
  const set = ['l', '1', 'I', '|'].map(shape);
  assert.equal(new Set(set).size, 4);
  assert.notEqual(shape('0'), shape('O'));
  const zero = new Set(cut.cmap.get(0x30).pixels.map(p => p.join()));
  assert.ok(zero.has('3,4') && zero.has('4,5'), 'zero has a centre dot');
});

test('sources and docs contain no em dash characters', () => {
  const banned = String.fromCodePoint(0x2014);
  const files = [];
  const walk = dir => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (['dist', 'preview', '.cache', 'node_modules'].includes(entry.name)) continue;
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else files.push(full);
    }
  };
  walk(PACKAGE_DIR);
  const offenders = files.filter(f => readFileSync(f, 'utf8').includes(banned)).map(f => path.relative(PACKAGE_DIR, f));
  assert.deepEqual(offenders, []);
});

// ---------------------------------------------------------------- CoreText

const swiftSource = path.join(PACKAGE_DIR, 'scripts', 'render-coretext.swift');
const renderer = path.join(PACKAGE_DIR, '.cache', 'render-coretext');
const hasSwift = process.platform === 'darwin' && spawnSync('swiftc', ['--version']).status === 0;

function expectedRows(cut, text) {
  const { items, width } = layout(cut, text);
  const rows = Array.from({ length: cut.em }, () => new Array(width).fill('.'));
  for (const { glyph, x } of items) {
    for (const [gx, gy] of glyph.pixels) {
      const col = x + gx;
      if (col >= 0 && col < width) rows[cut.ascent - 1 - gy][col] = '#';
    }
  }
  return rows.map(r => r.join(''));
}

test('CoreText renders the built TTFs pixel for pixel like the source bitmaps', { skip: !hasSwift && 'needs macOS and swiftc' }, () => {
  if (!existsSync(renderer) || statSync(renderer).mtimeMs < statSync(swiftSource).mtimeMs) {
    mkdirSync(path.dirname(renderer), { recursive: true });
    execFileSync('swiftc', ['-O', swiftSource, '-o', renderer], { stdio: 'inherit' });
  }
  const dir = mkdtempSync(path.join(os.tmpdir(), 'inkstep-'));
  const samples = [
    'Hold fn to talk',
    'Scribe  Agent  Code',
    'AVATAR To Te Ta Yo Ye Va Ve LT LV LY Wa r. r, f.',
    cps('Caf', 0xe9, ' fa', 0xe7, 'ade ', 0xc5, 'ngstr', 0xf6, 'm ', 0xd1, 'and', 0xfa, ' ', 0x2318, 0x21e7, ' ', 0x2190, 0x2192, ' ', 0x2713),
  ];
  // Every mapped character, in runs, except the soft hyphen, which CoreText
  // treats as an invisible format character.
  for (const id of cutIds) {
    const { cut, ttf } = fonts[id];
    const fontPath = path.join(dir, `${cut.fileName}.ttf`);
    writeFileSync(fontPath, ttf);
    const all = [...cut.cmap.keys()].filter(cp => cp !== 0xad).sort((a, b) => a - b).map(cp => String.fromCodePoint(cp));
    const runs = [];
    for (let i = 0; i < all.length; i += 48) runs.push(all.slice(i, i + 48).join(''));
    for (const text of [...samples, ...runs]) {
      const out = execFileSync(renderer, [fontPath, String(cut.em), '--ascii', text], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
      const actual = out.trimEnd().split('\n');
      const expected = expectedRows(cut, text);
      if (actual.join('\n') !== expected.join('\n')) {
        const diff = expected.map((row, i) => `${row}\n${actual[i] ?? ''}`).join('\n');
        assert.fail(`${id} differs for ${JSON.stringify(text)}\nexpected then CoreText, row by row:\n${diff}`);
      }
    }
  }
});
