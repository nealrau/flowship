/*
 * Footer.
 *
 * Structure from "Footer Two" by meschacirung on 21st.dev
 * (https://21st.dev/@meschacirung/components/footer-2, MIT, from Tailark): a
 * brand block beside grouped link columns, then a rule and a bottom row.
 * Changed: next/link replaced by plain anchors, the social icon row (X,
 * LinkedIn, Facebook, Threads, Instagram, TikTok SVGs) removed in favor of
 * one pixel GitHub link, the "All rights reserved" line replaced by the
 * licenses, link columns rewritten for FlowShip, a dotted pixel rule, and
 * token colors only.
 */
import { brand, links } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { Icon } from '@site/components/icon';
import { LogoBadge } from '@art/LogoBadge.tsx';

const COLUMNS: { title: string; items: { label: string; href: string; external?: boolean }[] }[] = [
  {
    title: 'Modes',
    items: [
      { label: 'Scribe', href: '#scribe' },
      { label: 'Agent', href: '#agent' },
      { label: 'Code', href: '#code' },
      { label: 'Local processing', href: '#local' },
    ],
  },
  {
    title: 'Download',
    items: [
      { label: 'Mac (stable)', href: links.macDmg, external: true },
      { label: 'Dev builds', href: links.devReleases, external: true },
      { label: 'Windows (experimental)', href: links.windowsSetup, external: true },
      { label: 'All releases', href: links.releases, external: true },
    ],
  },
  {
    title: 'Project',
    items: [
      { label: 'Report an issue', href: links.issues, external: true },
      { label: 'Minimum specs', href: '#specs' },
      { label: 'Open source', href: '#open-source' },
    ],
  },
];

export function Footer() {
  const { play } = useSound();
  const tick = () => play('tick');
  return (
    <footer className="border-t border-ink bg-paper-sunken pt-16 sm:pt-20">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <div className="grid gap-12 md:grid-cols-5">
          <div className="grid content-start gap-4 md:col-span-2">
            <a href="#top" onClick={tick} className="w-fit text-ink" aria-label={`${brand.name}, back to top`}>
              <LogoBadge size="lg" animated />
            </a>
            <p className="max-w-[34ch] text-[16px] leading-6 text-ink-muted">{brand.tagline}</p>
            <a href={links.source} rel="noopener" onClick={tick} className="label-px inline-flex w-fit items-center gap-2 py-2 text-ink underline underline-offset-4">
              <Icon name="github" />
              {brand.name} on GitHub
            </a>
          </div>
          <nav aria-label="Footer" className="grid grid-cols-2 gap-8 sm:grid-cols-3 md:col-span-3">
            {COLUMNS.map((col) => (
              <div key={col.title} className="grid content-start gap-4">
                <h2 className="label-px text-ink">{col.title}</h2>
                <ul className="grid gap-3">
                  {col.items.map((item) => (
                    <li key={item.label}>
                      <a
                        href={item.href}
                        rel={item.external ? 'noopener' : undefined}
                        onClick={tick}
                        className="text-[16px] leading-6 text-ink-muted underline-offset-4 hover:text-ink hover:underline"
                      >
                        {item.label}
                      </a>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </nav>
        </div>
        <div className="px-rule mt-14" aria-hidden="true" />
        <div className="flex flex-wrap items-center justify-between gap-4 py-6">
          <p className="text-[16px] leading-6 text-ink-muted">Code: MIT OR Apache-2.0. Fonts: OFL-1.1. No telemetry.</p>
          <a href="#top" onClick={tick} className="label-px inline-flex items-center gap-2 py-2 text-ink underline underline-offset-4">
            Back to top
            <span className="site-nudge site-nudge--up">
              <Icon name="arrow-up" />
            </span>
          </a>
        </div>
      </div>
    </footer>
  );
}
