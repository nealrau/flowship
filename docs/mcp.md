# Flow MCP: let other agents use your Mac through FlowShip

Flow MCP lets agent apps such as Claude Code, Codex, and Claude Desktop use your Mac through Flow, the assistant inside FlowShip. The agent reads the front window as a list of buttons, fields, and text, then presses, types, picks menu commands, and opens apps by name. It works with the parts of each app you see, not with guessed pixel positions.

FlowShip stays in charge. The agent asks, and FlowShip does the work.

## Why it goes through FlowShip

macOS gives screen and control permissions to apps you approve, not to the programs an agent starts. When an agent runs a program from a terminal, macOS treats that program as part of the terminal. So the small server the agent starts, `flowship-mcp`, does nothing on its own. It passes each request to the FlowShip app, which:

- uses the Accessibility permission you gave FlowShip,
- shows Flow's cursor, so you can see what is happening,
- applies your permission mode and the hard limits below,
- asks you before a new app can use Flow,
- writes every action to the activity log.

`flowship-mcp` ships inside FlowShip.app. It never starts FlowShip and never acts on your Mac by itself.

## Requirements

- FlowShip for Mac (Apple Silicon, macOS 26 or later), in your Applications folder.
- The Accessibility permission for FlowShip. Screen Recording is optional; only `look` needs it.
- Windows is not supported yet.

## Turn it on and allow an app

1. Open FlowShip.
2. Go to Settings, Other agents, and turn on "Let other agents use Flow". It is off until you turn it on.
3. Connect an agent app (see below).
4. The first time that app uses Flow, FlowShip asks whether to allow it. Click Allow.

FlowShip remembers your answer for each app. You can remove an app's access in Settings, Other agents, at any time.

## Connect an agent app

FlowShip's Settings shows these same steps, with the exact path to the server on your Mac. The commands below use the usual place, `/Applications/FlowShip.app/Contents/MacOS/flowship-mcp`. The server is named `flow`.

### Claude Code plugin

Adds Flow and a skill that teaches Claude Code to use it well.

```sh
claude plugin marketplace add nealrau/flowship
claude plugin install flowship@flowship
```

The plugin starts the server from `/Applications/FlowShip.app`. Plugins work in Claude Code, not in chat apps.

### Claude Code, server only

Just the tools, for every project on this Mac.

```sh
claude mcp add --transport stdio --scope user flow -- "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
```

### Codex plugin

Adds the FlowShip marketplace. Then install FlowShip from the Plugins Directory in the ChatGPT desktop app, or from `/plugins` in Codex.

```sh
codex plugin marketplace add nealrau/flowship
```

### Codex

Run the command, or add the lines to your Codex config.

```sh
codex mcp add flow -- "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
```

In `~/.codex/config.toml`:

```toml
[mcp_servers.flow]
command = "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
startup_timeout_sec = 20
tool_timeout_sec = 180
```

The longer tool timeout leaves time for FlowShip to ask you. An action can wait up to two minutes for your OK.

### Claude Desktop

Add this to `~/Library/Application Support/Claude/claude_desktop_config.json`, then restart Claude Desktop.

```json
{
  "mcpServers": {
    "flow": {
      "command": "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
    }
  }
}
```

### VS Code

For GitHub Copilot in VS Code. Add this to `~/.copilot/mcp-config.json`, then reload the window.

```json
{
  "mcpServers": {
    "flow": {
      "type": "stdio",
      "command": "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
    }
  }
}
```

### Grok Build (Cursor)

Cursor is now Grok Build. Add this to `~/.cursor/mcp.json`, then restart it.

```json
{
  "mcpServers": {
    "flow": {
      "type": "stdio",
      "command": "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
    }
  }
}
```

### Any other MCP app

Add a stdio server named `flow` that runs `/Applications/FlowShip.app/Contents/MacOS/flowship-mcp` with no arguments. It speaks MCP 2025-06-18, 2025-11-25, and 2026-07-28.

## The tools

Agent apps show these with the server's name in front, for example `mcp__flow__press` in Claude Code. "First use" means the first request from a new app waits until you allow that app.

| Tool | What it does | Reads or acts | Can wait for your OK | Refuses |
|---|---|---|---|---|
| `status` | Shows whether FlowShip is ready: the setting, this app's access, permissions, your permission mode, Watch or Ninja, and whether Flow's voice is on. | Reads | Never | Nothing |
| `screen` | Reads the front window as an outline of buttons, fields, and text. Each item has an id the other tools use. | Reads | First use | Never includes what is in a password field |
| `find` | Finds items in the front window by their text or kind, such as button or link. | Reads | First use | Nothing |
| `look` | Takes a picture of the front window or one item and reads its text on your Mac. | Reads | First use | Needs Screen Recording |
| `log` | Lists the app's recent actions through Flow, with what waited for you and what was refused. | Reads | First use | Nothing |
| `press` | Presses a button, link, checkbox, tab, or row. | Acts | Yes, depending on your mode. Always for spending and installs. | Showing or copying passwords. Anything in password apps or password prompts. |
| `type` | Types text into the focused field, the same way dictation does. It does not press Return. | Acts | Yes, for example a line break in a chat app | Password and other secret fields, password apps, terminals |
| `set_value` | Sets a field, slider, pop-up menu, or checkbox directly. | Acts | Yes, for example changes in System Settings | Secure fields, terminals |
| `key` | Presses a key or shortcut, such as Return or Cmd+S. | Acts | Yes, for example Cmd+Q, Cmd+Delete, or Cmd+Return | Typing into a password field. Return or paste in a terminal. |
| `scroll` | Scrolls a list, a page, or the window. | Acts | Only in Manual mode | Nothing |
| `menu` | Chooses a menu bar command, such as File, Export. | Acts | Yes, depending on your mode. Always for spending and installs. | The same as `press` |
| `open` | Opens an app, a web page, or a System Settings pane. | Acts | Depending on your mode | Nothing |
| `point` | Moves Flow's cursor to an item and shows a short caption. Flow says it aloud if its voice is on. Nothing is clicked. | Shows | First use | Nothing |
| `say` | Shows a short message in Flow's bubble and says it aloud if Flow's voice is on. | Shows | First use | Nothing |

## The rules for other agents

### Your permission mode

Other agents follow the same permission mode as Flow's own Agent:

- **Manual** asks before every action.
- **Auto** lets reading, moving around, and typing run. It asks before anything that sends, deletes, quits, signs out, accepts or allows something, or changes settings, and before anything it cannot judge.
- **Custom** follows your own ask or allow choice for each kind of step. Anything unclear still asks.
- **Rogue** runs without asking, except for the rules below.

When FlowShip asks, the card shows the app's name, what it wants to do, and why. You have two minutes to answer. If you do not answer, the action does not run.

### Always waits for your OK, in every mode

These wait for you even in Rogue and Custom:

- **Spending money.** Buy, pay, place order, checkout, subscribe, upgrade, donate, transfer, send money, and any button with a price such as $4.99.
- **Installing software.** Install, Add to Chrome and similar buttons, Get and Update in the App Store, and software updates. You can also click Install yourself while Flow points at it.

### Never allowed, in any mode

- Typing into password fields or other secret fields, such as passcodes, one-time codes, card numbers, security codes, and API keys.
- Showing or copying a password.
- Anything inside password apps, such as Keychain Access, Passwords, and 1Password.
- Answering password or administrator prompts.
- Typing, pressing Return, or pasting in a terminal. Flow's shell commands stay read-only. Agents that can run commands use their own tools for that, which ask you in their own way.

Ask the agent to stop and type a password yourself when one is needed.

### Seeing and stopping it

- In Watch mode, apps come forward, Flow's cursor shows each step, and a yellow ring with the app's name marks the screen.
- In Ninja mode, actions happen in the background where macOS allows.
- Flow never moves your own pointer.
- Press Esc, or click Stop, to stop an agent at once. The agent is told that you stopped it.
- Every action appears in FlowShip's activity log with the app's name.

## Privacy

What Flow reads from your screen goes back to the agent app that asked, and that app may send it to its own model provider under its own terms. FlowShip sends it nowhere else. The feature is off until you turn it on, each app needs your OK, and password fields are never read or typed. Read the full policy in [docs/privacy.md](privacy.md).

## Troubleshooting

| What you see | What to do |
|---|---|
| "FlowShip is not running, or "Let other agents use Flow" is off." | Open FlowShip. Turn on "Let other agents use Flow" in Settings, Other agents. The agent cannot start FlowShip for you. |
| "The user has not allowed this app to use Flow." | You said no, or removed the app's access. Allow it in Settings, Other agents. |
| FlowShip never asks to allow the app | Make sure the setting is on and FlowShip is open, then ask the agent to try again. |
| Presses and typing do nothing, or FlowShip says it needs Accessibility | In System Settings, Privacy & Security, Accessibility, turn on FlowShip. |
| `look` says it needs Screen Recording | In System Settings, Privacy & Security, Screen Recording, turn on FlowShip. Quit and reopen FlowShip if macOS asks you to. |
| The agent gives up while FlowShip is asking you | Raise the app's tool timeout above two minutes. For Codex, use `tool_timeout_sec = 180` as shown above. |
| "Element ids from an earlier screen have expired." | This is normal after the window changes. The agent reads the screen again. |
| The plugin says FlowShip is not installed in /Applications | Move FlowShip.app to your Applications folder, or connect the app by hand with the path shown in Settings. |
| Claude Desktop does not show Flow | Check that the config file is valid JSON, then quit and reopen Claude Desktop. |

To see what the server is doing, set `FLOWSHIP_MCP_LOG=debug` in the server's environment. Logs go to the agent app's MCP log, never to the conversation. They never include what you typed or what was on the screen.

## For developers

[docs/mcp-protocol.md](mcp-protocol.md) has the details: the MCP versions the server speaks, the socket protocol between the server and FlowShip, the result of each tool, error codes, and the full permission rules. The code is in `crates/flowship-mcp`, and the rules for presses, keys, and menus are in `crates/flowship-core/src/ui_risk.rs`.
