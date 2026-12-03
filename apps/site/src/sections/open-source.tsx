/*
 * Open source: what the license is, where the code lives, and how to get it.
 */
import { brand, links } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { PxLink } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { Snippet } from '@site/components/snippet';
import { Deco } from '@site/components/deco';

const FACTS: { term: string; detail: string }[] = [
  { term: 'Price', detail: 'Free' },
  { term: 'Code', detail: 'MIT OR Apache-2.0, at your option' },
  { term: 'Fonts', detail: 'SIL Open Font License 1.1' },
  { term: 'Telemetry', detail: 'None' },
];

export function OpenSource() {
  const { play } = useSound();
  return (
    <section id="open-source" aria-labelledby="oss-title" className="relative bg-paper py-20 sm:py-28">
      {/* Sparkles: in the top band toward the right, or in the right margin beside the facts card on wide screens. */}
      <Deco name="sparkles" depth={0} className="right-[22%] top-12 sm:block xl:left-[calc(50%+576px)] xl:right-auto xl:top-32" />
      <div className="mx-auto grid max-w-6xl items-start gap-10 px-4 sm:px-6 lg:grid-cols-2 lg:gap-16">
        <div className="grid gap-6">
          <h2 id="oss-title" className="h-disp-2 text-ink">
            Free and open source. <span className="text-ink-muted">Read it, build it, change it.</span>
          </h2>
          <p className="prose-body text-ink">
            {brand.name} is an open-source alternative to Wispr Flow. All of its code is public under MIT OR Apache-2.0, and its pixel
            typefaces, Inkstep Display and Inkstep Mono, are under the SIL Open Font License.
          </p>
          <p className="prose-body text-ink">
            Every network call is in the source for anyone to check, and issues and pull requests are welcome.
          </p>
          <div className="flex flex-wrap items-center gap-x-6 gap-y-4">
            <PxLink href={links.source} rel="noopener" variant="secondary" shadow onClick={() => play('tick')}>
              <Icon name="github" />
              {brand.name} on GitHub
            </PxLink>
            <a href={links.issues} rel="noopener" onClick={() => play('tick')} className="px-link label-px inline-flex items-center gap-2 py-2">
              Report an issue
              <span className="site-nudge-ext">
                <Icon name="external" />
              </span>
            </a>
          </div>
        </div>
        <div className="px-shadow">
          <div className="px-frame-lg grid gap-5 p-5 sm:p-6">
            <dl className="grid gap-3">
              {FACTS.map((f) => (
                <div key={f.term} className="grid grid-cols-[7rem_1fr] gap-4 sm:grid-cols-[9rem_1fr]">
                  <dt className="label-px pt-1 text-ink-muted">{f.term}</dt>
                  <dd className="text-[16px] leading-6 text-ink">{f.detail}</dd>
                </div>
              ))}
            </dl>
            <div className="px-rule" aria-hidden="true" />
            <div className="grid gap-3">
              <p className="text-[16px] leading-6 text-ink">Get the source:</p>
              <Snippet label="clone the repository" lines={[`git clone ${links.clone}`]} />
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
