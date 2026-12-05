// Reads a TIFF file far enough to say how many images it holds, how big each one is, and what its pixels are. The disk
// image's background is a two resolution TIFF (docs/design/install-window.md); the checks prove it holds both sizes and
// the very pixels of the two PNG files it is made from. Classic TIFF, either byte order, 8 bit RGB or RGBA, planar
// contiguous, uncompressed or LZW (what `tiffutil` writes), with or without the horizontal predictor.

function reader(buf) {
  const little = buf.toString('ascii', 0, 2) === 'II';
  if (!little && buf.toString('ascii', 0, 2) !== 'MM') throw new Error('not a TIFF file');
  const u16 = (o) => (little ? buf.readUInt16LE(o) : buf.readUInt16BE(o));
  const u32 = (o) => (little ? buf.readUInt32LE(o) : buf.readUInt32BE(o));
  if (u16(2) !== 42) throw new Error('not a classic TIFF file');
  return { u16, u32 };
}

/** Every image's directory: tag -> array of values, in order. */
function directories(buf) {
  const { u16, u32 } = reader(buf);
  const out = [];
  const seen = new Set();
  let at = u32(4);
  while (at !== 0) {
    if (seen.has(at) || at + 2 > buf.length) throw new Error('the image directory chain is damaged');
    seen.add(at);
    const count = u16(at);
    const tags = new Map();
    for (let i = 0; i < count; i++) {
      const entry = at + 2 + i * 12;
      const tag = u16(entry);
      const type = u16(entry + 2);
      const n = u32(entry + 4);
      const size = type === 3 ? 2 : type === 4 ? 4 : type === 1 ? 1 : 0;
      if (!size) continue;
      const where = size * n <= 4 ? entry + 8 : u32(entry + 8);
      const values = [];
      for (let k = 0; k < n; k++) values.push(type === 3 ? u16(where + k * 2) : type === 4 ? u32(where + k * 4) : buf[where + k]);
      tags.set(tag, values);
    }
    out.push(tags);
    at = u32(at + 2 + count * 12);
  }
  return out;
}

/** The width and height of every image (IFD) in the file, in order. */
export function tiffSizes(buf) {
  return directories(buf).map((t) => [t.get(256)?.[0], t.get(257)?.[0]]);
}

/** TIFF's flavor of LZW: codes are written most significant bit first and the width grows one code early. */
export function lzwDecode(data, expected) {
  const out = Buffer.alloc(expected);
  let o = 0;
  let bit = 0;
  const total = data.length * 8;
  const prefix = new Int32Array(4096);
  const suffix = new Uint8Array(4096);
  let next = 258;
  let width = 9;
  let prev = -1;
  const read = () => {
    let v = 0;
    for (let i = 0; i < width; i++, bit++) v = (v << 1) | ((data[bit >> 3] >> (7 - (bit & 7))) & 1);
    return v;
  };
  const expand = (code) => {
    const chars = [];
    let c = code;
    while (c >= 258) {
      chars.push(suffix[c]);
      c = prefix[c];
    }
    chars.push(c);
    return chars; // last element is the first character
  };
  while (bit + width <= total && o < expected) {
    const code = read();
    if (code === 257) break;
    if (code === 256) {
      next = 258;
      width = 9;
      prev = -1;
      continue;
    }
    let chars;
    if (prev === -1) chars = [code];
    else if (code < next) chars = expand(code);
    else {
      const before = expand(prev);
      chars = [before[before.length - 1], ...before];
    }
    for (let i = chars.length - 1; i >= 0 && o < expected; i--) out[o++] = chars[i];
    if (prev !== -1) {
      prefix[next] = prev;
      suffix[next] = chars[chars.length - 1];
      next++;
      if (next === 511) width = 10;
      else if (next === 1023) width = 11;
      else if (next === 2047) width = 12;
    }
    prev = code;
  }
  if (o !== expected) throw new Error(`the compressed picture is ${o} bytes, expected ${expected}`);
  return out;
}

/** Every image as { width, height, rgba } (rgba is 8 bit, opaque when the file has no alpha). */
export function tiffImages(buf) {
  return directories(buf).map((t) => {
    const width = t.get(256)[0];
    const height = t.get(257)[0];
    const bits = t.get(258) ?? [8];
    const spp = t.get(277)?.[0] ?? 1;
    const compression = t.get(259)?.[0] ?? 1;
    const predictor = t.get(317)?.[0] ?? 1;
    if (!bits.every((b) => b === 8) || (spp !== 3 && spp !== 4) || (t.get(284)?.[0] ?? 1) !== 1) throw new Error('only 8 bit RGB or RGBA pictures are read');
    if (compression !== 1 && compression !== 5) throw new Error(`compression ${compression} is not read`);
    const offsets = t.get(273);
    const counts = t.get(279);
    const rowsPerStrip = t.get(278)?.[0] ?? height;
    const stride = width * spp;
    const raw = Buffer.alloc(stride * height);
    offsets.forEach((offset, i) => {
      const rows = Math.min(rowsPerStrip, height - i * rowsPerStrip);
      const chunk = buf.subarray(offset, offset + counts[i]);
      const strip = compression === 5 ? lzwDecode(chunk, rows * stride) : chunk.subarray(0, rows * stride);
      strip.copy(raw, i * rowsPerStrip * stride);
    });
    if (predictor === 2) {
      for (let y = 0; y < height; y++) for (let x = spp; x < stride; x++) raw[y * stride + x] = (raw[y * stride + x] + raw[y * stride + x - spp]) & 255;
    }
    const rgba = new Uint8Array(width * height * 4);
    for (let p = 0; p < width * height; p++) {
      rgba[p * 4] = raw[p * spp];
      rgba[p * 4 + 1] = raw[p * spp + 1];
      rgba[p * 4 + 2] = raw[p * spp + 2];
      rgba[p * 4 + 3] = spp === 4 ? raw[p * spp + 3] : 255;
    }
    return { width, height, rgba };
  });
}
