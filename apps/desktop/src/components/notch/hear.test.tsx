// The notch while Flow listens to the Mac's own sound (the hear tool, src-tauri agent/hear.rs):
// the card says "Listening to the Mac" and its wing shows the sound's level; a pause or a hint still comes first.
//   pnpm --filter @flowship/desktop exec vitest run hear
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SAMPLE_NOTCH_SCREEN } from '@/bridge/areas/ghost';
import { hearIdle } from '@/bridge/areas/hear';
import { HEARING_LINE, cardLine, emptyFeed, reduce, type FeedEvent, type NotchFeed } from './feed';
import { layoutFor } from './geometry';
import { NotchView } from './notch-view';
import routeSource from '../../routes/notch.tsx?raw';

const run = (events: FeedEvent[], from: NotchFeed) => events.reduce(reduce, from);
const working: NotchFeed = { ...emptyFeed, work: { active: true, mode: 'watch', since: 1, planId: 'p1' }, label: 'Opening Safari' };

function card(feed: NotchFeed): string {
  const screen = SAMPLE_NOTCH_SCREEN;
  const layout = layoutFor(screen, { activity: 'working', open: false });
  return renderToStaticMarkup(
    <NotchView
      layout={layout}
      box={{ width: layout.frame.width, height: layout.frame.height }}
      still
      compact={layout}
      panel={layoutFor(screen, { activity: 'working', open: true })}
      feed={feed}
      activity="working"
      open={false}
      micLevel={() => 0}
      voiceLevel={() => 0}
      hearLevel={() => 0.5}
      onStop={() => {}}
      onUseNow={() => {}}
      onQuiet={() => {}}
      onSettings={() => {}}
      display="card"
      field={{ mode: 'note', draft: '', onDraft: () => {}, onDown: () => {}, onSubmit: () => {}, onKeyDown: () => {}, onBlur: () => {} }}
    />,
  );
}

describe("the notch while Flow listens to the Mac's sound", () => {
  it('follows the hear event and says so on the card', () => {
    expect(emptyFeed.hearing).toBe(false);
    const on = run([{ type: 'hear', state: { on: true } }], working);
    expect(on.hearing).toBe(true);
    expect(cardLine(on, 0)).toBe(HEARING_LINE);
    expect(HEARING_LINE).toBe('Listening to the Mac');
    const off = run([{ type: 'hear', state: hearIdle }], on);
    expect(off.hearing).toBe(false);
    expect(cardLine(off, 0)).toBeNull();
  });

  it('lets a pause or a hint come first', () => {
    const on = run([{ type: 'hear', state: { on: true } }], working);
    const paused = run([{ type: 'converse', state: { on: true, listening: true, muted: false, paused: 'input' } }], on);
    expect(cardLine(paused, 0)).toBe("Paused: you're using the Mac");
    const hinted = run([{ type: 'hint', hint: { text: 'Press Esc again to stop', ms: 1000 }, at: 10_000 }], on);
    expect(cardLine(hinted, 10_500)).toBe('Press Esc again to stop');
    expect(cardLine(hinted, 11_500)).toBe(HEARING_LINE);
  });

  it("shows the sound's level in the card's wing", () => {
    const html = card(run([{ type: 'hear', state: { on: true } }], working));
    expect(html).toContain('Flow is listening to the Mac');
    expect(html).toContain('Listening to the Mac');
    expect(card(working)).not.toContain('Flow is listening to the Mac');
  });

  it('hears the app events for it on the notch page', () => {
    for (const event of ["'hear'", "'hear-level'"]) expect(routeSource).toContain(`bridge.on(${event}`);
  });
});
