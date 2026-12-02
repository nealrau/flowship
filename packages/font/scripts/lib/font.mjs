// Loads one cut of Inkstep from its text sources into a pixel model:
// drawn glyphs, composed accented glyphs, generated box drawing, kerning.
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { parseSource, intSetting } from './source.mjs';
import { generateBoxGlyphs } from './boxdraw.mjs';

export const PACKAGE_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const SRC_DIR = path.join(PACKAGE_DIR, 'src');

export const CUTS = {
  display: { glyphs: 'display.glyphs', accents: 'display.accents', kern: 'display.kern', file: 'InkstepDisplay-Regular' },
  mono: { glyphs: 'mono.glyphs', accents: 'mono.accents', kern: null, file: 'InkstepMono-Regular' },
};

function read(srcDir, name) {
  const full = path.join(srcDir, name);
  return parseSource(readFileSync(full, 'utf8'), path.relative(PACKAGE_DIR, full));
}

export function bbox(pixels) {
  if (!pixels.length) return null;
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
  for (const [x, y] of pixels) {
    if (x < x0) x0 = x; if (x > x1) x1 = x;
    if (y < y0) y0 = y; if (y > y1) y1 = y;
  }
  return { x0, x1, y0, y1 };
}

// strict=false skips compositions whose parts are missing; previews use it
// while a cut is being drawn. Builds and tests always run strict.
export function loadCut(id, { srcDir = SRC_DIR, strict = true } = {}) {
  const spec = CUTS[id];
  if (!spec) throw new Error(`unknown cut "${id}"`);
  const main = read(srcDir, spec.glyphs);
  const accents = read(srcDir, spec.accents);
  const shared = read(srcDir, 'compose.txt');
  const kernSrc = spec.kern && existsSync(path.join(srcDir, spec.kern)) ? read(srcDir, spec.kern) : null;

  const s = main.settings;
  const int = key => intSetting(s, key, main.file);
  const cut = {
    id,
    fileName: spec.file,
    family: s.get('family'),
    style: s.get('style') ?? 'Regular',
    version: s.get('version') ?? '1.000',
    description: s.get('description') ?? '',
    em: int('em'),
    upm: int('units-per-em'),
    ascent: int('ascent'),
    descent: int('descent'),
    capHeight: int('cap-height'),
    xHeight: int('x-height'),
    monospace: s.has('monospace') ? int('monospace') : null,
    renderSizes: (s.get('render-sizes') ?? '').split(/\s+/).filter(Boolean).map(Number),
  };
  if (!cut.family) throw new Error(`${main.file}: missing @family`);
  if (cut.upm % cut.em !== 0) throw new Error(`${main.file}: units-per-em must be a multiple of em`);
  if (cut.ascent + cut.descent !== cut.em) throw new Error(`${main.file}: ascent + descent must equal em`);
  cut.unit = cut.upm / cut.em;

  const place = {
    lc: intSetting(accents.settings, 'accent-lc', accents.file),
    cap: intSetting(accents.settings, 'accent-cap', accents.file),
    below: intSetting(accents.settings, 'accent-below', accents.file),
  };

  // Drawn glyphs and accent components share one namespace.
  const byName = new Map();
  const define = glyph => {
    if (byName.has(glyph.name)) {
      const prev = byName.get(glyph.name);
      throw new Error(`${glyph.file ?? 'generated'}:${glyph.lineNo ?? 0}: glyph "${glyph.name}" already defined in ${prev.file ?? 'generated'}:${prev.lineNo ?? 0}`);
    }
    byName.set(glyph.name, glyph);
  };
  for (const g of main.glyphs) define({ ...g, kind: 'drawn' });
  for (const g of accents.glyphs) define({ ...g, kind: 'component' });

  // Composition rules: shared rules first, cut-specific rules override by name.
  const rules = new Map();
  for (const r of shared.composes) rules.set(r.name, r);
  for (const r of accents.composes) rules.set(r.name, r);
  for (const r of main.composes) rules.set(r.name, r);
  const resolving = new Set();
  const resolve = name => {
    if (byName.has(name)) return byName.get(name);
    const rule = rules.get(name);
    if (!rule) throw new Error(`${cut.id}: unknown glyph "${name}"`);
    if (resolving.has(name)) throw new Error(`${rule.file}:${rule.lineNo}: composition cycle at "${name}"`);
    resolving.add(name);
    const glyph = composeGlyph(rule, resolve, place);
    resolving.delete(name);
    define(glyph);
    return glyph;
  };
  for (const name of rules.keys()) {
    try {
      resolve(name);
    } catch (err) {
      if (strict) throw err;
      resolving.clear();
    }
  }

  // Generated box drawing and block elements fill the whole line box.
  const boxWidth = s.has('box-width') ? int('box-width') : cut.monospace;
  const [cx, cy] = (s.get('box-center') ?? '').split(/\s+/).map(Number);
  if (!boxWidth || !Number.isInteger(cx) || !Number.isInteger(cy)) throw new Error(`${main.file}: needs @box-width and @box-center <x> <y>`);
  for (const g of generateBoxGlyphs({ width: boxWidth, top: cut.ascent - 1, bottom: -cut.descent, cx, cy })) {
    define({ ...g, kind: 'generated' });
  }

  // Emit .notdef plus every encoded glyph, ordered by first codepoint.
  let notdef = byName.get('.notdef');
  if (!notdef) {
    if (strict) throw new Error(`${main.file}: missing .notdef`);
    notdef = { name: '.notdef', codepoints: [], advance: cut.monospace ?? 10, pixels: [], kind: 'drawn' };
  }
  const encoded = [...byName.values()].filter(g => g.codepoints.length && g.kind !== 'component');
  encoded.sort((a, b) => Math.min(...a.codepoints) - Math.min(...b.codepoints));
  cut.glyphs = [notdef, ...encoded];
  cut.byName = byName;
  cut.cmap = new Map();
  for (const g of encoded) {
    for (const cp of g.codepoints) {
      if (cut.cmap.has(cp)) throw new Error(`U+${hex(cp)} mapped twice: ${cut.cmap.get(cp).name} and ${g.name}`);
      cut.cmap.set(cp, g);
    }
  }

  for (const g of cut.glyphs) {
    if (cut.monospace && g.advance !== cut.monospace) {
      throw new Error(`${g.file ?? cut.id}:${g.lineNo ?? 0}: ${g.name} advance ${g.advance}, but this cut is monospaced at ${cut.monospace}`);
    }
    const box = bbox(g.pixels);
    if (box && (box.y1 > cut.ascent - 1 || box.y0 < -cut.descent)) {
      throw new Error(`${g.file ?? cut.id}:${g.lineNo ?? 0}: ${g.name} rows ${box.y0}..${box.y1} leave the line box (${-cut.descent}..${cut.ascent - 1})`);
    }
  }

  cut.kerning = expandKerning(kernSrc ? kernSrc.kerns : [], cut);
  return cut;
}

function composeGlyph(rule, resolve, place) {
  const [first, ...rest] = rule.components;
  const base = resolve(first.glyph);
  const pixels = new Map();
  const add = (src, dx, dy) => {
    for (const [x, y] of src) pixels.set(`${x + dx},${y + dy}`, [x + dx, y + dy]);
  };
  add(base.pixels, first.dx, first.dy);
  // A base without ink (a spacing accent cell) centres marks in its advance.
  const baseBox = bbox(base.pixels) ?? { x0: 0, x1: base.advance - 1 };
  for (const comp of rest) {
    const g = resolve(comp.glyph);
    let dx = comp.dx;
    let dy = comp.dy;
    if (comp.place) {
      const box = bbox(g.pixels);
      // Centre the mark over the base's ink; a half-pixel remainder goes right.
      dx += Math.round((baseBox.x0 + baseBox.x1 - (box.x0 + box.x1)) / 2) + first.dx;
      dy += place[comp.place];
    }
    add(g.pixels, dx, dy);
  }
  return {
    name: rule.name,
    codepoints: rule.codepoints,
    advance: rule.advance ?? base.advance,
    pixels: [...pixels.values()].sort((a, b) => b[1] - a[1] || a[0] - b[0]),
    base: base.base ?? base.name,
    kind: 'composed',
    file: rule.file,
    lineNo: rule.lineNo,
  };
}

// Kerning applies to a pair and to every composed glyph built on either side,
// unless the shifted glyphs would touch (for example T with o-dieresis).
function expandKerning(kerns, cut) {
  const emitted = new Set(cut.glyphs.map(g => g.name));
  const family = name => cut.glyphs.filter(g => g.name === name || g.base === name);
  const pairs = new Map();
  for (const k of kerns) {
    if (!cut.byName.has(k.left) || !cut.byName.has(k.right)) throw new Error(`${k.file}:${k.lineNo}: unknown glyph in kern pair`);
    for (const left of family(k.left)) {
      for (const right of family(k.right)) {
        if (!emitted.has(left.name) || !emitted.has(right.name)) continue;
        if (touches(left, right, k.value)) {
          if (left.name === k.left && right.name === k.right) {
            throw new Error(`${k.file}:${k.lineNo}: kerning ${k.left} ${k.right} by ${k.value} makes the glyphs touch`);
          }
          continue;
        }
        const key = `${left.name} ${right.name}`;
        // An explicit pair always wins over an inherited one.
        if (pairs.has(key) && !(left.name === k.left && right.name === k.right)) continue;
        pairs.set(key, { left: left.name, right: right.name, value: k.value });
      }
    }
  }
  return [...pairs.values()].filter(p => p.value !== 0);
}

function touches(left, right, value) {
  const occupied = new Set(left.pixels.map(([x, y]) => `${x},${y}`));
  const shift = left.advance + value;
  for (const [x, y] of right.pixels) {
    for (let dx = -1; dx <= 1; dx++) for (let dy = -1; dy <= 1; dy++) {
      if (occupied.has(`${x + shift + dx},${y + dy}`)) return true;
    }
  }
  return false;
}

export function hex(cp) {
  return cp.toString(16).toUpperCase().padStart(4, '0');
}

// Pen positions for a string laid out with this cut's advances and kerning.
export function layout(cut, text) {
  const kern = new Map(cut.kerning.map(p => [`${p.left} ${p.right}`, p.value]));
  const items = [];
  let x = 0;
  let prev = null;
  for (const ch of text) {
    const glyph = cut.cmap.get(ch.codePointAt(0)) ?? cut.glyphs[0];
    if (prev) x += kern.get(`${prev.name} ${glyph.name}`) ?? 0;
    items.push({ glyph, x });
    x += glyph.advance;
    prev = glyph;
  }
  return { items, width: x };
}
