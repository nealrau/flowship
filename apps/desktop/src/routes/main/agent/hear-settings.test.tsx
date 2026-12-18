// Flow hearing the Mac's sound, in Settings, Agent, Permissions (src-tauri agent/hear.rs):
// on by default, saved through the settings area, and not changeable before the settings have loaded.
//   pnpm --filter @flowship/desktop exec vitest run hear-settings
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { mockBridge } from '@/bridge/mock';
import { hearDefaults } from '@/bridge/areas/hear';
import { HEAR_LABEL, HEAR_LINE, HearSwitch } from './hear-settings';

const noop = () => undefined;
const switches = (html: string) => html.match(/<button[^>]*role="switch"[^>]*>/g) ?? [];

describe("the switch for Flow hearing the Mac's sound", () => {
  it('is on by default and says the sound stays on the Mac', async () => {
    expect(hearDefaults.macSound).toBe(true);
    const settings = await mockBridge.settings.get();
    expect(settings.hear.macSound).toBe(true);
    const html = renderToStaticMarkup(<HearSwitch on={settings.hear.macSound} ready onChange={noop} />);
    const [hear] = switches(html);
    expect(hear).toContain('aria-checked="true"');
    expect(html).toContain("can hear your Mac&#x27;s sound");
    expect(HEAR_LABEL).toMatch(/hear your Mac's sound$/);
    expect(HEAR_LINE).toContain('stays on this Mac');
    expect(HEAR_LINE).toContain('never saved');
    expect(`${HEAR_LABEL}${HEAR_LINE}`).not.toContain(String.fromCharCode(0x2014));
  });

  it('saves through the settings', async () => {
    const next = await mockBridge.settings.set({ hear: { macSound: false } });
    expect(next.hear.macSound).toBe(false);
    const back = await mockBridge.settings.set({ hear: { macSound: true } });
    expect(back.hear.macSound).toBe(true);
  });

  it('cannot be changed before the settings have loaded', () => {
    const html = renderToStaticMarkup(<HearSwitch on ready={false} onChange={noop} />);
    for (const tag of switches(html)) expect(tag).toContain(' disabled=""');
  });
});
