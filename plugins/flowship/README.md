# FlowShip plugin for Claude Code

This plugin connects Claude Code to Flow, the assistant inside [FlowShip](https://github.com/nealrau/flowship), so Claude can use your Mac the native way: it reads the accessibility outline of the front window, presses buttons and menu items by name, types into fields, scrolls, opens apps and pages, and can point Flow's cursor at something with a spoken caption. It acts through the accessibility tree instead of guessing pixel positions from screenshots, and falls back to a screenshot with on-device text recognition only when it has to.

FlowShip stays in charge of every action:

- Nothing works until you turn on Settings, Other agents, "Let other agents use Flow" in FlowShip, and allow Claude Code when FlowShip asks.
- Your permission mode decides which actions wait for your OK. Anything that spends money always waits, in every mode.
- Password fields are never read or typed.
- Flow's cursor and the yellow ring show what is happening, labeled "Claude Code is using Flow", and Esc stops it.
- Every action is listed in FlowShip's activity log.

## Requirements

- FlowShip for Mac (Apple Silicon, macOS 26 or later), installed in `/Applications`. The plugin starts the `flowship-mcp` server that ships inside FlowShip.app, so it does nothing without the app.
- Accessibility permission for FlowShip. Screen Recording is optional and only used for screenshots.

## Install

```sh
claude plugin marketplace add nealrau/flowship
claude plugin install flowship@flowship
```

Then open FlowShip, turn on Settings, Other agents, and allow Claude Code the first time it connects.

## What is inside

- `.mcp.json`: starts the `flow` MCP server from `/Applications/FlowShip.app/Contents/MacOS/flowship-mcp`.
- `skills/computer-use`: how to use Flow's tools well (read first, act by element, point when teaching, wait for approvals).
- `icon.png`: the FlowShip ship.

The tools are documented in [docs/mcp.md](https://github.com/nealrau/flowship/blob/master/docs/mcp.md).

## Privacy Policy

FlowShip runs on your Mac and sends nothing to the FlowShip project. When you let Claude Code use Flow, what Flow reads from your screen (the accessibility outline of the front window, and screenshots with text recognition if you grant Screen Recording) is returned to Claude Code, which sends it to Anthropic as part of your conversation under Anthropic's terms. FlowShip keeps its activity log on your Mac only. The full policy covers collection, use, storage, sharing, retention, and contact: https://github.com/nealrau/flowship/blob/master/docs/privacy.md

## License

MIT OR Apache-2.0, like FlowShip.
