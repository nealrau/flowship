/*
 * Deco: one of the art package's ornaments (packages/art, Ornament.tsx; see
 * "Ornaments" in docs/design/art.md) set absolutely in a page margin or in a
 * section's empty top band, so it never shifts the layout and never sits over
 * text or controls. Decorative: hidden from assistive technology and from the
 * pointer.
 *
 * The wrapper carries the placement and the breakpoint it shows from (the
 * ornament sets its own inline display, so a `hidden` class on it would not
 * hide it). Its idle loop and its parallax lag rest when motion is off, by the
 * Motion switch or reduced motion, and pause off screen.
 *
 * Placements used on the page, relative to the section unless noted:
 * - from 1280 px, in the side margin beside a heading: `right-[calc(50%+576px)]`
 *   (left margin) or `left-[calc(50%+576px)]` (right margin), which keeps the
 *   sprite 24 px clear of the content column at every width;
 * - from 640 px, in the section's top band (112 px of padding above the
 *   heading), toward the right, away from the left-aligned headings;
 * - below 640 px, hidden: the margins are too tight.
 */
import { Ornament } from '@art/Ornament.tsx';
import type { OrnamentName } from '@art/ornaments.ts';
import { cn } from '@ui/lib/utils';

export function Deco({ name, depth = 0.03, className }: { name: OrnamentName; depth?: number; className: string }) {
  return (
    <span aria-hidden="true" data-deco={name} className={cn('pointer-events-none absolute hidden select-none', className)}>
      <Ornament name={name} scale={2} depth={depth} />
    </span>
  );
}
