import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './styles.css';
import { App } from './App';

// The favicon is the 16 px ship logo (public/favicon-logo.png), linked in index.html.

const el = document.getElementById('root');
if (!el) throw new Error('missing #root');
createRoot(el).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
