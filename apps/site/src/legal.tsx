/*
 * The legal pages: the privacy policy and the terms of use, each at its own
 * address (/privacy and /terms), so they can be linked from the app, the store
 * listings and the sign-in screen. The text is the repository's own document
 * (docs/privacy.md, docs/terms.md), read at build time, so the page and the
 * repository never say different things.
 */
import '@site/fonts';
import { brand, links } from '@site/brand';
import { useMotionAttribute } from '@site/lib/motion';
import { Markdown, parseMarkdown } from '@site/lib/markdown';
import { LogoBadge } from '@art/LogoBadge.tsx';

const PAGES = [
  { label: 'Privacy', href: links.privacy },
  { label: 'Terms', href: links.terms },
] as const;

export function LegalPage({ source, current }: { source: string; current: 'Privacy' | 'Terms' }) {
  useMotionAttribute();
  const title = parseMarkdown(source).find((b) => b.kind === 'heading' && b.level === 1);
  return (
    <div className="site-root">
      <header className="border-b border-ink bg-paper">
        <span className="skip-link px-btn-wrap px-btn-wrap--shadow">
          <a href="#main" className="px-frame px-btn px-btn--primary px-btn--sm">
            Skip to content
          </a>
        </span>
        <nav aria-label="Main" className="mx-auto flex h-16 max-w-6xl items-center gap-6 px-4 sm:px-6">
          <a href="/" className="shrink-0 text-ink no-underline" aria-label={`${brand.name}, home`}>
            <LogoBadge size="md" />
          </a>
          <ul className="ml-auto flex items-center gap-6">
            {PAGES.map((page) => (
              <li key={page.label}>
                <a href={page.href} aria-current={page.label === current ? 'page' : undefined} className="label-px px-link py-2">
                  {page.label}
                </a>
              </li>
            ))}
          </ul>
        </nav>
      </header>
      <main id="main" tabIndex={-1} className="bg-paper outline-none">
        <article className="legal mx-auto max-w-3xl px-4 py-14 sm:px-6 sm:py-20">
          <h1 className="h-disp-2 text-ink">{title && title.kind === 'heading' ? title.text : current}</h1>
          <Markdown source={source} />
        </article>
      </main>
      <footer className="border-t border-ink bg-paper-sunken">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-4 py-8 sm:px-6">
          <p className="text-[16px] leading-6 text-ink-muted">Code: MIT OR Apache-2.0. Fonts: OFL-1.1.</p>
          <ul className="flex flex-wrap items-center gap-6">
            <li>
              <a href="/" className="label-px px-link py-2">
                Home
              </a>
            </li>
            <li>
              <a href={links.source} rel="noopener" className="label-px px-link py-2">
                Source
              </a>
            </li>
          </ul>
        </div>
      </footer>
    </div>
  );
}
