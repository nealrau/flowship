// Minimal TrueType (glyf-flavoured sfnt) writer for pixel fonts.
// Tables: OS/2, cmap (formats 4 and 12), glyf, head, hhea, hmtx, kern (format 0,
// optional), loca, maxp, name, post (format 3).
import { traceContours } from './outline.mjs';

// Fixed build date (2026-12-02 00:00 UTC) keeps the output byte-for-byte reproducible.
const BUILD_DATE_UNIX = Date.UTC(2026, 11, 2) / 1000;
const MAC_EPOCH_OFFSET = 2082844800; // seconds from 1904-01-01 to 1970-01-01

class Writer {
  constructor() { this.bytes = []; }
  u8(v) { this.bytes.push(v & 0xff); return this; }
  u16(v) { return this.u8(v >> 8).u8(v); }
  i16(v) { return this.u16(v < 0 ? v + 0x10000 : v); }
  u32(v) { return this.u16(Math.floor(v / 0x10000) & 0xffff).u16(v & 0xffff); }
  i64(v) { const hi = Math.floor(v / 2 ** 32); return this.u32(hi >>> 0).u32(v - hi * 2 ** 32); }
  tag(s) { for (const ch of s.padEnd(4, ' ')) this.u8(ch.charCodeAt(0)); return this; }
  raw(buf) { for (const b of buf) this.bytes.push(b); return this; }
  pad(n) { while (this.bytes.length % n) this.bytes.push(0); return this; }
  get length() { return this.bytes.length; }
  buffer() { return Buffer.from(this.bytes); }
}

export function checksum(buf) {
  let sum = 0;
  const padded = buf.length % 4 ? Buffer.concat([buf, Buffer.alloc(4 - (buf.length % 4))]) : buf;
  for (let i = 0; i < padded.length; i += 4) sum = (sum + padded.readUInt32BE(i)) >>> 0;
  return sum;
}

const log2floor = n => Math.floor(Math.log2(n));

// ---------------------------------------------------------------- glyf

function encodeGlyph(contours, unit) {
  if (!contours.length) return null;
  const points = [];
  const endPts = [];
  for (const contour of contours) {
    for (const [x, y] of contour) points.push([x * unit, y * unit]);
    endPts.push(points.length - 1);
  }
  const xs = points.map(p => p[0]);
  const ys = points.map(p => p[1]);
  const box = { xMin: Math.min(...xs), yMin: Math.min(...ys), xMax: Math.max(...xs), yMax: Math.max(...ys) };

  const flags = [];
  const xBytes = new Writer();
  const yBytes = new Writer();
  let px = 0, py = 0;
  for (const [x, y] of points) {
    const dx = x - px, dy = y - py;
    px = x; py = y;
    let flag = 0x01; // on curve
    if (dx === 0) flag |= 0x10;
    else if (Math.abs(dx) <= 255) { flag |= 0x02; if (dx > 0) flag |= 0x10; xBytes.u8(Math.abs(dx)); }
    else xBytes.i16(dx);
    if (dy === 0) flag |= 0x20;
    else if (Math.abs(dy) <= 255) { flag |= 0x04; if (dy > 0) flag |= 0x20; yBytes.u8(Math.abs(dy)); }
    else yBytes.i16(dy);
    flags.push(flag);
  }
  const w = new Writer();
  w.i16(contours.length).i16(box.xMin).i16(box.yMin).i16(box.xMax).i16(box.yMax);
  for (const e of endPts) w.u16(e);
  w.u16(0); // no instructions
  for (let i = 0; i < flags.length;) {
    let run = 1;
    while (i + run < flags.length && flags[i + run] === flags[i] && run < 256) run++;
    if (run > 1) { w.u8(flags[i] | 0x08).u8(run - 1); } else { w.u8(flags[i]); }
    i += run;
  }
  w.raw(xBytes.bytes).raw(yBytes.bytes);
  return { data: w.pad(4).buffer(), box, points: points.length, contours: contours.length };
}

// ---------------------------------------------------------------- cmap

function cmapFormat4(map) {
  const cps = [...map.keys()].filter(cp => cp <= 0xffff).sort((a, b) => a - b);
  const segments = [];
  for (let i = 0; i < cps.length;) {
    let j = i;
    while (j + 1 < cps.length && cps[j + 1] === cps[j] + 1) j++;
    const run = cps.slice(i, j + 1);
    const delta = map.get(run[0]) - run[0];
    if (run.every(cp => map.get(cp) - cp === delta)) segments.push({ start: run[0], end: run[run.length - 1], delta, ids: null });
    else segments.push({ start: run[0], end: run[run.length - 1], delta: 0, ids: run.map(cp => map.get(cp)) });
    i = j + 1;
  }
  segments.push({ start: 0xffff, end: 0xffff, delta: 1, ids: null });
  const segCount = segments.length;
  const searchRange = 2 * 2 ** log2floor(segCount);
  const glyphIds = [];
  const rangeOffsets = segments.map((seg, i) => {
    if (!seg.ids) return 0;
    const offset = 2 * (segCount - i) + 2 * glyphIds.length;
    glyphIds.push(...seg.ids);
    return offset;
  });
  const w = new Writer();
  const length = 16 + segCount * 8 + glyphIds.length * 2;
  if (length > 0xffff) throw new Error('cmap format 4 too large');
  w.u16(4).u16(length).u16(0).u16(segCount * 2).u16(searchRange).u16(log2floor(segCount)).u16(segCount * 2 - searchRange);
  for (const seg of segments) w.u16(seg.end);
  w.u16(0);
  for (const seg of segments) w.u16(seg.start);
  for (const seg of segments) w.u16((seg.delta + 0x10000) % 0x10000);
  for (const off of rangeOffsets) w.u16(off);
  for (const id of glyphIds) w.u16(id);
  return w.buffer();
}

function cmapFormat12(map) {
  const cps = [...map.keys()].sort((a, b) => a - b);
  const groups = [];
  for (const cp of cps) {
    const last = groups[groups.length - 1];
    if (last && cp === last.end + 1 && map.get(cp) === last.gid + (cp - last.start)) last.end = cp;
    else groups.push({ start: cp, end: cp, gid: map.get(cp) });
  }
  const w = new Writer();
  w.u16(12).u16(0).u32(16 + groups.length * 12).u32(0).u32(groups.length);
  for (const g of groups) w.u32(g.start).u32(g.end).u32(g.gid);
  return w.buffer();
}

function buildCmap(map) {
  const f4 = cmapFormat4(map);
  const f12 = cmapFormat12(map);
  const records = [[0, 3, 'f4'], [0, 4, 'f12'], [3, 1, 'f4'], [3, 10, 'f12']];
  const headerSize = 4 + records.length * 8;
  const offsets = { f4: headerSize, f12: headerSize + f4.length + (f4.length % 4 ? 4 - (f4.length % 4) : 0) };
  const w = new Writer();
  w.u16(0).u16(records.length);
  for (const [platform, encoding, which] of records) w.u16(platform).u16(encoding).u32(offsets[which]);
  w.raw(f4).pad(4).raw(f12);
  return w.buffer();
}

// ---------------------------------------------------------------- name

function buildName(strings) {
  const records = Object.entries(strings)
    .map(([id, text]) => ({ id: Number(id), data: Buffer.from(text, 'utf16le').swap16() }))
    .sort((a, b) => a.id - b.id);
  const w = new Writer();
  w.u16(0).u16(records.length).u16(6 + records.length * 12);
  let offset = 0;
  for (const r of records) {
    w.u16(3).u16(1).u16(0x0409).u16(r.id).u16(r.data.length).u16(offset);
    offset += r.data.length;
  }
  for (const r of records) w.raw(r.data);
  return w.buffer();
}

// ---------------------------------------------------------------- OS/2 helpers

// OS/2 ulUnicodeRange bits for the blocks Inkstep touches.
const UNICODE_RANGES = [
  [0, 0x0000, 0x007f], [1, 0x0080, 0x00ff], [2, 0x0100, 0x017f],
  [31, 0x2000, 0x206f], [33, 0x20a0, 0x20cf], [35, 0x2100, 0x214f], [37, 0x2190, 0x21ff],
  [39, 0x2300, 0x23ff], [43, 0x2500, 0x257f], [44, 0x2580, 0x259f], [45, 0x25a0, 0x25ff],
  [47, 0x2700, 0x27bf],
];

function unicodeRanges(cps) {
  const words = [0, 0, 0, 0];
  for (const [bit, lo, hi] of UNICODE_RANGES) {
    if (cps.some(cp => cp >= lo && cp <= hi)) words[bit >> 5] = (words[bit >> 5] | (1 << (bit & 31))) >>> 0;
  }
  return words;
}

// ---------------------------------------------------------------- font

export function buildTtf(cut) {
  const unit = cut.unit;
  const px = n => n * unit;
  const glyphs = cut.glyphs.map(g => {
    const enc = encodeGlyph(traceContours(g.pixels), unit);
    return { g, enc, advance: px(g.advance) };
  });
  const gidByName = new Map(glyphs.map((x, i) => [x.g.name, i]));

  // glyf + loca (long offsets)
  const glyf = new Writer();
  const loca = new Writer();
  for (const { enc } of glyphs) {
    loca.u32(glyf.length);
    if (enc) glyf.raw(enc.data);
  }
  loca.u32(glyf.length);

  // metrics
  const inked = glyphs.filter(x => x.enc);
  const xMin = Math.min(...inked.map(x => x.enc.box.xMin));
  const yMin = Math.min(...inked.map(x => x.enc.box.yMin));
  const xMax = Math.max(...inked.map(x => x.enc.box.xMax));
  const yMax = Math.max(...inked.map(x => x.enc.box.yMax));
  const advanceMax = Math.max(...glyphs.map(x => x.advance));
  const minLsb = Math.min(...inked.map(x => x.enc.box.xMin));
  const minRsb = Math.min(...inked.map(x => x.advance - x.enc.box.xMax));
  const maxExtent = Math.max(...inked.map(x => x.enc.box.xMax));
  const nonZero = glyphs.filter(x => x.advance > 0);
  const avgWidth = Math.round(nonZero.reduce((s, x) => s + x.advance, 0) / nonZero.length);
  const ascender = px(cut.ascent);
  const descender = -px(cut.descent);

  const hmtx = new Writer();
  for (const { enc, advance } of glyphs) hmtx.u16(advance).i16(enc ? enc.box.xMin : 0);

  const head = new Writer();
  const date = BUILD_DATE_UNIX + MAC_EPOCH_OFFSET;
  head.u16(1).u16(0)
    .u32(Math.round(parseFloat(cut.version) * 0x10000))
    .u32(0) // checkSumAdjustment, patched below
    .u32(0x5f0f3cf5)
    .u16(0x000b) // baseline at y=0, lsb at x=0, integer ppem
    .u16(cut.upm)
    .i64(date).i64(date)
    .i16(xMin).i16(yMin).i16(xMax).i16(yMax)
    .u16(0) // macStyle
    .u16(cut.em) // lowestRecPPEM: one font pixel per device pixel
    .i16(2)
    .i16(1) // long loca
    .i16(0);

  const hhea = new Writer();
  hhea.u16(1).u16(0).i16(ascender).i16(descender).i16(0)
    .u16(advanceMax).i16(minLsb).i16(minRsb).i16(maxExtent)
    .i16(1).i16(0).i16(0)
    .i16(0).i16(0).i16(0).i16(0)
    .i16(0).u16(glyphs.length);

  const maxp = new Writer();
  maxp.u32(0x00010000).u16(glyphs.length)
    .u16(Math.max(...inked.map(x => x.enc.points)))
    .u16(Math.max(...inked.map(x => x.enc.contours)))
    .u16(0).u16(0) // composite points / contours
    .u16(2).u16(0).u16(0).u16(0).u16(0).u16(0).u16(0).u16(0).u16(0);

  const cps = [...cut.cmap.keys()].sort((a, b) => a - b);
  const [r1, r2, r3, r4] = unicodeRanges(cps);
  const panose = cut.monospace ? [2, 0, 5, 9, 0, 0, 0, 0, 0, 0] : [2, 0, 5, 0, 0, 0, 0, 0, 0, 0];
  const os2 = new Writer();
  os2.u16(4).i16(avgWidth).u16(400).u16(5).u16(0)
    .i16(px(Math.round(cut.em * 0.65))).i16(px(Math.round(cut.em * 0.6))).i16(0).i16(px(Math.round(cut.em * 0.075)))
    .i16(px(Math.round(cut.em * 0.65))).i16(px(Math.round(cut.em * 0.6))).i16(0).i16(px(Math.round(cut.em * 0.35)))
    .i16(px(1)).i16(px(Math.ceil(cut.xHeight / 2)))
    .i16(0);
  for (const b of panose) os2.u8(b);
  os2.u32(r1).u32(r2).u32(r3).u32(r4)
    .tag('NONE')
    .u16(0x00c0) // REGULAR | USE_TYPO_METRICS
    .u16(Math.min(cps[0], 0xffff)).u16(Math.min(cps[cps.length - 1], 0xffff))
    .i16(ascender).i16(descender).i16(0)
    .u16(ascender).u16(-descender)
    .u32(1).u32(0) // code page: Latin 1
    .i16(px(cut.xHeight)).i16(px(cut.capHeight))
    .u16(0).u16(0x20).u16(0);

  const post = new Writer();
  post.u32(0x00030000).u32(0)
    .i16(-px(cut.monospace ? 1 : 2)).i16(px(1))
    .u32(cut.monospace ? 1 : 0)
    .u32(0).u32(0).u32(0).u32(0);

  const psName = `${cut.family.replace(/\s+/g, '')}-${cut.style}`;
  const name = buildName({
    0: 'Copyright 2026 The FlowShip Authors',
    1: cut.family,
    2: cut.style,
    3: `${cut.version};NONE;${psName}`,
    4: `${cut.family} ${cut.style}`,
    5: `Version ${cut.version}`,
    6: psName,
    8: 'The FlowShip Authors',
    9: 'The FlowShip Authors',
    10: cut.description,
    13: 'This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is available with a FAQ at: https://openfontlicense.org',
    14: 'https://openfontlicense.org',
  });

  const cmapMap = new Map(cps.map(cp => [cp, gidByName.get(cut.cmap.get(cp).name)]));
  const tables = {
    'OS/2': os2.buffer(),
    cmap: buildCmap(cmapMap),
    glyf: glyf.buffer(),
    head: head.buffer(),
    hhea: hhea.buffer(),
    hmtx: hmtx.buffer(),
    loca: loca.buffer(),
    maxp: maxp.buffer(),
    name,
    post: post.buffer(),
  };

  if (cut.kerning.length) {
    const pairs = cut.kerning
      .map(p => ({ l: gidByName.get(p.left), r: gidByName.get(p.right), v: px(p.value) }))
      .sort((a, b) => a.l - b.l || a.r - b.r);
    const n = pairs.length;
    const searchRange = 2 ** log2floor(n) * 6;
    const kern = new Writer();
    kern.u16(0).u16(1)
      .u16(0).u16(14 + n * 6).u16(0x0001)
      .u16(n).u16(searchRange).u16(log2floor(n)).u16(n * 6 - searchRange);
    for (const p of pairs) kern.u16(p.l).u16(p.r).i16(p.v);
    tables.kern = kern.buffer();
  }

  return assemble(tables);
}

function assemble(tables) {
  const tags = Object.keys(tables).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const numTables = tags.length;
  const searchRange = 2 ** log2floor(numTables) * 16;
  const w = new Writer();
  w.u32(0x00010000).u16(numTables).u16(searchRange).u16(log2floor(numTables)).u16(numTables * 16 - searchRange);
  let offset = 12 + numTables * 16;
  const layout = [];
  for (const tag of tags) {
    const data = tables[tag];
    layout.push({ tag, data, offset });
    offset += data.length + ((4 - (data.length % 4)) % 4);
  }
  for (const t of layout) w.tag(t.tag).u32(checksum(t.data)).u32(t.offset).u32(t.data.length);
  for (const t of layout) w.raw(t.data).pad(4);
  const font = w.buffer();
  const headOffset = layout.find(t => t.tag === 'head').offset;
  font.writeUInt32BE((0xb1b0afba - checksum(font) + 2 ** 32) % 2 ** 32, headOffset + 8);
  return font;
}

// Reads the table directory of an sfnt (used by the WOFF2 writer and tests).
export function readTables(font) {
  const numTables = font.readUInt16BE(4);
  const tables = [];
  for (let i = 0; i < numTables; i++) {
    const rec = 12 + i * 16;
    const tag = font.toString('latin1', rec, rec + 4);
    const offset = font.readUInt32BE(rec + 8);
    const length = font.readUInt32BE(rec + 12);
    tables.push({ tag, checksum: font.readUInt32BE(rec + 4), offset, length, data: font.subarray(offset, offset + length) });
  }
  return tables;
}
