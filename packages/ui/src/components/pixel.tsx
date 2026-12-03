/*
 * Pixel primitives shared by the restyled components: the mode marks, the
 * frame layer that carries .px-frame and .px-shadow, a stepped spinner, SVG
 * masks for dotted rules and dithers, and a few inline glyphs.
 *
 * Icons come from the shared set (PixelIcon, packages/ui/src/icons). The
 * glyphs here cover only what the set does not have or what must be smaller
 * than its 16 px grid: the 4 px palette caret, wrap, clear (ban), a bare "!",
 * and the unread dot. One grid pixel is one CSS pixel and every glyph renders
 * in currentColor.
 */
import type { CSSProperties, SVGProps } from 'react';
import { PixelIcon } from '../icons/PixelIcon';
import { cn } from './cn';
import { useMotionAllowed, useStepClock } from './hooks';

export type GlyphGrid = readonly string[];

/** '#' or '1' paints currentColor, '2' paints the second tone, '.' is empty. */
export const GLYPHS = {
  /** The active-row marker in lists and the palette. 4 x 7. */
  caret: ['#...', '##..', '###.', '####', '###.', '##..', '#...'],
  /** Wrap long lines. */
  wrap: ['###########.', '..........#.', '..........#.', '...#......#.', '..##......#.', '.##########.', '..##........', '...#........'],
  /** Clear output. */
  ban: ['...#####...', '.##.....##.', '.#......##.', '#......#..#', '#.....#...#', '#....#....#', '#...#.....#', '#..#......#', '.##......#.', '.##.....##.', '...#####...'],
  /** A bare exclamation mark, for markers that already draw their own frame. */
  bang: ['##', '##', '##', '##', '##', '##', '..', '##', '##'],
  /** Unread. */
  dot: ['.####.', '######', '######', '######', '######', '.####.'],
} as const satisfies Record<string, GlyphGrid>;

export type GlyphName = keyof typeof GLYPHS;

export interface PixelGlyphProps extends Omit<SVGProps<SVGSVGElement>, 'children' | 'name'> {
  /** A named glyph from GLYPHS. */
  name?: GlyphName;
  /** Or any grid of equal-length rows. */
  grid?: GlyphGrid;
  /** CSS pixels per grid pixel. Keep it a whole number. */
  scale?: number;
  /** Accessible name. Without it the glyph is decorative and hidden from assistive tech. */
  label?: string;
}

/** Draws a grid as merged horizontal runs of rects, so even large glyphs stay cheap. */
export function PixelGlyph({ name, grid, scale = 1, label, className, ...props }: PixelGlyphProps) {
  const rows: GlyphGrid = grid ?? (name ? GLYPHS[name] : []);
  const height = rows.length;
  const width = rows.reduce((w, row) => Math.max(w, row.length), 0);
  const rects: { x: number; y: number; w: number; tone: string }[] = [];
  rows.forEach((row, y) => {
    let x = 0;
    while (x < row.length) {
      const c = row[x];
      if (c === '.' || c === ' ' || c === undefined) {
        x++;
        continue;
      }
      let end = x + 1;
      while (end < row.length && row[end] === c) end++;
      rects.push({ x, y, w: end - x, tone: c });
      x = end;
    }
  });
  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      width={width * scale}
      height={height * scale}
      shapeRendering="crispEdges"
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      focusable="false"
      className={cn('block shrink-0', className)}
      {...props}
    >
      {rects.map((r) => (
        <rect key={`${r.x}-${r.y}`} x={r.x} y={r.y} width={r.w} height={1} fill={r.tone === '2' ? 'var(--pixel-icon-2, currentColor)' : 'currentColor'} />
      ))}
    </svg>
  );
}

/* ------------------------------------------------------------------ modes */

export type FlowMode = 'scribe' | 'agent' | 'code';

export const MODE_LABEL: Record<FlowMode, string> = { scribe: 'Scribe', agent: 'Agent', code: 'Code' };

const MODE_PIGMENT: Record<FlowMode, string> = { scribe: 'text-sepia', agent: 'text-moss', code: 'text-slate' };

export interface ModeMarkProps {
  mode: FlowMode;
  /** CSS pixels; a multiple of 16. */
  size?: 16 | 32;
  /** Accessible name. Without it the mark is decorative. */
  label?: string;
  className?: string;
}

/**
 * A mode's mark from the shared icon set (Scribe quill, Agent cursor with eyes, Code computer)
 * in its pigment. Shape first, color second.
 */
export function ModeMark({ mode, size = 16, label, className }: ModeMarkProps) {
  return <PixelIcon name={mode} size={size} title={label} className={cn('block shrink-0', MODE_PIGMENT[mode], className)} />;
}

/* ------------------------------------------------------------------ frame */

export interface FrameLayerProps {
  /** Two-step corners (.px-frame-lg) for windows, dialogs and panels. */
  lg?: boolean;
  /** A hard 2 px ink shadow (.px-shadow) on a wrapper, so the corners stay stepped. */
  shadow?: boolean;
  /** Classes for the frame itself, usually `[--frame-fill:...]` and `[--frame-color:...]`. */
  className?: string;
  /** Classes for the shadow wrapper. */
  shadowClassName?: string;
}

/**
 * The stepped frame, drawn as a layer behind the host's content instead of on
 * the host. The host keeps no clip-path, so its focus outline, popovers and
 * overflow stay visible. The host needs `relative isolate`.
 */
export function FrameLayer({ lg, shadow, className, shadowClassName }: FrameLayerProps) {
  const frame = lg ? 'px-frame-lg' : 'px-frame';
  if (!shadow) return <span aria-hidden className={cn(frame, 'pointer-events-none absolute inset-0 -z-10', className)} />;
  return (
    <span aria-hidden className={cn('px-shadow pointer-events-none absolute inset-0 -z-10', shadowClassName)}>
      <span className={cn(frame, 'block size-full', className)} />
    </span>
  );
}

/* ---------------------------------------------------------------- spinner */

// Eight 3 x 3 cells around a ring, clockwise from the top left.
const RING = [
  [0, 0],
  [1, 0],
  [2, 0],
  [2, 1],
  [2, 2],
  [1, 2],
  [0, 2],
  [0, 1],
] as const;

export interface PixelSpinnerProps {
  /** Spoken while busy. Omit when the surrounding text already says it. */
  label?: string;
  className?: string;
  /** Frames per second. */
  fps?: number;
}

/**
 * A stepped spinner that tells its cells apart by shape, not by tint, so it
 * works in currentColor on any surface: the lead cell is solid, the trail is a
 * plus, the rest are single pixels. Static under reduced motion or with the
 * motion switch off.
 */
export function PixelSpinner({ label, className, fps = 8 }: PixelSpinnerProps) {
  const allowed = useMotionAllowed();
  const frame = useStepClock(fps, allowed);
  const lead = frame % 8;
  const trail = (lead + 7) % 8;
  return (
    <svg
      viewBox="0 0 11 11"
      width={11}
      height={11}
      shapeRendering="crispEdges"
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      focusable="false"
      className={cn('block shrink-0', className)}
    >
      {RING.map(([cx, cy], i) => {
        const x = cx * 4;
        const y = cy * 4;
        if (i === lead) return <rect key={i} x={x} y={y} width={3} height={3} fill="currentColor" />;
        if (i === trail && allowed)
          return (
            <g key={i} fill="currentColor">
              <rect x={x + 1} y={y} width={1} height={3} />
              <rect x={x} y={y + 1} width={3} height={1} />
            </g>
          );
        return <rect key={i} x={x + 1} y={y + 1} width={1} height={1} fill="currentColor" />;
      })}
    </svg>
  );
}

/* ------------------------------------------------------------------ masks */

function svgUrl(width: number, height: number, body: string): string {
  const svg = `<svg xmlns='http://www.w3.org/2000/svg' width='${width}' height='${height}' shape-rendering='crispEdges'>${body}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

/** One pixel in four: a light ordered dither. */
export const DITHER_25 = svgUrl(2, 2, "<rect width='1' height='1'/>");
/** A checkerboard: one pixel in two. */
export const DITHER_50 = svgUrl(2, 2, "<rect width='1' height='1'/><rect x='1' y='1' width='1' height='1'/>");
/** Three pixels in four: the checkerboard plus the top-right pixel, so stepping 25, 50, 75 only ever adds pixels. */
export const DITHER_75 = svgUrl(2, 2, "<rect width='1' height='1'/><rect x='1' y='1' width='1' height='1'/><rect x='1' width='1' height='1'/>");
/** Horizontal 1 px lines every 2 px, for focused window title bars. */
export const STRIPES = svgUrl(1, 2, "<rect width='1' height='1'/>");

/** Mask style for an element whose background is a token color: shows the color only where the pattern is. */
export function maskStyle(image: string, size: string, repeat: 'repeat' | 'repeat-x' | 'repeat-y' = 'repeat'): CSSProperties {
  return { maskImage: image, WebkitMaskImage: image, maskSize: size, WebkitMaskSize: size, maskRepeat: repeat, WebkitMaskRepeat: repeat };
}

/** A dotted horizontal rule mask: `on` pixels of ink, `off` pixels of paper, `height` tall. */
export function dottedRule(on = 1, off = 1, height = 1): CSSProperties {
  return maskStyle(svgUrl(on + off, height, `<rect width='${on}' height='${height}'/>`), `${on + off}px ${height}px`, 'repeat-x');
}

/** A dotted vertical rule mask. */
export function dottedColumn(on = 1, off = 1, width = 1): CSSProperties {
  return maskStyle(svgUrl(width, on + off, `<rect width='${width}' height='${on}'/>`), `${width}px ${on + off}px`, 'repeat-y');
}
