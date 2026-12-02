// Renders specimens straight from the source bitmaps (no font file involved)
// into preview/*.png at 4x. Also usable ad hoc:
//   node scripts/preview.mjs --cut display --scale 6 --out /tmp/x.png "Hold fn to talk"
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { encodePng, scaleRgba } from '../../../scripts/lib/png.mjs';
import { loadCut, layout, PACKAGE_DIR } from './lib/font.mjs';

export const PREVIEW_DIR = path.join(PACKAGE_DIR, 'preview');

// FlowShip light theme (docs/design/color.md)
const C = {
  paper: [0xf5, 0xf0, 0xe6], raised: [0xfb, 0xf8, 0xf1], sunken: [0xec, 0xe5, 0xd6],
  ink: [0x1d, 0x1a, 0x16], muted: [0x5b, 0x52, 0x46], rule: [0xd8, 0xcd, 0xb9],
  mark: [0xf2, 0xd2, 0x57], darkPaper: [0x17, 0x15, 0x12], darkInk: [0xf2, 0xea, 0xdb],
  guide: [0xe6, 0xc9, 0xc0],
};

export class Canvas {
  constructor(width, height, bg = C.paper) {
    this.width = width; this.height = height;
    this.rgba = new Uint8Array(width * height * 4);
    this.rect(0, 0, width, height, bg);
  }
  rect(x, y, w, h, [r, g, b]) {
    for (let yy = Math.max(0, y); yy < Math.min(this.height, y + h); yy++) {
      for (let xx = Math.max(0, x); xx < Math.min(this.width, x + w); xx++) {
        const i = (yy * this.width + xx) * 4;
        this.rgba[i] = r; this.rgba[i + 1] = g; this.rgba[i + 2] = b; this.rgba[i + 3] = 255;
      }
    }
  }
  png(scale = 1) {
    if (scale === 1) return encodePng(this.width, this.height, this.rgba);
    const s = scaleRgba(this.width, this.height, this.rgba, scale);
    return encodePng(s.width, s.height, s.rgba);
  }
}

// Draws one line of text with its baseline at canvas row `baseline` (y down).
export function drawText(canvas, cut, text, x, baseline, { scale = 1, color = C.ink } = {}) {
  const { items, width } = layout(cut, text);
  for (const { glyph, x: pen } of items) {
    for (const [gx, gy] of glyph.pixels) {
      canvas.rect(x + (pen + gx) * scale, baseline - (gy + 1) * scale, scale, scale, color);
    }
  }
  return width * scale;
}

function textWidth(cut, text, scale = 1) { return layout(cut, text).width * scale; }

// A vertical stack of blocks; each block reports its size and draws itself.
function page(blocks, { pad = 12, bg = C.paper } = {}) {
  const width = Math.max(...blocks.map(b => b.width)) + pad * 2;
  const height = blocks.reduce((h, b) => h + b.height + (b.gap ?? 8), pad * 2);
  const canvas = new Canvas(width, height, bg);
  let y = pad;
  for (const b of blocks) { b.draw(canvas, pad, y); y += b.height + (b.gap ?? 8); }
  return canvas;
}

function lines(cut, texts, { scale = 1, color = C.ink, leading = 0, gap } = {}) {
  const lineHeight = cut.em * scale + leading;
  return {
    width: Math.max(...texts.map(t => textWidth(cut, t, scale))),
    height: texts.length * lineHeight - leading,
    gap,
    draw(canvas, x, y) {
      texts.forEach((t, i) => drawText(canvas, cut, t, x, y + i * lineHeight + cut.ascent * scale, { scale, color }));
    },
  };
}

function panel(inner, bg, padding = 6) {
  return {
    width: inner.width + padding * 2,
    height: inner.height + padding * 2,
    gap: inner.gap,
    draw(canvas, x, y) {
      canvas.rect(x, y, this.width, this.height, bg);
      inner.draw(canvas, x + padding, y + padding);
    },
  };
}

// Character grid with baseline, x-height and cap-height guides and advance marks.
function grid(cut, glyphs, columns = 16) {
  const cellW = Math.max(...glyphs.map(g => g.advance)) + 4;
  const cellH = cut.em + 4;
  const rows = Math.ceil(glyphs.length / columns);
  return {
    width: columns * cellW + 1,
    height: rows * cellH + 1,
    draw(canvas, x, y) {
      glyphs.forEach((g, i) => {
        const cx = x + (i % columns) * cellW;
        const cy = y + Math.floor(i / columns) * cellH;
        canvas.rect(cx, cy, cellW + 1, cellH + 1, C.rule);
        canvas.rect(cx + 1, cy + 1, cellW - 1, cellH - 1, C.raised);
        const ox = cx + 2 + Math.floor((cellW - 4 - g.advance) / 2);
        const base = cy + 2 + cut.ascent;
        canvas.rect(ox, cy + 2, g.advance, cut.em, C.paper);
        canvas.rect(ox, base - cut.xHeight, g.advance, 1, C.sunken);
        canvas.rect(ox, base - cut.capHeight, g.advance, 1, C.sunken);
        canvas.rect(ox, base, g.advance, 1, C.guide);
        for (const [gx, gy] of g.pixels) canvas.rect(ox + gx, base - gy - 1, 1, 1, C.ink);
      });
    },
  };
}

// Builds a string from code points and plain text pieces.
const cps = (...parts) => parts.map(p => (typeof p === 'number' ? String.fromCodePoint(p) : p)).join('');

// A boxed terminal sample generated from code points so every row is the same width.
function terminalSample() {
  const [h, v] = [cps(0x2500), cps(0x2502)];
  const left = 14;
  const right = 17;
  const inner = left + 1 + right;
  const fit = (text, n) => text + ' '.repeat(n - [...text].length);
  const title = ' flowship ';
  const rows = [['Scribe', 'sepia   ink'], ['Agent', 'moss    plan'], ['Code', 'slate   cursor']];
  return [
    cps(0x250c) + h + title + h.repeat(inner - 1 - title.length) + cps(0x2510),
    v + fit(' $ flowship listen --mode code', inner) + v,
    v + fit(cps(' ', 0x2713, ' mic open   ', 0x2588, 0x2588, 0x2588, 0x2588, 0x2588, 0x2593, 0x2592, 0x2591, '  62%'), inner) + v,
    cps(0x251c) + h.repeat(left) + cps(0x252c) + h.repeat(right) + cps(0x2524),
    ...rows.map(([a, b]) => v + fit(' ' + a, left) + v + fit(' ' + b, right) + v),
    cps(0x2514) + h.repeat(left) + cps(0x2534) + h.repeat(right) + cps(0x2518),
    cps(0x2554, 0x2550, 0x2550, 0x2566, 0x2550, 0x2550, 0x2557, ' ', 0x256d, 0x2500, 0x2500, 0x256e, ' ', 0x250f, 0x2501, 0x2501, 0x2533, 0x2501, 0x2501, 0x2513, ' ', 0x2591, 0x2592, 0x2593, 0x2588, ' ', 0x2596, 0x2597, 0x2598, 0x259d),
    cps(0x2551, ' 0', 0x2551, 'O ', 0x2551, ' ', 0x2502, 'il', 0x2502, ' ', 0x2503, ' 1', 0x2503, 'I|', 0x2503, ' ', 0x2571, 0x2572, 0x2573, ' ', 0x2504, 0x2508, 0x254c, 0x2506),
    cps(0x255a, 0x2550, 0x2550, 0x2569, 0x2550, 0x2550, 0x255d, ' ', 0x2570, 0x2500, 0x2500, 0x256f, ' ', 0x2517, 0x2501, 0x2501, 0x253b, 0x2501, 0x2501, 0x251b, ' ', 0x2580, 0x2584, 0x258c, 0x2590),
  ];
}

const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => String.fromCodePoint(a + i)).join('');

export const SAMPLES = {
  pangrams: [
    'The quick brown fox jumps over the lazy dog.',
    'Sphinx of black quartz, judge my vow!',
    'Pack my box with five dozen liquor jugs?',
    'THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG',
    'Waltz, bad nymph, for quick jigs vex. 0123456789',
  ],
  ui: ['Hold fn to talk', 'Scribe  Agent  Code', 'Listening\u2026  Paused  Done', 'Your words, written down.', 'Press \u2318\u21E7Space to start'],
  accents: ['Caf\u00E9 na\u00EFve fa\u00E7ade se\u00F1or \u00FCber cr\u00E8me br\u00FBl\u00E9e', '\u00C5ngstr\u00F6m \u00C9cole \u00D1and\u00FA \u00DCBER \u00C7A \u00C6ON \u00D8RE \u00DE\u00F0\u00FE\u00DF'],
  punctuation: ['\u201CQuoted,\u201D she said. \u2018Single\u2019 \u2013 dash \u2014 em \u2022 bullet \u2026', '(a) [b] {c} <d> #1 @2 $3 %4 ^5 &6 *7 _8 +9 =0 |\\ /?! ~`', '\u00A9 \u00AE \u2122 \u00A7 \u00B6 \u2020 \u2021 \u00B0 \u00B1 \u00D7 \u00F7 \u20AC \u00A3 \u00A5 \u00A2 \u2030 \u00BD \u00BC \u00BE'],
  keys: ['\u2318 \u2325 \u2303 \u21E7 \u238B \u232B \u23CE \u21B5 \u21A9 \u21AA  \u2190 \u2191 \u2192 \u2193 \u2194 \u2195 \u2196 \u2197 \u2198 \u2199', '\u21D0 \u21D1 \u21D2 \u21D3 \u21D4 \u21D5  \u2713 \u2717  \u25A0 \u25A1 \u25CF \u25CB  \u2032 \u2033 \u2039 \u203A \u00AB \u00BB'],
  terminal: terminalSample(),
  code: [
    'const mode = "code"; // 0O 1lI| {}',
    'if (heard.length > 0) { ship(); }',
    'fn main() -> Result<(), Error> {',
    '  let x = [1, 2, 3].iter().sum::<i32>();',
  ],
  ascii: [range(0x21, 0x4f), range(0x50, 0x7e)],
};

// A self-contained page that loads the built WOFF2 files (as data URLs, so it
// works from file://) and reports whether the browser accepted them, with
// measured widths to compare against the source layout.
function webfontCheckPage(cuts) {
  const dist = path.join(PACKAGE_DIR, 'dist');
  const faces = cuts.map(cut => {
    const file = path.join(dist, `${cut.fileName}.woff2`);
    if (!existsSync(file)) return null;
    const samples = ['Hold fn to talk', 'AVATAR To Ye Va r.', '0O 1lI|'];
    return {
      family: `${cut.family} check`,
      size: cut.em,
      data: readFileSync(file).toString('base64'),
      expected: Object.fromEntries(samples.map(t => [t, layout(cut, t).width])),
    };
  });
  if (faces.includes(null)) return null;
  return `<!doctype html><meta charset=utf-8><title>Inkstep webfont check</title>
<style>body { background: #F5F0E6; color: #1D1A16; margin: 16px; } pre { font: 13px monospace; }</style>
${faces.map(f => `<div style="font: ${f.size * 2}px/1 '${f.family}'">Hold fn to talk. AVATAR To 0O 1lI|</div>`).join('\n')}
<pre id=result>loading</pre>
<script>
const faces = ${JSON.stringify(faces)};
(async () => {
  const report = [];
  const ctx = document.createElement('canvas').getContext('2d');
  for (const f of faces) {
    const face = new FontFace(f.family, 'url(data:font/woff2;base64,' + f.data + ') format("woff2")');
    try { await face.load(); document.fonts.add(face); } catch (e) { report.push(f.family + ': REJECTED ' + e); continue; }
    ctx.font = f.size + 'px "' + f.family + '"';
    for (const [text, want] of Object.entries(f.expected)) {
      const got = ctx.measureText(text).width;
      report.push((got === want ? 'ok   ' : 'DIFF ') + f.family + ' ' + JSON.stringify(text) + ' width ' + got + ' (source ' + want + ')');
    }
  }
  document.getElementById('result').textContent = report.join('\\n');
})();
</script>
`;
}

export function specimens() {
  const display = loadCut('display', { strict: false });
  const mono = loadCut('mono', { strict: false });
  const sheets = {};
  sheets['display-specimen'] = page([
    lines(display, ['Inkstep Display'], { scale: 2 }),
    lines(display, SAMPLES.pangrams),
    lines(display, SAMPLES.ui, { color: C.muted }),
    lines(display, SAMPLES.accents),
    lines(display, SAMPLES.punctuation),
    lines(display, SAMPLES.keys),
  ]);
  sheets['display-headline'] = page([
    lines(display, ['Speak, and it', 'ships.'], { scale: 3 }),
    lines(display, ['Hold fn to talk'], { scale: 2 }),
    lines(display, ['Scribe  Agent  Code']),
  ]);
  sheets['display-charset'] = page([grid(display, display.glyphs.filter(g => g.kind !== 'generated'))]);
  sheets['mono-specimen'] = page([
    lines(mono, ['Inkstep Mono'], { scale: 2 }),
    lines(mono, SAMPLES.pangrams.slice(0, 4)),
    lines(mono, SAMPLES.ascii),
    lines(mono, SAMPLES.ui),
    lines(mono, SAMPLES.accents),
    lines(mono, SAMPLES.punctuation),
    lines(mono, SAMPLES.keys),
  ]);
  sheets['mono-terminal'] = page([
    panel(lines(mono, SAMPLES.code), C.sunken),
    lines(mono, SAMPLES.terminal),
    panel(lines(mono, SAMPLES.terminal.slice(0, 3), { color: C.darkInk }), C.darkPaper),
  ]);
  sheets['mono-charset'] = page([grid(mono, mono.glyphs)]);
  return sheets;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  const opt = (name, fallback) => {
    const i = args.indexOf(`--${name}`);
    if (i < 0) return fallback;
    const [value] = args.splice(i, 2).slice(1);
    return value;
  };
  const cutId = opt('cut', null);
  const scale = Number(opt('scale', 4));
  const out = opt('out', null);
  if (cutId) {
    const cut = loadCut(cutId, { strict: false });
    const canvas = page([lines(cut, args.length ? args : SAMPLES.pangrams)], { pad: 4 });
    const file = out ?? path.join(PREVIEW_DIR, `${cutId}-adhoc.png`);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, canvas.png(scale));
    console.log(file);
  } else {
    mkdirSync(PREVIEW_DIR, { recursive: true });
    for (const [name, canvas] of Object.entries(specimens())) {
      writeFileSync(path.join(PREVIEW_DIR, `${name}.png`), canvas.png(scale));
      writeFileSync(path.join(PREVIEW_DIR, `${name}@1x.png`), canvas.png(1));
      console.log(`preview/${name}.png  ${canvas.width * scale}x${canvas.height * scale}`);
    }
    const check = webfontCheckPage(['display', 'mono'].map(id => loadCut(id, { strict: false })));
    if (check) {
      writeFileSync(path.join(PREVIEW_DIR, 'webfont-check.html'), check);
      console.log('preview/webfont-check.html  open in a browser to confirm the WOFF2 files load');
    }
  }
}
