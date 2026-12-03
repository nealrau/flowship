/**
 * Setup instructions for connecting other agents to Flow through MCP (D72), shown in Settings.
 * One place for the commands so the app, the README, and docs/submit-plugin.md agree.
 * The server path comes from bridge.mcp.serverPath() so a moved app still gets correct commands.
 */
import brand from '../../../../brand.json';

/** The MCP server name agents see; its tools appear namespaced, for example mcp__flow__press in Claude Code. */
export const MCP_SERVER_NAME = brand.assistantName.toLowerCase();

/** The Claude Code plugin and marketplace names, from the repository's .claude-plugin files. */
export const PLUGIN_NAME = brand.name.toLowerCase();

export interface SetupRecipe {
  id: 'claude-code-plugin' | 'claude-code' | 'codex-plugin' | 'codex' | 'claude-desktop' | 'vscode' | 'grok-build';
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
      id: 'codex-plugin',
      title: 'Codex plugin',
      line: 'Adds the FlowShip marketplace; then install FlowShip from the Plugins Directory in the ChatGPT desktop app or from /plugins in Codex.',
      commands: [`codex plugin marketplace add ${brand.repo}`],
    },
    {
      id: 'codex',
      title: 'Codex',
      line: 'Run the command, or add the lines to your Codex config. The longer tool timeout leaves time for FlowShip to ask you.',
      commands: [`codex mcp add ${name} -- "${serverPath}"`],
      file: {
        path: '~/.codex/config.toml',
        language: 'toml',
        snippet: `[mcp_servers.${name}]\ncommand = "${serverPath}"\nstartup_timeout_sec = 20\ntool_timeout_sec = 180`,
      },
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
    {
      id: 'vscode',
      title: 'VS Code',
      line: 'For GitHub Copilot in VS Code. Add this to the Copilot MCP config, then reload the window.',
      file: {
        path: '~/.copilot/mcp-config.json',
        language: 'json',
        snippet: JSON.stringify({ mcpServers: { [name]: { type: 'stdio', command: serverPath } } }, null, 2),
      },
    },
    {
      id: 'grok-build',
      title: 'Grok Build (Cursor)',
      line: 'Cursor is now Grok Build. Add this to its MCP config, then restart it.',
      file: {
        path: '~/.cursor/mcp.json',
        language: 'json',
        snippet: JSON.stringify({ mcpServers: { [name]: { type: 'stdio', command: serverPath } } }, null, 2),
      },
    },
  ];
}

export type SetupGroupId = 'claude' | 'openai' | 'other';

export interface SetupOption extends SetupRecipe {
  /** Short label for the group's switch, such as Plugin, Server, or Desktop. */
  short: string;
}

/**
 * The recipes grouped by app family: one card each, with a mark and a switch between ways to connect.
 * The marks are FlowShip's own original pixel icons. Vendor logos are never redrawn or bundled;
 * the names identify the apps.
 */
export interface SetupGroup {
  id: SetupGroupId;
  title: string;
  /** Which apps the group covers. */
  line: string;
  /** FlowShip's own mark for the group (an icon name in packages/ui). */
  icon: 'client-claude' | 'client-openai' | 'client-other';
  options: SetupOption[];
}

export function setupGroups(serverPath: string): SetupGroup[] {
  const recipes = setupRecipes(serverPath);
  const option = (id: SetupRecipe['id'], short: string): SetupOption => {
    const recipe = recipes.find((r) => r.id === id);
    if (!recipe) throw new Error(`no setup recipe ${id}`);
    return { ...recipe, short };
  };
  return [
    {
      id: 'claude',
      title: 'Claude',
      line: 'Claude Code and Claude Desktop',
      icon: 'client-claude',
      options: [option('claude-code-plugin', 'Plugin'), option('claude-code', 'Server'), option('claude-desktop', 'Desktop')],
    },
    {
      id: 'openai',
      title: 'ChatGPT and Codex',
      line: 'Codex in the terminal and in the ChatGPT desktop app',
      icon: 'client-openai',
      options: [option('codex-plugin', 'Plugin'), option('codex', 'Server')],
    },
    {
      id: 'other',
      title: 'Other apps',
      line: 'VS Code with GitHub Copilot, and Grok Build',
      icon: 'client-other',
      options: [option('vscode', 'VS Code'), option('grok-build', 'Grok Build')],
    },
  ];
}
