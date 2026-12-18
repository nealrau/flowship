// Obvious mode's switch in Settings, Agent, Permissions (docs/obvious-mode.md):
// on by default, off when the person turned it off, and not changeable before
// the settings have loaded.
//   pnpm --filter @flowship/desktop exec vitest run obvious-settings
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { mockBridge } from '@/bridge/mock';
import { OBVIOUS_LABEL, ObviousSwitch } from './obvious-settings';

const noop = () => undefined;
const switchTag = (html: string) => html.match(/<button[^>]*role="switch"[^>]*>/)?.[0] ?? '';

describe('the Obvious mode switch', () => {
  it('is on by default', async () => {
    const settings = await mockBridge.settings.get();
    expect(settings.obviousMode).toBe(true);
    const html = renderToStaticMarkup(<ObviousSwitch on={settings.obviousMode} ready onChange={noop} />);
    expect(html).toContain(OBVIOUS_LABEL);
    expect(switchTag(html)).toContain('aria-checked="true"');
    expect(switchTag(html)).not.toContain(' disabled=""');
  });

  it('shows off when the person turned it off, and says what it does', () => {
    const html = renderToStaticMarkup(<ObviousSwitch on={false} ready onChange={noop} />);
    expect(switchTag(html)).toContain('aria-checked="false"');
    expect(html).toContain('with no cloud model');
    expect(html).toContain('is never sent');
    expect(html).toContain('your permission mode applies either way');
  });

  it('cannot be changed before the settings have loaded', () => {
    const html = renderToStaticMarkup(<ObviousSwitch on ready={false} onChange={noop} />);
    expect(switchTag(html)).toContain(' disabled=""');
  });
});
