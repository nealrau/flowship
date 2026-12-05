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
- Windows (experimental, not yet tried on a real PC): FlowShip for Windows 10 or later, 64-bit. The server is `flowship-mcp.exe` in FlowShip's folder (`%LOCALAPPDATA%\Programs\FlowShip`), and FlowShip and the server talk over a named pipe that only your Windows account can open. Settings, Other agents, Connect sets up Claude Code and Codex there (the same file names in your user folder, `%USERPROFILE%`); Claude Desktop is not set up from FlowShip on Windows yet, so its row shows the lines to add by hand. Ghost mode on Windows does not open apps, pages or Settings, and Windows needs no Accessibility or Screen Recording grant.

## Turn it on and allow an app

1. Open FlowShip.
2. Go to Settings, Other agents, Connect, and click Connect next to Claude Code, Claude Desktop, or Codex. That sets the app up and turns on "Let other agents use Flow" in one click. (The switch is off until then.)
3. Start a new session in that app, or quit and reopen it.
4. The first time that app uses Flow, FlowShip asks whether to allow it. Click Allow.

FlowShip remembers your answer for each app. You can remove an app's access in Settings, Other agents, at any time.

## Connect an agent app

### One click, or one command

Settings, Other agents, Connect has a Connect button for Claude Code, Claude Desktop, and Codex. Each row says, before you click, what FlowShip will run (for Claude Code, `claude mcp add`, when `claude` is installed) and which file it will edit, and it edits that app's own config file and changes nothing else in it. The same thing from a terminal:

```sh
/Applications/FlowShip.app/Contents/MacOS/flowship-mcp install --client claude-code
/Applications/FlowShip.app/Contents/MacOS/flowship-mcp install --client claude-desktop
/Applications/FlowShip.app/Contents/MacOS/flowship-mcp install --client codex
```

`--client all` does all three. Running it twice changes nothing the second time. `uninstall` takes Flow out again, and `status` says what each app has. The command does not turn on "Let other agents use Flow"; turn it on in Settings, Other agents. It keeps no copy of the file: `uninstall` takes out exactly the entry it wrote and leaves every other byte alone (and the `mcpServers` table too, if it made that table and nothing else is in it). Uninstall right after install gives back the file exactly as it was, or no file if there was none. A `<name>.flowship-backup` that an older FlowShip left is never deleted; the message says it was left as it is. For Claude Code it uses Claude Code's own `claude mcp add` when `claude` is installed, runs it from your home folder, and edits the file otherwise; the message says which. It edits in place, keeps everything else in the file as it was (a symlinked config is written through the link), checks that the result still parses, and if it cannot do that safely it changes nothing and prints the lines to add yourself.

**A `flow` entry you wrote yourself is yours.** FlowShip treats an entry as its own only if it wrote it (it keeps a small note, `<name>.flowship-record`, beside the file) or if it is exactly what it would write now. If the app already has some other `flow` entry, `install` and the Connect button change nothing and say so ("already set up by you"), the command prints what it would have written and exits with code 3 (0 is done, 1 is a failure, 2 is wrong use), and `uninstall` leaves it too. To use FlowShip's entry instead, run `install --replace` or click Replace with FlowShip's: your entry is kept in a copy of the file (`<name>.flowship-replaced`, the only copy FlowShip makes), and `uninstall` (or Disconnect) puts your entry back into the file as it is then, keeps any other change made since, and deletes the copy.

| App | File it edits | What it writes |
|---|---|---|
| Claude Code | `~/.claude.json` (inside `$CLAUDE_CONFIG_DIR` when that is set) | `mcpServers.flow`, a stdio server |
| Claude Desktop | `~/Library/Application Support/Claude/claude_desktop_config.json` | `mcpServers.flow` |
| Codex | `~/.codex/config.toml` (inside `$CODEX_HOME` when that is set) | a `[mcp_servers.flow]` table with `startup_timeout_sec = 20` and `tool_timeout_sec = 180` |

To try it without touching your real config, add `--home /some/empty/folder`; every file is then written under that folder.

### First-time setup from Claude or Codex

While FlowShip's first-time setup is not finished, the server says so when the app connects, and lists three extra tools, `setup_next`, `setup_answer`, and `setup_skip`. The agent asks you the same questions the FlowShip window asks, in the chat, and passes your answers on. A question about a macOS permission opens the right System Settings pane; you grant it yourself. When the setup is done the three tools disappear. This needs FlowShip open with "Let other agents use Flow" on, like every other tool.

### Chrome

Flow can also work inside Chrome with its own extension, in a background tab in Ghost mode. In Settings, Other agents, Connect, click Connect Chrome, then add the FlowShip extension in Chrome and choose Allow on all sites in its popup. The extension talks to FlowShip only on this Mac, through Chrome's native messaging. Flow's tasks then get `browser_*` tools, and every action goes through your permission mode like any other. [docs/chrome-web-store.md](chrome-web-store.md) has the owner's steps for trying and publishing it.

### By hand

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
| `status` | Shows whether FlowShip is ready: the setting, this app's access, permissions, your permission mode, Watch or Ghost, and whether Flow's voice is on. | Reads | Never | Nothing |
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
- In Ghost mode, actions happen in the background where macOS allows. Keys and text without an element go only to the text field the agent focused (`press` with the action `focus`) or typed into by its id, never to whatever has the focus, and so do menu commands that edit (cut, copy, paste, delete, select all, undo, find, format). Any other menu command acts on the window in front in that app, so it runs only when that window is one the agent typed into or opened itself with File, New, or when the command is for the whole app (About, Settings, File New). Help menu items and File Open bring the Help app or a file panel forward, so Ghost mode refuses them. Otherwise it is refused and the agent is told to press the window's own button or to use Watch mode. A field that already holds text Flow did not write is yours: before the agent may type there, set its value or press keys in it, Flow asks you in the approval queue with Allow and Deny only. The card shows the app, the window, the field and the text. No Allow all covers it, no answer within the time is a no, and Flow's question and its refusal do not quote the text to the agent: it is told that you were asked and what you answered. (An agent that read the screen has seen the text of the fields on it, except secret fields; the question is about changing it.) The card says so before its buttons: after an Allow the agent reads the text. A scroll needs an element. Each agent, and each of its sessions, has its own.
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
