import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { GhostRogueWarning, ghostRogueWarning } from '@/routes/main/agent/execution';
import { GhostIndicator, INDICATOR_GAP, indicatorPlace, indicatorText, overlayParts } from './ghost-indicator';

// The owner's 14-inch MacBook Pro: 1512 by 982 points; its notch is about 185 points wide and 32 tall.
const MBP_NOTCH = { x: 664, width: 185, height: 32 };

describe('ghost indicator', () => {
  it('is the only thing the overlay draws in Ghost mode', () => {
    expect(overlayParts('ghost')).toEqual({ ring: false, banner: false, cursor: false, outline: false, caption: false, indicator: true });
    const watch = overlayParts('watch');
    expect(watch.indicator).toBe(false);
    expect(watch.ring && watch.banner && watch.cursor).toBe(true);
  });

  it('sits right under the notch, or at the top centre without one', () => {
    const under = indicatorPlace(1512, MBP_NOTCH);
    expect(under.top).toBe(32 + INDICATOR_GAP);
    expect(under.left).toBe(Math.round(664 + 185 / 2));
    expect(under.transform).toBe('translateX(-50%)');
    const plain = indicatorPlace(1920, null);
    expect(plain.left).toBe(960);
    expect(plain.top).toBeLessThan(12);
  });

  it('names the app in use, and what it waits for', () => {
    const html = renderToStaticMarkup(<GhostIndicator app="Safari" appId="com.apple.Safari" onStop={() => {}} />);
    expect(html).toContain('Safari');
    expect(html).toContain('Flow is working in Safari');
    expect(html).toContain('Stop Flow');
    expect(html).not.toContain('Use it now');
    const waiting = renderToStaticMarkup(<GhostIndicator app="Mail" waitingFor="Safari" waitingForId="com.apple.Safari" onStop={() => {}} onUseNow={() => {}} />);
    expect(waiting).toContain('Waiting for Safari');
    expect(waiting).toContain('Use it now');
    expect(indicatorText({ client: 'Claude Code', app: 'Keynote' })).toBe('Claude Code is using Flow in Keynote');
    expect(indicatorText({})).toBe('Flow is working in the background');
  });
});

describe('ghost and rogue warning', () => {
  it('shows when both are on and says the risk in plain words', () => {
    const text = ghostRogueWarning('ghost', 'rogue');
    expect(text).toContain('does not stop to ask');
    expect(text).toContain('you may not see what it did until it is done');
    expect(text).not.toMatch(/autonomous|unattended|execute/i);
    expect(ghostRogueWarning('ghost', 'rogue', 'clients')).toContain('Other agents');
    expect(renderToStaticMarkup(<GhostRogueWarning execution="ghost" permission="rogue" />)).toContain('data-ghost-rogue');
  });

  it('does not show otherwise', () => {
    for (const [execution, permission] of [
      ['watch', 'rogue'],
      ['ghost', 'auto'],
      ['ghost', 'manual'],
      ['ghost', 'custom'],
      ['watch', 'auto'],
    ] as const) {
      expect(ghostRogueWarning(execution, permission)).toBeNull();
      expect(renderToStaticMarkup(<GhostRogueWarning execution={execution} permission={permission} />)).not.toContain('data-ghost-rogue');
    }
  });
});

describe('ghost and rogue warning on the indicator', () => {
  it('shows under the indicator when the run has both, in the same plain words', () => {
    const text = ghostRogueWarning('ghost', 'rogue')!;
    const html = renderToStaticMarkup(<GhostIndicator app="Mail" warning={text} onStop={() => {}} />);
    expect(html).toContain('data-ghost-rogue');
    expect(html).toContain('does not stop to ask');
    expect(renderToStaticMarkup(<GhostIndicator app="Mail" onStop={() => {}} />)).not.toContain('data-ghost-rogue');
  });
});
