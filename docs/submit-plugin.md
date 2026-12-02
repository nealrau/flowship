# Submitting Flow MCP and the FlowShip plugin

This is the checklist for getting Flow's MCP server and the FlowShip plugin listed. Every step uses your own accounts (GitHub, Claude, OpenAI), and none of it can be done from the build Mac, whose network blocks GitHub. The facts below were checked against each venue's documentation on 2026-12-02; the notes with sources are in `docs/research/notes/plugin-submission-anthropic.md` and `docs/research/notes/plugin-submission-openai-registry.md`.

## What you are submitting

- **`plugins/flowship/`**, one plugin folder that works in two formats:
  - Claude Code: `.claude-plugin/plugin.json` and `.mcp.json`.
  - Agent Plugins clients (Codex and ChatGPT, VS Code with Copilot, Grok Build, and others): `plugin.json` and `mcp.json`.
  - Inside: a skill (`skills/computer-use`), the monochrome ship icon, and a small launcher (`bin/flowship-mcp`) that starts the server inside FlowShip.app. The plugin does nothing without FlowShip installed and "Let other agents use Flow" turned on.
- **Two marketplaces in this repository:** `.claude-plugin/marketplace.json` (Claude Code) and `.agents/plugins/marketplace.json` (Codex and other Agent Plugins clients).
- **An MCP Bundle and a registry entry** for the official MCP Registry, built by the release workflow (`scripts/build-mcpb.mjs`).

`pnpm check` runs `scripts/check-plugin.mjs`, which fails if the manifests, marketplaces, launcher, or versions drift from `brand.json` and the app version.

## Before any submission (once)

1. **Publish the repository.** Push to github.com/nealrau/flowship, make it public, add the secrets listed in `docs/updates.md`, and merge to `master` so the first release (v0.1.0) exists. Reviewers and users need a FlowShip.app to install.
2. **Check the links the listings use:**
   - Privacy policy: https://github.com/nealrau/flowship/blob/master/docs/privacy.md
   - Tool reference: https://github.com/nealrau/flowship/blob/master/docs/mcp.md
   - Support: https://github.com/nealrau/flowship/issues
3. **Try the plugin yourself** from a clone, with FlowShip installed and "Let other agents use Flow" on:

   ```sh
   claude plugin validate --strict ./plugins/flowship
   ```

   ```sh
   claude plugin marketplace add ./
   ```

   ```sh
   claude plugin install flowship@flowship
   ```

   In Claude Code, ask "Use Flow to show me where the Export command is in Preview". FlowShip should ask you to allow Claude Code, then show the ring labeled "Claude Code is using Flow" while Flow's cursor points. For Codex, run `codex plugin marketplace add ./` and install FlowShip from `/plugins`.

## 1. Claude Code: Anthropic's plugin directory

**Who can submit:** any paid Claude plan (Pro, Max, Ultra, Team, Enterprise). On Team and Enterprise, an Owner submits, or someone an Enterprise Owner gave the Directory permission. Free accounts cannot submit.

**Steps:**

1. On claude.ai, connect GitHub with an account that can push to `nealrau/flowship`.
2. Open https://claude.ai/directory/manage, choose **Submit new**, then **Plugin bundle**.
3. **Source:** `nealrau/flowship`, plugin path `plugins/flowship`, branch `master`. Click **Validate**.
4. **Listing details:** the name, description, icon, and the documentation, support, and privacy URLs come from `plugins/flowship/.claude-plugin/plugin.json`.
5. **Data handling.** Suggested answers, edit as you see fit:
   - Personal data: Flow can read what is on the user's screen (the accessibility outline of the front window, and screenshots with on-device text recognition if the user grants Screen Recording), only after the user turns the feature on and allows Claude Code. It never reads or types into password fields.
   - Third-party data flows: what Flow reads is returned to Claude Code and becomes part of the user's conversation with Anthropic. FlowShip sends it nowhere else.
   - Retention: FlowShip keeps its activity log on the Mac only. The plugin stores nothing.
   - Use by people under 18: not directed at children.
6. **Compliance:** your contact email and the four acknowledgements.
7. **Review and submit:** choose the GitHub push webhook (each commit to `master` is checked), and leave auto-publish off for the first version.

**What to expect:**

- Every commit on the tracked branch is validated and security-scanned. A version can pass, be held for an Anthropic reviewer, or fail; a security failure on the first version means rejection.
- Expect the first version to be held for a reviewer, because the launcher starts a program outside the plugin folder (`/Applications/FlowShip.app/Contents/MacOS/flowship-mcp`). The answer: the plugin is the client half of FlowShip, an open-source app; the launcher only starts the app's own server, which relays to the app, and the app enforces approvals, the hard limits, and the activity log. Payments always wait for the user's OK, in line with the directory policy on financial transactions.
- No review timeline is published. Statuses run Draft, Scanning, Needs changes, In review, Approved, Published. The limit is 10 submissions per organization per 24 hours. Questions go to directory@anthropic.com, and appeals start from the plugin's page.
- **Updates:** bump the version in `apps/desktop/package.json` and the plugin files (check-plugin fails until they match), then merge to `master`; the portal picks up the commit.

**Users can install now, without the directory:**

```sh
claude plugin marketplace add nealrau/flowship
```

```sh
claude plugin install flowship@flowship
```

**Claude Desktop:** its chat does not load plugin MCP servers, and Anthropic's directory no longer accepts MCP Bundles, so there is nothing separate to submit. Claude Desktop users add the server through the config file shown in FlowShip under Settings, Other agents.

## 2. OpenAI: Codex and ChatGPT

**Users install from this repository's marketplace,** with no review:

```sh
codex plugin marketplace add nealrau/flowship
```

Then install FlowShip from the Plugins Directory in the ChatGPT desktop app, or from `/plugins` in Codex. The server alone works too:

```sh
codex mcp add flow -- /Applications/FlowShip.app/Contents/MacOS/flowship-mcp
```

Raise `tool_timeout_sec` to 180 for `[mcp_servers.flow]` in `~/.codex/config.toml`, so FlowShip's approval prompts have time; FlowShip's Settings shows the exact lines.

**The public directory** (https://platform.openai.com/plugins) accepts plugins with a local server only from approved partners. If you want to try:

1. Ask an OpenAI representative to allowlist your organization ID for local MCP submissions. Your organization needs individual or business verification.
2. Choose **Create plugin**, then **Skills only**, and upload a ZIP of the contents of `plugins/flowship`. It will be listed as Desktop only.
3. Fill in the listing: display name and short description (30 characters each), long description, developer name, category, and HTTPS links for website, support, privacy policy, and terms of service; the logo and composer icon can both be `plugins/flowship/icon.png`. FlowShip has no terms of service beyond its license, so you would need to add a terms page first.
4. Every tool declares `readOnlyHint`, `destructiveHint`, and `openWorldHint`, which OpenAI's guidelines require.

Without an OpenAI representative, skip the directory; the marketplace route works for everyone.

## 3. The official MCP Registry

The registry (https://registry.modelcontextprotocol.io) lists servers, and other directories read from it. FlowShip's entry is `io.github.nealrau/flowship`, pointing at an MCP Bundle attached to each release.

**Automatic (recommended):** in the repository's Settings, under Secrets and variables, Actions, Variables, add `MCP_REGISTRY_PUBLISH` with the value `true`. From then on, each stable release:

1. packs `flowship-mcp-<version>-darwin-arm64.mcpb` (the launcher and a manifest; no binary of its own) and attaches it to the GitHub release;
2. after the release is public, publishes `server.json` with the workflow's own GitHub identity (OIDC), so there is no token to store.

**By hand** (the first time, or to test), after the release for that version is public:

```sh
brew install mcp-publisher
```

```sh
node scripts/build-mcpb.mjs dist/mcp
```

```sh
gh release upload v0.1.0 dist/mcp/flowship-mcp-0.1.0-darwin-arm64.mcpb
```

```sh
cd dist/mcp && mcp-publisher login github && mcp-publisher publish
```

Check the listing:

```sh
curl "https://registry.modelcontextprotocol.io/v0.1/servers?search=io.github.nealrau/flowship"
```

**Rules to know:** each version can be published once and never changed, so bump the version to republish. `server.json` carries the bundle's SHA-256, so upload exactly the file the script hashed. The registry is in preview and may reset its data.

## 4. Other places worth listing

- **Glama:** on glama.ai, MCP servers, **Add MCP Server**, give the repository URL, a display name, and a short description. Free. Its Linux build cannot run a macOS server, so expect no health score.
- **awesome-mcp-servers** (punkpeye): a pull request adding one line to its README. It asks for a link to the Glama listing, so do Glama first.
- **VS Code:** GitHub Copilot reads the same plugin. Share `vscode://chat-plugin/install?source=nealrau%2Fflowship&plugin=flowship`. The github/awesome-copilot list takes external plugins through its issue form.
- **Grok Build (formerly Cursor):** its marketplace is curated; send the public repository link at cursor.com/marketplace/publish. The plugin's manifests already avoid absolute paths, which its checklist requires.
- **Skip for now:** Smithery (no self-serve listings since 2026-10-31), PulseMCP (submissions paused; it reads the registry when it reopens), and mcp.so (a $39 paid listing; your call).

## What only you can do

- **GitHub:** push, make the repository public, add the secrets, and set `MCP_REGISTRY_PUBLISH`.
- **Anthropic:** a paid plan, the submission form, and your contact email.
- **OpenAI:** organization verification and allowlisting, only if you want the public directory.
- **Apple (optional, recommended):** a Developer ID lets the release workflow sign and notarize FlowShip, so reviewers and users can open it without the extra steps in `docs/install.md`.
