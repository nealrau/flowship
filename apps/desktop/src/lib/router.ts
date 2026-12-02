import { useEffect, useState } from 'react';

/*
 * A tiny router. Routes come from the hash (#/bubble, used by Tauri windows) or
 * the path (/gallery, used in the browser preview). Both forms work everywhere.
 */
export function currentRoute(): string {
  const hash = window.location.hash.replace(/^#/, '');
  if (hash.startsWith('/')) return hash;
  return window.location.pathname || '/';
}

export function navigate(route: string): void {
  if (window.location.hash.startsWith('#/')) window.location.hash = route;
  else window.history.pushState(null, '', route);
  window.dispatchEvent(new Event('flowship:navigate'));
}

export function useRoute(): string {
  const [route, setRoute] = useState(currentRoute);
  useEffect(() => {
    const update = () => setRoute(currentRoute());
    window.addEventListener('popstate', update);
    window.addEventListener('hashchange', update);
    window.addEventListener('flowship:navigate', update);
    return () => {
      window.removeEventListener('popstate', update);
      window.removeEventListener('hashchange', update);
      window.removeEventListener('flowship:navigate', update);
    };
  }, []);
  return route;
}
