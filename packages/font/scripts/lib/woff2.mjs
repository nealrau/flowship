// WOFF2 writer using the null transform for every table (transform version 3
// for glyf and loca, version 0 for the rest), compressed with Brotli.
import { brotliCompressSync, constants } from 'node:zlib';
import { readTables } from './ttf.mjs';

const KNOWN_TAGS = [
  'cmap', 'head', 'hhea', 'hmtx', 'maxp', 'name', 'OS/2', 'post', 'cvt ', 'fpgm', 'glyf', 'loca', 'prep', 'CFF ',
  'VORG', 'EBDT', 'EBLC', 'gasp', 'hdmx', 'kern', 'LTSH', 'PCLT', 'VDMX', 'vhea', 'vmtx', 'BASE', 'GDEF', 'GPOS',
  'GSUB', 'EBSC', 'JSTF', 'MATH', 'CBDT', 'CBLC', 'COLR', 'CPAL', 'SVG ', 'sbix', 'acnt', 'avar', 'bdat', 'bloc',
  'bsln', 'cvar', 'fdsc', 'feat', 'fmtx', 'fvar', 'gvar', 'hsty', 'just', 'lcar', 'mort', 'morx', 'opbd', 'prop',
  'trak', 'Zapf', 'Silf', 'Glat', 'Gloc', 'Feat', 'Sill',
];
export { KNOWN_TAGS };

export function uintBase128(value) {
  const out = [value & 0x7f];
  for (let v = Math.floor(value / 128); v > 0; v = Math.floor(v / 128)) out.unshift((v & 0x7f) | 0x80);
  return out;
}

export function buildWoff2(ttf) {
  // Directory order: by tag, except loca sits directly after glyf, as the
  // reference encoder writes it.
  const tables = readTables(ttf).sort((a, b) => (a.tag < b.tag ? -1 : a.tag > b.tag ? 1 : 0));
  const locaIndex = tables.findIndex(t => t.tag === 'loca');
  const [loca] = tables.splice(locaIndex, 1);
  tables.splice(tables.findIndex(t => t.tag === 'glyf') + 1, 0, loca);

  const directory = [];
  for (const t of tables) {
    const known = KNOWN_TAGS.indexOf(t.tag);
    const nullTransform = t.tag === 'glyf' || t.tag === 'loca' ? 3 : 0;
    directory.push(((known >= 0 ? known : 63) | (nullTransform << 6)) & 0xff);
    if (known < 0) for (const ch of t.tag) directory.push(ch.charCodeAt(0));
    directory.push(...uintBase128(t.length));
  }
  const stream = Buffer.concat(tables.map(t => t.data));
  const compressed = brotliCompressSync(stream, {
    params: {
      [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_FONT,
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_SIZE_HINT]: stream.length,
    },
  });

  const headerSize = 48;
  const unpadded = headerSize + directory.length + compressed.length;
  const total = unpadded + ((4 - (unpadded % 4)) % 4);
  const head = tables.find(t => t.tag === 'head').data;
  const revision = head.readUInt32BE(4);

  const header = Buffer.alloc(headerSize);
  header.write('wOF2', 0, 'latin1');
  header.writeUInt32BE(0x00010000, 4); // flavor: TrueType outlines
  header.writeUInt32BE(total, 8);
  header.writeUInt16BE(tables.length, 12);
  header.writeUInt16BE(0, 14);
  header.writeUInt32BE(ttf.length, 16); // totalSfntSize
  header.writeUInt32BE(compressed.length, 20);
  header.writeUInt16BE(revision >>> 16, 24); // major version
  header.writeUInt16BE(Math.round(((revision & 0xffff) / 0x10000) * 1000), 26); // minor version
  // metadata and private blocks: none (offsets and lengths stay 0)

  return Buffer.concat([header, Buffer.from(directory), compressed, Buffer.alloc(total - unpadded)]);
}
