// Settings, Other agents (idea 13): a one-click connect for Claude Code, Claude Desktop and Codex,
// and the click that also turns on "Let other agents use Flow". Rendered as static markup, since
// the test runs without a browser.
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { browserMock, type ChromeStatus, type McpClientId, type McpConnection } from '@/bridge/areas/browser';
import { connectAndEnable, type ConnectDeps } from '@/lib/mcp-connect';
import { ChromeCard, ConnectClients } from './connect-clients';

const PATHS: Record<McpClientId, string> = { 'claude-code': '/Users/sam/.claude.json', 'claude-desktop': '/Users/sam/Library/Application Support/Claude/claude_desktop_config.json', codex: '/Users/sam/.codex/config.toml' };
const sample = (over: Partial<Record<McpClientId, boolean>> = {}, yours: McpClientId[] = []): McpConnection[] =>
  (['claude-code', 'claude-desktop', 'codex'] as const).map((client) => ({
    client,
    title: { 'claude-code': 'Claude Code', 'claude-desktop': 'Claude Desktop', codex: 'Codex' }[client],
    connected: over[client] ?? false,
    yours: yours.includes(client),
    path: PATHS[client],
    message: over[client] ? 'Starts Flow from this app.' : 'Not connected yet.',
    willDo:
      client === 'claude-code'
        ? `FlowShip will run claude mcp add, Claude Code's own command. If that does not work, it edits ${PATHS[client]} instead.`
        : `FlowShip will edit ${PATHS[client]}.`,
  }));

describe('other agents: one-click connect', () => {
  it('shows a Connect button for Claude Code, Claude Desktop and Codex', () => {
    const html = renderToStaticMarkup(<ConnectClients connections={sample()} onConnect={() => {}} onDisconnect={() => {}} />);
    for (const title of ['Claude Code', 'Claude Desktop', 'Codex']) {
      expect(html).toContain(`aria-label="Connect ${title}"`);
      expect(html).toContain(title);
    }
    expect(html.match(/>Connect</g)?.length).toBe(3);
    expect(html).not.toContain('Disconnect');
  });

  it('says which apps are connected and offers to disconnect only those', () => {
    const html = renderToStaticMarkup(<ConnectClients connections={sample({ codex: true })} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(html).toContain('aria-label="Disconnect Codex"');
    expect(html).toContain('aria-label="Connect Claude Code"');
    expect(html).not.toContain('aria-label="Connect Codex"');
    expect(html).toContain('Connected');
  });

  it('blocks the other buttons while one app is being connected, and shows a failure in words', () => {
    const html = renderToStaticMarkup(
      <ConnectClients connections={sample()} busy="codex" notice={{ kind: 'error', text: 'The config file is not valid JSON, so it was left alone.' }} onConnect={() => {}} onDisconnect={() => {}} />,
    );
    expect(html).toContain('left alone');
    expect(html.match(/disabled=""/g)?.length).toBeGreaterThanOrEqual(3);
  });

  it('says before the click what it will run and which file it will edit, and names the file', () => {
    const html = renderToStaticMarkup(<ConnectClients connections={sample()} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(html).toContain('FlowShip will run claude mcp add');
    expect(html).toContain('/Users/sam/.claude.json');
    expect(html).toContain('FlowShip will edit /Users/sam/Library/Application Support/Claude/claude_desktop_config.json');
    expect(html).toContain('FlowShip will edit /Users/sam/.codex/config.toml');
    // A plain connect keeps no copy of the file (only Replace keeps the person's entry in one), so none is promised.
    expect(html).not.toContain('A copy of the file is kept first');
  });

  it('shows a flow entry the person made as already set up by them, with Replace as its own clearly worded button', () => {
    const html = renderToStaticMarkup(<ConnectClients connections={sample({}, ['codex'])} onConnect={() => {}} onReplace={() => {}} onDisconnect={() => {}} />);
    expect(html).toContain('Already set up by you');
    expect(html).toContain("Codex has a flow entry that you wrote. FlowShip leaves it as it is");
    expect(html).toContain('aria-label="Replace your own flow entry in Codex with FlowShip&#x27;s"');
    expect(html).toContain('Replace with FlowShip&#x27;s');
    expect(html).toContain('Your entry is kept in a copy of the file, and Disconnect puts it back');
    // That app offers Replace, not Connect; the others still offer Connect.
    expect(html).not.toContain('aria-label="Connect Codex"');
    expect(html).toContain('aria-label="Connect Claude Code"');
    expect(html).toContain('aria-label="Connect Claude Desktop"');
    expect(html.match(/>Replace with /g)?.length).toBe(1);
    // It still names the file before the click.
    expect(html).toContain('/Users/sam/.codex/config.toml');
  });

  it('Replace needs its own handler: without one the button is off', () => {
    const html = renderToStaticMarkup(<ConnectClients connections={sample({}, ['codex'])} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(/<button[^>]*disabled=""[^>]*aria-label="Replace your own flow entry in Codex/.test(html)).toBe(true);
  });

  it('a plain click never asks to replace, and the Replace click does', async () => {
    const calls: Array<[McpClientId, boolean | undefined]> = [];
    const deps: ConnectDeps = {
      connect: vi.fn(async (client, replace) => {
        calls.push([client, replace]);
        return { ...sample({ [client]: true })[2]!, client };
      }),
      disconnect: vi.fn(),
      enable: vi.fn(async () => {}),
    };
    await connectAndEnable('codex', deps);
    await connectAndEnable('codex', deps, true);
    expect(calls).toEqual([
      ['codex', false],
      ['codex', true],
    ]);
  });

  it('the click connects the app and turns on the setting, in that order', async () => {
    const order: string[] = [];
    const deps: ConnectDeps = {
      connect: vi.fn(async (client) => {
        order.push(`connect ${client}`);
        return { ...sample({ codex: true })[2]! };
      }),
      disconnect: vi.fn(),
      enable: vi.fn(async () => {
        order.push('enable');
      }),
    };
    const result = await connectAndEnable('codex', deps);
    expect(result.connected).toBe(true);
    expect(order).toEqual(['connect codex', 'enable']);
  });

  it('leaves the setting alone when the entry is the person\'s and was left as it is', async () => {
    const enable = vi.fn(async () => {});
    const left: McpConnection = { ...sample({}, ['codex'])[2]!, message: 'Codex already has a flow entry that you set up yourself. It was left as it is.' };
    const deps: ConnectDeps = { connect: async () => left, disconnect: vi.fn(), enable };
    const result = await connectAndEnable('codex', deps);
    expect(result.yours && !result.connected).toBe(true);
    expect(enable).not.toHaveBeenCalled();
  });

  it('leaves the setting alone when the connect did not work', async () => {
    const enable = vi.fn(async () => {});
    const deps: ConnectDeps = { connect: async () => sample()[0]!, disconnect: vi.fn(), enable };
    expect((await connectAndEnable('claude-code', deps)).connected).toBe(false);
    expect(enable).not.toHaveBeenCalled();
    const failing: ConnectDeps = { connect: async () => Promise.reject(new Error('nope')), disconnect: vi.fn(), enable };
    await expect(connectAndEnable('codex', failing)).rejects.toThrow('nope');
    expect(enable).not.toHaveBeenCalled();
  });

  it('the browser preview connects, reports, and disconnects each app', async () => {
    const mock = browserMock(() => {});
    expect((await mock.connections()).map((c) => c.client)).toEqual(['claude-code', 'claude-desktop', 'codex']);
    expect((await mock.connectClient('claude-desktop')).connected).toBe(true);
    expect((await mock.connectClient('claude-desktop')).message).toContain('Nothing changed');
    expect((await mock.connections()).filter((c) => c.connected).map((c) => c.client)).toEqual(['claude-desktop']);
    expect((await mock.disconnectClient('claude-desktop')).connected).toBe(false);
  });

  it('the browser preview leaves a hand-made entry alone, replaces it on request, and puts it back', async () => {
    const mock = browserMock(() => {}, { yours: ['codex'] });
    const start = (await mock.connections()).find((c) => c.client === 'codex')!;
    expect(start.yours).toBe(true);
    expect(start.connected).toBe(false);
    expect(start.willDo).toContain('~/.codex/config.toml');
    const left = await mock.connectClient('codex');
    expect(left.yours && !left.connected).toBe(true);
    expect(left.message).toContain('It was left as it is');
    expect((await mock.disconnectClient('codex')).yours).toBe(true);
    const replaced = await mock.connectClient('codex', true);
    expect(replaced.connected && !replaced.yours).toBe(true);
    expect(replaced.message).toContain('Replaced the flow entry you set up yourself');
    const back = await mock.disconnectClient('codex');
    expect(back.yours && !back.connected).toBe(true);
    expect(back.message).toContain('Put the flow entry you set up yourself back');
  });

  it('Chrome has its own Connect Chrome button, and says what to do while it waits for the extension', () => {
    const off: ChromeStatus = { enabled: false, connected: false, chromeInstalled: true, hostRegistered: false, extensionId: 'abc', storeUrl: null, unpackedOnly: true, allowUnpacked: false, message: 'Chrome is not connected.' };
    const html = renderToStaticMarkup(<ChromeCard status={off} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(html).toContain('aria-label="Connect Chrome"');
    expect(html).toContain('Not connected');
    const waiting = renderToStaticMarkup(<ChromeCard status={{ ...off, enabled: true, message: 'Waiting for the extension.' }} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(waiting).toContain('aria-label="Disconnect Chrome"');
    expect(waiting).toContain('Waiting for the extension');
    expect(waiting).toContain('not in the Chrome Web Store yet');
    expect(waiting).toContain('Anyone can make a copy that Chrome treats as the same extension');
    expect(waiting).toContain('only while you are testing');
    const published = renderToStaticMarkup(<ChromeCard status={{ ...off, enabled: true, unpackedOnly: false, storeUrl: 'https://chromewebstore.google.com/detail/abc' }} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(published).toContain('https://chromewebstore.google.com/detail/abc');
    expect(published).not.toContain('Anyone can make a copy that Chrome treats as the same extension');
    const on = renderToStaticMarkup(<ChromeCard status={{ ...off, enabled: true, connected: true, unpackedOnly: false, message: 'Chrome is connected.' }} onConnect={() => {}} onDisconnect={() => {}} />);
    expect(on).toContain('Connected');
    expect(on).not.toContain('Web Store');
  });

  it('says where the page text goes, and offers the developer switch only when the store copy exists', () => {
    const base: ChromeStatus = { enabled: true, connected: false, chromeInstalled: true, hostRegistered: true, extensionId: 'abc', storeUrl: 'https://chromewebstore.google.com/detail/abc', unpackedOnly: false, allowUnpacked: false, message: 'Waiting.' };
    const store = renderToStaticMarkup(<ChromeCard status={base} onConnect={() => {}} onDisconnect={() => {}} onAllowUnpacked={() => {}} />);
    expect(store).toContain('Also allow the developer copy');
    const early = renderToStaticMarkup(<ChromeCard status={{ ...base, unpackedOnly: true, storeUrl: null }} onConnect={() => {}} onDisconnect={() => {}} onAllowUnpacked={() => {}} />);
    expect(early).not.toContain('Also allow the developer copy');
  });

  it('the browser preview connects and disconnects Chrome', async () => {
    const mock = browserMock(() => {});
    expect((await mock.chromeStatus()).enabled).toBe(false);
    expect((await mock.chromeConnect()).enabled).toBe(true);
    expect((await mock.chromeDisconnect()).enabled).toBe(false);
    expect((await mock.chromeAllowUnpacked(true)).allowUnpacked).toBe(true);
  });
});
