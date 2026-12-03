/*
 * Footer: pixel art all the way down.
 *
 * No rule at the top: the section above dissolves into the footer's sunken
 * paper through the art package's Bayer dither fade. Then the name in tall
 * raised pixel capitals colored like the hero's sunset (as wide as the column
 * allows at a whole-number pixel size), a strip of sunset sea with the ship
 * sailing slowly across, and the important links as pixel-framed boxes in
 * three short groups. The licenses and Back to top close it. Every canvas
 * stays inside its own clipping box, and the footer clips sideways too, so
 * nothing here can widen the page.
 *
 * The art moves only while motion is allowed (the Motion switch, or the OS
 * setting when the switch has not been touched): DitherFade is still, and the
 * sea strip rests on its first frame otherwise.
 */
import type { ReactNode } from 'react';
import { brand, links } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { useMedia } from '@site/lib/media';
import { Icon } from '@site/components/icon';
import { ModeIcon } from '@site/components/mode-icon';
import { DitherFade } from '@art/DitherFade.tsx';
import { SeaStrip } from '@art/SeaStrip.tsx';
import { WordmarkBanner } from '@art/WordmarkBanner.tsx';

interface Item {
  label: string;
  note: string;
  href: string;
  external?: boolean;
  icon: ReactNode;
}

const GROUPS: { title: string; items: Item[] }[] = [
  {
    title: `Get ${brand.name}`,
    items: [
      { label: 'Download for Mac', note: 'Stable, for Apple Silicon', href: links.macDmg, external: true, icon: <Icon name="download" /> },
      { label: 'All releases', note: 'Every version, with notes', href: links.releases, external: true, icon: <Icon name="package" /> },
      { label: 'Dev builds', note: 'Prereleases from the dev branch', href: links.devReleases, external: true, icon: <Icon name="branch" /> },
      { label: 'Windows (experimental)', note: 'x64 installer', href: links.windowsSetup, external: true, icon: <Icon name="download" /> },
    ],
  },
  {
    title: 'Modes',
    items: [
      { label: 'Scribe', note: 'Talk, and clean text lands at your cursor', href: '#scribe', icon: <ModeIcon id="scribe" /> },
      { label: 'Agent', note: 'Flow does light work on your Mac', href: '#agent', icon: <ModeIcon id="agent" /> },
      { label: 'Code', note: 'A coding terminal on your own API key', href: '#code', icon: <ModeIcon id="code" /> },
    ],
  },
  {
    title: 'Project',
    items: [
      { label: 'Source on GitHub', note: brand.repo, href: links.source, external: true, icon: <Icon name="github" /> },
      { label: 'Report an issue', note: 'Bugs and ideas', href: links.issues, external: true, icon: <Icon name="warning" /> },
      { label: 'Flow MCP docs', note: 'Connect your agents to Flow', href: links.mcpDocs, external: true, icon: <Icon name="file" /> },
      { label: 'Privacy', note: 'The privacy policy', href: links.privacy, external: true, icon: <Icon name="file" /> },
    ],
  },
];

function LinkBox({ item, onClick }: { item: Item; onClick: () => void }) {
  return (
    <span className="px-btn-wrap px-btn-wrap--shadow w-full">
      <a
        href={item.href}
        rel={item.external ? 'noopener' : undefined}
        onClick={onClick}
        className="site-raise px-frame flex min-h-16 w-full items-center gap-3 px-4 py-3 text-ink no-underline [--frame-fill:var(--paper-raised)] hover:[--frame-fill:var(--paper)] focus-visible:outline-none"
      >
        <span aria-hidden="true" className="flex shrink-0">
          {item.icon}
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="label-px">{item.label}</span>
          <span className="text-[14px] leading-5 text-ink-muted">{item.note}</span>
        </span>
        {item.external && (
          <span aria-hidden="true" className="site-nudge-ext flex shrink-0 text-ink-muted">
            <Icon name="external" />
          </span>
        )}
      </a>
    </span>
  );
}

export function Footer() {
  const { play } = useSound();
  const tick = () => play('tick');
  // whole art pixels: 3 CSS px each from the small breakpoint up, 2 on phones
  const roomy = useMedia('(min-width: 640px)');
  return (
    <footer className="overflow-x-clip bg-paper-sunken">
      <DitherFade rows={16} scale={3} from="var(--paper)" to="var(--paper-sunken)" />
      <div className="mx-auto max-w-6xl px-4 pt-8 sm:px-6 sm:pt-12">
        <WordmarkBanner />
      </div>
      <SeaStrip scale={roomy ? 3 : 2} className="mt-6 sm:mt-8" />
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <nav aria-label="Footer" className="grid gap-10 pt-12 md:grid-cols-3 md:gap-8">
          {GROUPS.map((group) => (
            <div key={group.title} className="grid content-start gap-4">
              <h2 className="label-px text-ink">{group.title}</h2>
              <ul className="grid grid-cols-1 gap-4 sm:grid-cols-2 md:grid-cols-1">
                {group.items.map((item) => (
                  <li key={item.label} className="flex">
                    <LinkBox item={item} onClick={tick} />
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </nav>
        <div className="flex flex-wrap items-center justify-between gap-4 pb-8 pt-14">
          <p className="text-[16px] leading-6 text-ink-muted">Code: MIT OR Apache-2.0. Fonts: OFL-1.1.</p>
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
