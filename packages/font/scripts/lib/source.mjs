// Parser for the Inkstep text sources (*.glyphs, *.accents, compose.txt, *.kern).
// The grammar is documented in packages/font/README.md under "Source format".

const PIXEL_ROW = /^[#.]+$/;
const BASELINE_ROW = /^-+$/;
const CODEPOINT = /^U\+([0-9A-Fa-f]{4,6})$/;
const NAME = /^[A-Za-z0-9._]+$/;
const COMPONENT = /^([A-Za-z0-9._]+)(?:@(lc|cap|below))?(?:\((-?\d+),(-?\d+)\))?$/;

export function parseSource(text, file) {
  const result = { file, settings: new Map(), glyphs: [], composes: [], kerns: [] };
  const fail = (lineNo, message) => new Error(`${file}:${lineNo}: ${message}`);
  let block = null;

  const closeBlock = () => {
    if (!block) return;
    result.glyphs.push(finishGlyph(block, fail));
    block = null;
  };

  const lines = text.split(/\r?\n/);
  for (let index = 0; index < lines.length; index++) {
    const lineNo = index + 1;
    const line = lines[index].trimEnd();
    if (line.trim() === '') { closeBlock(); continue; }
    if (line.trimStart().startsWith(';')) continue;
    if (PIXEL_ROW.test(line) || BASELINE_ROW.test(line)) {
      if (!block) throw fail(lineNo, 'pixel row outside a glyph block');
      block.rows.push({ text: line, lineNo });
      continue;
    }
    closeBlock();
    const trimmed = line.trim();
    const [keyword, ...rest] = trimmed.split(/\s+/);
    if (keyword.startsWith('@')) {
      result.settings.set(keyword.slice(1), rest.join(' '));
    } else if (keyword === 'glyph') {
      block = parseGlyphHeader(rest, lineNo, fail);
      block.file = file;
    } else if (keyword === 'compose') {
      result.composes.push(parseCompose(trimmed.slice('compose'.length).trim(), lineNo, fail, file));
    } else if (keyword === 'kern') {
      if (rest.length !== 3 || !/^-?\d+$/.test(rest[2])) throw fail(lineNo, 'expected: kern <left> <right> <pixels>');
      result.kerns.push({ left: rest[0], right: rest[1], value: Number(rest[2]), file, lineNo });
    } else {
      throw fail(lineNo, `unknown statement "${keyword}"`);
    }
  }
  closeBlock();
  return result;
}

function parseGlyphHeader(tokens, lineNo, fail) {
  const [name, ...fields] = tokens;
  if (!name || !NAME.test(name)) throw fail(lineNo, `bad glyph name "${name ?? ''}"`);
  const block = { name, codepoints: [], advance: null, offset: null, rows: [], lineNo };
  for (const field of fields) {
    const cp = CODEPOINT.exec(field);
    if (cp) { block.codepoints.push(parseInt(cp[1], 16)); continue; }
    const kv = /^(advance|offset)=(-?\d+)$/.exec(field);
    if (kv) { block[kv[1]] = Number(kv[2]); continue; }
    throw fail(lineNo, `unknown glyph field "${field}"`);
  }
  return block;
}

function finishGlyph(block, fail) {
  const rows = [];
  let baselineIndex = -1;
  for (const row of block.rows) {
    if (BASELINE_ROW.test(row.text)) {
      if (baselineIndex !== -1) throw fail(row.lineNo, `glyph ${block.name} has two baseline markers`);
      baselineIndex = rows.length;
    } else {
      rows.push(row);
    }
  }
  if (rows.length && baselineIndex === -1) throw fail(block.lineNo, `glyph ${block.name} has no baseline marker row (----)`);
  const width = rows.length ? rows[0].text.length : 0;
  for (const row of rows) {
    if (row.text.length !== width) throw fail(row.lineNo, `glyph ${block.name}: row is ${row.text.length} wide, expected ${width}`);
  }
  if (!rows.length && block.advance === null) throw fail(block.lineNo, `glyph ${block.name} has no rows, so it needs advance=`);
  if (rows.length && block.advance !== null && block.offset === null && block.advance !== width) {
    throw fail(block.lineNo, `glyph ${block.name}: advance=${block.advance} but the grid is ${width} wide (use offset= for overhangs)`);
  }
  const offset = block.offset ?? 0;
  const pixels = [];
  rows.forEach((row, i) => {
    const y = baselineIndex - 1 - i;
    for (let c = 0; c < width; c++) if (row.text[c] === '#') pixels.push([offset + c, y]);
  });
  return {
    name: block.name,
    codepoints: block.codepoints,
    advance: block.advance ?? width,
    pixels,
    file: block.file,
    lineNo: block.lineNo,
  };
}

function parseCompose(body, lineNo, fail, file) {
  const eq = body.indexOf('=');
  if (eq < 0) throw fail(lineNo, 'expected: compose <name> <U+XXXX|-> = <component> + <component> ...');
  const head = body.slice(0, eq).trim().split(/\s+/);
  if (head.length !== 2 || !NAME.test(head[0])) throw fail(lineNo, 'expected: compose <name> <U+XXXX|-> = ...');
  let codepoints = [];
  if (head[1] !== '-') {
    const cp = CODEPOINT.exec(head[1]);
    if (!cp) throw fail(lineNo, `bad codepoint "${head[1]}"`);
    codepoints = [parseInt(cp[1], 16)];
  }
  let tail = body.slice(eq + 1).trim();
  let advance = null;
  const adv = /\s+advance=(\d+)$/.exec(tail);
  if (adv) { advance = Number(adv[1]); tail = tail.slice(0, adv.index).trim(); }
  const components = tail.split(/\s+\+\s+/).map(text => {
    const m = COMPONENT.exec(text.trim());
    if (!m) throw fail(lineNo, `bad component "${text}"`);
    return { glyph: m[1], place: m[2] ?? null, dx: Number(m[3] ?? 0), dy: Number(m[4] ?? 0) };
  });
  return { name: head[0], codepoints, components, advance, file, lineNo };
}

// Settings arrive as strings; these helpers read them with a clear error.
export function intSetting(settings, key, file) {
  const raw = settings.get(key);
  if (raw === undefined || !/^-?\d+$/.test(raw)) throw new Error(`${file}: missing or non-integer setting @${key}`);
  return Number(raw);
}
