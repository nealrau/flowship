/**
 * Which palette a component should use. "auto" follows a data-theme
 * attribute on <html> first ("dark" or "dusk" picks dusk, "light" or "day"
 * picks day), then prefers-color-scheme. Browser only.
 */
import type { PaletteName } from './palette.ts';

export type ArtTheme = 'auto' | 'day' | 'dusk';

export function resolvePalette(theme: ArtTheme): PaletteName {
  if (theme !== 'auto') return theme;
  const attr = document.documentElement.getAttribute('data-theme');
  if (attr === 'dark' || attr === 'dusk') return 'dusk';
  if (attr === 'light' || attr === 'day') return 'day';
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dusk' : 'day';
}

/** Call `onChange` whenever the resolved palette may have changed. Returns an unsubscribe. */
export function watchPalette(theme: ArtTheme, onChange: () => void): () => void {
  if (theme !== 'auto') return () => {};
  const attr = new MutationObserver(onChange);
  attr.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  const scheme = window.matchMedia('(prefers-color-scheme: dark)');
  scheme.addEventListener('change', onChange);
  return () => {
    attr.disconnect();
    scheme.removeEventListener('change', onChange);
  };
}
