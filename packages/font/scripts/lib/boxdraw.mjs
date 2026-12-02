// Box drawing (U+2500 to U+257F) and block elements (U+2580 to U+259F),
// generated from line specs so every cut gets a consistent, seamless set.
//
// A cell is the full line box: `width` columns by `ascent + descent` rows.
// Lines are positioned from one light-line coordinate per axis:
//   light: 1 px at (cx, cy)
//   heavy: 2 px, (cx, cx+1) and (cy, cy+1)
//   double: two 1 px lines at cx-1 and cx+1 (and cy-1, cy+1)
//
// Arms are written up, right, down, left with weights L (light), H (heavy),
// D (double) or . (none). Example: "D.DL" is up double, down double, left light.

// codepoint -> arms (up right down left)
const ARMS = {
  0x2500: '.L.L', 0x2501: '.H.H', 0x2502: 'L.L.', 0x2503: 'H.H.',
  0x250C: '.LL.', 0x250D: '.HL.', 0x250E: '.LH.', 0x250F: '.HH.',
  0x2510: '..LL', 0x2511: '..LH', 0x2512: '..HL', 0x2513: '..HH',
  0x2514: 'LL..', 0x2515: 'LH..', 0x2516: 'HL..', 0x2517: 'HH..',
  0x2518: 'L..L', 0x2519: 'L..H', 0x251A: 'H..L', 0x251B: 'H..H',
  0x251C: 'LLL.', 0x251D: 'LHL.', 0x251E: 'HLL.', 0x251F: 'LLH.',
  0x2520: 'HLH.', 0x2521: 'HHL.', 0x2522: 'LHH.', 0x2523: 'HHH.',
  0x2524: 'L.LL', 0x2525: 'L.LH', 0x2526: 'H.LL', 0x2527: 'L.HL',
  0x2528: 'H.HL', 0x2529: 'H.LH', 0x252A: 'L.HH', 0x252B: 'H.HH',
  0x252C: '.LLL', 0x252D: '.LLH', 0x252E: '.HLL', 0x252F: '.HLH',
  0x2530: '.LHL', 0x2531: '.LHH', 0x2532: '.HHL', 0x2533: '.HHH',
  0x2534: 'LL.L', 0x2535: 'LL.H', 0x2536: 'LH.L', 0x2537: 'LH.H',
  0x2538: 'HL.L', 0x2539: 'HL.H', 0x253A: 'HH.L', 0x253B: 'HH.H',
  0x253C: 'LLLL', 0x253D: 'LLLH', 0x253E: 'LHLL', 0x253F: 'LHLH',
  0x2540: 'HLLL', 0x2541: 'LLHL', 0x2542: 'HLHL', 0x2543: 'HLLH',
  0x2544: 'HHLL', 0x2545: 'LLHH', 0x2546: 'LHHL', 0x2547: 'HHLH',
  0x2548: 'LHHH', 0x2549: 'HLHH', 0x254A: 'HHHL', 0x254B: 'HHHH',
  0x2550: '.D.D', 0x2551: 'D.D.',
  0x2552: '.DL.', 0x2553: '.LD.', 0x2554: '.DD.',
  0x2555: '..LD', 0x2556: '..DL', 0x2557: '..DD',
  0x2558: 'LD..', 0x2559: 'DL..', 0x255A: 'DD..',
  0x255B: 'L..D', 0x255C: 'D..L', 0x255D: 'D..D',
  0x255E: 'LDL.', 0x255F: 'DLD.', 0x2560: 'DDD.',
  0x2561: 'L.LD', 0x2562: 'D.DL', 0x2563: 'D.DD',
  0x2564: '.DLD', 0x2565: '.LDL', 0x2566: '.DDD',
  0x2567: 'LD.D', 0x2568: 'DL.L', 0x2569: 'DD.D',
  0x256A: 'LDLD', 0x256B: 'DLDL', 0x256C: 'DDDD',
  0x2574: '...L', 0x2575: 'L...', 0x2576: '.L..', 0x2577: '..L.',
  0x2578: '...H', 0x2579: 'H...', 0x257A: '.H..', 0x257B: '..H.',
  0x257C: '.H.L', 0x257D: 'L.H.', 0x257E: '.L.H', 0x257F: 'H.L.',
};

// codepoint -> [axis, weight, dash count]
const DASHES = {
  0x2504: ['h', 'L', 3], 0x2505: ['h', 'H', 3], 0x2506: ['v', 'L', 3], 0x2507: ['v', 'H', 3],
  0x2508: ['h', 'L', 4], 0x2509: ['h', 'H', 4], 0x250A: ['v', 'L', 4], 0x250B: ['v', 'H', 4],
  0x254C: ['h', 'L', 2], 0x254D: ['h', 'H', 2], 0x254E: ['v', 'L', 2], 0x254F: ['v', 'H', 2],
};

// Rounded corners: codepoint -> [horizontal direction, vertical direction]
const ARCS = { 0x256D: [1, -1], 0x256E: [-1, -1], 0x256F: [-1, 1], 0x2570: [1, 1] };

// Light arc from the vertical line into the horizontal line, as (dx, dy)
// offsets for the down-and-right corner. Steps run 1, 1, 2 so the curve is
// gradual, matching the stepping used in the letters.
const ARC_STEPS = [[0, -3], [0, -2], [1, -1], [2, 0], [3, 0]];

// Block elements: codepoint -> spec
//   ['lower', k]  lower k eighths      ['left', k]   left k eighths
//   ['upper', k]  upper k eighths      ['right', k]  right k eighths
//   ['quad', 'TL TR BL BR' flags]      ['shade', 1|2|3]
const BLOCKS = {
  0x2580: ['upper', 4], 0x2581: ['lower', 1], 0x2582: ['lower', 2], 0x2583: ['lower', 3],
  0x2584: ['lower', 4], 0x2585: ['lower', 5], 0x2586: ['lower', 6], 0x2587: ['lower', 7],
  0x2588: ['lower', 8], 0x2589: ['left', 7], 0x258A: ['left', 6], 0x258B: ['left', 5],
  0x258C: ['left', 4], 0x258D: ['left', 3], 0x258E: ['left', 2], 0x258F: ['left', 1],
  0x2590: ['right', 4], 0x2591: ['shade', 1], 0x2592: ['shade', 2], 0x2593: ['shade', 3],
  0x2594: ['upper', 1], 0x2595: ['right', 1],
  0x2596: ['quad', '0010'], 0x2597: ['quad', '0001'], 0x2598: ['quad', '1000'],
  0x2599: ['quad', '1011'], 0x259A: ['quad', '1001'], 0x259B: ['quad', '1110'],
  0x259C: ['quad', '1101'], 0x259D: ['quad', '0100'], 0x259E: ['quad', '0110'],
  0x259F: ['quad', '0111'],
};

export const BOX_CODEPOINTS = (() => {
  const list = [];
  for (let cp = 0x2500; cp <= 0x259F; cp++) list.push(cp);
  return list;
})();

class Canvas {
  constructor() { this.set = new Map(); }
  fill(x0, x1, y0, y1) {
    for (let x = Math.min(x0, x1); x <= Math.max(x0, x1); x++)
      for (let y = Math.min(y0, y1); y <= Math.max(y0, y1); y++) this.set.set(`${x},${y}`, [x, y]);
  }
  clear(x0, x1, y0, y1) {
    for (let x = Math.min(x0, x1); x <= Math.max(x0, x1); x++)
      for (let y = Math.min(y0, y1); y <= Math.max(y0, y1); y++) this.set.delete(`${x},${y}`);
  }
  dot(x, y) { this.set.set(`${x},${y}`, [x, y]); }
  pixels() { return [...this.set.values()].sort((a, b) => b[1] - a[1] || a[0] - b[0]); }
}

// cell = { width, top, bottom, cx, cy }; top and bottom are inclusive row y values.
export function generateBoxGlyphs(cell) {
  const glyphs = [];
  for (const cp of BOX_CODEPOINTS) {
    const canvas = new Canvas();
    if (ARMS[cp]) drawArms(canvas, cell, ARMS[cp]);
    else if (DASHES[cp]) drawDashes(canvas, cell, ...DASHES[cp]);
    else if (ARCS[cp]) drawArc(canvas, cell, ...ARCS[cp]);
    else if (cp >= 0x2571 && cp <= 0x2573) drawDiagonals(canvas, cell, cp);
    else if (BLOCKS[cp]) drawBlock(canvas, cell, BLOCKS[cp]);
    else throw new Error(`no box spec for U+${cp.toString(16)}`);
    glyphs.push({
      name: `uni${cp.toString(16).toUpperCase().padStart(4, '0')}`,
      codepoints: [cp],
      advance: cell.width,
      pixels: canvas.pixels(),
      generated: true,
    });
  }
  return glyphs;
}

function colSpan(cell, w) {
  return w === 'L' ? [cell.cx, cell.cx] : w === 'H' ? [cell.cx, cell.cx + 1] : [cell.cx - 1, cell.cx + 1];
}
function rowSpan(cell, w) {
  return w === 'L' ? [cell.cy, cell.cy] : w === 'H' ? [cell.cy, cell.cy + 1] : [cell.cy - 1, cell.cy + 1];
}

function drawArms(canvas, cell, spec) {
  const [u, r, d, l] = [...spec].map(ch => (ch === '.' ? null : ch));
  const { width, top, bottom, cx, cy } = cell;
  const single = w => w === 'L' || w === 'H';

  // The centre box is where arms meet: the union of the vertical arms'
  // columns and the horizontal arms' rows.
  let c0 = Infinity, c1 = -Infinity, r0 = Infinity, r1 = -Infinity;
  for (const w of [u, d]) if (w) { const [a, b] = colSpan(cell, w); c0 = Math.min(c0, a); c1 = Math.max(c1, b); }
  for (const w of [l, r]) if (w) { const [a, b] = rowSpan(cell, w); r0 = Math.min(r0, a); r1 = Math.max(r1, b); }
  if (c0 === Infinity) { c0 = cx; c1 = cx; }
  if (r0 === Infinity) { r0 = cy; r1 = cy; }
  const vThroughDouble = u === 'D' && d === 'D';
  const hThroughDouble = l === 'D' && r === 'D';

  // 1. Double arms as 3 px bands reaching across the centre box.
  if (u === 'D') canvas.fill(cx - 1, cx + 1, r0, top);
  if (d === 'D') canvas.fill(cx - 1, cx + 1, bottom, r1);
  if (l === 'D') canvas.fill(0, c1, cy - 1, cy + 1);
  if (r === 'D') canvas.fill(c0, width - 1, cy - 1, cy + 1);
  // 2. Cut the channel between each pair of double lines, up to the centre lines.
  if (u === 'D') canvas.clear(cx, cx, cy, top);
  if (d === 'D') canvas.clear(cx, cx, bottom, cy);
  if (l === 'D') canvas.clear(0, cx, cy, cy);
  if (r === 'D') canvas.clear(cx, width - 1, cy, cy);
  // 3. Single (light or heavy) arms. A single arm that meets a through-going
  // double line without an opposite partner stops at the near double line;
  // otherwise it crosses the whole centre box.
  if (single(u)) {
    const [a, b] = colSpan(cell, u);
    canvas.fill(a, b, hThroughDouble && !single(d) ? r1 : r0, top);
  }
  if (single(d)) {
    const [a, b] = colSpan(cell, d);
    canvas.fill(a, b, bottom, hThroughDouble && !single(u) ? r0 : r1);
  }
  if (single(l)) {
    const [a, b] = rowSpan(cell, l);
    canvas.fill(0, vThroughDouble && !single(r) ? c0 : c1, a, b);
  }
  if (single(r)) {
    const [a, b] = rowSpan(cell, r);
    canvas.fill(vThroughDouble && !single(l) ? c1 : c0, width - 1, a, b);
  }
}

// Dashes: the line is split into `count` equal segments; each segment keeps a
// gap split around the dash so the pattern stays even across adjacent cells.
function dashMask(length, count, gapRatio) {
  const mask = new Array(length).fill(false);
  for (let i = 0; i < count; i++) {
    const start = Math.floor((i * length) / count);
    const end = Math.floor(((i + 1) * length) / count);
    const seg = end - start;
    const gap = Math.max(1, Math.round(seg * gapRatio));
    const before = Math.floor(gap / 2);
    for (let p = start + before; p < end - (gap - before); p++) mask[p] = true;
  }
  return mask;
}

function drawDashes(canvas, cell, axis, weight, count) {
  const { width, top, bottom } = cell;
  if (axis === 'h') {
    const mask = dashMask(width, count, 0.3);
    const [a, b] = rowSpan(cell, weight);
    mask.forEach((on, x) => { if (on) canvas.fill(x, x, a, b); });
  } else {
    const height = top - bottom + 1;
    const mask = dashMask(height, count, 0.3);
    const [a, b] = colSpan(cell, weight);
    // index 0 is the top row
    mask.forEach((on, i) => { if (on) canvas.fill(a, b, top - i, top - i); });
  }
}

function drawArc(canvas, cell, hx, vy) {
  const { width, top, bottom, cx, cy } = cell;
  for (const [dx, dy] of ARC_STEPS) canvas.dot(cx + dx * hx, cy + dy * -vy);
  const reach = ARC_STEPS[ARC_STEPS.length - 1][0];
  const drop = -ARC_STEPS[0][1];
  // horizontal arm from the arc to the cell edge
  if (hx > 0) canvas.fill(cx + reach, width - 1, cy, cy);
  else canvas.fill(0, cx - reach, cy, cy);
  // vertical arm from the arc to the cell edge (vy = -1 goes down)
  if (vy < 0) canvas.fill(cx, cx, bottom, cy - drop);
  else canvas.fill(cx, cx, cy + drop, top);
}

function drawDiagonals(canvas, cell, cp) {
  const { width, top, bottom } = cell;
  const height = top - bottom + 1;
  const rising = (x, flip) => {
    const col = flip ? width - 1 - x : x;
    const y0 = bottom + Math.floor((x * height) / width);
    const y1 = bottom + Math.ceil(((x + 1) * height) / width) - 1;
    canvas.fill(col, col, y0, y1);
  };
  for (let x = 0; x < width; x++) {
    if (cp === 0x2571 || cp === 0x2573) rising(x, false);
    if (cp === 0x2572 || cp === 0x2573) rising(x, true);
  }
}

function drawBlock(canvas, cell, spec) {
  const { width, top, bottom } = cell;
  const height = top - bottom + 1;
  const eighthsY = k => Math.round((k * height) / 8);
  const eighthsX = k => Math.round((k * width) / 8);
  const [kind, arg] = spec;
  if (kind === 'lower') canvas.fill(0, width - 1, bottom, bottom + eighthsY(arg) - 1);
  else if (kind === 'upper') canvas.fill(0, width - 1, top - eighthsY(arg) + 1, top);
  else if (kind === 'left') canvas.fill(0, eighthsX(arg) - 1, bottom, top);
  else if (kind === 'right') canvas.fill(width - eighthsX(arg), width - 1, bottom, top);
  else if (kind === 'quad') {
    const midX = Math.floor(width / 2);
    const midY = bottom + Math.floor(height / 2); // first row of the upper half
    const [tl, tr, bl, br] = [...arg].map(c => c === '1');
    if (tl) canvas.fill(0, midX - 1, midY, top);
    if (tr) canvas.fill(midX, width - 1, midY, top);
    if (bl) canvas.fill(0, midX - 1, bottom, midY - 1);
    if (br) canvas.fill(midX, width - 1, bottom, midY - 1);
  } else if (kind === 'shade') {
    // Patterns tile with period 2 across and 4 down, which divides every cell.
    for (let x = 0; x < width; x++) {
      for (let y = bottom; y <= top; y++) {
        const row = top - y;
        const light = (row % 4 === 0 && x % 2 === 0) || (row % 4 === 2 && x % 2 === 1);
        const medium = (x + row) % 2 === 0;
        const on = arg === 1 ? light : arg === 2 ? medium : !light;
        if (on) canvas.dot(x, y);
      }
    }
  }
}
