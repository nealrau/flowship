/**
 * One-click connect for agent apps (idea 13). The click sets the app up (the same
 * work as `flowship-mcp install`) and turns on "Let other agents use Flow", so
 * there is nothing else to find in Settings. Kept apart from React so a test can run it.
 */
import type { McpClientId, McpConnection } from '@/bridge/areas/browser';

export interface ConnectDeps {
  connect(client: McpClientId, replace?: boolean): Promise<McpConnection>;
  disconnect(client: McpClientId): Promise<McpConnection>;
  /** Turns on "Let other agents use Flow" (a no-op when it already is on). */
  enable(): Promise<void>;
}

/**
 * Sets the app up, then turns the setting on. The setting is touched only when the setup worked. A flow entry
 * the person made is left as it is (the result says `yours`) unless `replace` is true, which is its own click.
 */
export async function connectAndEnable(client: McpClientId, deps: ConnectDeps, replace = false): Promise<McpConnection> {
  const result = await deps.connect(client, replace);
  if (result.connected) await deps.enable();
  return result;
}

/** Takes Flow out of the app's config. The setting stays as the person left it: other apps may use it. */
export async function disconnect(client: McpClientId, deps: ConnectDeps): Promise<McpConnection> {
  return deps.disconnect(client);
}

/** Which kind of mark the app gets: Claude and OpenAI take their own, as in the setup cards. */
export const CLIENT_MARK: Record<McpClientId, 'client-claude' | 'client-openai'> = {
  'claude-code': 'client-claude',
  'claude-desktop': 'client-claude',
  codex: 'client-openai',
};

/** The words under each app's name when it is not connected yet. */
export const CLIENT_LINE: Record<McpClientId, string> = {
  'claude-code': 'The terminal app. Adds Flow for every project.',
  'claude-desktop': 'The Claude app on your Mac.',
  codex: 'Codex in the terminal and in the ChatGPT app.',
};
