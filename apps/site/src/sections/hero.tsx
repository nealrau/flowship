/*
 * Hero: one full-bleed pixel scene does the work. On wide screens the copy
 * sits in the calm upper-left sky the scene leaves for it (its copySpace); on
 * narrower screens the copy comes first and the scene follows, its paper sky
 * melting into the page.
 *
 * Structure from "Hero Section" by redrob-labs on 21st.dev
 * (https://21st.dev/@redrob-labs/components/hero, MIT): one statement, one
 * supporting line, one action, and the second path as a plain link rather than
 * a second button; motion is withheld under reduced motion. Changed: the
 * background film is the pixel scene, the "mark" slot above the statement is
 * dropped (no labels above headings), the statement's second clause drops into
 * muted ink instead, and everything is restyled to the FlowShip pixel system.
 *
 * The supporting line ends in a rotating word (components/rotating-word.tsx);
 * screen readers get one static sentence in its place.
 */
import { useState, type CSSProperties } from 'react';
import { brand, links } from '@site/brand';
import { SceneView, sceneMeta, type SceneLayout } from '@site/components/scene-view';
import { DitherFade } from '@art/DitherFade.tsx';
import type { RaggedFade } from '@art/fade.ts';
import { PxLink } from '@site/components/px';
import { Icon } from '@site/components/icon';
import { HeroFlow } from '@site/components/hero-flow';
import { RotatingWord } from '@site/components/rotating-word';
import { useSound } from '@site/lib/sound';
import { useMedia } from '@site/lib/media';
import { cn } from '@ui/lib/utils';

/** The sail-bubble boat, kept in view when narrow screens crop the scene. */
const BOAT = [268, 160] as const;
/** On wide screens, keep the calm left side and let the right edge crop first. */
const WIDE_FOCUS = [150, 108] as const;

/**
 * How the scene's bottom dissolves into the page: unevenly, about 24 art rows
 * under the boat rising to 64 to 96 toward the sides of what is on screen,
 * wavering with seeded noise, and kept low under the boat (its bubble, hull
 * and reflection) and the sun's path on the water. Art columns.
 */
const HERO_FADE: RaggedFade = {
  base: 24,
  edge: 56,
  noise: 16,
  wavelength: 40,
  seed: 7,
  min: 12,
  zones: [
    { from: 226, to: 300, max: 18 },
    { from: 166, to: 226, max: 30 },
  ],
};

/** The supporting line's rotating word, in order; with motion off it rests on Dictation. */
const ROTATING = ['Wispr Flow', 'Dictation', 'Agent', 'Coding'] as const;
const ROTATING_REST = 1;

function splitTagline(tagline: string): [string, string] {
  const i = tagline.indexOf('. ');
  return i > 0 ? [tagline.slice(0, i + 1), tagline.slice(i + 2)] : [tagline, ''];
}

function HeroCopy({ big }: { big: boolean }) {
  const { play } = useSound();
  const [first, second] = splitTagline(brand.tagline);
  return (
    <div className="grid gap-6">
      <h1 id="hero-title" className={cn(big ? 'h-disp-3' : 'h-disp-2', 'text-ink')}>
        <span className="block">{first}</span>
        {second && <span className="block text-ink-muted">{second}</span>}
      </h1>
      <p className="prose-body text-ink">
        <span className="sr-only">Your open source, free Wispr Flow alternative for dictation, agent work, and coding.</span>
        <span aria-hidden="true">
          Your open source, free <RotatingWord words={ROTATING} rest={ROTATING_REST} />
        </span>
      </p>
      <div className="flex flex-wrap items-center gap-x-6 gap-y-4">
        <PxLink href={links.macDmg} onClick={() => play('tick')}>
          <Icon name="download" />
          Download for Mac
        </PxLink>
        <a href={links.source} rel="noopener" onClick={() => play('tick')} className="px-link label-px inline-flex items-center gap-2 py-2">
          Read the source
          <span className="site-nudge-ext">
            <Icon name="external" />
          </span>
        </a>
      </div>
    </div>
  );
}

export function Hero() {
  const wide = useMedia('(min-width: 1160px)');
  const [layout, setLayout] = useState<SceneLayout | null>(null);
  const [frame, setFrame] = useState(0);
  const space = sceneMeta('hero')?.copySpace;

  let copyStyle: CSSProperties = { left: 48, top: 48, width: 520 };
  if (wide && layout && space) {
    const left = 48;
    const right = (space.x + space.w) * layout.scale + layout.left - 32;
    copyStyle = { left, top: space.y * layout.scale + layout.top + 48, width: Math.max(360, right - left) };
  }

  return (
    <section id="top" aria-labelledby="hero-title" className="relative">
      <div className={wide ? 'absolute z-10' : 'mx-auto max-w-6xl px-4 pb-10 pt-10 sm:px-6 sm:pt-16'} style={wide ? copyStyle : undefined}>
        <HeroCopy big={wide && (layout?.scale ?? 0) >= 5} />
      </div>
      <SceneView
        id="hero"
        fit="width"
        parallax
        minScale={2}
        focus={wide ? WIDE_FOCUS : BOAT}
        onLayout={setLayout}
        onFrame={setFrame}
        placeholderSize={[384, 216]}
      >
        {layout && (
          // The scene's bottom dissolves into the page through a Bayer dither on the scene's own pixel grid,
          // so the section below starts on plain paper with no edge.
          <DitherFade ragged={HERO_FADE} scale={layout.scale} offsetX={layout.left} style={{ position: 'absolute', left: 0, right: 0, bottom: 0 }} />
        )}
        <HeroFlow layout={layout} frame={frame} copySpace={space} copyOver={wide} />
      </SceneView>
    </section>
  );
}
