# @flowship/font: Inkstep

Inkstep is FlowShip's own pixel typeface, in two cuts:

| Family | Use | Grid | Metrics (pixels) | Pixel-exact sizes |
|---|---|---|---|---|
| `"Inkstep Display"` | headlines, display copy | 20 px em, proportional | ascent 16, descent 4, cap height 13, x-height 9, ascenders 14, descenders 4 | 20, 40, 60, 80 px |
| `"Inkstep Mono"` | text, labels, terminal | 8 by 16 cell, every advance 8 | ascent 13, descent 3, cap height 10, x-height 7, ascenders 11, descenders 3 | 16, 32, 48 px |

Display is a pixel book serif: 2 pixel vertical stems, 1 pixel horizontals and serifs, stepped brackets on the capitals, gradual curve steps with a slight diagonal stress (bowls a touch heavier at 8 and 2 o'clock), 2 by 2 ball terminals on a, c, f, r and y, double-storey a and g, lining figures at cap height, and curly quotes drawn as small pixel commas. It has a kern table.

Mono uses 1 pixel strokes with humanist touches from Display: slab serifs on i, j, l, r and 1, open apertures on a, c, e and s, terminal drops on a, f and r, a dotted zero, distinct l, 1, I and |, and a single-storey g. Box drawing and block elements fill the whole cell so they join across columns and rows at line height 1.

Licensed under the SIL Open Font License 1.1 (see `OFL.txt` and `FONTLOG.txt`).

## Using the fonts

```css
@import "@flowship/font/inkstep.css";

h1 { font-family: "Inkstep Display", serif; font-size: 40px; line-height: 1; }
code, .terminal { font-family: "Inkstep Mono", monospace; font-size: 16px; line-height: 1; }
```

Pixels stay sharp only when one font pixel is a whole number of device pixels: Display at 20, 40, 60 or 80 px, Mono at 16, 32 or 48 px. Keep `line-height` at 1 (or a whole multiple of the font pixel) so rows stay on the grid. The fonts carry no hinting; at other sizes they still render, just with soft edges.

## Commands

Run from this directory (or with `pnpm --filter @flowship/font <script>` from the repo root). There are no dependencies to install.

| Command | What it does |
|---|---|
| `npm run build` | Parses `src/`, writes `dist/InkstepDisplay-Regular.{ttf,woff2}`, `dist/InkstepMono-Regular.{ttf,woff2}` and `dist/inkstep.css`. Takes well under a second. |
| `npm run preview` | Renders specimens straight from the source bitmaps into `preview/*.png` at 4x (plus `@1x` copies). No font file is involved. After a build it also writes `preview/webfont-check.html`: open it in any browser to see whether the WOFF2 files load and whether measured widths, kerning included, match the source. |
| `npm test` | Runs `node --test`: coverage, metrics, outline round trip, checksums, WOFF2, determinism, kerning, and (on macOS with `swiftc`) a pixel-exact CoreText comparison. |

Ad hoc previews while drawing:

```sh
node scripts/preview.mjs --cut display --scale 8 --out /tmp/proof.png "Hamburgefonstiv" "HAMBURG"
```

CoreText proofs of the built files (macOS, Command Line Tools are enough):

```sh
swiftc -O scripts/render-coretext.swift -o .cache/render-coretext
.cache/render-coretext dist/InkstepDisplay-Regular.ttf 20,40 /tmp/display.png "Hold fn to talk"
.cache/render-coretext dist/InkstepMono-Regular.ttf 16 --ascii "0O 1lI|"
```

The renderer loads the font from its bytes through `CTFontManagerCreateFontDescriptorFromData`, turns antialiasing and font smoothing off, and draws at whole pixel positions. `--ascii` prints the first line as `#` and `.` rows, which the test compares with the source bitmaps for every mapped character.

## Files

```
src/display.glyphs   Display glyphs, drawn
src/display.accents  Display marks, their placement heights, cut-only compositions (fractions, Aring)
src/display.kern     Display kerning pairs
src/mono.glyphs      Mono glyphs, drawn
src/mono.accents     Mono marks and placement heights
src/compose.txt      Composition rules shared by both cuts (accented letters, spacing accents)
scripts/build.mjs            build entry point
scripts/preview.mjs          PNG specimens from the source bitmaps
scripts/render-coretext.swift  CoreText renderer for the built TTF
scripts/lib/source.mjs       source parser
scripts/lib/font.mjs         assembles a cut: composition, generated glyphs, kerning, validation
scripts/lib/boxdraw.mjs      box drawing and block elements from line specs
scripts/lib/outline.mjs      pixel boundary tracing into contours
scripts/lib/ttf.mjs          TrueType writer
scripts/lib/woff2.mjs        WOFF2 writer (null transform, Brotli)
scripts/lib/coverage.mjs     the character set every cut must map
test/                        node --test suite and an independent sfnt reader
```

## Source format

All sources are plain text. Lines starting with `;` are comments. A blank line ends a glyph block.

### Settings

`@key value` lines set cut-wide values. In a `.glyphs` file: `@family`, `@style`, `@version`, `@description`, `@em`, `@units-per-em` (a multiple of `@em`, so a pixel is a whole number of units: 50 for Display, 64 for Mono), `@ascent`, `@descent` (they must add up to `@em`), `@cap-height`, `@x-height`, `@render-sizes`, `@monospace <advance>` (every glyph must use it), `@box-width` and `@box-center <x> <y>` for the generated box drawing. In a `.accents` file: `@accent-lc`, `@accent-cap` and `@accent-below`, the rows a mark's baseline is moved to.

### Glyph blocks

```
glyph a U+0061 advance=12
....####....
..##....##..
..##....##..
........##..
....######..
..##....##..
.###....##..
.##....###..
..#####.###.
------------
```

- Header: `glyph <name> [U+XXXX ...] [advance=N] [offset=X]`. Names follow the Adobe Glyph List style (`a`, `period`, `Aring`). A glyph may carry several codepoints (`space` maps U+0020 and U+00A0). A glyph without codepoints is a part for compositions.
- Rows: `#` is ink and `.` is paper. Every row in a block has the same width, and by convention the grid is exactly the advance, so the columns you see are the spacing you get. The build rejects a mismatch unless `offset=` is given; `offset=-1` shifts the grid one pixel left for an overhang.
- Baseline: the row of `-` marks the baseline. The row just above it sits on the baseline (y = 0); rows above go up, rows below it are descenders. Every block with rows needs exactly one marker, and rows only need to cover the ink plus whatever positions it (a quote mark still lists the empty rows down to its baseline).
- A glyph with no rows needs `advance=` (`glyph space U+0020 U+00A0 advance=5`).
- Ink must stay inside the line box: rows from `-descent` to `ascent - 1`.

### Marks and compositions

Marks live in the `.accents` files and are drawn once, with their own baseline marker. Compositions build accented letters from a base and marks:

```
compose aacute U+00E1 = a + acutecomb@lc
compose Ccedilla U+00C7 = C + cedillacomb@below
compose Aring U+00C5 = A + ringcomb@cap(0,-1)
compose onehalf U+00BD = onesuperior + fracbar(4,0) + twosuperior(8,-6) advance=16
```

- `@lc`, `@cap` and `@below` move the mark's baseline to `@accent-lc`, `@accent-cap` or `@accent-below` and centre the mark on the base's ink (a half-pixel remainder goes right). A base with no ink centres marks in its advance, which is how the spacing accents are made.
- `(dx,dy)` nudges a component by whole pixels; without a placement it positions the component from the origin.
- The first component is the base: the result takes its advance unless `advance=N` is given, and inherits its kerning.
- Rules in `compose.txt` apply to both cuts. A rule with the same name in a cut's `.accents` file replaces the shared one for that cut.
- Composed glyphs are merged into one bitmap before tracing, so marks never overlap their base in the outline.

### Kerning

```
kern A V -4
kern r period -2
```

Values are in font pixels. A pair also applies to every composed glyph built on either side (Á V, T ò) unless the shifted glyphs would touch, in which case that inherited pair is skipped. A listed pair that makes its own glyphs touch stops the build.

### Box drawing

U+2500 to U+259F are not drawn by hand. `scripts/lib/boxdraw.mjs` holds a table of arms (light, heavy, double) for every box drawing character, plus dashes, arcs, diagonals and block elements, and generates each cut's set from `@box-width` and `@box-center`. Change a line position there once and every junction follows.

## How the build works

1. Parse the sources, resolve compositions and generated glyphs, and validate advances, coverage and the line box.
2. Trace each bitmap: every edge between ink and paper becomes a unit edge with ink on its right, edges chain into loops (turning left where two pixels touch only at a corner), and runs in one direction collapse to their end points. Outer contours come out clockwise and holes counter-clockwise, as TrueType expects, with no overlapping squares.
3. Write the TrueType tables (OS/2, cmap formats 4 and 12, glyf, head, hhea, hmtx, kern format 0 for Display, loca, maxp, name, post format 3) with typo, win and hhea metrics in agreement and `USE_TYPO_METRICS` set, 4-byte aligned tables, correct checksums and `checkSumAdjustment`, and a fixed timestamp so builds are byte-for-byte reproducible.
4. Write WOFF2 with the null transform for every table (transform version 3 for glyf and loca), compressed with Brotli from `node:zlib`.

## Editing workflow

1. Edit a grid in `src/` and run `node scripts/preview.mjs --cut display --scale 8 "your test word"` to look at it.
2. `npm run build`, then `npm test`. The outline round trip and the CoreText comparison catch anything that does not come out of the font exactly as drawn.
3. Note the change in `FONTLOG.txt` and bump `@version` in both `.glyphs` files for a release.
