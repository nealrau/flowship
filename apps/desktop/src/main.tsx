import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// Inkstep pixel fonts, built by packages/font (pnpm dev runs that build first).
import '../../../packages/font/dist/inkstep.css';
import './styles.css';
import { App } from './App';

const el = document.getElementById('root');
if (!el) throw new Error('missing #root');
createRoot(el).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
