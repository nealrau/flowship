/*
 * The bridge for the Chrome extension and MCP setup (ideas 12 and 13). Owner: builder-browser.
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/browser.rs, camelCase JSON, same defaults), the events
 * it sends to the webviews, its commands, and both implementations of them.
 */
import { invoke } from '@tauri-apps/api/core';

export interface BrowserSettings {
  /** The person clicked Connect Chrome: FlowShip registered its connection with Chrome and listens for the extension. */
  chromeEnabled: boolean;
  /** Developer switch: an unpacked copy of the extension may connect although the Web Store version exists. */
  allowUnpacked: boolean;
}

export const browserDefaults: BrowserSettings = { chromeEnabled: false, allowUnpacked: false };

/** Events this area sends to the webviews: name to payload. */
// eslint-disable-next-line @typescript-eslint/no-empty-object-type
export interface BrowserEvents {}

/** The agent apps FlowShip can set up with one click. */
export type McpClientId = 'claude-code' | 'claude-desktop' | 'codex';

/** One agent app and whether its config starts the Flow server inside this app. */
export interface McpConnection {
  client: McpClientId;
  /** "Claude Code" and so on. */
  title: string;
  /** FlowShip's own entry is in the app's config and starts this app's server. */
  connected: boolean;
  /** The app's config has a flow entry that the person set up themselves. A plain connect leaves it as it is. */
  yours: boolean;
  /** The config file the one click edits. */
  path: string;
  /** One plain sentence: what happened, or what to do next. */
  message: string;
  /** What a click will do, said before the click: the program it may run and the file it edits. */
  willDo: string;
}

/** Where Chrome stands. */
export interface ChromeStatus {
  /** Connect Chrome was clicked. */
  enabled: boolean;
  /** The extension is connected right now. */
  connected: boolean;
  chromeInstalled: boolean;
  /** FlowShip's connection file is in place for Chrome. */
  hostRegistered: boolean;
  extensionId: string;
  /** The extension's Chrome Web Store page, once it is published. */
  storeUrl: string | null;
  /** No Web Store version yet: only an unpacked copy (built with the key in the repository) can connect. */
  unpackedOnly: boolean;
  /** The developer switch is on. */
  allowUnpacked: boolean;
  /** One plain sentence about where things stand. */
  message: string;
}

/** Commands of this area, as `bridge.browser`. */
export interface BrowserBridge {
  /** Where Chrome stands: off, waiting for the extension, or connected. */
  chromeStatus(): Promise<ChromeStatus>;
  /** Connect Chrome: registers FlowShip's connection with Chrome and listens for the extension. */
  chromeConnect(): Promise<ChromeStatus>;
  /** Takes the connection away from Chrome again. */
  chromeDisconnect(): Promise<ChromeStatus>;
  /** The developer switch: let an unpacked copy of the extension connect although the Web Store version exists. */
  chromeAllowUnpacked(allow: boolean): Promise<ChromeStatus>;
  /** Sets an agent app up to use Flow: the same as `flowship-mcp install --client ...`. Safe to run twice. Turning on "Let other agents use Flow" is the caller's part of the same click. A flow entry the person made is left as it is unless `replace` is true, which keeps it in a copy of the file. */
  connectClient(client: McpClientId, replace?: boolean): Promise<McpConnection>;
  /** Takes FlowShip's own entry out of the agent app's config; after a replace, the person's entry comes back. Everything else in the config stays. */
  disconnectClient(client: McpClientId): Promise<McpConnection>;
  /** Each agent app's state, in the order the screen shows them. */
  connections(): Promise<McpConnection[]>;
}

/** Native: each method calls a Tauri command (snake_case) in src-tauri. */
export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const browserTauri: BrowserBridge = {
  chromeStatus: () => call('browser_chrome_status'),
  chromeConnect: () => call('browser_chrome_connect'),
  chromeDisconnect: () => call('browser_chrome_disconnect'),
  chromeAllowUnpacked: (allow) => call('browser_chrome_allow_unpacked', { allow }),
  connectClient: (client, replace = false) => call('mcp_connect', { client, replace }),
  disconnectClient: (client) => call('mcp_disconnect', { client }),
  connections: () => call('mcp_connections'),
};

const MOCK_APPS: Record<McpClientId, { title: string; path: string }> = {
  'claude-code': { title: 'Claude Code', path: '~/.claude.json' },
  'claude-desktop': { title: 'Claude Desktop', path: '~/Library/Application Support/Claude/claude_desktop_config.json' },
  codex: { title: 'Codex', path: '~/.codex/config.toml' },
};
/** What the click says it will do, as the native side does. */
const mockWillDo = (client: McpClientId): string =>
  client === 'claude-code'
    ? `FlowShip will run claude mcp add, Claude Code's own command. If that does not work, it edits ${MOCK_APPS[client].path} instead.`
    : `FlowShip will edit ${MOCK_APPS[client].path}.`;
const MOCK_RESTART: Record<McpClientId, string> = {
  'claude-code': 'Start a new Claude Code session to use it.',
  'claude-desktop': 'Quit and reopen Claude Desktop to use it.',
  codex: 'Start a new Codex session to use it.',
};

/** Browser preview: answers from memory, so every screen works in a plain browser. `yours` lists the apps that start with a flow entry the person made by hand. */
export function browserMock(_emit: <K extends keyof BrowserEvents>(event: K, payload: BrowserEvents[K]) => void, options: { yours?: McpClientId[] } = {}): BrowserBridge {
  const connected = new Set<McpClientId>();
  const yours = new Set<McpClientId>(options.yours ?? []);
  const replaced = new Set<McpClientId>();
  let chrome = false;
  let unpacked = false;
  const chromeNow = (): ChromeStatus => ({
    enabled: chrome,
    connected: false,
    chromeInstalled: true,
    hostRegistered: chrome,
    extensionId: 'gibhhbigkpclpjpanjagojaapjdibdkm',
    storeUrl: null,
    unpackedOnly: true,
    allowUnpacked: unpacked,
    message: chrome ? 'Waiting for the extension. Install it in Chrome and open Chrome.' : 'Chrome is not connected.',
  });
  const entry = (client: McpClientId, message?: string): McpConnection => {
    const app = MOCK_APPS[client];
    const on = connected.has(client);
    const mine = yours.has(client);
    const idle = mine ? `${app.title} has a flow entry that you set up yourself. FlowShip leaves it as it is.` : `${app.title} is not connected yet.`;
    return { client, title: app.title, connected: on, yours: mine, path: app.path, message: message ?? (on ? `${app.title} starts Flow from this app.` : idle), willDo: mockWillDo(client) };
  };
  const order = Object.keys(MOCK_APPS) as McpClientId[];
  return {
    chromeStatus: async () => chromeNow(),
    chromeConnect: async () => {
      chrome = true;
      return chromeNow();
    },
    chromeDisconnect: async () => {
      chrome = false;
      return chromeNow();
    },
    chromeAllowUnpacked: async (allow) => {
      unpacked = allow;
      return chromeNow();
    },
    connectClient: async (client, replace = false) => {
      const { title, path } = MOCK_APPS[client];
      if (yours.has(client) && !replace) return entry(client, `${title} already has a flow entry that you set up yourself (${path}). It was left as it is.`);
      const already = connected.has(client);
      connected.add(client);
      if (yours.has(client)) {
        replaced.add(client);
        yours.delete(client);
        return entry(client, `Replaced the flow entry you set up yourself in ${title} (${path}) with FlowShip's. ${MOCK_RESTART[client]} Your entry is kept in a copy of the file, and uninstall puts it back.`);
      }
      return entry(client, already ? `${title} already has flow set up (${path}). Nothing changed.` : `Added flow to ${title} (${path}). ${MOCK_RESTART[client]}`);
    },
    disconnectClient: async (client) => {
      const { title, path } = MOCK_APPS[client];
      if (yours.has(client)) return entry(client, `${title} has a flow entry that FlowShip did not set up, or that was changed since (${path}). It was left as it is.`);
      const had = connected.delete(client);
      if (had && replaced.delete(client)) {
        yours.add(client);
        return entry(client, `Put the flow entry you set up yourself back in ${title} (${path}).`);
      }
      return entry(client, had ? `Removed flow from ${title} (${path}).` : `${title} has no flow entry (${path}). Nothing changed.`);
    },
    connections: async () => order.map((c) => entry(c)),
  };
}
