// A small, independent reader for the fonts the build writes, so the tests
// check the bytes on disk rather than trusting the writer's own bookkeeping.

export function readSfnt(font) {
  const tables = new Map();
  const numTables = font.readUInt16BE(4);
  for (let i = 0; i < numTables; i++) {
    const rec = 12 + i * 16;
    const tag = font.toString('latin1', rec, rec + 4);
    const checksum = font.readUInt32BE(rec + 4);
    const offset = font.readUInt32BE(rec + 8);
    const length = font.readUInt32BE(rec + 12);
    tables.set(tag, { tag, checksum, offset, length, data: font.subarray(offset, offset + length) });
  }
  const t = tag => tables.get(tag).data;

  const headData = t('head');
  const head = {
    checkSumAdjustment: headData.readUInt32BE(8),
    magic: headData.readUInt32BE(12),
    unitsPerEm: headData.readUInt16BE(18),
    xMin: headData.readInt16BE(36), yMin: headData.readInt16BE(38),
    xMax: headData.readInt16BE(40), yMax: headData.readInt16BE(42),
    lowestRecPPEM: headData.readUInt16BE(46),
    indexToLocFormat: headData.readInt16BE(50),
  };
  const hh = t('hhea');
  const hhea = {
    ascender: hh.readInt16BE(4), descender: hh.readInt16BE(6), lineGap: hh.readInt16BE(8),
    advanceWidthMax: hh.readUInt16BE(10), numberOfHMetrics: hh.readUInt16BE(34),
  };
  const numGlyphs = t('maxp').readUInt16BE(4);
  const os = t('OS/2');
  const os2 = {
    version: os.readUInt16BE(0), fsSelection: os.readUInt16BE(62),
    typoAscender: os.readInt16BE(68), typoDescender: os.readInt16BE(70), typoLineGap: os.readInt16BE(72),
    winAscent: os.readUInt16BE(74), winDescent: os.readUInt16BE(76),
    xHeight: os.readInt16BE(86), capHeight: os.readInt16BE(88),
  };
  const post = { version: t('post').readUInt32BE(0), isFixedPitch: t('post').readUInt32BE(12) };

  const hmtx = [];
  for (let i = 0; i < numGlyphs; i++) {
    const m = Math.min(i, hhea.numberOfHMetrics - 1);
    hmtx.push({
      advance: t('hmtx').readUInt16BE(m * 4),
      lsb: i < hhea.numberOfHMetrics ? t('hmtx').readInt16BE(i * 4 + 2) : t('hmtx').readInt16BE(hhea.numberOfHMetrics * 4 + (i - hhea.numberOfHMetrics) * 2),
    });
  }

  const loca = [];
  for (let i = 0; i <= numGlyphs; i++) {
    loca.push(head.indexToLocFormat ? t('loca').readUInt32BE(i * 4) : t('loca').readUInt16BE(i * 2) * 2);
  }
  const glyphs = [];
  for (let i = 0; i < numGlyphs; i++) glyphs.push(readGlyph(t('glyf').subarray(loca[i], loca[i + 1])));

  return { tables, head, hhea, os2, post, numGlyphs, hmtx, loca, glyphs, cmap: readCmap(t('cmap')), kern: tables.has('kern') ? readKern(t('kern')) : null };
}

function readGlyph(data) {
  if (data.length === 0) return { contours: [], bbox: null, onCurve: true };
  const n = data.readInt16BE(0);
  if (n < 0) throw new Error('composite glyphs are not expected');
  const bbox = { xMin: data.readInt16BE(2), yMin: data.readInt16BE(4), xMax: data.readInt16BE(6), yMax: data.readInt16BE(8) };
  const endPts = [];
  for (let i = 0; i < n; i++) endPts.push(data.readUInt16BE(10 + i * 2));
  const pointCount = endPts[n - 1] + 1;
  let pos = 10 + n * 2;
  const instructionLength = data.readUInt16BE(pos);
  pos += 2 + instructionLength;
  const flags = [];
  while (flags.length < pointCount) {
    const f = data[pos++];
    flags.push(f);
    if (f & 0x08) { const repeat = data[pos++]; for (let r = 0; r < repeat; r++) flags.push(f); }
  }
  const read = (shortBit, sameBit) => {
    const values = [];
    let v = 0;
    for (const f of flags) {
      if (f & shortBit) { const d = data[pos++]; v += f & sameBit ? d : -d; }
      else if (!(f & sameBit)) { v += data.readInt16BE(pos); pos += 2; }
      values.push(v);
    }
    return values;
  };
  const xs = read(0x02, 0x10);
  const ys = read(0x04, 0x20);
  const contours = [];
  let start = 0;
  for (const end of endPts) {
    const contour = [];
    for (let i = start; i <= end; i++) contour.push([xs[i], ys[i]]);
    contours.push(contour);
    start = end + 1;
  }
  return { contours, bbox, onCurve: flags.every(f => f & 0x01), instructionLength };
}

function readCmap(data) {
  const result = { format4: new Map(), format12: new Map(), records: [] };
  const count = data.readUInt16BE(2);
  for (let i = 0; i < count; i++) {
    const platform = data.readUInt16BE(4 + i * 8);
    const encoding = data.readUInt16BE(6 + i * 8);
    const offset = data.readUInt32BE(8 + i * 8);
    const format = data.readUInt16BE(offset);
    result.records.push({ platform, encoding, format });
    if (format === 4 && !result.format4.size) {
      const segX2 = data.readUInt16BE(offset + 6);
      const seg = segX2 / 2;
      const ends = offset + 14;
      const starts = ends + segX2 + 2;
      const deltas = starts + segX2;
      const ranges = deltas + segX2;
      for (let s = 0; s < seg; s++) {
        const end = data.readUInt16BE(ends + s * 2);
        const begin = data.readUInt16BE(starts + s * 2);
        const delta = data.readInt16BE(deltas + s * 2);
        const rangeOffset = data.readUInt16BE(ranges + s * 2);
        for (let c = begin; c <= end && c !== 0xffff; c++) {
          let gid;
          if (rangeOffset === 0) gid = (c + delta) & 0xffff;
          else {
            const g = data.readUInt16BE(ranges + s * 2 + rangeOffset + (c - begin) * 2);
            gid = g === 0 ? 0 : (g + delta) & 0xffff;
          }
          if (gid) result.format4.set(c, gid);
        }
      }
    }
    if (format === 12 && !result.format12.size) {
      const groups = data.readUInt32BE(offset + 12);
      for (let g = 0; g < groups; g++) {
        const at = offset + 16 + g * 12;
        const startChar = data.readUInt32BE(at);
        const endChar = data.readUInt32BE(at + 4);
        const startGlyph = data.readUInt32BE(at + 8);
        for (let c = startChar; c <= endChar; c++) result.format12.set(c, startGlyph + c - startChar);
      }
    }
  }
  return result;
}

function readKern(data) {
  const nPairs = data.readUInt16BE(10);
  const pairs = [];
  for (let i = 0; i < nPairs; i++) {
    const at = 18 + i * 6;
    pairs.push({ left: data.readUInt16BE(at), right: data.readUInt16BE(at + 2), value: data.readInt16BE(at + 4) });
  }
  return { version: data.readUInt16BE(0), nTables: data.readUInt16BE(2), coverage: data.readUInt16BE(8), searchRange: data.readUInt16BE(12), pairs };
}

export function sfntChecksum(buf) {
  let sum = 0;
  const padded = buf.length % 4 ? Buffer.concat([buf, Buffer.alloc(4 - (buf.length % 4))]) : buf;
  for (let i = 0; i < padded.length; i += 4) sum = (sum + padded.readUInt32BE(i)) >>> 0;
  return sum;
}

export function readUIntBase128(buf, pos) {
  let value = 0;
  for (let i = 0; i < 5; i++) {
    const b = buf[pos + i];
    if (i === 0 && b === 0x80) throw new Error('UIntBase128 with a leading zero');
    value = value * 128 + (b & 0x7f);
    if (!(b & 0x80)) return { value, next: pos + i + 1 };
  }
  throw new Error('UIntBase128 longer than 5 bytes');
}
