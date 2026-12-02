/*
 * Class merging for the restyled components.
 *
 * Same idea as `cn` in lib/utils, but taught FlowShip's pixel type sizes. Plain
 * tailwind-merge does not know `text-px-*` and `text-disp-*`, reads them as
 * text colors, and drops them when a color such as `text-ink` follows. This
 * merge keeps both.
 */
import { clsx, type ClassValue } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

const merge = extendTailwindMerge({
  extend: { theme: { text: ['px-1', 'px-2', 'px-3', 'disp-1', 'disp-2', 'disp-3', 'disp-4'] } },
});

export function cn(...inputs: ClassValue[]): string {
  return merge(clsx(inputs));
}
