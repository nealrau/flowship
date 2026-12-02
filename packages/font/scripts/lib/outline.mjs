// Pixel bitmap to polygon outlines.
//
// Every boundary edge between an ink pixel and an empty pixel becomes a
// directed unit edge with the ink on its right-hand side. In TrueType's y-up
// space that makes outer contours run clockwise and holes counter-clockwise,
// which is exactly what the glyf table expects. Edges are then chained into
// loops; where two ink pixels touch only at a corner, the walk turns left so
// diagonal neighbours join into one staircase contour. Runs of edges in the
// same direction collapse, so only corner points remain and squares never
// overlap.

const STEP = { E: [1, 0], S: [0, -1], W: [-1, 0], N: [0, 1] };
const LEFT_OF = { E: 'N', N: 'W', W: 'S', S: 'E' };

const vkey = (x, y) => `${x},${y}`;

export function traceContours(pixels) {
  const ink = new Set(pixels.map(([x, y]) => vkey(x, y)));
  const has = (x, y) => ink.has(vkey(x, y));
  // Top-to-bottom, left-to-right so the output is deterministic.
  const ordered = [...pixels].sort((a, b) => b[1] - a[1] || a[0] - b[0]);

  const outgoing = new Map(); // vertex -> edges starting there
  const edges = [];
  const add = (x, y, dir) => {
    const edge = { x, y, dir, used: false };
    edges.push(edge);
    const k = vkey(x, y);
    if (!outgoing.has(k)) outgoing.set(k, []);
    outgoing.get(k).push(edge);
  };
  for (const [x, y] of ordered) {
    if (!has(x, y + 1)) add(x, y + 1, 'E'); // top edge, left to right
    if (!has(x + 1, y)) add(x + 1, y + 1, 'S'); // right edge, downwards
    if (!has(x, y - 1)) add(x + 1, y, 'W'); // bottom edge, right to left
    if (!has(x - 1, y)) add(x, y, 'N'); // left edge, upwards
  }

  const contours = [];
  for (const first of edges) {
    if (first.used) continue;
    const walk = [];
    let edge = first;
    do {
      edge.used = true;
      walk.push(edge);
      const [dx, dy] = STEP[edge.dir];
      const next = outgoing.get(vkey(edge.x + dx, edge.y + dy)) ?? [];
      // One way out at an ordinary vertex; at a corner-touch vertex the left
      // turn pairs each incoming edge with exactly one outgoing edge.
      const chosen = next.length === 1 ? next[0] : next.find(e => e.dir === LEFT_OF[edge.dir]);
      if (!chosen || (chosen.used && chosen !== first)) throw new Error('outline trace: inconsistent contour');
      edge = chosen;
    } while (edge !== first);
    // Keep only the vertices where the direction changes.
    const points = [];
    for (let i = 0; i < walk.length; i++) {
      const prev = walk[(i + walk.length - 1) % walk.length];
      if (prev.dir !== walk[i].dir) points.push([walk[i].x, walk[i].y]);
    }
    contours.push(points);
  }
  return contours;
}

// Signed area (shoelace) in y-up space: negative means clockwise.
export function signedArea(contour) {
  let sum = 0;
  for (let i = 0; i < contour.length; i++) {
    const [x0, y0] = contour[i];
    const [x1, y1] = contour[(i + 1) % contour.length];
    sum += x0 * y1 - x1 * y0;
  }
  return sum / 2;
}

// Nonzero winding number of the point (px, py) against rectilinear contours.
export function windingAt(contours, px, py) {
  let winding = 0;
  for (const contour of contours) {
    for (let i = 0; i < contour.length; i++) {
      const [x0, y0] = contour[i];
      const [x1, y1] = contour[(i + 1) % contour.length];
      if (x0 !== x1 || x0 <= px) continue; // only vertical edges right of the point
      if (py > Math.min(y0, y1) && py < Math.max(y0, y1)) winding += y1 > y0 ? 1 : -1;
    }
  }
  return winding;
}

// Rasterise contours back to pixels by sampling pixel centres (used by tests).
export function rasterise(contours) {
  const xs = contours.flat().map(p => p[0]);
  const ys = contours.flat().map(p => p[1]);
  if (!xs.length) return { pixels: [], windings: new Set() };
  const pixels = [];
  const windings = new Set();
  for (let y = Math.min(...ys); y < Math.max(...ys); y++) {
    for (let x = Math.min(...xs); x < Math.max(...xs); x++) {
      const w = windingAt(contours, x + 0.5, y + 0.5);
      windings.add(w);
      if (w !== 0) pixels.push([x, y]);
    }
  }
  return { pixels, windings };
}
