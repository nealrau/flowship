import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { favicon, appIconPalette } from '@ui/icons/app-icon';
import './styles.css';
import { App } from './App';

// The favicon is the shared 16 x 16 favicon grid, drawn as crisp SVG. Only this
// app's own page needs it; everything the page needs to look right is imported
// from App (fonts.ts, styles via styles.css) so the shared preview gets it too.
function setFavicon() {
  const palette = appIconPalette as Readonly<Record<string, string | null>>;
  let rects = '';
  favicon.forEach((row, y) => {
    [...row].forEach((key, x) => {
      const fill = palette[key];
      if (fill) rects += `<rect x="${x}" y="${y}" width="1" height="1" fill="${fill}"/>`;
    });
  });
  if (!rects) return;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" shape-rendering="crispEdges">${rects}</svg>`;
  const link = document.querySelector<HTMLLinkElement>('link[rel="icon"]') ?? document.head.appendChild(document.createElement('link'));
  link.rel = 'icon';
  link.type = 'image/svg+xml';
  link.href = `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
setFavicon();

const el = document.getElementById('root');
if (!el) throw new Error('missing #root');
createRoot(el).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
