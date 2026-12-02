/**
 * Whether the art may move. A page's own Motion switch wins: <html
 * data-motion="off"> stops every scene and logo on their still frames, and
 * data-motion="on" lets them move even when the reader's system asks for
 * reduced motion (an explicit choice on the page). With neither, the art
 * follows prefers-reduced-motion. Browser only.
 */

const REDUCED = '(prefers-reduced-motion: reduce)';

export function motionAllowed(): boolean {
  if (typeof document === 'undefined' || typeof window === 'undefined') return false;
  const choice = document.documentElement.getAttribute('data-motion');
  if (choice === 'off') return false;
  if (choice === 'on') return true;
  return !window.matchMedia(REDUCED).matches;
}

/** Call `onChange` whenever motionAllowed() may have changed. Returns an unsubscribe. */
export function watchMotion(onChange: () => void): () => void {
  const query = window.matchMedia(REDUCED);
  query.addEventListener('change', onChange);
  const attr = new MutationObserver(onChange);
  attr.observe(document.documentElement, { attributes: true, attributeFilter: ['data-motion'] });
  return () => {
    query.removeEventListener('change', onChange);
    attr.disconnect();
  };
}
