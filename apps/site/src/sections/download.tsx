/*
 * Download: the scene's calm left column holds the heading and the button on
 * wide screens; cards for each build follow, then updates, checksums, and
 * how to open a preview build that is not notarized.
 *
 * Card idea from "Multi-Platform Download Grid" (download-01) by shadcnspace
 * on 21st.dev (https://21st.dev/@shadcnspace/components/download-01, listed
 * with no license, so only the idea was used and no code was copied): one card
 * per build with an icon box, a title, one line on who it is for, and its own
 * button. Here: four cards for FlowShip's real builds and channels instead of
 * nine platforms, in-repo pixel icons instead of remote brand logos and an
 * icon library arrow, no stagger animations, no badge above the heading,
 * stepped pixel frames instead of rounded cards and pill buttons, and token
 * colors only.
 */
import { useState, type CSSProperties } from 'react';
import type { IconName } from '@ui/icons/icons';
import { brand, files, links } from '@site/brand';
import { useSound } from '@site/lib/sound';
import { useMedia } from '@site/lib/media';
import { SceneView, sceneMeta, type SceneLayout } from '@site/components/scene-view';
import { PxLink } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { Snippet } from '@site/components/snippet';
import { Deco } from '@site/components/deco';

/** Keep the calm left column on wide screens; the crate and the ship on narrow ones. */
const WIDE_FOCUS = [96, 72] as const;
const NARROW_FOCUS = [205, 72] as const;

const BUILDS: { icon: IconName; title: string; body: string; cta: string; href: string; primary?: boolean }[] = [
  {
    icon: 'laptop',
    title: 'Mac',
    body: 'The stable channel, built from the master branch. Apple Silicon, macOS 26 or later.',
    cta: 'Download the DMG',
    href: links.macDmg,
    primary: true,
  },
  {
    icon: 'refresh',
    title: 'Dev channel',
    body: 'Prerelease builds from every push to the dev branch. Newer, and less tested.',
    cta: 'Browse dev builds',
    href: links.devReleases,
  },
  {
    icon: 'app-window',
    title: 'Windows 11',
    body: 'Experimental: built automatically, and not yet tested on Windows hardware.',
    cta: 'Download for Windows',
    href: links.windowsSetup,
  },
  {
    icon: 'history',
    title: 'All releases',
    body: 'Release notes, SHA-256 checksums, and every earlier version.',
    cta: 'See all releases',
    href: links.releases,
  },
];

function DownloadHeader() {
  const { play } = useSound();
  return (
    <div className="grid gap-6">
      <h2 id="download-title" className="h-disp-2 text-ink">
        Download {brand.name}. <span className="text-ink-muted">Free for Apple Silicon Macs.</span>
      </h2>
      <div>
        <PxLink href={links.macDmg} onClick={() => play('tick')}>
          <Icon name="download" />
          Download for Mac
        </PxLink>
      </div>
    </div>
  );
}

export function Download() {
  const { play } = useSound();
  const wide = useMedia('(min-width: 1024px)');
  const [layout, setLayout] = useState<SceneLayout | null>(null);
  const space = sceneMeta('download')?.copySpace;

  let copyStyle: CSSProperties = { left: 32, top: 32, width: 400 };
  if (wide && layout && space) {
    const right = (space.x + space.w) * layout.scale + layout.left;
    copyStyle = { left: 32, top: 32, width: Math.max(280, right - 64) };
  }

  return (
    <section id="download" aria-labelledby="download-title" className="relative bg-paper py-20 sm:py-28">
      {/* The lighthouse: in the top band on the right, or in the left margin beside the banner on wide screens. */}
      <Deco name="lighthouse" depth={0.02} className="right-[6%] top-10 sm:block xl:right-[calc(50%+576px)] xl:top-28" />
      <div className="mx-auto grid max-w-6xl gap-12 px-4 sm:px-6">
        {!wide && <DownloadHeader />}
        <div className="relative">
          {wide && (
            <div className="absolute z-10" style={copyStyle}>
              <DownloadHeader />
            </div>
          )}
          <div className="px-shadow">
            <div className="px-frame p-px [--frame-fill:var(--ink)]">
              <SceneView
                id="download"
                fit="width"
                parallax
                minScale={2}
                focus={wide ? WIDE_FOCUS : NARROW_FOCUS}
                onLayout={setLayout}
                placeholderSize={[320, 144]}
              />
            </div>
          </div>
        </div>

        <ul className="grid gap-6 sm:grid-cols-2 lg:grid-cols-4">
          {BUILDS.map((b) => (
            <li key={b.title} className="px-shadow">
              <div className="px-frame-lg flex h-full flex-col gap-5 p-5">
                <span className="px-frame px-well grid size-10 place-items-center text-ink">
                  <Icon name={b.icon} />
                </span>
                <div className="grid gap-2">
                  <h3 className="h-disp-1 text-ink">{b.title}</h3>
                  <p className="text-[16px] leading-6 text-ink-muted">{b.body}</p>
                </div>
                <div className="mt-auto">
                  <PxLink
                    href={b.href}
                    rel={b.primary ? undefined : 'noopener'}
                    variant={b.primary ? 'primary' : 'secondary'}
                    size="sm"
                    shadow={b.primary}
                    onClick={() => play('tick')}
                  >
                    {b.cta}
                    {!b.primary && (
                      <span className="site-nudge-ext">
                        <Icon name="external" />
                      </span>
                    )}
                  </PxLink>
                </div>
              </div>
            </li>
          ))}
        </ul>

        <div className="grid gap-10 lg:grid-cols-3 lg:gap-12">
          <div className="grid content-start gap-3">
            <h3 className="h-disp-1 text-ink">Updates and channels</h3>
            <p className="text-[16px] leading-7 text-ink">
              {brand.name} checks for updates in the background, downloads them, and shows an Update button when one is ready. Settings has a
              channel switch: Stable follows the master branch, and Dev gets frequent builds from the dev branch. Switching back to Stable
              installs the newest stable build.
            </p>
          </div>
          <div className="grid content-start gap-3">
            <h3 className="h-disp-1 text-ink">Check the download</h3>
            <p className="text-[16px] leading-7 text-ink">
              Each release lists SHA-256 checksums. Compute yours and compare it with the one on the{' '}
              <a href={links.releases} rel="noopener" className="px-link">
                release page
              </a>
              :
            </p>
            <Snippet label="checksum command" lines={[`shasum -a 256 ~/Downloads/${files.dmg}`]} />
          </div>
          <div className="grid content-start gap-3">
            <h3 className="h-disp-1 text-ink">Opening a preview build</h3>
            <p className="text-[16px] leading-7 text-ink">
              Preview builds are not notarized yet, so macOS stops the first launch. To open {brand.name} anyway:
            </p>
            <ol className="grid list-decimal gap-1 pl-6 text-[16px] leading-7 text-ink marker:text-ink-muted">
              <li>Try to open {brand.name} once, and dismiss the warning.</li>
              <li>Open System Settings, then Privacy &amp; Security.</li>
              <li>Scroll down, click Open Anyway, and confirm.</li>
            </ol>
            <p className="text-[16px] leading-7 text-ink">Or, after checking the checksum, run this in Terminal:</p>
            <Snippet label="remove the quarantine flag" lines={[`xattr -dr com.apple.quarantine ${files.app}`]} />
          </div>
        </div>
      </div>
    </section>
  );
}
