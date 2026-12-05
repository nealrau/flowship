import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './styles.css';
import source from '../../../docs/privacy.md?raw';
import { LegalPage } from './legal';

const el = document.getElementById('root');
if (!el) throw new Error('missing #root');
createRoot(el).render(
  <StrictMode>
    <LegalPage source={source} current="Privacy" />
  </StrictMode>,
);
