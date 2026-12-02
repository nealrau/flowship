/**
 * Setup instructions for connecting other agents to Flow through MCP (D72), shown in Settings.
 * One place for the commands so the app, the README, and docs/submit-plugin.md agree.
 * The server path comes from bridge.mcp.serverPath() so a moved app still gets correct commands.
 */
import brand from '../../../../brand.json';

/** The MCP server name agents see; tools appear as flow_screen, flow_press, and so on. */
export const MCP_SERVER_NAME = brand.assistantName.toLowerCase();

/** The Claude Code plugin and marketplace names, from the repository's .claude-plugin files. */
export const PLUGIN_NAME = brand.name.toLowerCase();

export interface SetupRecipe {
  id: 'claude-code-plugin' | 'claude-code' | 'codex' | 'claude-desktop';
  title: string;
  /** One line on when to use this one. */
  line: string;
  /** Shell commands, one per entry, each copyable on its own. */
  commands?: string[];
  /** A config file and the snippet to add to it. */
  file?: { path: string; language: 'json' | 'toml'; snippet: string };
}

export function setupRecipes(serverPath: string): SetupRecipe[] {
  const name = MCP_SERVER_NAME;
  return [
    {
      id: 'claude-code-plugin',
      title: 'Claude Code plugin',
      line: 'Adds Flow and a skill that teaches Claude Code to use it well.',
      commands: [`claude plugin marketplace add ${brand.repo}`, `claude plugin install ${PLUGIN_NAME}@${PLUGIN_NAME}`],
    },
    {
      id: 'claude-code',
      title: 'Claude Code, server only',
      line: 'Just the tools, for every project on this Mac.',
      commands: [`claude mcp add --transport stdio --scope user ${name} -- "${serverPath}"`],
    },
    {
      id: 'codex',
      title: 'Codex',
      line: 'Run the command, or add the lines to your Codex config.',
      commands: [`codex mcp add ${name} -- "${serverPath}"`],
      file: { path: '~/.codex/config.toml', language: 'toml', snippet: `[mcp_servers.${name}]\ncommand = "${serverPath}"` },
    },
    {
      id: 'claude-desktop',
      title: 'Claude Desktop',
      line: 'Add this to the Claude Desktop config file, then restart Claude Desktop.',
      file: {
        path: '~/Library/Application Support/Claude/claude_desktop_config.json',
        language: 'json',
        snippet: JSON.stringify({ mcpServers: { [name]: { command: serverPath } } }, null, 2),
      },
    },
  ];
}
