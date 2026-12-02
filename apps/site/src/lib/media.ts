import { useEffect, useState } from 'react';

export function useMedia(query: string): boolean {
  const [matches, setMatches] = useState(() => typeof window !== 'undefined' && window.matchMedia(query).matches);
  useEffect(() => {
    const mq = window.matchMedia(query);
    const update = () => setMatches(mq.matches);
    update();
    mq.addEventListener('change', update);
    return () => mq.removeEventListener('change', update);
  }, [query]);
  return matches;
}

export function usePrefersReducedMotion(): boolean {
  return useMedia('(prefers-reduced-motion: reduce)');
}

/**
 * True when the page is in the dark theme: the OS preference, unless
 * <html data-theme> pins one (the same rule tokens.css follows).
 */
export function useDarkTheme(): boolean {
  const osDark = useMedia('(prefers-color-scheme: dark)');
  const [pinned, setPinned] = useState<string | null>(() =>
    typeof document === 'undefined' ? null : document.documentElement.getAttribute('data-theme'),
  );
  useEffect(() => {
    const el = document.documentElement;
    const mo = new MutationObserver(() => setPinned(el.getAttribute('data-theme')));
    mo.observe(el, { attributes: true, attributeFilter: ['data-theme'] });
    return () => mo.disconnect();
  }, []);
  if (pinned === 'dark') return true;
  if (pinned === 'light') return false;
  return osDark;
}
