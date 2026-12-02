// The character set every Inkstep cut must map. The build refuses to write a
// font that misses any of these, and the tests check the built cmap again.

const span = (from, to) => Array.from({ length: to - from + 1 }, (_, i) => from + i);

export const REQUIRED = [
  // Basic Latin and Latin-1 Supplement
  ...span(0x0020, 0x007e),
  ...span(0x00a0, 0x00ff),
  // Punctuation (U+2014 is included for completeness; FlowShip copy never uses it)
  0x2013, 0x2014, ...span(0x2018, 0x201f), 0x2020, 0x2021, 0x2022, 0x2026, 0x2030,
  0x2032, 0x2033, 0x2039, 0x203a, 0x20ac, 0x2122, 0x2713, 0x2717,
  // Arrows
  ...span(0x2190, 0x2199), 0x21a9, 0x21aa, 0x21b5, ...span(0x21d0, 0x21d5), 0x21e7,
  // Keyboard symbols for shortcut keycaps
  0x2318, 0x2325, 0x2303, 0x238b, 0x232b, 0x23ce,
  // Box drawing and block elements
  ...span(0x2500, 0x257f),
  ...span(0x2580, 0x259f),
  // Geometric shapes
  0x25a0, 0x25a1, 0x25cf, 0x25cb,
];

export function missingCodepoints(mapped) {
  return REQUIRED.filter(cp => !mapped.has(cp));
}
