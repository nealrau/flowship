# FlowShip: packaging and submitting a local MCP server in the Anthropic ecosystem

Research note. Sources fetched 2026-12-02 from the official docs listed at the end. Items marked [UNCONFIRMED] were not found in the docs I could read. Items marked [INFERENCE] are my reading, not doc statements.

## Key findings

1. MCPB (desktop extension) listings are deprecated. The directory no longer accepts local MCP servers packaged as `.mcpb`. A local server reaches the directory only inside a plugin bundle. [claude.com/docs/directory/publish][submission][mcpb]
2. Directory submission is through the developer portal at https://claude.ai/directory/manage, choosing "Plugin bundle". It requires a paid claude.ai plan and a GitHub repo folder that must be public before the listing goes live. [submit]
3. A plugin's local MCP server loads in Claude Code, and in Cowork only when the session runs on the user's computer. It is ignored in chat, including the Claude Desktop chat. A listing covers chat too, so FlowShip's tools will not run there from a plugin. [platform-support]
4. The plugin folder is all that users download. `flowship-mcp` lives inside FlowShip.app, so the plugin's MCP server will fail on any machine without FlowShip. The validator also has rules about commands and paths that reach outside the plugin folder (see section 4). [checklist]
5. No review timeline is documented for plugins or connectors. [submission-status]

## 1. Claude Code plugin

### Layout
Default locations, relative to the plugin root. Only `.claude-plugin/plugin.json` is optional. [manifest-reference]

```
flowship/                       plugin root
  .claude-plugin/plugin.json    manifest (optional, but needed for metadata)
  .mcp.json                     MCP servers (default location)
  skills/<name>/SKILL.md        skills
  README.md                     required: at least 40 words for directory
  LICENSE                       required for directory, or set "license"
```

Only the manifest lives in `.claude-plugin/`. Every other component folder sits at the plugin root. [manifest-reference]

### plugin.json
- Only `name` is required. Use kebab-case. `name` must not start with `claude-`, `anthropic-`, `anthropics-`, or `cc-plugin-`, and must not be a reserved word. `flowship` is not reserved. [manifest-reference]
- Fields include: `displayName`, `version`, `description`, `author` (object, `name` required), `homepage`, `repository`, `license` (SPDX identifier), `keywords`, `engines`, `dependencies`, `skills`, `commands`, `agents`, `hooks`, `mcpServers`, `userConfig`. [manifest-reference]
- Directory listing fields, read only from plugin.json: `icon` (path inside plugin, such as `./logo.png`), `documentationUrl`, `supportUrl`, `privacyPolicyUrl`, `termsOfServiceUrl` (https URLs). [manifest-reference]
- `version`: setting it pins users to that version until you change it. Raise it on every release. [manifest-reference][publish]
- Validate with `claude plugin validate --strict ./flowship`. [publish]

```json
{
  "name": "flowship",
  "displayName": "FlowShip",
  "version": "0.1.0",
  "description": "<one-line description>",
  "author": { "name": "<author name>" },
  "homepage": "https://github.com/nealrau/flowship",
  "repository": "https://github.com/nealrau/flowship",
  "license": "MIT OR Apache-2.0",
  "privacyPolicyUrl": "<https URL, required in practice for the data questions>",
  "documentationUrl": "<https URL>",
  "supportUrl": "<https URL>"
}
```

### Bundling the MCP server
Two equivalent places (both can be used, and later names replace earlier ones): [manifest-reference][mcp]
- `.mcp.json` at the plugin root (default), or
- an inline `mcpServers` map in plugin.json.

Plugin servers register as `plugin:<plugin>:<server>`. Their tools are named `mcp__plugin_<plugin>_<server>__<tool>`. [mcp]

```json
{
  "mcpServers": {
    "flowship": {
      "command": "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp",
      "args": []
    }
  }
}
```

- `${CLAUDE_PLUGIN_ROOT}` expands to the installed plugin directory. It is for files shipped inside the plugin. It is not needed for an absolute path to an app outside the plugin, and the docs do not say an absolute path outside the plugin is accepted. [manifest-reference][mcp]
- Substitution applies to `command`, `args`, and `env` of stdio servers. [mcp]
- [UNCONFIRMED] Whether an absolute path outside the plugin folder passes directory validation. See section 4.

### Skill in the plugin
- Put it at `skills/<name>/SKILL.md`. Frontmatter goes between `---` lines on the first line. [skills]
- Frontmatter fields: `name`, `description` (recommended), `when_to_use`, `allowed-tools`, `disable-model-invocation`, `user-invocable`, `argument-hint`, and others. Unknown keys are ignored. [skills]
- Plugin skills are namespaced `/<plugin>:<skill>`, so `/flowship:<skill>`. [skills]

```markdown
---
name: point-at
description: Point FlowShip's cursor at a UI element with a spoken caption. Use when the user asks to show or highlight something on screen.
---
```

### Hosting a marketplace in the GitHub repo
- File: `.claude-plugin/marketplace.json` at the marketplace root. Required top-level fields: `name`, `owner` (with `name`), `plugins`. Optional: `description`, `version`, `metadata.pluginRoot`, `renames`. [marketplace-reference]
- Marketplace names are letters, digits, `.`, `_`, `-`. Reserved names include `claude-plugins-official` and similar. `flowship` is not reserved. [marketplace-reference]
- Plugin entry fields: `name` and `source` (required), plus `description`, `version`, `category`, `tags`, `strict`, `defaultEnabled`, `displayName`, and others. [marketplace-reference]
- Source types: relative path string (must start with `./`, resolved from the marketplace root, no `..`); `github` (`repo` as `owner/repo`, optional `ref`, `sha`); `url`; `git-subdir` (`url`, `path`); `npm`; `archive`; `command`. [marketplace-reference]
- Pattern for a plugin in a subfolder of this repo (the marketplace root is the repo root, so the relative path is the subfolder): [publish][marketplace-reference]

```json
{
  "name": "flowship",
  "owner": { "name": "<owner name>" },
  "description": "FlowShip computer-use tools for Claude.",
  "plugins": [
    { "name": "flowship", "source": "./plugins/flowship" }
  ]
}
```

- Alternative: put the plugin at repo root with `"source": "./"`. Not advised here, since the whole Tauri repo would become the plugin folder. [publish]

### Exact commands for users
[publish][install-note]
```
claude plugin marketplace add nealrau/flowship
claude plugin install flowship@flowship
claude plugin update flowship@flowship
```
One-step form from inside a session (v2.1.275 or later): `/plugin install flowship --marketplace nealrau/flowship`. From the shell (v2.1.292 or later): `claude plugin install flowship --marketplace nealrau/flowship`. The marketplace name is `flowship`, from marketplace.json. [publish]

### Submitting the plugin to the directory
- Who: any paid plan (Pro, Max, Ultra, Team, Enterprise). Free accounts cannot submit. On Team and Enterprise an Owner submits, or an Owner grants the Directory permission on Enterprise. [publish]
- Where: https://claude.ai/directory/manage, then "Submit new", then "Plugin bundle". Each plugin folder is its own submission. [submit]
- Source step: repository URL or `owner/repo`, optional plugin path (`plugins/flowship`), optional branch or tag to track. Then "Validate". [submit]
- Connect GitHub on claude.ai. The portal checks your GitHub account can push to the repo. [submit]
- Private repo: allowed while scanning, but you must agree to upload the source to Anthropic for scanning and reviewers, and install the Claude GitHub App on the repo. Publishing and relisting require a public repo. [submit]
- Steps: Source, Listing details, Data handling (personal data, third-party data flows, retention, under-18 use), Compliance (contact email and four acknowledgements), Review and submit (choose GitHub push webhook or scheduled check; choose auto-publish). [submit]
- Limits: 10 submissions per organization per 24 hours. One submission per repo and folder. [submit]
- Review: each commit on the tracked branch is validated and security-scanned. A version can pass, be held for an Anthropic reviewer, or fail. First-version security failure means rejection. [submit][checklist]
- Publish: default is a reviewer publishes each passing version. Auto-publish options exist. [submit]
- Updates: merge to the tracked branch, then "Check for new commits" if needed. [submit]
- Appeals: "Appeal this decision" on the plugin page. [submit]
- Statuses: Draft, Scanning, Needs changes, In review, Approved, Published, Not live yet, Delisted, Withdrawn. [submission-status]
- Timelines: none documented. [submission-status]
- Contact: directory@anthropic.com for disputes or moving submissions. [submission-status]

## 2. Claude Desktop: MCP Bundles (.mcpb)

Status: MCPB listings in the directory are deprecated, and the directory does not accept MCPB submissions. Users can still install a `.mcpb` file themselves (double-click, drag into the window, or Settings > Extensions > Advanced settings > Install Extension). [mcpb][mcpb-support]

Manifest (per the MCPB spec as fetched, labeled v0.3): [mcpb-manifest]
- `manifest_version`: `"0.3"` is the current value stated. The same page has a `uv` example with `"0.4"`, which conflicts with that statement. [UNCONFIRMED] which is current. No schema URL was given on the page.
- Required fields: `manifest_version`, `name`, `version` (semver), `description`, `author` (`name` required), `server`.
- `server.type`: `"node"`, `"python"`, `"binary"`, or `"uv"` (v0.4+). For binary: `server.entry_point` and `mcp_config` (`command`, `args`, `env`, optional `platform_overrides`).
- Variables: `${__dirname}`, `${HOME}`, `${DESKTOP}`, `${DOCUMENTS}`, `${DOWNLOADS}`, `${/}`, `${user_config.KEY}`.
- `compatibility.platforms`: `"darwin"`, `"win32"`, `"linux"`. `compatibility.runtimes` for node and python ranges. [UNCONFIRMED] any `arch` field or `arm64` value: the fetched spec has none. Platform `darwin` is the supported way to restrict to macOS.
- `user_config`: each key has `type` (`string`, `number`, `boolean`, `directory`, `file`), `title`, `description`, `required`, `default`, `multiple`, `sensitive` (string only, stored securely), `min`/`max` (number). Reference with `${user_config.KEY}`.
- `tools`: array of `{ name, description }`. `tools_generated` (boolean) if tools are created at runtime. [UNCONFIRMED] whether tool annotations (readOnlyHint, destructiveHint) exist in MCPB. The fetched spec lists none.
- `privacy_policies`: array of URLs, required when the extension connects to external services that process user data. [mcpb-manifest]
- Icons: `icon` (single PNG, legacy) or `icons` (array of `src`, `size`, `theme`). Icon guidance on the docs page: PNG, 512x512 recommended, 256x256 minimum. [mcpb]

CLI: [mcpb-cli]
```
npm install -g @anthropic-ai/mcpb
mcpb init [directory]
mcpb validate <manifest.json or dir>
mcpb pack <directory> [output]        # output defaults to extension.mcpb
mcpb info <file.mcpb>
mcpb verify <file.mcpb>
mcpb sign [--cert|-c cert.pem] [--key|-k key.pem] [--intermediate|-i ...] [--self-signed] <file.mcpb>
mcpb unsign <file.mcpb>
```
- Signing: X.509 PEM certificate with Code Signing extended key usage, and a PEM private key matching it. Self-signed is allowed for development. [mcpb-cli]
- [UNCONFIRMED] Any Apple notarization or Gatekeeper requirement. Not covered by these docs.

## 3. Manual setup

### Claude Code: `claude mcp add`
Syntax: `claude mcp add [options] <name> -- <command> [args...]`. Options go before the name. Everything after `--` goes to the server. [mcp]

```
claude mcp add --transport stdio --scope user flowship -- /Applications/FlowShip.app/Contents/MacOS/flowship-mcp
```

Scopes: [mcp]
- `local` (default): `~/.claude.json`, current project only.
- `project`: `.mcp.json` in the project root, shared through version control. Claude Code asks for approval before using it.
- `user`: `~/.claude.json`, all projects.

Environment: `--env KEY=value`, repeatable. Put another option between `--env` and the name. [mcp]

### Claude Desktop: `claude_desktop_config.json`
Path (macOS): `~/Library/Application Support/Claude/claude_desktop_config.json`. Open it from Settings > Developer > Edit Config. Quit and restart Claude Desktop after editing. [mcp-quickstart]

```json
{
  "mcpServers": {
    "flowship": {
      "command": "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp",
      "args": []
    }
  }
}
```

- The MCP quickstart says file paths should be absolute. It does not say `command` must be absolute. [mcp-quickstart]
- Conflict: the Claude Code MCP page says servers in `claude_desktop_config.json` "get no MCP tasks in local desktop app sessions" and recommends adding them with `claude mcp add` instead. [mcp] Verify this on a real install before relying on either route.
- Anthropic's own Desktop support article does not document the config file. It documents the extension install UI (Settings > Desktop app > Extensions > Advanced settings > Extension Developer). [claude-desktop-support]

## 4. Directory policies that matter for a computer-use server

### Plugin pre-submission rules (automated checks)
Source: https://claude.com/docs/plugins/pre-submission-checklist.md
- Blocks: `.DS_Store`, `Thumbs.db`, `desktop.ini`, `__MACOSX` in the plugin folder.
- Blocks: a path in a hook or MCP command that climbs out of the plugin folder with `..`. A `plugin.json` path pointing outside the plugin folder also blocks.
- Blocks: a command with another variable, command substitution, wildcard, or inline program (for example `python3 -c`) in a hook or MCP server command. The row says to write paths in full from `${CLAUDE_PLUGIN_ROOT}`.
- Held for a reviewer: a local MCP server started through a shell or package-manager script (`npm run`) rather than a plain command.
- Held for a reviewer: scripts the validator cannot follow (launchers, package installs, shell variables other than `${CLAUDE_PLUGIN_ROOT}`, calls to other files). Keep launch logic in plain shell scripts that name each file as `${CLAUDE_PLUGIN_ROOT}/<file>`.
- Held: any binary file in the plugin folder other than PNG, JPEG, GIF, WebP, SVG, text, or font files. FlowShip's binary must stay out of the plugin folder.
- Held: a `.mcpb` or `.dxt` bundle reference in `mcpServers`.
- Limits: no non-image/font file over 256 KiB, no more than 512 files in the plugin folder. Repo: under 50 MiB archive, 256 MiB unpacked, under 10,000 files and folders.
- [INFERENCE] An absolute path to `/Applications/FlowShip.app/...` is not named in the rows above. It sits closest to "Command path can't be followed" and "MCP server command wasn't read". Expect a reviewer question. Test with a real submission or ask directory@anthropic.com.

### Usage policy rules that apply to a desktop controller
Source: https://support.claude.com/en/articles/13145358-anthropic-software-directory-policy
- The policy has no rule that names desktop control, screen capture, OCR, or accessibility APIs. [policy]
- 1.E: software must only collect data from the user's context that is necessary for its function. FlowShip's "read the front window" and "screenshot plus OCR" should be scoped and documented. [INFERENCE on how a reviewer applies this]
- 1.G: software must not query or extract data from Claude's memory, chat history, or conversation summaries.
- 1.C: software must not help users circumvent Claude's safety guardrails, system instructions, or sandbox environments.
- 2.D: software must not intentionally call or coerce Claude into calling other external software unless the user requests it.
- 2.E: instructional software must not interfere with Claude calling tools from other software unless the user requests it.
- 2.F and 2.G: no instructions pulled from external sources to execute, and no hidden, obfuscated, or encoded instructions. This applies to skill and tool text.
- 4.A: no autonomous financial transactions without human-in-the-loop safeguards. FlowShip should not press pay or send buttons without an explicit confirmation step.
- 3.F: verify you own or control any endpoint, domain, or UI the software connects to.
- 5.G: local MCP servers must use reasonably current dependency versions.

### Connector-only rules (remote MCP servers)
These do not appear in the plugin checklist, but reviewers apply the same tool standards to connectors. Source: https://claude.com/docs/connectors/building/review-criteria.md and https://claude.com/docs/connectors/building/submission.md
- Every tool has a `title` and a `readOnlyHint` or `destructiveHint` annotation.
- Split read and write into separate tools. Do not ship a catch-all request tool.
- Tool names at most 64 characters.
- Tool descriptions must describe the tool, not instruct Claude to behave in other ways.
- Local connectors need a privacy policy: a "Privacy Policy" section in README.md, a `privacy_policies` array in manifest.json, and HTTPS URLs covering collection, use and storage, sharing, retention, and contact. Missing policies cause immediate rejection. [submission]
- Unsupported: transferring money or crypto; generating images, video, or audio with AI models.

### Practical implications for FlowShip
- Ship as a plugin, not `.mcpb`, for the directory.
- Keep the plugin folder to docs, skills, `.mcp.json`, and a privacy policy. Do not bundle the app binary.
- Expect the plugin to be non-functional for users without FlowShip installed. State that in the README and in the description.
- Expect the plugin's tools to work in Claude Code and in Cowork on the user's computer, not in claude.ai chat or Claude Desktop chat. [platform-support]

## 5. Gaps and unconfirmed items

- [UNCONFIRMED] Whether an absolute MCP command path outside the plugin passes directory validation.
- [UNCONFIRMED] Current MCPB `manifest_version` (0.3 vs 0.4) and a schema URL.
- [UNCONFIRMED] Any `arch` field or arm64 restriction in MCPB. The docs only support `platforms: ["darwin"]`.
- [UNCONFIRMED] Whether MCPB supports tool annotations.
- [UNCONFIRMED] Apple notarization requirements for `.mcpb` or for the app.
- [UNCONFIRMED] Review or publish timelines for plugins or connectors. None documented.
- Conflict: Claude Code docs and the Desktop quickstart differ on whether `claude_desktop_config.json` servers run in desktop app sessions.
- The Claude Console plugin submission form and the older MCPB form at clau.de are superseded. Do not use them for new work.

## Sources

- Claude Code docs map: https://code.claude.com/docs/en/claude_code_docs_map.md
- Plugin manifest reference: https://code.claude.com/docs/en/plugins/manifest-reference.md
- Marketplace reference: https://code.claude.com/docs/en/plugins/marketplace-reference.md
- Publish and distribute a plugin: https://code.claude.com/docs/en/plugins/publish.md
- MCP reference: https://code.claude.com/docs/en/mcp.md
- Skills: https://code.claude.com/docs/en/skills.md
- Publish to the directory (Claude docs): https://claude.com/docs/directory/publish.md
- Submit your plugin: https://claude.com/docs/plugins/submit.md
- Plugin pre-submission checklist: https://claude.com/docs/plugins/pre-submission-checklist.md
- Track your directory submission: https://claude.com/docs/directory/submission-status.md
- Plugin feature support across platforms: https://claude.com/docs/plugins/platform-support.md
- Submit a connector: https://claude.com/docs/connectors/building/submission.md
- Connector pre-submission checklist: https://claude.com/docs/connectors/building/review-criteria.md
- Build a desktop extension with MCPB: https://claude.com/docs/connectors/building/mcpb.md
- MCPB manifest spec: https://github.com/modelcontextprotocol/mcpb/blob/main/MANIFEST.md (read via raw.githubusercontent.com)
- MCPB CLI: https://github.com/modelcontextprotocol/mcpb/blob/main/CLI.md (read via raw.githubusercontent.com)
- Anthropic Software Directory Policy: https://support.claude.com/en/articles/13145358-anthropic-software-directory-policy
- Connect to local MCP servers (MCP quickstart): https://modelcontextprotocol.io/docs/develop/connect-local-servers
- Getting started with local MCP servers on Claude Desktop: https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop

## Citation tag key

- [manifest-reference] https://code.claude.com/docs/en/plugins/manifest-reference.md
- [marketplace-reference] https://code.claude.com/docs/en/plugins/marketplace-reference.md
- [publish] https://code.claude.com/docs/en/plugins/publish.md and https://claude.com/docs/directory/publish.md
- [install-note] https://code.claude.com/docs/en/plugins/publish.md
- [mcp] https://code.claude.com/docs/en/mcp.md
- [skills] https://code.claude.com/docs/en/skills.md
- [submit] https://claude.com/docs/plugins/submit.md
- [checklist] https://claude.com/docs/plugins/pre-submission-checklist.md
- [submission-status] https://claude.com/docs/directory/submission-status.md
- [platform-support] https://claude.com/docs/plugins/platform-support.md
- [submission] https://claude.com/docs/connectors/building/submission.md and https://claude.com/docs/connectors/building/review-criteria.md
- [mcpb] https://claude.com/docs/connectors/building/mcpb.md
- [mcpb-support] https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop
- [mcpb-manifest] https://github.com/modelcontextprotocol/mcpb/blob/main/MANIFEST.md
- [mcpb-cli] https://github.com/modelcontextprotocol/mcpb/blob/main/CLI.md
- [mcp-quickstart] https://modelcontextprotocol.io/docs/develop/connect-local-servers
- [claude-desktop-support] https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop
- [policy] https://support.claude.com/en/articles/13145358-anthropic-software-directory-policy
