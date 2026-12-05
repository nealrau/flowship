---
name: computer-use
description: Operate Mac apps for the user through FlowShip's Flow tools (accessibility tree, press, type, menus, pointing). Use when the user asks to do something in a Mac app, find or click something on screen, fill in a native form, or show them where a control is.
---

# Computer use on a Mac with Flow

Flow is the assistant inside FlowShip, a local app for macOS. Its MCP server (`flow`) lets you read and operate the user's Mac through the accessibility tree, the same structure screen readers use. FlowShip does the work with its own permissions and stays in charge: the user's permission mode decides which actions wait for their OK, password fields are always refused, and the user can stop you with Esc at any time.

## Before you start

1. Call `status`. If FlowShip is not running, or "Let other agents use Flow" is off, or this app has not been allowed yet, tell the user exactly what to do: open FlowShip, go to Settings, Other agents, turn the switch on, and allow this app when FlowShip asks.
2. If the server's instructions say FlowShip's first-time setup is not finished, and `setup_next`, `setup_answer`, and `setup_skip` are in your tool list, offer to finish it now. Call `setup_next`, ask the user its question in plain words, and pass what they say to `setup_answer` (or call `setup_skip` if they would rather skip it). Repeat until setup is complete; the setup tools then disappear. A permission question opens a System Settings pane for the user to grant themselves; do not try to grant it for them.
3. If `status` shows Accessibility is missing, ask the user to grant it to FlowShip in System Settings, Privacy and Security, Accessibility.

## Read, then act by element

- Call `screen` to get the front window as an outline of elements, each with an id, role, label, and frame. Use `find` to search it by text or role.
- Act with element ids: `press` for buttons, checkboxes, and links; `type` for text; `set_value` for sliders, pop-ups, and fields; `menu` for menu bar commands (for example `["File", "Export..."]`); `scroll` to reach more content.
- Element ids expire when the window changes. After anything that changes the view (opening a dialog, navigating, switching tabs), call `screen` again before the next action.
- Prefer named controls and menu commands over keyboard shortcuts. Use `key` only for shortcuts the app documents.
- Use `open` to open apps, web pages, and System Settings panes instead of navigating to them by hand.
- Use `look` (a screenshot of the front window with on-device text recognition) only when the outline is missing what you need, such as canvas apps or images. It needs Screen Recording, which the user may not have granted.

## When the user is learning

If the user asks where something is or how to do something themselves, use `point` with a short caption instead of pressing it. Flow's cursor moves there and says the caption aloud if the user has voice on. Then let the user do it.

## Approvals and limits

- Some actions wait for the user's OK in FlowShip, depending on their permission mode. While a call is waiting, tell the user what you asked for. If they say no, do not repeat the same action; ask what they want instead.
- Never try to enter passwords, passcodes, or other secrets. Flow refuses secure fields. Ask the user to type them.
- If a call returns that the user stopped Flow, stop and ask before doing anything else.
- Everything you do appears in FlowShip's activity log under your app's name, so describe your steps plainly as you go.

## Privacy

What Flow reads from the screen comes back to you, so it goes wherever your conversation goes. Read only what the task needs, and do not read windows the user did not ask about.
