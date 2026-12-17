// The notch with Flow's drawings and web answers: Clear while something is
// drawn, and the sources under the answer (src-tauri agent/draw.rs, agent/web.rs).
//   pnpm --filter @flowship/desktop exec vitest run notch-web
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SAMPLE_NOTCH_SCREEN } from '@/bridge/areas/ghost';
import { emptyFeed, reduce, type NotchFeed } from './feed';
import { layoutFor } from './geometry';
import { NotchView, siteOf } from './notch-view';

const sources = [
  { title: 'Paris weather', url: 'https://www.meteo.example/paris' },
  { title: 'BBC Weather', url: 'https://www.bbc.co.uk/weather' },
];

const view = (feed: NotchFeed, withClear = true) => {
  const layout = layoutFor(SAMPLE_NOTCH_SCREEN, { activity: 'idle', open: true });
  return renderToStaticMarkup(
    <NotchView
      layout={layout}
      box={{ width: layout.frame.width, height: layout.frame.height }}
      still
      compact={layoutFor(SAMPLE_NOTCH_SCREEN, { activity: 'listening', open: false })}
      panel={layout}
      feed={feed}
      activity="idle"
      open
      micLevel={() => 0}
      voiceLevel={() => 0}
      onStop={() => {}}
      onUseNow={() => {}}
      onQuiet={() => {}}
      onSettings={() => {}}
      onClear={withClear ? () => {} : undefined}
      onOpenSource={() => {}}
      display="open"
      field={{ mode: 'ask', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
    />,
  );
};

describe('web answers on the notch', () => {
  it('puts the sources under the answer, whichever comes first', () => {
    let feed = reduce(emptyFeed, { type: 'task', event: { kind: 'sources', planId: 'p1', sources } });
    feed = reduce(feed, { type: 'task', event: { kind: 'done', planId: 'p1', ok: true, text: 'Sunny, 21 degrees.' } });
    expect(feed.chat.at(-1)).toMatchObject({ kind: 'done', sources });
    let late = reduce(emptyFeed, { type: 'task', event: { kind: 'done', planId: 'p2', ok: true, text: 'It rains.' } });
    late = reduce(late, { type: 'task', event: { kind: 'sources', planId: 'p2', sources } });
    expect(late.chat.find((c) => c.key === 'done-p2')).toMatchObject({ sources });
    const html = view(feed);
    expect(html).toContain('data-notch-sources');
    expect(html).toContain('meteo.example</button>');
    expect(html).toContain('bbc.co.uk</button>');
    expect(html).toContain('aria-label="Open Paris weather in your browser"');
    expect(siteOf('https://www.bbc.co.uk/weather')).toBe('bbc.co.uk');
  });

  it('shows the search as a step while it happens', () => {
    const feed = reduce(emptyFeed, { type: 'task', event: { kind: 'step', planId: 'p1', id: 'web-0', title: 'Searching the web for “weather in Paris”', status: 'running' } });
    expect(view(feed)).toContain('Searching the web for “weather in Paris”');
  });

  it('keeps the sources of the last few tasks only', () => {
    let feed = emptyFeed;
    for (let i = 0; i < 12; i++) feed = reduce(feed, { type: 'task', event: { kind: 'sources', planId: `p${i}`, sources } });
    expect(Object.keys(feed.sources)).toHaveLength(8);
    expect(feed.sources.p11).toEqual(sources);
  });
});

describe('Clear on the notch', () => {
  it('shows while Flow has drawings on the screen, and only then', () => {
    expect(view(emptyFeed)).not.toContain('>Clear<');
    const drawn = reduce(emptyFeed, { type: 'drawings', count: 3 });
    expect(drawn.drawings).toBe(3);
    expect(view(drawn)).toContain(`drawings off the screen" title=`);
    expect(view(drawn, false)).not.toContain(`drawings off the screen`);
    expect(reduce(drawn, { type: 'drawings', count: 3 })).toBe(drawn);
    expect(view(reduce(drawn, { type: 'drawings', count: 0 }))).not.toContain(`drawings off the screen`);
  });
});
