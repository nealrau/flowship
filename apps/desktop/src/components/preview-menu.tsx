/*
 * The single local preview's switcher. Browser only (never in the native app):
 * a small pixel button at the bottom left that jumps between the marketing
 * site, the app, the gallery, and other surfaces on the same dev server.
 */
import { useState } from 'react';
import { navigate } from '@/lib/router';

const ROUTES: { path: string; label: string; note: string }[] = [
  { path: '/', label: 'Site', note: 'Marketing site' },
  { path: '/app', label: 'App', note: 'Main window with a simulated microphone' },
  { path: '/onboarding', label: 'Onboarding', note: 'First launch' },
  { path: '/lesson', label: 'Lesson', note: 'Flow teaching on its board' },
  { path: '/gallery', label: 'Gallery', note: 'Every component in every state' },
];

export function PreviewMenu({ route }: { route: string }) {
  const [open, setOpen] = useState(false);
  const current = ROUTES.find((r) => (r.path === '/' ? route === '/' || route.startsWith('/site') : route.startsWith(r.path)))?.label ?? 'Preview';
  return (
    <nav aria-label="Preview pages" className="fixed bottom-3 left-3 z-[1000] font-pixel text-px-1">
      {open && (
        <ul className="px-shadow mb-2">
          <div className="px-frame flex w-64 flex-col py-1">
            {ROUTES.map((r) => (
              <li key={r.path} className="list-none">
                <a
                  href={r.path}
                  onClick={(e) => {
                    e.preventDefault();
                    setOpen(false);
                    navigate(r.path);
                    window.scrollTo(0, 0);
                  }}
                  className="flex flex-col px-3 py-1.5 text-ink hover:bg-paper-sunken"
                  aria-current={current === r.label ? 'page' : undefined}
                >
                  <span>{current === r.label ? `> ${r.label}` : `  ${r.label}`}</span>
                  <span className="text-[13px] leading-4 text-ink-faint" style={{ fontFamily: 'var(--font-body)' }}>
                    {r.note}
                  </span>
                </a>
              </li>
            ))}
          </div>
        </ul>
      )}
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        className="px-shadow block"
      >
        <span className="px-frame block px-3 py-1 text-ink [--frame-fill:var(--paper-raised)]">preview: {current.toLowerCase()}</span>
      </button>
    </nav>
  );
}
