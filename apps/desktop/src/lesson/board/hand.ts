/*
 * Flow's handwriting: text to pen strokes (hand-glyphs.ts has the letters).
 *
 * Each letter is the same letter drawn slightly differently every time: a
 * small lean, a little size, baseline drift and a soft warp, all seeded. The
 * space between two letters follows their shapes, not their boxes, so "To"
 * and "AV" sit the way a hand would put them.
 *
 * `_x`, `^x`, `_{..}` and `^{..}` make subscripts and superscripts; the ready
 * made ones (₄, ²⁻) do too. A script the hand cannot write (Chinese, Arabic)
 * comes back as a run of system text, which the pencil uncovers as it passes.
 */
import { ACCENTS, GLYPHS, SAME_AS } from './hand-glyphs';
import { bounds, box, random, seedOf, smooth, union, type Box, type Line, type Pt } from './geometry';

/** One stroke of the pen, and which word it belongs to. */
export interface WordStroke {
  line: Line;
  word: number;
}

/** Text the hand cannot write, shown in the system font. `x`, `y`: its left end on the baseline. */
export interface SystemRun {
  text: string;
  x: number;
  y: number;
  w: number;
  size: number;
  rtl: boolean;
  word: number;
}

export interface HandWord {
  /** The word as it reads, without the script marks: "SO42-". */
  text: string;
  box: Box;
  /** The line it is on. */
  row: number;
  /** Where each of its characters sits. */
  chars: { ch: string; box: Box }[];
}

export interface HandText {
  w: number;
  h: number;
  /** Strokes and system runs in writing order. */
  ink: (WordStroke | SystemRun)[];
  words: HandWord[];
  lines: number;
}

export interface HandOptions {
  /** Pixels for a capital letter's height. */
  cap: number;
  maxWidth?: number;
  align?: 'left' | 'center';
  seed?: number;
  /** Line height in capitals' heights. */
  leading?: number;
  /** The width of system text, in pixels. Measured on the page; tests pass their own. */
  measure?: (text: string, size: number) => number;
}

const CAP = 92;
/** The clear space between two letters, in glyph units. */
const GAP = 16;
const SPACE = 40;
const SCRIPT = 0.62;
/** A slight forward lean, in x per y. */
const SLANT = 0.06;

export const isRun = (i: WordStroke | SystemRun): i is SystemRun => 'text' in i;

/* ------------------------------------------------------------------ glyphs */

interface Glyph {
  /** Control points of each stroke, split where the pen turns a corner. */
  strokes: { points: Pt[]; corner: boolean[] }[];
  w: number;
  /** Ink edges in bands of height, for the spacing. */
  left: number[];
  right: number[];
  top: number;
}

const BAND = 11;
const BANDS = 14;
const bandOf = (y: number) => Math.max(0, Math.min(BANDS - 1, Math.floor((y + 104) / BAND)));

function parse(source: string): Glyph['strokes'] {
  return source.split('|').map((stroke) => {
    const points: Pt[] = [];
    const corner: boolean[] = [];
    for (const item of stroke.trim().split(/\s+/)) {
      const [x, y] = item.replace('!', '').split(',').map(Number);
      points.push({ x: x ?? 0, y: y ?? 0 });
      corner.push(item.endsWith('!'));
    }
    return { points, corner };
  });
}

/** The pen's path through a stroke's points: smooth between corners, sharp at them. */
export function trace(points: readonly Pt[], corner: readonly boolean[], step: number): Line {
  const out: Line = [];
  let from = 0;
  for (let i = 1; i < points.length; i++) {
    if (!corner[i] && i < points.length - 1) continue;
    const part = smooth(points.slice(from, i + 1), step);
    out.push(...(out.length ? part.slice(2) : part));
    from = i;
  }
  return out.length ? out : points[0] ? [points[0].x, points[0].y] : [];
}

const glyphs = new Map<string, Glyph | null>();

function glyphOf(ch: string): Glyph | null {
  const known = glyphs.get(ch);
  if (known !== undefined) return known;
  const name = GLYPHS[ch] ? ch : (SAME_AS[ch] ?? '');
  let source = Object.hasOwn(GLYPHS, name) ? GLYPHS[name] : undefined;
  let marks: string[] = [];
  if (!source) {
    // é is e and an acute accent; ế is two accents, one over the other.
    const parts = [...ch.normalize('NFD')];
    const base = parts[0] ?? '';
    if (parts.length > 1 && parts.slice(1).every((m) => ACCENTS[m])) {
      marks = parts.slice(1);
      const above = marks.some((m) => !ACCENTS[m]!.below);
      const bare = above && base === 'i' ? 'ı' : above && base === 'j' ? 'ȷ' : base;
      source = GLYPHS[bare] ?? GLYPHS[SAME_AS[base] ?? ''];
    }
  }
  const glyph = source ? build(source, marks) : null;
  glyphs.set(ch, glyph);
  return glyph;
}

function build(source: string, marks: string[]): Glyph {
  const strokes = parse(source);
  const ink = union(strokes.map((s) => bounds(trace(s.points, s.corner, 4))));
  let top = ink.y;
  for (const m of marks) {
    const accent = ACCENTS[m]!;
    for (const s of parse(accent.strokes)) {
      const y = accent.below ? 0 : top;
      strokes.push({ points: s.points.map((p) => ({ x: p.x + ink.x + ink.w / 2, y: p.y + y })), corner: s.corner });
    }
    if (!accent.below) top -= 20;
  }
  // The letter starts at x = 0, and each band of height remembers how far its ink reaches.
  const left = Array.from({ length: BANDS }, () => Infinity);
  const right = Array.from({ length: BANDS }, () => -Infinity);
  let w = 0;
  for (const s of strokes) {
    s.points = s.points.map((p) => ({ x: p.x - ink.x, y: p.y }));
    const line = trace(s.points, s.corner, 4);
    for (let i = 0; i < line.length; i += 2) {
      const b = bandOf(line[i + 1]!);
      for (const k of [b - 1, b, b + 1]) {
        if (k < 0 || k >= BANDS) continue;
        // A neighbouring band counts a little less, so near misses still keep apart.
        const ease = k === b ? 0 : 3;
        left[k] = Math.min(left[k]!, line[i]! + ease);
        right[k] = Math.max(right[k]!, line[i]! - ease);
      }
      w = Math.max(w, line[i]!);
    }
  }
  return { strokes, w, left, right, top };
}

/** How far after `a` starts `b` starts, in glyph units: their nearest ink sits GAP apart. */
export function advance(a: Glyph, b: Glyph): number {
  let need = -Infinity;
  for (let k = 0; k < BANDS; k++) if (a.right[k]! > -Infinity && b.left[k]! < Infinity) need = Math.max(need, a.right[k]! - b.left[k]!);
  // Letters tuck into each other by at most this much; a comma or a full stop keeps its distance.
  return Math.max(need, a.w - (b.w < 10 ? 2 : 14)) + GAP;
}

/** The hand can write this character. */
export const writes = (ch: string): boolean => glyphOf(ch) !== null;

/* ------------------------------------------------------------------ scripts */

type Level = 'base' | 'sub' | 'sup';
interface Piece {
  text: string;
  level: Level;
}

const SUB: Record<string, string> = { '₀': '0', '₁': '1', '₂': '2', '₃': '3', '₄': '4', '₅': '5', '₆': '6', '₇': '7', '₈': '8', '₉': '9', '₊': '+', '₋': '−', '₍': '(', '₎': ')', 'ₙ': 'n', 'ₓ': 'x', 'ₐ': 'a', 'ₑ': 'e', 'ᵢ': 'i' };
const SUP: Record<string, string> = { '⁰': '0', '¹': '1', '²': '2', '³': '3', '⁴': '4', '⁵': '5', '⁶': '6', '⁷': '7', '⁸': '8', '⁹': '9', '⁺': '+', '⁻': '−', '⁽': '(', '⁾': ')', 'ⁿ': 'n', 'ⁱ': 'i' };

/** Splits a word into its parts on the line, below it and above it. */
export function scripts(word: string): Piece[] {
  // ½ is a small 1, a slash and a small 2.
  const source = word.replace(/[¼-¾⅐-⅞]/g, (f) => f.normalize('NFKD').replace(/^(\d+)⁄(\d+)$/, '^{$1}/_{$2}'));
  const out: Piece[] = [];
  const add = (text: string, level: Level) => {
    if (!text) return;
    const last = out.at(-1);
    if (last && last.level === level && level === 'base') last.text += text;
    else out.push({ text, level });
  };
  const chars = [...source];
  for (let i = 0; i < chars.length; i++) {
    const ch = chars[i]!;
    if (SUB[ch] || SUP[ch]) {
      const table = SUB[ch] ? SUB : SUP;
      let text = '';
      while (i < chars.length && table[chars[i]!]) text += table[chars[i++]!];
      i -= 1;
      add(text, table === SUB ? 'sub' : 'sup');
      continue;
    }
    const next = chars[i + 1];
    if ((ch !== '_' && ch !== '^') || next === undefined || next === '_' || next === '^') {
      add(ch, 'base');
      continue;
    }
    const level: Level = ch === '_' ? 'sub' : 'sup';
    let text = '';
    if (next === '{') {
      const end = chars.indexOf('}', i + 2);
      text = chars.slice(i + 2, end < 0 ? undefined : end).join('');
      i = end < 0 ? chars.length : end;
    } else {
      text = next;
      i += 1;
      // "SO_4^2-": a number then a sign at the end of a formula is one charge.
      const sign = chars[i + 1];
      const after = chars[i + 2];
      if (level === 'sup' && /\d/.test(text) && sign && /[+\-−]/.test(sign) && (after === undefined || /[\s),.;:\]]/.test(after))) {
        text += sign;
        i += 1;
      }
    }
    // A hyphen up there is a minus sign.
    add(level === 'sup' ? text.replace(/-/g, '−') : text, level);
  }
  return out;
}

/** A word as it reads, without marks: "SO_4^{2-}" is "SO42-". */
export const plain = (text: string): string =>
  scripts(text)
    .map((p) => p.text)
    .join('')
    .replace(/−/g, '-');

const flip = (table: Record<string, string>) => new Map(Object.entries(table).map(([small, full]) => [full, small]));
const TO_SUB = flip(SUB);
const TO_SUP = flip(SUP);

/** The same words for the interface's font: "SO_4^{2-}" is "SO₄²⁻". */
export const readable = (text: string): string =>
  scripts(text)
    .map((p) => {
      const table = p.level === 'sub' ? TO_SUB : p.level === 'sup' ? TO_SUP : null;
      const small = table ? [...p.text].map((ch) => table.get(ch)) : [];
      return table && small.every(Boolean) ? small.join('') : p.text;
    })
    .join('');

/** The same words for a voice: "SO_4^{2-}" is "SO 4 2 minus". */
export const spoken = (text: string): string =>
  scripts(text)
    .map((p) => (p.level === 'base' ? p.text : ` ${p.text.replace(/[−-]/g, ' minus').replace(/\+/g, ' plus')} `))
    .join('')
    .replace(/ +([.,;:!?)]|$)/g, '$1')
    .replace(/ {2,}/g, ' ');

/* ------------------------------------------------------------------- layout */

interface Laid {
  strokes: Line[];
  run?: { text: string; size: number; rtl: boolean };
  chars: { ch: string; box: Box }[];
  w: number;
  text: string;
}

const RTL = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff]/;
const WIDE = /[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef]/;

function fallbackMeasure(text: string, size: number): number {
  let w = 0;
  for (const ch of text) w += size * (WIDE.test(ch) ? 1 : 0.55);
  return w;
}

let context: CanvasRenderingContext2D | null | undefined;
/** The system font's width for `text`, measured once the page has a canvas. */
function pageMeasure(text: string, size: number): number {
  if (context === undefined) context = typeof document === 'undefined' ? null : (document.createElement('canvas').getContext?.('2d') ?? null);
  if (!context) return fallbackMeasure(text, size);
  context.font = `${size}px ${SYSTEM_FONT}`;
  return context.measureText(text).width || fallbackMeasure(text, size);
}

export const SYSTEM_FONT = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", system-ui, sans-serif';

/** The letters of one word, from x = 0 on the baseline y = 0, in pixels. */
function word(source: string, scale: number, rand: () => number): Laid {
  const strokes: Line[] = [];
  const chars: Laid['chars'] = [];
  let x = 0;
  /** Where a subscript and a superscript on the same letter both start. */
  let stack: { x: number; end: number; level: Level } | null = null;
  let previous: { glyph: Glyph; scale: number; level: Level } | null = null;
  for (const piece of scripts(source)) {
    const small = piece.level !== 'base';
    const size = scale * (small ? SCRIPT : 1);
    const lift = piece.level === 'sub' ? 27 * scale : piece.level === 'sup' ? -56 * scale : 0;
    let at: number;
    if (small && stack && stack.level !== piece.level) at = stack.x;
    else if (small) at = x + (previous ? 13 * scale : 0);
    else at = x + (previous && previous.level !== 'base' ? 13 * scale : 0);
    const start = at;
    let inPiece: Glyph | null = null;
    for (const ch of piece.text) {
      if (ch === ' ') {
        at += SPACE * 0.7 * size;
        inPiece = null;
        continue;
      }
      const glyph = glyphOf(ch);
      if (!glyph) continue;
      if (inPiece) at += advance(inPiece, glyph) * size;
      else if (previous && !small && previous.level === 'base') at += 0;
      // Each letter leans, grows and drifts by a hair.
      const lean = SLANT + (rand() - 0.5) * 0.035;
      const grow = size * (0.985 + rand() * 0.03);
      const drift = (rand() - 0.5) * 2.6 * size;
      const [p1, p2] = [rand() * 6.28, rand() * 6.28];
      const line: Line[] = [];
      for (const s of glyph.strokes) {
        const points = s.points.map((p) => {
          const wx = p.x + Math.sin(p.y / 26 + p1) * 1.1 + Math.sin(p.x / 19 + p2) * 0.5;
          const wy = p.y + Math.sin(p.x / 24 + p2) * 1.2;
          return { x: at + (wx - wy * lean) * grow, y: lift + drift + wy * grow };
        });
        line.push(trace(points, s.corner, Math.max(0.8, scale * 4)));
      }
      strokes.push(...line);
      chars.push({ ch, box: union(line.map(bounds)) });
      inPiece = glyph;
      previous = { glyph, scale: size, level: piece.level };
    }
    const end = at + (inPiece ? inPiece.w * size : 0);
    if (small) {
      stack = stack && stack.level !== piece.level ? null : { x: start, end, level: piece.level };
      x = Math.max(x, end);
    } else {
      stack = null;
      x = end;
    }
  }
  return { strokes, chars, w: x, text: plain(source) };
}

/** Lays text out in Flow's handwriting. The result starts at (0, 0), its top left. */
export function handwrite(text: string, options: HandOptions): HandText {
  const scale = options.cap / CAP;
  const rand = random(options.seed ?? seedOf(text));
  const measure = options.measure ?? pageMeasure;
  const max = options.maxWidth ?? Infinity;
  const size = options.cap * 1.28;
  const lead = options.cap * (options.leading ?? 1.72);
  const space = SPACE * scale;

  // Lines of words; neighbouring words the hand cannot write stay one run, so Arabic keeps its order.
  const rows: { items: { laid: Laid; x: number }[]; w: number }[] = [];
  for (const paragraph of text.replace(/\t/g, ' ').split('\n')) {
    const tokens: { text: string; system: boolean; wide: boolean }[] = [];
    for (const [, gap = '', token = ''] of paragraph.matchAll(/(\s*)(\S+)/g)) {
      // Two spaces or more were meant as a gap.
      const wide = gap.length > 1 && tokens.length > 0;
      const system = [...plain(token)].some((ch) => !writes(ch) && !writes(ch.normalize('NFC')));
      const last = tokens.at(-1);
      if (system && last?.system && !wide) last.text += ` ${token}`;
      else tokens.push({ text: system ? token : token.normalize('NFC'), system, wide });
    }
    let row: (typeof rows)[number] = { items: [], w: 0 };
    rows.push(row);
    const place = (laid: Laid, wide: boolean) => {
      const gap = space * (wide ? 3 : 1);
      if (row.items.length > 0 && row.w + gap + laid.w > max) {
        row = { items: [], w: 0 };
        rows.push(row);
      }
      const x = row.items.length ? row.w + gap : 0;
      row.items.push({ laid, x });
      row.w = x + laid.w;
    };
    for (const token of tokens) {
      if (!token.system) {
        for (const part of fit(token.text, scale, max)) place(word(part, scale, rand), token.wide);
        continue;
      }
      for (const part of cut(token.text, size, max, measure)) {
        place({ strokes: [], chars: [], run: { text: part, size, rtl: RTL.test(part) }, w: measure(part, size), text: part }, token.wide);
      }
    }
  }

  const ink: HandText['ink'] = [];
  const words: HandWord[] = [];
  const w = Math.max(0, ...rows.map((r) => r.w));
  rows.forEach((row, r) => {
    const base = options.cap * 1.26 + r * lead;
    const indent = options.align === 'center' ? (w - row.w) / 2 : 0;
    // A line of handwriting climbs or falls by a hair.
    const tilt = (rand() - 0.5) * 0.006;
    for (const { laid, x } of row.items) {
      const index = words.length;
      const dx = indent + x;
      const dy = base + x * tilt;
      if (laid.run) {
        ink.push({ text: laid.run.text, x: dx, y: dy, w: laid.w, size: laid.run.size, rtl: laid.run.rtl, word: index });
        words.push({ text: laid.text, box: box(dx, dy - laid.run.size * 0.86, laid.w, laid.run.size * 1.1), row: r, chars: [] });
        continue;
      }
      for (const line of laid.strokes) ink.push({ line: line.map((v, i) => (i % 2 ? v + dy : v + dx)), word: index });
      const chars = laid.chars.map((c) => ({ ch: c.ch, box: { ...c.box, x: c.box.x + dx, y: c.box.y + dy } }));
      words.push({ text: laid.text, box: chars.length ? union(chars.map((c) => c.box)) : box(dx, dy - options.cap, laid.w, options.cap), row: r, chars });
    }
  });
  return { w, h: options.cap * 1.74 + (rows.length - 1) * lead, ink, words, lines: rows.length };
}

/** A word wider than the line is cut into parts that fit. */
function fit(token: string, scale: number, max: number): string[] {
  if (!Number.isFinite(max) || [...token].length * 40 * scale <= max) return [token];
  if (word(token, scale, () => 0.5).w <= max) return [token];
  const each = Math.max(1, Math.floor(max / (58 * scale)));
  const chars = [...token];
  const out: string[] = [];
  for (let i = 0; i < chars.length; i += each) out.push(chars.slice(i, i + each).join(''));
  return out;
}

/** System text cut to the line: at spaces, or between characters where a script has none. */
function cut(text: string, size: number, max: number, measure: (text: string, size: number) => number): string[] {
  if (measure(text, size) <= max) return [text];
  const units = WIDE.test(text) && !text.includes(' ') ? [...text] : text.split(/(?<= )/);
  const out: string[] = [];
  let line = '';
  for (const unit of units) {
    if (line && measure(line + unit, size) > max) {
      out.push(line.trim());
      line = '';
    }
    line += unit;
  }
  if (line.trim()) out.push(line.trim());
  return out;
}

/** Where `wanted` sits in the text, any letter case and without script marks: whole words first, then part of one. One box for each line it runs over. */
export function findWords(text: HandText, wanted: string): Box[] | null {
  const clean = (s: string) => plain(s).toLowerCase().normalize('NFC').replace(/^[\s"'.,;:!?()[\]]+|[\s"'.,;:!?()[\]]+$/g, '');
  const want = clean(wanted).split(/\s+/).map(clean).filter(Boolean);
  if (want.length === 0) return null;
  const have = text.words.map((w) => clean(w.text));
  for (let i = 0; i + want.length <= have.length; i++) {
    if (!want.every((w, k) => have[i + k] === w)) continue;
    const lines: HandWord[][] = [];
    for (const w of text.words.slice(i, i + want.length)) {
      if (lines.at(-1)?.[0]?.row === w.row) lines.at(-1)!.push(w);
      else lines.push([w]);
    }
    return lines.map((l) => union(l.map((w) => w.box)));
  }
  // Part of a word, for "w1:NO3" in "NO3-". A single letter would match anywhere.
  const one = want.join('');
  if ([...one].length < 2) return null;
  for (const w of text.words) {
    const letters = w.chars.map((c) => (c.ch === '−' ? '-' : c.ch.toLowerCase())).join('');
    const at = w.chars.length ? letters.indexOf(one) : -1;
    if (at >= 0 && letters.length === w.chars.length) return [union(w.chars.slice(at, at + one.length).map((c) => c.box))];
    if (clean(w.text).includes(one)) return [w.box];
  }
  return null;
}
