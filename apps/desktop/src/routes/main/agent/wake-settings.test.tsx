// Idea 1, L13: where FlowShip cannot tell that the screen is locked, the
// switch for listening without a key is off, cannot be turned on, and one
// line says why.
//   pnpm --filter @flowship/desktop exec vitest run wake-settings
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ListenSwitch } from './wake-settings';

const noop = () => undefined;
const REASON = 'Not available on this computer yet: FlowShip cannot tell here when the screen is locked.';
const switchTag = (html: string) => html.match(/<button[^>]*role="switch"[^>]*>/)?.[0] ?? '';

describe('the switch for listening without a key', () => {
  it('is off and disabled with the reason where the lock check is missing', () => {
    // The user had turned it on in settings: it still shows off, and cannot be changed.
    const html = renderToStaticMarkup(<ListenSwitch on ready availability={{ available: false, reason: REASON }} wakeWord="Hey Flow" onChange={noop} />);
    expect(html).toContain(REASON);
    expect(switchTag(html)).toContain(' disabled=""');
    expect(switchTag(html)).toContain('aria-checked="false"');
  });

  it('works, with no reason line, where the lock check exists', () => {
    const html = renderToStaticMarkup(<ListenSwitch on ready availability={{ available: true, reason: null }} wakeWord="Hey Flow" onChange={noop} />);
    expect(switchTag(html)).not.toContain(' disabled=""');
    expect(switchTag(html)).toContain('aria-checked="true"');
    expect(html).not.toContain('Not available');
    expect(html).toContain('listens for “Hey Flow”');
  });

  it('stays off until the app has answered', () => {
    const html = renderToStaticMarkup(<ListenSwitch on ready availability={null} wakeWord="Hey Flow" onChange={noop} />);
    expect(switchTag(html)).toContain(' disabled=""');
    expect(switchTag(html)).toContain('aria-checked="false"');
  });
});
