import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// Inkstep pixel fonts, built by packages/font (pnpm dev runs that build first).
import '../../../packages/font/dist/inkstep.css';
import './styles.css';
import { App } from './App';

// The notch's window is see-through from its first paint: nothing but its shape may ever show.
if (window.location.hash.startsWith('#/notch')) {
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
}

const el = document.getElementById('root');
if (!el) throw new Error('missing #root');
createRoot(el).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
