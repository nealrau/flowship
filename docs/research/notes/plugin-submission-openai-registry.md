# FlowShip: distributing flowship-mcp to Codex, the MCP Registry, and other directories

Researched 2026-12-02. Every claim carries a [tag]; the tag key with URLs is at the end. "(unconfirmed)" means no primary source settled it. "(inference)" means my reading for FlowShip, not a documented rule. github.com was unreachable from this machine, so GitHub repo files were read through jsDelivr mirrors. Nothing was submitted and no accounts were created. Anthropic (Claude Code plugin, Claude Desktop MCPB) is covered in [plugin-submission-anthropic.md](plugin-submission-anthropic.md).

## Key findings

1. Codex: a local stdio server is one `[mcp_servers.<name>]` table in `~/.codex/config.toml` or one `codex mcp add` command. The ChatGPT desktop app (which now hosts Codex), Codex CLI, and the Codex IDE extension share that file [codex-mcp].
2. Codex now has plugins in the cross-vendor Agent Plugins format (`plugin.json` plus `mcp.json`), installable from repo or personal marketplaces (`codex plugin marketplace add owner/repo`) [openai-build]. The public OpenAI Plugin Directory is shared by ChatGPT and Codex; plugins with a local stdio server are "Desktop only" and "limited to approved partners" who get allowlisted through an OpenAI representative [openai-desktop-only].
3. MCP Registry: current schema `2025-12-11`; package types npm, pypi, nuget, cargo, oci, mcpb. An MCPB must be a GitHub or GitLab release asset URL containing "mcp", with `fileSha256`. GitHub login grants `io.github.<login>/*`. Versions are unique and immutable. The registry is still labeled preview [reg-package-types] [reg-mcpb-go] [reg-versioning] [reg-about].
4. MCP spec: latest is `2026-07-28`, a stateless revision with no `initialize` handshake, a required `server/discover`, `resultType` on every result, and cache hints on `tools/list` [spec-changelog]. A server may be "dual-era" (answer both `initialize` and the new per-request form), which keeps 2025-06-18 and 2025-11-25 clients working [spec-versioning].
5. Cursor is now "Grok Build". Its MCP install deeplink keeps the `cursor://` scheme; its marketplace is curated with manual review [cursor-changelog] [grok-deeplinks] [grok-security].
6. Smithery shut down accounts, API, and CLI on 2026-10-31 (directory stays) [smithery-future]. PulseMCP submissions are paused and it will pick up registry entries when it reopens [pulse-submit]. Glama is self-serve from a GitHub repo [glama-faq]. mcp.so offers a $39 no-review listing [mcpso-submit].

## 1. OpenAI Codex

### 1.1 Surfaces today

- Codex runs inside the ChatGPT desktop app (pick ChatGPT or Codex when starting a chat), in Codex CLI, in the IDE extension, and as Codex Cloud tasks in cloud environments [chatgpt-app] [codex-cloud].
- Old developers.openai.com/codex URLs 308-redirect to learn.chatgpt.com (for example /codex/mcp goes to /docs/extend/mcp) [codex-mcp].
- Desktop app, CLI, and IDE extension support stdio and Streamable HTTP servers and share MCP config "for the same Codex host". ChatGPT web does not read local config and uses remote MCP tools only through plugins [codex-mcp].
- Codex Cloud: the MCP page does not say cloud tasks read this config (unconfirmed). A cloud container cannot reach a Mac's FlowShip app (inference).
- Codex reads the server's `instructions` and advises keeping the first 512 characters self-contained [codex-mcp].

### 1.2 Adding a local stdio server

- CLI: `codex mcp add <server-name> --env VAR1=VALUE1 -- <stdio server-command>`. TUI: `/mcp` lists active servers [codex-mcp].
- `codex mcp` subcommands: `add`, `get --json`, `list --json`, `login`, `logout`, `remove`. `add` flags: `--env KEY=VALUE` (repeatable, stdio), `--url`, `--bearer-token-env-var`, `--oauth-client-id`, `--oauth-resource` [codex-cli-ref].
- Desktop app: Settings, MCP servers, Add server, choose STDIO, enter command, save, Restart. IDE extension: gear menu, MCP servers, Add server, Restart extension [codex-mcp].
- File: `~/.codex/config.toml`, or project `.codex/config.toml` for trusted projects only [codex-mcp].

Keys under `[mcp_servers.<id>]` that matter for stdio [codex-config-ref] [codex-mcp]:

| Key | Type | Notes |
| --- | --- | --- |
| `command` | string | required |
| `args` | array of strings | |
| `env` | map | set for the process |
| `env_vars` | array of names or `{ name, source = "local" or "remote" }` | forward from the environment |
| `cwd` | string | working directory |
| `enabled` | boolean | `false` disables without deleting |
| `required` | boolean | startup fails if this server is not ready |
| `startup_readiness` | `connection` (default) or `catalog` | `catalog` lets a cached tool list satisfy `required` |
| `startup_timeout_sec` (alias `startup_timeout_ms`) | number | default 10 s |
| `tool_timeout_sec` | number | default 60 s |
| `enabled_tools` / `disabled_tools` | arrays | allow list, then deny list |
| `default_tools_approval_mode` | `auto`, `prompt`, `writes`, `approve` | `writes` prompts only for tools not marked read-only |
| `tools.<tool>.approval_mode`, `tools.<tool>.output_token_limit` | | per-tool overrides |
| `supports_parallel_tool_calls` | boolean | default false |
| `tool_input_schema_max_bytes`, `omit_tools_from`, `environment_id` | | schema compaction (default 5,000 bytes), surface omission, executor (default `local`) |

Top level: `mcp_optional_startup_grace_ms` (default 1000) and `features.mcp_lazy_stdio_startup` (default true: an optional stdio server starts on first tool call when a cached tool list exists) [codex-config-ref].

FlowShip entry (timeouts and approval mode are my suggestions: FlowShip's own approval prompt can outlast the 60 s default, and `writes` depends on correct `readOnlyHint` annotations) (inference):

```toml
[mcp_servers.flow]
command = "/Applications/FlowShip.app/Contents/MacOS/flowship-mcp"
startup_timeout_sec = 20
tool_timeout_sec = 180
default_tools_approval_mode = "writes"
```

Same thing from the CLI: `codex mcp add flow -- /Applications/FlowShip.app/Contents/MacOS/flowship-mcp`.

### 1.3 Plugins (ChatGPT and Codex)

- A plugin bundles skills, MCP servers, browser extensions, and hooks. ChatGPT and Codex share one universal plugin directory. Codex CLI has a `/plugins` browser; the IDE extension does not support plugins [chatgpt-plugins].
- Format: portable Agent Plugins package with root `plugin.json` (`$schema` `https://agent-plugins.org/schemas/1.0.0/plugin.schema.json`; only `$schema` and `name` required by the schema; name at most 64 chars, lowercase) plus optional root `mcp.json`, `skills/<name>/SKILL.md`, and `assets/`. OpenAI-specific settings go in `extensions["com.openai"]` (`interface`, `apps`, `hooks`, `onboardingSkill`). A legacy `.codex-plugin/plugin.json` overlay still works, and OpenAI also accepts Claude-compatible manifests [openai-build] [ap-plugin-schema].
- `mcp.json` stdio entry: `type: "stdio"`, `command` required; optional `args`, `env`, `cwd` [ap-mcp-schema]. Spec rule: `command` is one executable token, either a bare name found on PATH or a `./` plugin-relative path. No placeholder expansion in `command`; `${PLUGIN_ROOT}` and `${PLUGIN_DATA}` expand in `args`, `env` values, and `cwd` [ap-mcp]. FlowShip's current `.mcp.json` uses an absolute `/Applications/...` path, which is neither; the JSON schema does not catch it, and how each client treats it is unconfirmed. A small `./bin/flowship-mcp` shell shim that execs the app's binary would conform (inference).
- Marketplace files: `$REPO_ROOT/.agents/plugins/marketplace.json`, `~/.agents/plugins/marketplace.json`, or legacy `$REPO_ROOT/.claude-plugin/marketplace.json`. Each entry needs `name`, `source` (local `./` path, `url`, `git-subdir`, or `npm`), `policy.installation` (`AVAILABLE`, `INSTALLED_BY_DEFAULT`, `NOT_AVAILABLE`), `policy.authentication` (for example `ON_INSTALL`), and `category` [openai-build]. FlowShip's root `.claude-plugin/marketplace.json` has no `policy`; whether the legacy reader needs it is unconfirmed.
- Commands: `codex plugin marketplace add owner/repo [--ref REF] [--sparse PATH]`, `list`, `upgrade`, `remove`; `codex plugin add/list/remove` [codex-cli-ref]. Installs are cached at `~/.codex/plugins/cache/<marketplace>/<plugin>/<version>/` [openai-build].
- Users can tune a plugin's servers with `[plugins."<plugin>@<marketplace>".mcp_servers.<server>]` (`enabled`, `default_tools_approval_mode`, `enabled_tools`, per-tool approval) [codex-mcp].
- Hooks run only in manually installed Codex desktop plugins and make a plugin ineligible for the public directory [openai-build].

### 1.4 Public directory submission

- Portal: https://platform.openai.com/plugins. Org owners, or members with Apps Management Write. Individual or business verification. Upload a ZIP, fix automated findings, submit for review, then publish when approved [openai-submission].
- Listing fields: `displayName` and `shortDescription` (30 chars each), `longDescription`, `developerName`, `category`; HTTPS `websiteURL`, `supportURL`, `privacyPolicyURL`, `termsOfServiceURL` required for MCP review; `logo` and `composerIcon` required for Codex (PNG, JPEG, WebP, or SVG, square, at least 48x48, at most 5 MiB). MCP review needs exactly 5 positive and 3 negative test cases and a demo video URL [openai-submission].
- "With MCP" is for remote HTTPS servers: one connected server per plugin, domain proof at `/.well-known/openai-apps-challenge`. ZIPs with hooks or `.app.json` cannot be submitted [openai-submission].
- Local stdio: "Local MCP submissions are limited to approved partners." Send your org ID to your OpenAI representative for allowlisting, then choose Create plugin, Skills only, Upload ZIP with the local MCP config. Include the server and its dependencies; `${PLUGIN_ROOT}` is available. Result: "Desktop only" badge, install from the ChatGPT desktop app only, usable only in threads that run locally [openai-desktop-only].
- The portal does not accept `.mcpb` files, and Claude marketplace approvals do not transfer [openai-claude].
- Guidelines: explicit boolean `readOnlyHint`, `destructiveHint`, `openWorldHint` on every tool; one tool per operation, no generic executor [openai-guidelines].
- For FlowShip: the public listing needs a partner allowlist that an indie project may not get. Ship config docs and a repo marketplace first (inference).

## 2. Official MCP Registry

- Preview: "Breaking changes or data resets may occur." Metadata only, public servers only [reg-about].
- API base `https://registry.modelcontextprotocol.io`, current path `/v0.1` (`/v0` still served): `GET /v0.1/servers` (`search`, `version=latest`, `cursor`, `updated_since`), `GET /v0.1/servers/{name}/versions[/{version}]`, `POST /v0.1/publish`, `POST /v0.1/validate`. Live build was 1.8.21 on 2026-12-02 [reg-openapi] [reg-aggregators] [reg-version].
- Schema URL: `https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json` is the registry's current constant. The unreleased draft only adds template variables in transport URLs [reg-constants] [reg-schema-changelog].

server.json fields [reg-schema] [reg-faq]:

- Required: `name` (reverse-DNS, 3 to 200 chars, exactly one `/`), `description` (1 to 100 chars), `version` (at most 255 chars).
- Optional: `$schema`, `title` (at most 100), `websiteUrl`, `repository` (`url`, `source`, `id`, `subfolder`), `icons` (`src` HTTPS at most 255 chars, `mimeType`, `sizes`, `theme`), `packages`, `remotes`, `_meta`. Custom data goes under `_meta["io.modelcontextprotocol.registry/publisher-provided"]` (4 KB max).
- Package: `registryType`, `identifier`, `transport` (`{"type": "stdio"}`) required; also `version` (no ranges), `registryBaseUrl`, `fileSha256`, `runtimeHint` (`npx`, `uvx`, `docker`, `dnx`), `runtimeArguments`, `packageArguments`, `environmentVariables`.

Package types and ownership checks [reg-package-types] [reg-constants]:

| registryType | Registry | Ownership proof |
| --- | --- | --- |
| `npm` | registry.npmjs.org | `mcpName` in package.json equals server name |
| `pypi` | pypi.org | `mcp-name: <name>` in README |
| `nuget` | api.nuget.org | `mcp-name: <name>` in README |
| `cargo` | crates.io | visible `mcp-name: <name>` in README (crates.io strips HTML comments) |
| `oci` | docker.io, ghcr.io, quay.io, *.pkg.dev, *.azurecr.io, mcr.microsoft.com | label `io.modelcontextprotocol.server.name` |
| `mcpb` | GitHub or GitLab release assets | URL and hash rules below |

MCPB on GitHub Releases (docs plus validator source) [reg-package-types] [reg-mcpb-go]:

- `identifier` is the full HTTPS asset URL on github.com or gitlab.com. A GitHub path must match `/owner/repo/releases/download/<tag>/<file>`, so a `releases/latest/download/...` URL fails the pattern (inference from the regex).
- The URL must contain "mcp" (case-insensitive). The file name or the `.mcpb` extension both count.
- `fileSha256` is required (64 lowercase hex), from `openssl dgst -sha256 file.mcpb` or `shasum -a 256 file.mcpb`. The registry does not check the hash; clients do before install.
- No `registryBaseUrl`. Package `version` is optional for MCPB.
- At publish time the registry HEADs the URL without following redirects. It accepts 200, or a 3xx with a Location header (GitHub's normal 302). Publish the GitHub release before running `mcp-publisher publish`.
- The MCPB validator ignores the server name, so the asset's repo owner does not have to match the namespace (from source).

mcp-publisher [reg-quickstart] [reg-publisher-readme] [reg-gha]:

- Install: `brew install mcp-publisher`, or the release tarball from github.com/modelcontextprotocol/registry/releases. In CI the docs pin a version (shown: `v1.8.1`) and verify its Sigstore bundle with cosign.
- Commands: `init` (template server.json), `login` (`github`, `github-oidc`, `dns`, `http`, `none` for local testing), `logout`, `publish`, `status`, `validate`.
- Flow: `mcp-publisher init`, edit server.json, `mcp-publisher login github` (device code at github.com/login/device), `mcp-publisher publish`, then check with `curl "https://registry.modelcontextprotocol.io/v0.1/servers?search=io.github.<user>/<name>"`.
- CI: workflow on `v*` tags with `permissions: id-token: write`, then `mcp-publisher login github-oidc` and `mcp-publisher publish`.

Namespaces [reg-auth] [reg-github-at]:

- GitHub auth grants `io.github.<login>/*`, using the login GitHub returns.
- Org namespaces need the org Owner role and do not work with the device flow today (issue #1468). Use Actions OIDC or a PAT with `read:org`.
- Domain namespaces: DNS TXT on the apex, or `https://<domain>/.well-known/mcp-registry-auth`. On macOS the system LibreSSL lacks Ed25519; use `openssl@3`.

Versioning [reg-versioning] [reg-faq]:

- `version` is required, must be unique per publish, and cannot be changed after publish. Semver is recommended.
- Ranges (`^1.2.3`, `1.x`, `>=1.2.3`) are rejected.
- A non-semver version is always marked latest.
- Prerelease (`1.2.3-1`) is the documented way to republish metadata only. It sorts before `1.2.3`, so it is not marked latest if published after it.
- Keep the server version aligned with the package version.
- `mcp-publisher status --status deprecated|deleted` hides versions, but metadata is never removed.

Moderation removes illegal content, malware, spam, and non-functioning servers only [reg-moderation].

Draft for FlowShip (inference; name, asset name, and version to confirm; description is 92 chars):

```json
{
  "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
  "name": "io.github.nealrau/flowship",
  "title": "FlowShip",
  "description": "Native macOS computer use via the FlowShip app: accessibility tree, press, type, menus, OCR.",
  "version": "0.1.0",
  "websiteUrl": "https://github.com/nealrau/flowship",
  "repository": { "url": "https://github.com/nealrau/flowship", "source": "github" },
  "packages": [
    {
      "registryType": "mcpb",
      "identifier": "https://github.com/nealrau/flowship/releases/download/v0.1.0/flowship-mcp-0.1.0-darwin-arm64.mcpb",
      "fileSha256": "<64 hex chars>",
      "transport": { "type": "stdio" }
    }
  ]
}
```

MCPB bundle basics [mcpb-manifest] [mcpb-schema] [mcpb-cli]:

- `manifest.json` (current schema `manifest_version` "0.3") needs `name`, `version`, `description`, `author.name`, and `server`. Use `server.type: "binary"` with `entry_point` and `mcp_config` (`${__dirname}` for bundle paths).
- `compatibility.platforms: ["darwin"]`. There is no CPU-architecture field, so state Apple Silicon in the description.
- CLI: `npm install -g @anthropic-ai/mcpb`, then `mcpb init`, `validate`, `pack`, `sign`, `verify`, `info`.
- The bundle would carry a copy of the relay binary, which still needs the running app. Sign and notarize it, since hosts run a downloaded binary (Gatekeeper handling by each host unconfirmed) (inference).

## 3. MCP specification

Latest version string: `2026-07-28` (`/specification/latest` redirects there). Earlier: `2025-11-25`, `2025-06-18` [spec-index] [spec-changelog].

Changes from 2025-06-18 to 2025-11-25 that touch a tools server [spec-changelog-1125] [spec-schema] [spec-tools]:

- Optional `icons` on tools, resources, resource templates, and prompts; `Implementation` (serverInfo) gained optional `description`. The current schema's `Implementation` also has `icons` and `websiteUrl`.
- Tool name guidance: 1 to 128 chars from `A-Z a-z 0-9 _ - .`, case-sensitive, unique per server.
- Input validation failures should come back as tool execution errors (`isError: true`), not JSON-RPC errors.
- JSON Schema 2020-12 is the default dialect. stdio servers may log anything to stderr.
- Experimental tasks, URL-mode elicitation, and tool calling in sampling were added (tasks later moved to an extension).

Changes from 2025-11-25 to 2026-07-28 [spec-changelog] [spec-basic] [spec-discover] [spec-caching] [spec-stdio] [spec-tools]:

- No `initialize` / `notifications/initialized`. Every request carries `_meta` with `io.modelcontextprotocol/protocolVersion` (required) and `io.modelcontextprotocol/clientCapabilities` (required); `io.modelcontextprotocol/clientInfo` is optional but should be sent. A request missing required fields is malformed. Servers should put `io.modelcontextprotocol/serverInfo` in each result's `_meta`.
- `server/discover` is mandatory. It returns `supportedVersions`, `capabilities`, `_meta` serverInfo, optional `instructions`, plus `ttlMs` and `cacheScope`.
- Errors: unsupported version returns `UnsupportedProtocolVersionError` (code -32022) with `data.supported` and `data.requested`; MissingRequiredClientCapability is -32021.
- Every result has `resultType`: `"complete"`, or `"input_required"` for multi round-trip requests.
- `server/discover`, `tools/list`, `prompts/list`, `resources/list`, `resources/templates/list`, and `resources/read` must include `ttlMs` (>= 0) and `cacheScope` (`"public"` or `"private"`). `tools/list` should be in a stable order.
- Server-to-client requests (sampling, elicitation, roots) are replaced by `InputRequiredResult` retries. On stdio the server must not write JSON-RPC requests to stdout.
- `ping`, `logging/setLevel`, and `notifications/roots/list_changed` are removed. Log level now comes per request in `_meta` (`io.modelcontextprotocol/logLevel`), and no `notifications/message` is sent unless asked. List-changed notifications move to opt-in `subscriptions/listen`.
- `inputSchema` / `outputSchema` may use any JSON Schema 2020-12. `structuredContent` may be any JSON value; with `outputSchema` it must conform, and a serialized-JSON text block should still be sent for older clients.
- Tasks became the `io.modelcontextprotocol/tasks` extension, and capabilities gained `extensions`. Roots, Sampling, and Logging are deprecated.

Unchanged but still needed [spec-schema] [spec-progress] [spec-stdio]:

- Tool annotations are hints and untrusted unless the server is trusted: `title`, `readOnlyHint` (default false), `destructiveHint` (default true), `idempotentHint` (default false), `openWorldHint` (default true).
- Progress: the client sends `progressToken` in request `_meta`; the server may send `notifications/progress` with `progressToken`, increasing `progress`, and optional `total` and `message`.
- Cancellation uses `notifications/cancelled`. Servers should exit when stdin closes.

Backward compatibility [spec-versioning] [spec-stdio]:

- A "dual-era" server answers `initialize` with legacy semantics for that stdio process, and serves `_meta` requests statelessly.
- Dual-era clients probe stdio with `server/discover` first and fall back to `initialize` on a non-modern error or timeout.
- A modern-only server should name its supported versions in the error it returns to `initialize`.

flowship-mcp checklist (inference):

- Be dual-era: `supportedVersions` such as `["2026-07-28", "2025-11-25", "2025-06-18"]`.
- Keep `tools/list` static and stable, with `ttlMs`.
- Give every tool explicit annotations (OpenAI requires them, and Codex `writes` mode reads `readOnlyHint`).
- Use `outputSchema` plus `structuredContent` plus a text fallback.
- Return `isError: true` when FlowShip refuses an action (permission mode, password field).
- Send progress while waiting for the user's OK in FlowShip.
- Keep the core guidance in the first 512 characters of `instructions`.
- Use HTTPS or `data:` icons (registry icons must be HTTPS).

The Rust SDK is Tier 1, and Tier 1 SDKs ship new protocol features before a spec release. Whether the rmcp version in use is dual-era is unconfirmed [mcp-sdks] [sdk-tiers].

## 4. Other places to list

### Cursor (now Grok Build)

- cursor.com shows "Cursor is now Grok Build", and docs redirect to docs.grok.com/build [cursor-changelog] [grok-mcp].
- Config: `~/.cursor/mcp.json` (global) or `.cursor/mcp.json` (project). stdio fields: `type` ("stdio", listed as required), `command` (on PATH or a full path), `args`, `env`, `envFile` [grok-mcp].
- Install link: `cursor://anysphere.cursor-deeplink/mcp/install?name=$NAME&config=$BASE64_ENCODED_CONFIG`, where config is the server JSON, base64'd, then URL-encoded. The `cursor://` scheme survived the rename; `grok://` opens nothing [grok-install-links] [grok-deeplinks].
- FlowShip link (computed from the documented example form, untested): `cursor://anysphere.cursor-deeplink/mcp/install?name=flow&config=eyJjb21tYW5kIjoiL0FwcGxpY2F0aW9ucy9GbG93U2hpcC5hcHAvQ29udGVudHMvTWFjT1MvZmxvd3NoaXAtbWNwIn0%3D`
- Marketplace (cursor.com/marketplace): curated, every plugin and every update manually reviewed, open source required, "a small group of trusted partners", opening "more broadly as vetting standards mature" [grok-security].
- To submit, push to a public Git repo and send the link at cursor.com/marketplace/publish. The checklist includes a valid `plugin.json` or `.cursor-plugin/plugin.json`, a kebab-case name, a README, and no absolute paths [grok-plugin-ref].
- Grok Build loads Agent Plugins but does not expand `${PLUGIN_ROOT}` / `${PLUGIN_DATA}`; use `${CURSOR_PLUGIN_ROOT}` [grok-plugin-ref].
- Community plugins and MCP servers live on cursor.directory [grok-plugins]. Its submission steps are unconfirmed (the site served a bot checkpoint).

### VS Code, Copilot, GitHub MCP Registry

- VS Code's Copilot harness reads `~/.copilot/mcp-config.json` (or `$COPILOT_HOME`) and workspace-root `.mcp.json`, with a top-level `mcpServers` and `"type": "stdio"` entries. `.vscode/mcp.json` belongs to the Local harness, which is deprecated and will be removed in February 2027 [vscode-mcp-config].
- Links: `vscode:mcp/install?<url-encoded {"name":...,"command":...}>`; `vscode:mcp/by-name/<registry-server-name>` resolves against the active gallery; the web wrapper is `https://vscode.dev/redirect?url=<encoded>` [vscode-mcp-api]. Which config file the install link writes under the Copilot harness is unconfirmed.
- FlowShip install link (computed, untested): `vscode:mcp/install?%7B%22name%22%3A%22flow%22%2C%22command%22%3A%22%2FApplications%2FFlowShip.app%2FContents%2FMacOS%2Fflowship-mcp%22%7D`
- Discovery runs through the Customization Marketplace (preview) "GitHub Feed" source (experimental, `@type:mcp`) [vscode-mcp-servers].
- Plugins: VS Code reads Agent Plugins and Claude formats. Deep link: `vscode://chat-plugin/install?source=owner%2Frepo&plugin=<name>`. The docs name github/copilot-plugins and github/awesome-copilot as marketplaces to browse [vscode-agent-plugins].
- awesome-copilot takes external plugins through an issue-form review (public GitHub repos only in v1), not direct PRs [awesome-copilot].
- GitHub MCP Registry (github.com/mcp) is "a curated list", in public preview [gh-docs-mcp]. The Sep 2025 launch post said OSS-registry servers would "automatically appear" [gh-blog-launch]; the Oct 2025 how-to says to email partnerships@github.com after publishing [gh-blog-howto]. The process as of Dec 2026 is unconfirmed.

### Smithery

- Now part of Arcade. On 2026-10-31 it shut down server URLs, the API, accounts and API keys, and the CLI and SDKs. smithery.ai stays up as a public, non-proxied directory with a curated set of verified servers [smithery-future].
- No self-serve submission path remains (inference; unconfirmed).

### Glama

- Indexes GitHub, the official registry, and community submissions [glama-llms].
- To submit, click "Add MCP Server" on the servers page and give the GitHub repo URL, a display name, and a short description. Automated license, security, and health checks run; source-run servers must be on GitHub [glama-faq].
- Claiming: the repo owner gets access directly. For org repos, commit `glama.json` with `{"$schema": "https://glama.ai/mcp/schemas/server.json", "maintainers": ["<github-user>"]}` [glama-faq].
- Ranking counts a Glama release built from an Admin Dockerfile, tool-definition quality, license, README plus glama.json, and claimed status [glama-faq]. A macOS-only server cannot run in that Linux build, so expect no health or tool scores (inference).

### PulseMCP

- Submissions are paused: "We are not accepting new MCP server or client submissions right now". The page was last updated 2026-09-03.
- It advises publishing to the official registry; "we will pick it up automatically once we are back" [pulse-submit]. Read via WebFetch; curl was blocked by Cloudflare.

### mcp.so

- /submit takes MCP Server (GitHub repo URL), Remote Server, MCP Client, or AI Product.
- A $39 one-time paid listing publishes immediately without review [mcpso-submit].
- llms.txt says anyone can submit [mcpso-llms]. A free reviewed path is implied but unconfirmed. Whether to pay is the owner's call.

### Others worth doing

- Agent Plugins clients: VS Code, Cursor, GitHub Copilot, ChatGPT and Codex, Kiro, Hermes Agent, OpenClaw, Grok Bot, NanoClaw, OpenHands, Google Antigravity, and Devin support stdio; Perplexity Computer is HTTP only [ap-clients]. The steering committee includes Amazon, Cursor, Microsoft, OpenAI, and Vercel [ap-home]. One conformant package should cover most of them (inference).
- Gemini CLI gallery: auto-indexes public GitHub repos that have the `gemini-cli-extension` topic and `gemini-extension.json` at the root. `mcpServers` uses `${extensionPath}`. Platform archives are named like `darwin.arm64.<name>.tar.gz` [gemini-release] [gemini-ref].
- LM Studio: `lmstudio://add_mcp?name=<name>&config=<base64 JSON>` for an "Add to LM Studio" button [lmstudio].
- punkpeye/awesome-mcp-servers: PR to the README. It requires a backlink to the server's Glama listing [awesome-mcp].
- ARD: optional `https://<domain>/.well-known/ard.json` (entries with `urn:air:` identifier, `type: application/mcp-server+json`, `url`, `representativeQueries`) [ard-publish]. GitHub's agent finder implements ARD [gh-docs-mcp].

## 5. Suggested order for FlowShip (inference)

1. Make flowship-mcp dual-era and annotate every tool (section 3).
2. Document manual setup: Codex TOML and `codex mcp add`, the Cursor and VS Code links, `~/.copilot/mcp-config.json`, the LM Studio link.
3. In release CI: attach `flowship-mcp-<ver>-darwin-arm64.mcpb` to the GitHub release, compute its sha256, then `mcp-publisher login github-oidc` and `publish`.
4. Make the plugin portable: root `plugin.json` plus `mcp.json` with `command: "./bin/flowship-mcp"` (shim), keep `.claude-plugin/`, add `.agents/plugins/marketplace.json` with `policy` and `category`. Test `codex plugin marketplace add nealrau/flowship` and the VS Code plugin link.
5. List on Glama, then awesome-mcp-servers, awesome-copilot (issue form), the Grok Build marketplace (curated), and the Gemini gallery (topic plus manifest). mcp.so if the owner wants to pay. Skip Smithery (no self-serve) and PulseMCP (paused; reads the registry later). Ask OpenAI about desktop-only allowlisting only if a rep relationship exists.

## 6. Gaps and unconfirmed items

- Which MCP protocol versions Codex clients speak; whether Codex's tool timeout resets on progress notifications.
- Whether Codex CLI (not just the desktop app) reads `.claude-plugin/marketplace.json`, and whether legacy entries need `policy`.
- Whether Agent Plugins clients reject an absolute `command` path.
- Which hosts install `registryType: mcpb` from registry metadata, and how they handle quarantined binaries.
- GitHub MCP Registry inclusion process now; cursor.directory submission steps; mcp.so free path; the config file `vscode:mcp/install` writes.

## Sources

Citation tags used above, with their URLs:

- [codex-mcp] https://learn.chatgpt.com/docs/extend/mcp
- [codex-config-ref] https://learn.chatgpt.com/docs/config-file/config-reference
- [codex-cli-ref] https://learn.chatgpt.com/docs/developer-commands?surface=cli
- [chatgpt-app] https://learn.chatgpt.com/docs/app
- [codex-cloud] https://learn.chatgpt.com/docs/cloud
- [chatgpt-plugins] https://learn.chatgpt.com/docs/plugins
- [openai-build] https://developers.openai.com/plugins/build/plugins
- [openai-submission] https://developers.openai.com/plugins/deploy/submission
- [openai-desktop-only] https://developers.openai.com/plugins/deploy/desktop-only
- [openai-claude] https://developers.openai.com/plugins/guides/submit-claude-plugin
- [openai-guidelines] https://developers.openai.com/plugins/plugin-guidelines
- [ap-home] https://agent-plugins.org/
- [ap-mcp] https://agent-plugins.org/plugin-authors/mcp-servers
- [ap-clients] https://agent-plugins.org/compatible-clients
- [ap-plugin-schema] https://agent-plugins.org/schemas/1.0.0/plugin.schema.json
- [ap-mcp-schema] https://agent-plugins.org/schemas/1.0.0/mcp.schema.json
- [reg-about] https://modelcontextprotocol.io/registry/about
- [reg-quickstart] https://modelcontextprotocol.io/registry/quickstart
- [reg-package-types] https://modelcontextprotocol.io/registry/package-types
- [reg-auth] https://modelcontextprotocol.io/registry/authentication
- [reg-versioning] https://modelcontextprotocol.io/registry/versioning
- [reg-gha] https://modelcontextprotocol.io/registry/github-actions
- [reg-faq] https://modelcontextprotocol.io/registry/faq
- [reg-moderation] https://modelcontextprotocol.io/registry/moderation-policy
- [reg-aggregators] https://modelcontextprotocol.io/registry/registry-aggregators
- [reg-openapi] https://registry.modelcontextprotocol.io/openapi.yaml
- [reg-version] https://registry.modelcontextprotocol.io/v0.1/version
- [reg-schema] https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json
- [reg-schema-changelog] https://cdn.jsdelivr.net/gh/modelcontextprotocol/registry@main/docs/reference/server-json/CHANGELOG.md
- [reg-constants] https://cdn.jsdelivr.net/gh/modelcontextprotocol/registry@main/pkg/model/constants.go
- [reg-mcpb-go] https://cdn.jsdelivr.net/gh/modelcontextprotocol/registry@main/internal/validators/registries/mcpb.go
- [reg-github-at] https://cdn.jsdelivr.net/gh/modelcontextprotocol/registry@main/internal/api/handlers/v0/auth/github_at.go
- [reg-publisher-readme] https://cdn.jsdelivr.net/gh/modelcontextprotocol/registry@main/cmd/publisher/README.md
- [mcpb-manifest] https://cdn.jsdelivr.net/gh/modelcontextprotocol/mcpb@main/MANIFEST.md
- [mcpb-schema] https://cdn.jsdelivr.net/gh/modelcontextprotocol/mcpb@main/schemas/mcpb-manifest-latest.schema.json
- [mcpb-cli] https://cdn.jsdelivr.net/gh/modelcontextprotocol/mcpb@main/CLI.md
- [spec-index] https://modelcontextprotocol.io/specification/2026-07-28
- [spec-changelog] https://modelcontextprotocol.io/specification/2026-07-28/changelog
- [spec-changelog-1125] https://modelcontextprotocol.io/specification/2025-11-25/changelog
- [spec-versioning] https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning
- [spec-basic] https://modelcontextprotocol.io/specification/2026-07-28/basic/index
- [spec-discover] https://modelcontextprotocol.io/specification/2026-07-28/server/discover
- [spec-caching] https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching
- [spec-stdio] https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio
- [spec-tools] https://modelcontextprotocol.io/specification/2026-07-28/server/tools
- [spec-progress] https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/progress
- [spec-schema] https://modelcontextprotocol.io/specification/2026-07-28/schema
- [mcp-sdks] https://modelcontextprotocol.io/docs/2026-07-28/sdk
- [sdk-tiers] https://modelcontextprotocol.io/community/sdk-tiers
- [cursor-changelog] https://cursor.com/changelog
- [grok-mcp] https://docs.grok.com/build/agents-window/mcp
- [grok-install-links] https://docs.grok.com/build/agents-window/mcp/install-links
- [grok-deeplinks] https://docs.grok.com/build/agents-window/reference/deeplinks
- [grok-plugins] https://docs.grok.com/build/agents-window/plugins
- [grok-plugin-ref] https://docs.grok.com/build/agents-window/reference/plugins
- [grok-security] https://docs.grok.com/build/agents-window/help/security-and-privacy/marketplace-security
- [vscode-mcp-servers] https://code.visualstudio.com/docs/agent-customization/mcp-servers
- [vscode-mcp-config] https://code.visualstudio.com/docs/agents/reference/mcp-configuration
- [vscode-mcp-api] https://code.visualstudio.com/api/extension-guides/ai/mcp
- [vscode-agent-plugins] https://code.visualstudio.com/docs/agent-customization/agent-plugins
- [awesome-copilot] https://cdn.jsdelivr.net/gh/github/awesome-copilot@main/CONTRIBUTING.md
- [gh-docs-mcp] https://docs.github.com/en/copilot/concepts/customizations/mcp
- [gh-blog-launch] https://github.blog/ai-and-ml/github-copilot/meet-the-github-mcp-registry-the-fastest-way-to-discover-mcp-servers/
- [gh-blog-howto] https://github.blog/ai-and-ml/generative-ai/how-to-find-install-and-manage-mcp-servers-with-the-github-mcp-registry/
- [smithery-future] https://smithery.ai/future
- [glama-llms] https://glama.ai/llms.txt
- [glama-faq] https://glama.ai/mcp/faq
- [pulse-submit] https://www.pulsemcp.com/submit
- [mcpso-submit] https://mcp.so/submit
- [mcpso-llms] https://mcp.so/llms.txt
- [gemini-release] https://geminicli.com/docs/extensions/releasing/
- [gemini-ref] https://geminicli.com/docs/extensions/reference/
- [lmstudio] https://lmstudio.ai/docs/app/mcp/deeplink
- [awesome-mcp] https://cdn.jsdelivr.net/gh/punkpeye/awesome-mcp-servers@main/CONTRIBUTING.md
- [ard-publish] https://agenticresourcediscovery.org/how_to_publish/
