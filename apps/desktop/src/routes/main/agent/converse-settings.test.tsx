// Listening while Flow works and spoken progress, in Settings, Agent, Permissions (src-tauri converse.rs):
// listening on and spoken progress off by default, and neither changeable before the settings have loaded.
//   pnpm --filter @flowship/desktop exec vitest run converse-settings
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { mockBridge } from '@/bridge/mock';
import { ConverseSwitches, LISTEN_LINE, PROGRESS_LINE } from './converse-settings';

const noop = () => undefined;
const switches = (html: string) => html.match(/<button[^>]*role="switch"[^>]*>/g) ?? [];

describe('the switches for talking to Flow while it works', () => {
  it('listen by default and keep progress quiet', async () => {
    const settings = await mockBridge.settings.get();
    expect(settings.agentListenDuringTasks).toBe(true);
    expect(settings.agentSpokenProgress).toBe(false);
    const html = renderToStaticMarkup(<ConverseSwitches listen={settings.agentListenDuringTasks} progress={settings.agentSpokenProgress} ready onListen={noop} onProgress={noop} />);
    const [listen, progress] = switches(html);
    expect(listen).toContain('aria-checked="true"');
    expect(progress).toContain('aria-checked="false"');
    expect(html).toContain('Spoken progress');
    // Says that the voice stays on the Mac, and how to stop and pause by voice.
    expect(LISTEN_LINE).toContain('on this Mac');
    expect(LISTEN_LINE).toMatch(/stop.*wait.*go on/);
    expect(PROGRESS_LINE.length).toBeGreaterThan(20);
    expect(`${LISTEN_LINE}${PROGRESS_LINE}`).not.toContain(String.fromCharCode(0x2014));
  });

  it('save through the settings', async () => {
    const next = await mockBridge.settings.set({ agentListenDuringTasks: false, agentSpokenProgress: true });
    expect(next.agentListenDuringTasks).toBe(false);
    expect(next.agentSpokenProgress).toBe(true);
    await mockBridge.settings.set({ agentListenDuringTasks: true, agentSpokenProgress: false });
  });

  it('cannot be changed before the settings have loaded', () => {
    const html = renderToStaticMarkup(<ConverseSwitches listen progress={false} ready={false} onListen={noop} onProgress={noop} />);
    for (const tag of switches(html)) expect(tag).toContain(' disabled=""');
  });
});
