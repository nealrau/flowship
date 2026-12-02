import { clsx, type ClassValue } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

/*
 * tailwind-merge does not know FlowShip's pixel type scale, so by default it
 * reads text-px-1 as a color and drops it when a color class like text-ink
 * follows. Teach it that these are font sizes.
 */
const twMerge = extendTailwindMerge({
  extend: {
    classGroups: {
      'font-size': [{ text: ['px-1', 'px-2', 'px-3', 'disp-1', 'disp-2', 'disp-3', 'disp-4'] }],
    },
  },
});

/** Merge class names, letting later Tailwind utilities win. */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}
