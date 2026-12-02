# Code Mode: bring-your-own-API-key coding agent in a Tauri v2 app (Claude Agent SDK vs. own loop, providers, keys, UX, terms) — researched 2026-12-02

Tag legend: **[verified]** = read on a primary source in this session (official docs, official repo/package metadata, or the cited scanner source code). **[inferred]** = deduced from verified facts or from secondary sources; the reason is given inline.

Environment note for the report writer: `registry.npmjs.org` and `api.github.com` were unreachable from the research sandbox, so npm metadata was read through the jsDelivr mirror of the npm package (`cdn.jsdelivr.net/npm/...`) and GitHub files through jsDelivr's GitHub mirror (`cdn.jsdelivr.net/gh/...`). These mirror the same published artifacts.

---

## Q1. Should an open-source Tauri app embed the Claude Agent SDK or implement its own Messages API loop? What are the size, licensing, and runtime tradeoffs?

### Takeaway
The Claude Agent SDK is Claude Code packaged as a library: it drives a bundled, proprietary native Claude Code binary (well over 150 MB per platform) and is licensed under Anthropic's Commercial Terms, not an OSI license. It is Claude-only and needs a JS runtime (TypeScript) or Python on top. For an MIT/Apache Tauri app that must hold keys only in the macOS Keychain, support many providers, and keep tight network rules, a Rust-native, provider-neutral tool-use loop is the better default. If Claude Code-grade behavior matters, add an optional adapter that drives a user-installed `claude` binary in headless mode rather than bundling it.

### Cited Findings

#### Agent SDK architecture and runtime
- [verified] Anthropic describes the Agent SDK as a library that runs the Claude Code binary and exposes Claude Code's built-in tools, permissions, sessions and hooks. It contrasts this with the Client SDK, where you write the tool loop yourself, and with Managed Agents, where Anthropic hosts the loop. — [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview)
- [verified] For languages other than Python and TypeScript, the docs say to run the CLI as a subprocess with `-p` and `--output-format json`. — [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview)
- [verified] The TypeScript SDK ships the native Claude Code binary as a platform-specific optional npm dependency (for example `@anthropic-ai/claude-agent-sdk-darwin-arm64`), and the SDK version tracks the bundled Claude Code version. If a package manager skips optional dependencies, the SDK throws `Native CLI binary for <platform>-<arch> not found`, and you then set `pathToClaudeCodeExecutable` to a separately installed `claude`. — [TS SDK reference](https://code.claude.com/docs/en/agent-sdk/typescript)
- [verified] TS SDK runtime: the `executable` option accepts `'bun' | 'deno' | 'node'` and is auto-detected. `bun build --compile` is supported, but the binary must be embedded as an asset and pulled out with `extractFromBunfs()` (v0.3.144+). Bundlers should import from `@anthropic-ai/claude-agent-sdk/core` (v0.3.282+). The `env` option replaces the subprocess environment rather than merging it, so you must spread `process.env` to keep `PATH`. `settingSources: []` disables filesystem settings. `CLAUDE_AGENT_SDK_CLIENT_APP` identifies your app in the User-Agent. — [TS SDK reference](https://code.claude.com/docs/en/agent-sdk/typescript)
- [verified] Published npm metadata for `@anthropic-ai/claude-agent-sdk@0.3.334`: license `SEE LICENSE IN README.md`; `engines.node >=18.14.0`; ESM (`main: sdk.mjs`); no runtime `dependencies`; peerDependencies `@anthropic-ai/sdk >=0.93.0`, `@modelcontextprotocol/sdk ^1.29.0`, `zod ^4.0.0`; eight optional platform packages (linux x64/arm64 glibc and musl, darwin x64/arm64, win32 x64/arm64); `claudeCodeVersion: 2.1.334`. — [package.json via jsDelivr npm mirror](https://cdn.jsdelivr.net/npm/@anthropic-ai/claude-agent-sdk/package.json) (npm page: [npmjs.com](https://www.npmjs.com/package/@anthropic-ai/claude-agent-sdk))
- [verified] The Claude Code CLI package itself (`@anthropic-ai/claude-code@2.1.334`) is now a native binary: `bin.claude` points to `bin/claude.exe`, with eight native optional platform packages and `engines.node >=22.0.0`. Its license field is also `SEE LICENSE IN README.md`. — [Claude Code package.json via jsDelivr](https://cdn.jsdelivr.net/npm/@anthropic-ai/claude-code/package.json)
- [verified] Python `claude-agent-sdk` 0.2.189 (uploaded 2026-11-25): requires Python >=3.10; dependencies are `anyio`, `jsonschema`, `mcp>=1.23,<3`, `sniffio` and `typing-extensions` (on Python <3.11). Wheels are platform-specific. — [PyPI JSON](https://pypi.org/pypi/claude-agent-sdk/json)
- [verified] The Python README says the Claude Code CLI is bundled automatically, with no separate install needed. To use another binary, pass `ClaudeAgentOptions(cli_path=...)`. Custom tools run as in-process SDK MCP servers (`create_sdk_mcp_server`). — [claude-agent-sdk-python README](https://github.com/anthropics/claude-agent-sdk-python)
- [inferred] Version skew: PyPI is at 0.2.189 while npm is at 0.3.334, so the two SDKs are versioned independently. I did not verify which Claude Code build the Python wheels bundle. — [PyPI JSON](https://pypi.org/pypi/claude-agent-sdk/json), [package.json](https://cdn.jsdelivr.net/npm/@anthropic-ai/claude-agent-sdk/package.json)

#### Size
- [verified] The TypeScript package's own JS payload is about 5.27 MB in total (largest files: `sdk.mjs` 1.47 MB, `bridge.mjs` 1.01 MB, `browser-sdk.js` 0.93 MB, `sdk.d.ts` 0.63 MB). — [jsDelivr file listing @0.3.334](https://data.jsdelivr.com/v1/packages/npm/@anthropic-ai/claude-agent-sdk@0.3.334)
- [verified] The darwin-arm64 binary package (`@anthropic-ai/claude-agent-sdk-darwin-arm64@0.3.334`) is too large for jsDelivr, which refused it with "Package size exceeded the configured limit of 150 MB". So the macOS arm64 native binary package is larger than 150 MB. — [jsDelivr data API](https://data.jsdelivr.com/v1/packages/npm/@anthropic-ai/claude-agent-sdk-darwin-arm64@0.3.334)
- [verified] Python wheel sizes (compressed) for 0.2.189: macOS arm64 165.6 MB, macOS x86_64 173.0 MB, manylinux aarch64 174.4 MB, manylinux x86_64 177.8 MB, win_amd64 178.2 MB; the sdist without the binary is 0.41 MB. Almost all of each wheel is the bundled CLI. — [PyPI JSON](https://pypi.org/pypi/claude-agent-sdk/json)
- [inferred] Embedding via the TS SDK means shipping roughly 150–180+ MB of Claude Code binary per architecture, plus a Node/Bun runtime if you use a JS sidecar. A universal macOS build would need both darwin-arm64 and darwin-x64 binaries. (Basis: the sizes above.)

#### License and terms of the SDK itself
- [verified] The overview states that the Commercial Terms of Service govern use of the Agent SDK, including when it powers products offered to your own customers and end users. The exception is any component whose own LICENSE file says otherwise. — [Agent SDK overview — License and terms](https://code.claude.com/docs/en/agent-sdk/overview)
- [verified] The TypeScript repo's LICENSE.md is a copyright notice only (Anthropic PBC, all rights reserved), with use subject to the Commercial Terms. It is not an open-source license. — [claude-agent-sdk-typescript LICENSE.md](https://github.com/anthropics/claude-agent-sdk-typescript/blob/main/LICENSE.md)
- [verified] The Python repo's LICENSE file is MIT (Copyright 2025 Anthropic, PBC), and PyPI metadata says MIT. However, the README says use of the SDK is governed by the Commercial Terms, and the wheels bundle the proprietary CLI. — [Python LICENSE](https://github.com/anthropics/claude-agent-sdk-python/blob/main/LICENSE), [PyPI JSON](https://pypi.org/pypi/claude-agent-sdk/json), [README](https://github.com/anthropics/claude-agent-sdk-python)
- [verified] Products that preinstall or run Claude Code must accept the Commercial Terms and follow conditions: the binary must not be modified, its built-in auth methods (including Claude-account sign-in and the user's own API key) must not be removed or restricted, and usage must not be paid for, resold or intermediated. Each end user authenticates with their own key, subscription or cloud credential. — [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)

#### Built-in capabilities (what you would get "for free")
- [verified] SDK capabilities: built-in tools (read, write and edit files, run commands, web search), hooks, subagents, MCP, permissions, sessions (resume and fork), skills, commands and memory loaded from `.claude/` and `~/.claude/`, and plugins. — [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview)
- [verified] Tool names referenced in the permissions docs include `Read`, `Write`, `Edit`, `NotebookEdit`, `Bash`, `Glob`, `Grep`, `WebFetch`, `AskUserQuestion` and `Agent`. — [SDK permissions](https://code.claude.com/docs/en/agent-sdk/permissions)
- [verified] Permission evaluation order: (1) hooks, (2) deny rules, (3) ask rules, (4) permission mode, (5) allow rules, (6) the `canUseTool` callback. Deny rules apply even in `bypassPermissions`. Calls that are auto-approved never reach `canUseTool`, so checks that must always run belong in a `PreToolUse` hook. — [SDK permissions](https://code.claude.com/docs/en/agent-sdk/permissions)
- [verified] Permission modes: `default`, `dontAsk`, `acceptEdits`, `bypassPermissions`, `plan` and `auto`. `auto` uses a classifier model to review shell commands and network requests. `acceptEdits` auto-approves Edit/Write/NotebookEdit and `mkdir`/`touch`/`rm`/`rmdir`/`mv`/`cp`/`sed` inside the working directories. `bypassPermissions` refuses to start as root or under sudo outside a recognized sandbox. Since Claude Code v2.1.302, SDK apps start in `default` mode unless configured otherwise. — [SDK permissions](https://code.claude.com/docs/en/agent-sdk/permissions)
- [verified] Rule syntax examples: `Bash(npm test *)`, `Bash(rm *)`, and `Edit(//secrets/**)` for absolute paths or `Edit(/secrets/**)` for paths relative to the project. `Edit(...)` rules cover Write and NotebookEdit too. The mode can be changed mid-session with `setPermissionMode()` / `set_permission_mode()`. — [SDK permissions](https://code.claude.com/docs/en/agent-sdk/permissions)
- [verified] Hook events available in both SDKs: `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `UserPromptSubmit`, `Stop`, `SubagentStart`, `SubagentStop`, `PreCompact`, `PermissionRequest`, `Notification`. Many more are TypeScript-only, including `PostToolBatch`, `MessageDisplay`, `StopFailure`, `PostCompact`, `PermissionDenied`, `SessionStart`, `SessionEnd`, `Setup`, `Elicitation`, `ConfigChange`, `InstructionsLoaded`, `FileChanged` and `CwdChanged`. A `PreToolUse` hook can return `permissionDecision` (`allow`/`deny`/`ask`/`defer`) and `updatedInput`. A `PostToolUse` hook can return `additionalContext` or `updatedToolOutput`. — [SDK hooks](https://code.claude.com/docs/en/agent-sdk/hooks)
- [verified] MCP transports: stdio (`command`/`args`), `http` (streamable HTTP; `streamable-http` is accepted as an alias in JSON config), `sse`, and in-process SDK servers. Tools are named `mcp__<server>__<tool>`. Tool search (deferred tool loading) is on by default. `acceptEdits` does not auto-approve MCP tools. — [SDK MCP](https://code.claude.com/docs/en/agent-sdk/mcp)
- [verified] Claude Code's sandboxed Bash uses Seatbelt on macOS and bubblewrap on Linux/WSL2, and is off by default. Writes are limited to the working directory, a temp directory and added directories, with protected paths (for example `.claude/settings*`, shell startup files, `.git/hooks`) denied. Reads are broadly allowed, including `~/.ssh`, unless denied. Network goes through a local proxy with an allowlist that starts empty. It is built on the open-source `@anthropic-ai/sandbox-runtime`. — [Claude Code sandboxing](https://code.claude.com/docs/en/sandboxing); that runtime is Apache-2.0: [sandbox-runtime LICENSE](https://github.com/anthropics/sandbox-runtime)
- [verified] Checkpointing (a Claude Code feature): each prompt creates a checkpoint, and the 100 most recent are kept. `/rewind` (or Esc Esc) can restore code, conversation, or both. Changes made only by Bash are not tracked, edits by most subagents are not restored, and checkpoints are not a replacement for git. — [Claude Code checkpointing](https://code.claude.com/docs/en/checkpointing)

#### Headless CLI: a Node-free way to drive Claude Code from Rust
- [verified] `claude -p` supports `--output-format text|json|stream-json`, `--input-format stream-json`, `--include-partial-messages` (with `--verbose`), `--allowedTools`, `--permission-mode`, `--permission-prompt-tool`, `--permission-prompts none` (v2.1.259+), `--append-system-prompt`, `--settings`, `--mcp-config`, `--json-schema`, `--continue`/`--resume`, and `--max-budget-usd`. Stream-json emits `system/init`, `system/api_retry`, `permission_denied` and `result` events. — [Run Claude Code programmatically](https://code.claude.com/docs/en/headless)
- [verified] `--bare` skips discovery of hooks, skills, plugins, MCP servers, auto memory and CLAUDE.md. In bare mode it never reads OAuth credentials or the system keychain, so it needs `ANTHROPIC_API_KEY` or an `apiKeyHelper`. Hooks (including SDK hook callbacks) do not run in bare mode. Anthropic recommends `--bare` for scripted and SDK calls and says it will become the default for `-p`. — [Run Claude Code programmatically](https://code.claude.com/docs/en/headless)
- [verified] Security caveat: without `--bare`, a `-p` session runs the hooks in a project's `.claude/settings.json` and connects its `.mcp.json` servers even in a folder never trusted, with no trust dialog. — [Run Claude Code programmatically](https://code.claude.com/docs/en/headless)
- [verified] `ANTHROPIC_API_KEY` is sent as the `X-Api-Key` header. With `-p` it is always used when present. — [Claude Code env vars](https://code.claude.com/docs/en/env-vars)
- [verified] Claude Code makes non-inference network calls (auto-updates, telemetry, error reporting, feedback, release notes, feature-flag fetches, availability checks). `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` disables them; even `0` or `false` disables, so unset it to re-enable. `DISABLE_TELEMETRY`, `DISABLE_ERROR_REPORTING`, `CLAUDE_CODE_DISABLE_FEATURE_FLAGS` (v2.1.319+) and `CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL` exist too. — [Claude Code env vars](https://code.claude.com/docs/en/env-vars)

#### Direct Messages API loop (own harness)
- [verified] Official Anthropic client SDKs exist for Python, TypeScript, C#, Go, Java, PHP and Ruby, plus the `ant` CLI. **There is no official Rust SDK.** Current versions: TS `@anthropic-ai/sdk` 1.16.0, Python `anthropic` 2.16.0. Anthropic also lists an OpenAI SDK compatibility layer. — [SDKs, CLI, and libraries](https://platform.claude.com/docs/en/cli-sdks-libraries/overview)
- [verified] Every request needs an `anthropic-version` header. The newest version is `2026-10-21`. Under it, `temperature`, `top_p` and `top_k` are removed (sending them returns a 400 on every model), and so are `document` blocks in assistant messages. `2023-06-01` remains in the version history. — [API versions](https://platform.claude.com/docs/en/api/versioning)
- [verified] Loop mechanics: client tools make Claude return `stop_reason: "tool_use"` with `tool_use` blocks. Your code runs each call and sends back `tool_result` blocks (with `tool_use_id`) in the next user message. `tool_choice: {type:"auto", disable_parallel_tool_use:true}` limits a turn to one call, and `strict: true` guarantees schema-conformant inputs. Auth is the `x-api-key` header plus `anthropic-version: 2026-10-21`. — [Tool use overview](https://platform.claude.com/docs/en/agents-and-tools/tool-use/overview)
- [verified] Anthropic-schema client tools (bash, text editor, memory, computer use, browser use) have schemas that Anthropic publishes and trains Claude on, but your application executes them. — [Tool use overview](https://platform.claude.com/docs/en/agents-and-tools/tool-use/overview)
- [verified] Text editor tool: `type: "text_editor_20250728"`, `name: "str_replace_based_edit_tool"`, optional `max_characters`. Commands are `view` (with `view_range`), `str_replace` (`old_str` must match exactly, including whitespace), `create` and `insert`. Recommended practice: validate paths against directory traversal, back up files before editing, and make sure a replacement matches exactly one location. — [Text editor tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/text-editor-tool)
- [verified] Bash tool: `type: "bash_20250124"`, with inputs `command` and `restart`. It expects a persistent bash session. The host owns the shell, timeout and safety checks, and should run commands in their own process group so a timeout kills every child. Use a command allowlist rather than a blocklist. — [Bash tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/bash-tool)
- [verified] Fine-grained tool streaming: setting `eager_input_streaming: true` on a tool streams its input as `input_json_delta` / `partial_json` without server-side buffering. No beta header is needed; it replaces `fine-grained-tool-streaming-2025-05-14`. The accumulated JSON can be invalid or cut off at `max_tokens`. Return `{"INVALID_JSON": "..."}` as a `tool_result` with `is_error: true`. Available on every model. — [Fine-grained tool streaming](https://platform.claude.com/docs/en/agents-and-tools/tool-use/fine-grained-tool-streaming)
- [verified] Prompt caching:
  - Turn it on with a top-level `cache_control: {type:"ephemeral"}` (automatic) or with up to 4 explicit breakpoints.
  - TTL is 5 minutes by default (writes cost 1.25×) or 1 hour (writes cost 2×).
  - Reads cost 0.1× of base input, except 0.05× on Opus 5.5 and Sonnet 5.5, and 0.025× on Fable 5.2 and 5.1.
  - The minimum cacheable prefix is 512 tokens on Opus 5.5, Sonnet 5.5, Haiku 5.5 and Fable 5.x.
  - Prefix order is tools → system → messages. Changing tool definitions invalidates everything; changing thinking or effort settings invalidates messages.
  - Check `cache_read_input_tokens` and `cache_creation_input_tokens` in usage.
  - [Prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching)
- [verified] Thinking:
  - Thinking is on by default on Claude 5+ models, and `display` defaults to `"omitted"`. Set `thinking: {type:"adaptive", display:"summarized"}` to stream readable summaries.
  - The raw chain of thought is never returned.
  - Thinking blocks must be passed back unchanged; the signature carries the encrypted reasoning.
  - `display: "updates"` (beta) returns short progress notes between tool calls.
  - [Thinking](https://platform.claude.com/docs/en/build-with-claude/thinking)
- [verified] Extended thinking (`thinking.type: "enabled"` + `budget_tokens`) is deprecated on Opus 4.6 and Sonnet 4.6 and not accepted on later models. — [Models overview](https://platform.claude.com/docs/en/about-claude/models/overview)

#### Tauri embedding mechanics
- [verified] Tauri v2 sidecars are declared in `bundle.externalBin`. Each binary needs a `-$TARGET_TRIPLE` filename suffix (for example `-aarch64-apple-darwin`). Rust spawns one with `app.shell().sidecar("name")`; the frontend uses `Command.sidecar(...)` from `@tauri-apps/plugin-shell`. Capabilities need `shell:allow-execute` or `shell:allow-spawn` with `sidecar: true`, and arguments can be pinned or regex-validated. The docs also list a separate "Node.js as a sidecar" guide. — [Tauri v2 sidecar](https://v2.tauri.app/develop/sidecar/)

### Inferences
- [inferred] **Recommendation: build a Rust-native, provider-neutral loop and keep the key in the Rust core.**
  - Size: the SDK route adds 150–180+ MB per architecture, plus a JS runtime for the TS SDK. That is larger than a typical whole Tauri app.
  - Licensing: the Agent SDK and binary are proprietary and governed by the Commercial Terms, with conditions for anyone who preinstalls the binary. That fits poorly with redistribution inside an MIT/Apache project.
  - Providers: the Agent SDK only authenticates to Claude (Anthropic API or cloud providers), so OpenAI-compatible providers would need a second engine anyway.
  - Network policy: the binary makes non-inference network calls unless env vars turn them off, which matters for FlowShip's "Code mode is the only networked inference" rule.
  - Key exposure: the binary takes the key through an env var or `apiKeyHelper` in a child process, a wider exposure surface than an in-process `reqwest` client.
  - Sources: [overview](https://code.claude.com/docs/en/agent-sdk/overview), [PyPI](https://pypi.org/pypi/claude-agent-sdk/json), [jsDelivr](https://data.jsdelivr.com/v1/packages/npm/@anthropic-ai/claude-agent-sdk-darwin-arm64@0.3.334), [legal](https://code.claude.com/docs/en/legal-and-compliance), [env vars](https://code.claude.com/docs/en/env-vars).
- [inferred] **Optional "Use my installed Claude Code" adapter:** spawn the user's own `claude` with `-p --bare --input-format stream-json --output-format stream-json`.
  - Pass `ANTHROPIC_API_KEY` from the Keychain in the child env, set `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, and use `--permission-prompt-tool` pointing at a FlowShip-provided MCP server to route approvals to the UI. Hooks do not run under `--bare`.
  - This avoids redistributing the binary and avoids running repo-supplied hooks or MCP servers.
  - Open question: whether forcing `--bare` (which skips OAuth/keychain login) counts as "restricting authentication methods" under the legal page. Ask Anthropic before shipping. — [headless](https://code.claude.com/docs/en/headless), [legal](https://code.claude.com/docs/en/legal-and-compliance)
- [inferred] Reimplementing the TS SDK's `canUseTool` from Rust would mean speaking the SDK's control protocol over stdio. The public docs mention control requests (for example `initialize`) but do not document the protocol for third-party clients, so that route would be fragile. — [SDK MCP page mentions initialize control request](https://code.claude.com/docs/en/agent-sdk/mcp)
- [inferred] **Own-loop design (Anthropic path):**
  - POST `https://api.anthropic.com/v1/messages` with `anthropic-version: 2026-10-21` and `stream: true`. Never send temperature/top_p/top_k.
  - Use top-level automatic `cache_control`.
  - Request `thinking: {type:"adaptive", display:"summarized"}` so the terminal can show reasoning summaries, and pass thinking blocks back unchanged.
  - Set `eager_input_streaming: true` on write/edit tools so large file bodies stream.
  - Treat `str_replace` "exactly one match" semantics as the contract for `edit_file`.
  - For Claude, consider the trained Anthropic-schema tools (`text_editor_20250728`, `bash_20250124`). For OpenAI-compatible providers, use your own JSON-schema tools: `read_file`, `write_file`, `edit_file{path, old_string, new_string, replace_all}`, `list_dir`, `glob`, `grep`, `run_command{command, cwd, timeout_ms}`.
  - Sources: [versioning](https://platform.claude.com/docs/en/api/versioning), [caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching), [thinking](https://platform.claude.com/docs/en/build-with-claude/thinking), [text editor](https://platform.claude.com/docs/en/agents-and-tools/tool-use/text-editor-tool), [bash](https://platform.claude.com/docs/en/agents-and-tools/tool-use/bash-tool), [FGTS](https://platform.claude.com/docs/en/agents-and-tools/tool-use/fine-grained-tool-streaming)
- [inferred] Without a Rust SDK, FlowShip writes its own typed HTTP/SSE client (`reqwest` + an SSE parser) or uses a community crate. The `ant` CLI and the TS SDK are the reference shapes to copy. — [SDKs overview](https://platform.claude.com/docs/en/cli-sdks-libraries/overview)
- [inferred] Anthropic's Apache-2.0 `sandbox-runtime` (Seatbelt/bubblewrap plus a network proxy) is the closest license-compatible prior art for sandboxing `run_command`. It is a JS/TS package, so FlowShip would port its approach (a Seatbelt profile plus an egress proxy) to Rust or invoke it as a tool. — [sandboxing](https://code.claude.com/docs/en/sandboxing), [sandbox-runtime](https://github.com/anthropics/sandbox-runtime)

### Gaps
- Exact uncompressed size of the darwin-arm64 binary. jsDelivr refuses packages over 150 MB and the npm registry was unreachable from the sandbox; the PyPI wheel sizes serve as a proxy.
- Which Claude Code version the Python 0.2.189 wheels bundle.
- The Tauri "Node.js as a sidecar" guide page could not be fetched (socket error), so its packaging recipe (pkg / Node SEA) and size figures are unverified.
- Whether the SDK's stdio control protocol is documented anywhere for non-SDK clients. Nothing was found.
- Whether Claude Code supports non-Claude models through `ANTHROPIC_BASE_URL` gateways in an officially sanctioned way. Not researched; assume Claude-only.

---

## Q2. What are the current Anthropic and OpenAI model IDs and API features relevant to a coding agent as of December 2026 (and which OpenAI-compatible endpoints exist)?

### Takeaway
Anthropic's current lineup has a 1M-token context and 128K output across the board. Anthropic tells developers to start with `claude-opus-5-5` for most workloads, with `claude-sonnet-5-5` cheaper and `claude-fable-5-2` for the hardest long-horizon work. OpenAI's flagship family is GPT-6.x: `gpt-6.2-astra` for the hardest coding, `gpt-6.2-sol` for coding and agents at scale. OpenAI recommends the Responses API for new work, and the newest Astra/Sol models require it for tool calling. Most other providers expose OpenAI Chat Completions-compatible endpoints at distinct base URLs. Several also expose `/v1/responses`. Model pickers should be populated live from each provider's models endpoint.

### Cited Findings

#### Anthropic models (Claude API IDs)
- [verified] Latest models:

  | Model | ID | Price in/out per MTok | Context | Max output | Thinking | Default effort |
  | --- | --- | --- | --- | --- | --- | --- |
  | Claude Fable 5.2 | `claude-fable-5-2` | $8 / $40 | 1M | 128K | adaptive, always on | `high` |
  | Claude Opus 5.5 | `claude-opus-5-5` | $4 / $20 | 1M | 128K | adaptive, always on | `medium` |
  | Claude Sonnet 5.5 | `claude-sonnet-5-5` | $2 / $10 | 1M | 128K | adaptive | `high` |
  | Claude Haiku 5.5 | `claude-haiku-5-5` | from $0.10 / $0.50 | 1M | 128K | adaptive | `medium` |

  All four have a reliable knowledge cutoff of Jun 2026. Anthropic says to start with Opus 5.5 for most workloads and describes it as built for long-running agentic coding. — [Models overview](https://platform.claude.com/docs/en/about-claude/models/overview)
- [verified] Still listed: Fable 5.1 / Fable 5 ($10/$50), Opus 5 and Opus 4.8/4.7/4.6 ($5/$25, 1M), Opus 4.5 (200K), Sonnet 5 ($2/$10, 1M), Sonnet 4.6 ($3/$15, 1M) and Haiku 4.5 (200K, $1/$5). Mythos 5.x models have limited availability (verified organizations only). Sonnet 4.5, Opus 4.1 and Opus 4 are retired except on some cloud platforms. — [Models overview](https://platform.claude.com/docs/en/about-claude/models/overview)
- [verified] Every Claude model ID is a pinned snapshot, including the dateless IDs used from the 4.6 generation onward. Retirement for the current four is not sooner than Sep–Nov 2027. The Batch API allows up to 300K output with beta `output-300k-2026-03-24`. — [Models overview](https://platform.claude.com/docs/en/about-claude/models/overview)
- [verified] The Models API (`GET /v1/models`) returns `max_input_tokens`, `max_tokens`, a `capabilities` object (including whether thinking can be disabled) and a `line` field for grouping model pickers. — [Models overview — Using the Models API](https://platform.claude.com/docs/en/about-claude/models/overview)
- [verified] Tool-use system-prompt overhead is 286 tokens for Opus 5.5 and Sonnet 5.5 (`auto`/`none`). The table has no entry for those two models under forced `any`/`tool`. — [Tool use overview — Pricing](https://platform.claude.com/docs/en/agents-and-tools/tool-use/overview)
- [inferred] The blank cells are consistent with Opus 5.5 and Sonnet 5.5 not supporting forced `tool_choice`. An agent loop should use `auto` and steer through the prompt. (Basis: the table above; Anthropic's model-migration guidance says forced tool_choice returns 400 on these models, but I did not fetch that page.)

#### OpenAI models and API surface
- [verified] Flagship models:

  | Model | ID | Price in/out per MTok | Reasoning levels | Positioning |
  | --- | --- | --- | --- | --- |
  | GPT-6.2 Astra | `gpt-6.2-astra` | $8 / $40 | low–max | most capable; complex reasoning and coding |
  | GPT-6.2 Sol | `gpt-6.2-sol` | $2 / $10 | low–max | everyday work, coding and agents at scale |
  | GPT-6.1 Terra | `gpt-6.1-terra` | $1 / $5 | none–max | fast and efficient |
  | GPT-6 Luna | `gpt-6-luna` | $0.10 / $0.50 | none–max | high-volume tasks |

  All four have a 1.05M-token context and 128K max output. — [OpenAI models](https://developers.openai.com/api/docs/models)
- [verified] OpenAI recommends the Responses API for all new projects. Chat Completions is still supported, with no deprecation date given. The Assistants API was sunset on Aug 26, 2026. — [Migrate to Responses](https://developers.openai.com/api/docs/guides/migrate-to-responses)
- [verified] Responses vs. Chat Completions differences:
  - Responses uses `input` items instead of `messages` and returns `output` items such as `reasoning`, `message` and `function_call`.
  - Tool definitions are flat (`{"type":"function","name":...,"parameters":...}`) instead of nested under `function`.
  - Tool calls pair `function_call` and `function_call_output` items by `call_id`.
  - `previous_response_id` or manual replay carries state. With `store:false`, reasoning items carrying `encrypted_content` must be replayed.
  - Streaming uses typed SSE events such as `response.output_text.delta` and `response.function_call_arguments.delta`.
  - Chat Completions cannot use OpenAI-hosted tools natively.
  - [Migrate to Responses](https://developers.openai.com/api/docs/guides/migrate-to-responses)
- [verified] The migration guide says GPT-6 Astra and GPT-6.1 Sol require the Responses API for tool calling. From GPT-5.4 on, Chat Completions does not support tool calling with any `reasoning_effort` other than `none`. — [Migrate to Responses](https://developers.openai.com/api/docs/guides/migrate-to-responses)
- [inferred] There is a naming mismatch. The guide's "GPT-6 Astra / GPT-6.1 Sol" do not match the models page's `gpt-6.2-astra` / `gpt-6.2-sol`. Treat the whole Astra/Sol family as needing the Responses API for tools. (Basis: the two pages above.)
- [verified] Function calling in Responses: a `function_call` item carries `id`, `call_id`, `name` and `arguments` (a JSON string). Results go back as `{"type":"function_call_output","call_id":...,"output":"..."}`. Strict mode needs `additionalProperties:false` and every property listed in `required`, with optional fields typed as nullable. `parallel_tool_calls:false` limits a turn to at most one call. Reasoning items returned alongside tool calls must be passed back with the tool outputs. — [Function calling guide](https://developers.openai.com/api/docs/guides/function-calling)
- [inferred] Chat Completions shape (for compatible providers): the assistant message carries `tool_calls[]` of `{id, type:"function", function:{name, arguments}}`, and results go back as `{role:"tool", tool_call_id, content}`. This is from prior knowledge, not re-verified this session; the fetched function-calling page covered only Responses shapes. — [Function calling guide](https://developers.openai.com/api/docs/guides/function-calling)

#### OpenAI-compatible providers (base URLs, verified where marked)

| Provider | Base URL | Responses API | Notes |
| --- | --- | --- | --- |
| OpenAI | `https://api.openai.com/v1` | Yes (native) | [inferred] Host and `/v1` confirmed by the TruffleHog OpenAI detector calling `https://api.openai.com/v1/me`. — [TruffleHog openai.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/openai/openai.go) |
| OpenRouter | `https://openrouter.ai/api/v1` | not checked | [verified] Key info at `GET https://openrouter.ai/api/v1/key` with a Bearer token. — [OpenRouter get current key](https://openrouter.ai/docs/api/api-reference/api-keys/get-current-key) |
| Groq | `https://api.groq.com/openai/v1` | Yes | [verified] Returns 400 for `logprobs`, `logit_bias`, `top_logprobs` and `messages[].name`; `n` must be 1. — [Groq OpenAI compatibility](https://console.groq.com/docs/openai) |
| Together | `https://api.together.ai/v1` | Yes (`POST /v1/responses`) | [verified] Tools/`tool_choice` and `GET /v1/models` supported; optional US-only endpoint `https://us-api.together.ai/v1`. — [Together OpenAI compatibility](https://docs.together.ai/docs/openai-api-compatibility) |
| Mistral | `https://api.mistral.ai` (paths `/v1/chat/completions`, `/v1/models`) | not checked | [verified] Host from the official Python client README; paths from API reference operation IDs. — [Mistral client-python README](https://github.com/mistralai/client-python), [Mistral API reference](https://docs.mistral.ai/api/) |
| DeepSeek | `https://api.deepseek.com` (also accepts OpenAI SDK `base_url`) | not checked | [inferred] From search-result snippets of the official docs (page fetch timed out): list models is `GET /models`; an Anthropic-compatible endpoint exists at `https://api.deepseek.com/anthropic`; model IDs changed in 2026 (`deepseek-chat`/`deepseek-reasoner` slated for deprecation 2026-07-24; v4 "flash"/"pro" names appear). The host is confirmed by the TruffleHog detector calling `https://api.deepseek.com/user/balance`. — [DeepSeek list models](https://api-docs.deepseek.com/api/list-models), [TruffleHog deepseek.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/deepseek/deepseek.go) |
| xAI | inference host `https://api.x.ai`, so OpenAI SDK base URL `https://api.x.ai/v1` | Yes (listed) | [verified] xAI says the API is compatible with the OpenAI REST API and lists Responses. docs.x.ai now redirects to docs.grok.com. — [xAI REST API reference](https://docs.grok.com/developers/rest-api-reference). [inferred] the `/v1` path comes from the TruffleHog detector calling `https://api.x.ai/v1/api-key`. — [TruffleHog xai.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/xai/xai.go) |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai/` | not mentioned | [verified] Bearer auth; models at `GET .../v1beta/openai/models`; tools and streaming supported; compatibility still in beta; reasoning cannot be turned off for Gemini 3/4. Example IDs: `gemini-4-hydrogen`, `gemini-4-neon`, `gemini-3.8-flash`. The doc moved from ai.google.dev to aistudio.google.com. — [Gemini OpenAI compatibility](https://aistudio.google.com/docs/openai) |
| Fireworks | `https://api.fireworks.ai/inference/v1` | not mentioned | [verified] Model IDs look like `accounts/fireworks/models/...`; the page does not cover tools. — [Fireworks OpenAI compatibility](https://docs.fireworks.ai/tools-sdks/openai-compatibility) |
| Ollama (local) | `http://localhost:11434/v1/` | Yes, stateless only | [verified] An API key is required by clients but ignored (placeholder `ollama`). Endpoints: `/v1/chat/completions`, `/v1/responses` (no `previous_response_id`), `/v1/models`, `/v1/embeddings`. Tool calling is supported, but `tool_choice` is not on chat completions. Ollama cloud is at `https://ollama.com/v1` with `OLLAMA_API_KEY`. — [Ollama OpenAI compatibility](https://docs.ollama.com/api/openai-compatibility) |
| LM Studio (local) | `http://localhost:1234/v1` | Yes | [verified] Endpoints: `/v1/models`, `/v1/responses`, `/v1/chat/completions`, `/v1/embeddings`. There is also an "Anthropic Compatibility" section. — [LM Studio OpenAI compat](https://lmstudio.ai/docs/developer/openai-compat) |

#### Recency flags (things that changed recently and are easy to get wrong)
- [verified] `anthropic-version: 2026-10-21` removes `temperature`/`top_p`/`top_k`. — [API versions](https://platform.claude.com/docs/en/api/versioning)
- [verified] On Claude 5+ models, thinking `display` defaults to `"omitted"`. — [Thinking](https://platform.claude.com/docs/en/build-with-claude/thinking)
- [verified] Opus 5.5's default effort is `medium`, not `high`. — [Models overview](https://platform.claude.com/docs/en/about-claude/models/overview)
- [verified] OpenAI's Assistants API was sunset on 2026-08-26, and its Astra/Sol models need Responses for tools. — [Migrate to Responses](https://developers.openai.com/api/docs/guides/migrate-to-responses)
- [verified] Docs moved: Gemini to aistudio.google.com, xAI to docs.grok.com, and Codex docs to learn.chatgpt.com. — [Gemini](https://aistudio.google.com/docs/openai), [xAI](https://docs.grok.com/developers/rest-api-reference), [Codex](https://learn.chatgpt.com/docs/agent-approvals-security)
- [inferred] Together's base URL now appears as `api.together.ai`; older integrations used `api.together.xyz` (prior knowledge). — [Together](https://docs.together.ai/docs/openai-api-compatibility)

### Inferences
- [inferred] Suggested defaults for Code mode:
  - Anthropic: `claude-opus-5-5` with effort set explicitly, because its default is only `medium`. Offer `claude-sonnet-5-5` as the cheaper option. (Basis: the models overview.)
  - OpenAI: `gpt-6.2-sol` as the default and `gpt-6.2-astra` for hard tasks, via the Responses API. (Basis: the models page and migration guide.)
  - Fetch model lists live (`GET /v1/models` on each provider) instead of hard-coding IDs, because IDs churned across 2026 (DeepSeek renames, Gemini 4, GPT-6.x).
- [inferred] Implement three wire adapters behind one internal transcript model: Anthropic Messages, OpenAI Responses, and OpenAI Chat Completions (the lowest common denominator for compatible providers). Use Responses where the provider supports it (OpenAI, Groq, Together, xAI, Ollama, LM Studio) to unify tool-call and reasoning replay. (Basis: the provider table above.)
- [inferred] The provider-neutral `edit_file` tool should use OpenAI strict-mode-friendly schemas: every property required, with optional values as nullable types. Strict mode rejects schemas otherwise. — [Function calling guide](https://developers.openai.com/api/docs/guides/function-calling)

### Gaps
- No Codex-specific OpenAI model IDs (for example a `-codex` variant of GPT-6.x) appeared on the models page; a "View more" control hid further models.
- The OpenAI Chat Completions tool-call JSON shapes were not re-verified this session.
- The DeepSeek docs pages timed out; DeepSeek details come from search snippets plus the TruffleHog source.
- Responses API support for OpenRouter, Mistral, DeepSeek, Fireworks and Gemini's compatibility layer was not verified.
- Whether `ANTHROPIC_BASE_URL`-style Anthropic-compatible endpoints from third parties (DeepSeek, LM Studio) are good enough for an Anthropic-schema tool loop was not evaluated.

---

## Q3. Which key prefixes reliably identify which provider, how do you validate a key cheaply, and how should keys be stored (macOS Keychain from Rust) and kept out of logs?

### Takeaway
Distinctive prefixes reliably identify Anthropic (`sk-ant-api03-`, plus `sk-ant-admin01-` for admin keys), OpenAI (`sk-proj-` / `sk-svcacct-` / `sk-admin-`, all containing the `T3BlbkFJ` marker), OpenRouter (`sk-or-v1-`), Groq (`gsk_`), xAI (`xai-`), Fireworks (`fw_`), Perplexity (`pplx-`) and Hugging Face (`hf_`). `AIza` keys identify Google but not necessarily Gemini access. A bare `sk-` plus 32 characters is ambiguous: it could be DeepSeek, a legacy OpenAI key, or something else. Mistral and Together have no documented prefix. Validate every key with one cheap authenticated GET, ideally one that cannot spend tokens. Store keys with `keyring-core` + `apple-native-keyring-store` (or keyring v3 with `apple-native`, or `security-framework`) and wrap them in `secrecy` types and sensitive `HeaderValue`s so they never reach logs or the webview.

### Cited Findings

#### Prefix patterns (from open-source secret-scanner rules plus provider docs)
- [verified] **Anthropic**:
  - API keys: `sk-ant-api03-`, then 93 `[A-Za-z0-9_-]` characters, then `AA`.
  - Admin keys: `sk-ant-admin01-`, same shape.
  - Validation: TruffleHog checks API keys with `GET https://api.anthropic.com/v1/models` and admin keys with `GET https://api.anthropic.com/v1/organizations/api_keys`.
  - [gitleaks rules](https://github.com/gitleaks/gitleaks/blob/master/config/gitleaks.toml), [TruffleHog anthropic.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/anthropic/anthropic.go)
- [verified] Anthropic request headers for that GET are `x-api-key` and `anthropic-version`. — [Tool use overview (curl example)](https://platform.claude.com/docs/en/agents-and-tools/tool-use/overview)
- [inferred] **Anthropic subscription OAuth tokens** use the prefix `sk-ant-oat01-` (issued by `claude setup-token` and used as `CLAUDE_CODE_OAUTH_TOKEN`). The sources are third-party docs and user-filed GitHub issues, not Anthropic docs. FlowShip should recognize and reject them (see Q5). — [hexdocs claude_agent_sdk (Elixir)](https://hexdocs.pm/claude_agent_sdk/ClaudeAgentSDK.Auth.Providers.Anthropic.html), [anthropics/claude-code issue #28089](https://github.com/anthropics/claude-code/issues/28089)
- [verified] **OpenAI**:
  - Gitleaks matches `sk-proj-`, `sk-svcacct-` or `sk-admin-`, then 58 or 74 characters, the literal `T3BlbkFJ`, and 58 or 74 more characters. It also matches the legacy form `sk-` + 20 alphanumerics + `T3BlbkFJ` + 20.
  - TruffleHog keys on the `T3BlbkFJ` marker (it also accepts `sk-service-`) and verifies with `GET https://api.openai.com/v1/me`.
  - [gitleaks rules](https://github.com/gitleaks/gitleaks/blob/master/config/gitleaks.toml), [TruffleHog openai.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/openai/openai.go)
- [verified] **OpenRouter**:
  - Format: `sk-or-v1-` + 64 lowercase hex characters (TruffleHog).
  - Validation: `GET https://openrouter.ai/api/v1/key` returns `label`, `limit`, `limit_remaining`, `usage*`, `is_free_tier`, `is_management_key` and related fields, or 401 for a bad key.
  - [TruffleHog openrouter.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/openrouter/openrouter.go), [OpenRouter get current key](https://openrouter.ai/docs/api/api-reference/api-keys/get-current-key)
- [verified] **Groq**: `gsk_` + 52 alphanumerics. Validate with `GET https://api.groq.com/openai/v1/models`. — [TruffleHog groq.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/groq/groq.go)
- [verified] **xAI**: `xai-` + 80 `[0-9a-zA-Z_]` characters. Validate with `GET https://api.x.ai/v1/api-key`. — [TruffleHog xai.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/xai/xai.go)
- [verified] **Google (Gemini)**:
  - TruffleHog's Gemini detector matches `AIzaSy` + 33 `[A-Za-z0-9_-]` characters and verifies with `GET https://generativelanguage.googleapis.com/v1/models`.
  - Gitleaks treats `AIza` + 35 characters as a generic GCP API key.
  - The OpenAI-compatible models list is `GET https://generativelanguage.googleapis.com/v1beta/openai/models` with a Bearer token.
  - [TruffleHog googlegemini.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/googlegemini/googlegemini.go), [gitleaks rules](https://github.com/gitleaks/gitleaks/blob/master/config/gitleaks.toml), [Gemini OpenAI compatibility](https://aistudio.google.com/docs/openai)
- [verified] **Fireworks**: `fw_` + 20–40 alphanumerics. Validate with `GET https://api.fireworks.ai/inference/v1/models`. Fireworks' own compatibility page does not mention the prefix. — [TruffleHog fireworks.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/fireworks/fireworks.go), [Fireworks docs](https://docs.fireworks.ai/tools-sdks/openai-compatibility)
- [verified] **DeepSeek**: `sk-` + 32 `[a-z0-9]` characters. TruffleHog also requires the keyword "deepseek" nearby, which means the prefix alone does not identify it. Validate with `GET https://api.deepseek.com/user/balance`. — [TruffleHog deepseek.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/deepseek/deepseek.go)
- [verified] **Perplexity**: `pplx-` + 48 alphanumerics. **Hugging Face**: `hf_` or `api_org_` + 34 characters (gitleaks: letters only; TruffleHog: alphanumerics); validate with `GET https://huggingface.co/api/whoami-v2`. **AWS Bedrock API keys**: long-lived keys start with `ABSK`, and short-lived keys contain the fixed string `bedrock-api-key-YmVkcm9jay5hbWF6b25hd3MuY29t`. — [gitleaks rules](https://github.com/gitleaks/gitleaks/blob/master/config/gitleaks.toml), [TruffleHog huggingface.go](https://github.com/trufflesecurity/trufflehog/blob/main/pkg/detectors/huggingface/huggingface.go)
- [verified] **No provider-specific rule** exists in gitleaks for Mistral, Together or Cerebras. TruffleHog has no detector file at `pkg/detectors/<name>/<name>.go` for `mistral`, `together`, `togetherai`, `cerebras`, `perplexity` or `cohere` (HTTP 404). Detectors under other names were not ruled out, and perplexity is covered by gitleaks. — [gitleaks rules](https://github.com/gitleaks/gitleaks/blob/master/config/gitleaks.toml), [TruffleHog detectors tree](https://github.com/trufflesecurity/trufflehog/tree/main/pkg/detectors)
- [verified] **Local providers**: Ollama ignores the key (placeholder `ollama`). Ollama cloud keys come from ollama.com/settings/keys, with no format documented. — [Ollama OpenAI compatibility](https://docs.ollama.com/api/openai-compatibility)

#### Key storage in the macOS Keychain from Rust
- [verified] `keyring` 4.2.0 has been restructured. Apps that choose their own credential stores are told to depend on `keyring-core` plus specific store crates instead of linking `keyring`. — [keyring 4.2.0 docs](https://docs.rs/keyring/latest/keyring/)
- [verified] `keyring-core` 1.1.0: call `set_default_store(...)` first; otherwise `Entry::new(service, user)` returns `NoDefaultStore`. Entry methods: `set_password`, `get_password`, `set_secret`, `get_secret`, `delete_credential`, `get_attributes`, `update_attributes`. There are also explicit-store constructors (`new_in_store`, `new_in_named_store`). — [keyring-core Entry](https://docs.rs/keyring-core/latest/keyring_core/struct.Entry.html), [keyring-core crate](https://docs.rs/keyring-core/latest/keyring_core/)
- [verified] `apple-native-keyring-store` 1.0.3 offers two feature-gated modules: `keychain` (the legacy keychain, available to all apps) and `protected` (the data-protection keychain, for sandboxed apps on macOS 10.15+; some features need provisioning profiles). It has no default features, so at least one must be enabled. — [apple-native-keyring-store](https://docs.rs/apple-native-keyring-store/latest/apple_native_keyring_store/)
- [verified] On `keyring` v3 (3.6.3), the `apple-native` feature selects the macOS/iOS Keychain. There are no default features: without a platform feature the crate silently falls back to a mock (non-persistent) store. Service and user map to a generic password's attributes. The docs warn that concurrent access to the same credential can fail (especially on Windows/Linux). — [keyring 3.6.3 docs](https://docs.rs/keyring/3.6.3/keyring/)
- [inferred] A Rust users' forum thread titled "keyring-core churn" (seen only as a search snippet) suggests the v4 split is still settling. Pin versions and wrap the crate behind a small internal trait. — [Rust forum](https://users.rust-lang.org/t/keyring-core-churn/140496)
- [verified] `security-framework` 3.7.0 `passwords` module: `set_generic_password`, `set_generic_password_options` (with `PasswordOptions`), `generic_password` (read; returns `errSecItemNotFound` if absent), `delete_generic_password` and `delete_generic_password_options`. An `AccessControlOptions` type exists. — [security-framework passwords](https://docs.rs/security-framework/latest/security_framework/passwords/index.html)
- [verified] Licenses are compatible with MIT/Apache: the keyring-rs repo ships an MIT license file, and rust-security-framework ships an MIT license file. — [keyring-rs LICENSE-MIT](https://github.com/open-source-cooperative/keyring-rs/blob/main/LICENSE-MIT), [rust-security-framework LICENSE-MIT](https://github.com/kornelski/rust-security-framework/blob/main/LICENSE-MIT)

#### Never logging keys
- [verified] `secrecy` 0.10.3 (Apache-2.0 OR MIT):
  - `SecretBox` makes access explicit through `ExposeSecret`, guards against leaking secrets through debug logging, and zeroizes the value on drop.
  - Serde `Serialize` is not implemented by default; you opt in with the `SerializableSecret` marker.
  - [secrecy source/docs](https://github.com/iqlusioninc/crates/blob/main/secrecy/src/lib.rs)
- [verified] `http::HeaderValue::set_sensitive(true)` marks a header value as sensitive. Its `Debug` output then prints `Sensitive` instead of the value, caches can skip storing it, and HPACK encoders may skip compressing it. — [hyperium/http value.rs](https://github.com/hyperium/http/blob/master/src/header/value.rs), [docs.rs HeaderValue](https://docs.rs/http/latest/http/header/struct.HeaderValue.html)
- [verified] OpenAI's key-safety guidance:
  - Never deploy keys in client-side environments such as browsers or mobile apps.
  - Do not share keys.
  - Store keys in env vars or a secrets manager.
  - Set hard spend limits and rotate keys, immediately if one leaks.
  - [OpenAI API key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety)

### Inferences
- [inferred] **Detection order**, so generic `sk-` checks don't swallow specific prefixes:
  1. `sk-ant-oat` → reject as a subscription token.
  2. `sk-ant-admin01-` → reject as an admin key that cannot run inference. This assumes regular inference is not allowed on admin keys; verify.
  3. `sk-ant-api03-` → Anthropic.
  4. `sk-or-v1-` → OpenRouter.
  5. `sk-proj-` / `sk-svcacct-` / `sk-admin-` → OpenAI. Flag `sk-admin-` as an admin key.
  6. Any `sk-…T3BlbkFJ…` → OpenAI (legacy).
  7. `gsk_` → Groq.
  8. `xai-` → xAI.
  9. `fw_` → Fireworks.
  10. `pplx-` → Perplexity.
  11. `hf_` → Hugging Face.
  12. `AIza` → Google, then confirm Gemini access with a call.
  13. Bare `sk-` + 32 → ambiguous (DeepSeek or others): ask the user.
  14. No prefix → ask the user (Mistral, Together, custom base URL).

  Basis: the scanner rules above.
- [inferred] **Cheapest validation calls** (no token spend):
  - Anthropic: `GET /v1/models`.
  - OpenAI: `GET /v1/models` or `/v1/me`.
  - OpenRouter: `GET /api/v1/key`. Its models list is commonly public, so it would not prove the key works. This is unverified; it is why TruffleHog uses `/key`.
  - Groq and Fireworks: `GET .../models`.
  - xAI: `GET /v1/api-key`.
  - DeepSeek: `GET /user/balance` or `/models`.
  - Gemini: `GET .../v1beta/openai/models` with a Bearer header. Prefer headers over a `?key=` query parameter so the secret stays out of URLs and logs.
  - Treat 401/403 as invalid, 429 as valid-but-rate-limited, and network errors as "unknown — retry".
  - Basis: the endpoints above.
- [inferred] **Tauri key-handling pattern:**
  - Keep keys only in Rust. Read from the Keychain at request time into a `SecretString`, and build headers with `set_sensitive(true)`.
  - Never expose a Tauri command that returns the key to the webview. The UI receives only the provider name, a masked fingerprint such as the last 4 characters, and the validation status.
  - Keep reqwest/hyper and tracing log levels for HTTP headers off in release builds. Run log lines through a redactor that applies the prefix regexes above as a backstop.
  - If driving an external CLI (the Claude Code adapter), pass the key via the child's env only, never on the command line, which `ps` can show.
  - Sources: [secrecy](https://github.com/iqlusioninc/crates/blob/main/secrecy/src/lib.rs), [http HeaderValue](https://github.com/hyperium/http/blob/master/src/header/value.rs), [OpenAI key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety), [Claude Code env vars](https://code.claude.com/docs/en/env-vars)
- [inferred] The keyring v3 mock-store fallback is a real foot-gun: a missing `apple-native` feature silently stores keys in memory only. Add a startup self-test that writes, reads and deletes a probe entry. — [keyring 3.6.3 docs](https://docs.rs/keyring/3.6.3/keyring/)

### Gaps
- No primary Anthropic documentation of the `sk-ant-oat01-` format was found.
- Whether Anthropic admin keys can call `/v1/messages` was not verified.
- Mistral, Together, Cerebras and Ollama-cloud key formats were not found.
- Whether OpenAI restricted (permission-scoped) project keys can call `/v1/models` was not verified.
- macOS Keychain behavior across app re-signing (access prompts when a dev build's signature changes) and the trade-offs of the `protected` (data-protection) keychain for a notarized but non-sandboxed Tauri app were not researched.
- The licenses of the TruffleHog and gitleaks rules themselves were not checked. FlowShip should write its own patterns from the documented formats rather than copy detector code.

---

## Q4. What permission / diff / sandbox / undo UX patterns are considered best practice (Claude Code, Codex CLI, opencode, aider, Cline, Goose), and how do they structure prompts?

### Takeaway
The field has converged on five patterns.
1. A small set of named autonomy modes: read-only/plan, ask-every-time, auto-accept edits inside the workspace, and full auto. Full auto is discouraged outside sandboxes.
2. Rule-based allow/ask/deny lists with command-prefix globs, where deny always wins and "allow always" persists per project.
3. OS-level sandboxing of shell commands: macOS Seatbelt, Linux bubblewrap, network off by default, `.git` and agent config read-only.
4. Per-turn checkpoints, either a shadow git repo or file snapshots, with restore of code, conversation, or both, plus auto-commits as an alternative (aider).
5. Diff review before acceptance.

Prompts work best with a goal, context, constraints and an explicit "done when" check the agent can run.

### Cited Findings

#### Claude Code (Anthropic)
- [verified] Six modes (`default`, `dontAsk`, `acceptEdits`, `bypassPermissions`, `plan`, `auto`). They are evaluated after hooks and deny/ask rules, so deny rules apply in every mode. `acceptEdits` covers file edits and common filesystem commands only inside the working directories. — [SDK permissions](https://code.claude.com/docs/en/agent-sdk/permissions)
- [verified] Best practices:
  - Put never-rules (for example `.env`, secrets) in `deny`, which holds in every mode including auto and bypass.
  - Put risky-but-OK commands such as `git push *` in `ask`.
  - Use the sandbox for OS-level filesystem and network limits, because rules match tool calls, not intent. A script can still open a denied file.
  - [Claude Code best practices](https://code.claude.com/docs/en/best-practices)
- [verified] Sandbox: Seatbelt/bubblewrap. Writes go to the working directory plus temp. An egress proxy enforces a domain allowlist that starts empty. A blocked command may be retried unsandboxed (`dangerouslyDisableSandbox`) through the normal permission flow, or that retry can be turned off (`allowUnsandboxedCommands: false`). — [Claude Code sandboxing](https://code.claude.com/docs/en/sandboxing)
- [verified] Undo: per-prompt checkpoints, rewind to code, conversation or both, and "summarize from here" to compact context. — [Claude Code checkpointing](https://code.claude.com/docs/en/checkpointing)
- [verified] Prompting guidance:
  - Be specific: name the file, describe the symptom, and say what "fixed" looks like.
  - Hand over files, screenshots or logs directly.
  - Give the agent a pass/fail check (tests, build exit code, linter, fixture diff, screenshot), and ask for evidence (the command run and its output) rather than an "all tests pass" claim.
  - Checks can be enforced with a Stop hook or `/goal`.
  - [Claude Code best practices](https://code.claude.com/docs/en/best-practices)

#### OpenAI Codex CLI (Apache-2.0)
- [verified] Codex has three sandbox modes: `read-only`, `workspace-write` and `danger-full-access`. Approval policies are `on-request`, `never` and `granular`. `untrusted` is retired and can stop Codex from starting. — [Codex agent approvals & security](https://learn.chatgpt.com/docs/agent-approvals-security)
- [verified] Codex presets:
  - Version-controlled folders get **Auto** (`workspace-write` + `on-request`). Non-VCS folders get read-only.
  - Network is off by default inside the sandbox.
  - `.git`, `.codex`, `.agents` and `.aws` are read-only even in `workspace-write`.
  - `--dangerously-bypass-approvals-and-sandbox` (`--yolo`) is marked not recommended.
  - Approvals can be granted once or for the session.
  - An optional `approvals_reviewer = "auto_review"` sends requests to a reviewer agent first.
  - [Codex agent approvals & security](https://learn.chatgpt.com/docs/agent-approvals-security)
- [verified] Codex safety workflow advice: work on a feature branch with a clean `git status`, prefer patch-based workflows (`git diff`/`git apply`), commit often for small rollbacks, and treat output like a PR. — [Codex agent approvals & security](https://learn.chatgpt.com/docs/agent-approvals-security)
- [verified] Sandbox implementation: Seatbelt on macOS. Linux uses bubblewrap, falling back to a bundled helper that needs unprivileged user namespaces. Native Windows uses its own sandbox. Extra writable roots are added via `sandbox_workspace_write.writable_roots`. — [Codex sandboxing](https://learn.chatgpt.com/docs/sandboxing)
- [verified] Prompt structure: Goal, Context (files, docs, examples, errors), Constraints (standards, architecture, safety) and "Done when" (for example, tests pass or a bug no longer reproduces). Durable rules go in AGENTS.md (commands, conventions, verification steps). Plan first for complex or ambiguous tasks. Review diffs in the diff panel or with `/review`. Isolate parallel work in git worktrees. — [Codex best practices](https://learn.chatgpt.com/docs/learn/best-practices)
- [verified] License is Apache-2.0. — [openai/codex LICENSE](https://github.com/openai/codex/blob/main/LICENSE)

#### opencode (MIT)
- [verified] Permissions V2:
  - An ordered rule list of `{action, resource, effect}` with effects `allow`/`ask`/`deny`. The last match wins, and with no match the default is `ask`.
  - Shell patterns support `*`/`?`; a trailing ` *` also matches the bare command.
  - The base policy allows everything but asks for `*.env`.
  - Per-agent overrides apply: the `plan` agent denies edits.
  - Prompt choices are **Allow once**, **Allow always** (saved as project-scoped allow rules that never override deny) and **Reject** (rejects all pending requests in the session).
  - [opencode permissions](https://opencode.ai/docs/permissions); license MIT: [opencode LICENSE](https://github.com/sst/opencode/blob/dev/LICENSE)

#### aider (Apache-2.0)
- [verified] Aider auto-commits every edit with a generated, Conventional-Commits-style message. It commits pre-existing dirty files separately first, so user and AI changes stay distinct. `/diff`, `/undo` and `/commit` are available, and `--no-auto-commits` / `--no-dirty-commits` turn the behavior off. Attribution appends "(aider)" to author/committer, or a Co-authored-by trailer is available. — [aider git integration](https://aider.chat/docs/git.html); license: [aider LICENSE.txt](https://github.com/Aider-AI/aider/blob/main/LICENSE.txt)

#### Cline (Apache-2.0)
- [verified] Cline checkpoints live in a shadow git repository separate from the user's repo. A snapshot is taken after each tool use, includes untracked files, and persists across sessions. Restore offers **Restore Files**, **Restore Task Only** or **Restore Files & Task**, and **Compare** opens the editor's diff view. — [Cline checkpoints](https://docs.cline.bot/features/checkpoints); license: [cline LICENSE](https://github.com/cline/cline/blob/main/LICENSE)

#### Goose (Apache-2.0)
- [verified] Modes: **Completely Autonomous** (`auto`, the default), **Manual Approval** (`approve`) and **Smart Approval** (`smart_approve`, which auto-approves low-risk actions). Switch with `/mode`. Per-tool permissions apply in Manual/Smart, and approval is requested only for tools the LLM classifies as write tools, a best-effort classification. — [goose permission modes](https://goose-docs.ai/docs/guides/managing-tools/goose-permissions); license: [goose LICENSE](https://github.com/block/goose/blob/main/LICENSE)
- [inferred] Search snippets mention a PR that changed the `GOOSE_MODE` default from `smart_approve` to `auto`, consistent with the docs. — [search: goose PR #1853](https://github.com/block/goose/pull/1853)

#### Anthropic tool-implementation safety guidance
- [verified] For file editing: validate paths against traversal, back up before editing, and require a unique match for replacements. — [Text editor tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/text-editor-tool)
- [verified] For shell: run in its own process group with a kill-on-timeout, and prefer an allowlist over a blocklist. — [Bash tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/bash-tool)

### Inferences
- [inferred] **Recommended FlowShip Code-mode UX:**
  1. A mode switcher modeled on Codex and Claude Code: **Plan** (read-only), **Ask** (default; reads inside the project auto-approved), **Auto-edit** (file edits inside the project auto-approved, commands still ask) and **Full auto** (only with the sandbox on).
  2. Permission prompt buttons **Allow once / Always allow in this project / Deny**, with persisted rules shaped like `run_command("npm test *")` (opencode and Claude Code). Deny rules (`.env*`, `~/.ssh`, `~/.aws`, the Keychain) override everything.
  3. Every `write_file`/`edit_file` rendered as a unified diff the user can accept or reject before writing, or after writing with one-click revert in Auto-edit.
  4. Per-turn checkpoints in a shadow git directory under FlowShip's app-data folder, never inside the user's `.git` (Cline), with **Restore files / Restore conversation / Both** (Claude Code and Cline). Offer aider-style auto-commit only as opt-in.
  5. `run_command` sandboxed with Seatbelt, writable to the project and temp only. Network is denied unless the user approves per-domain (Codex/Claude Code). `.git`, `.flowship` and agent config stay read-only (Codex protected paths).
  6. A first-run trust prompt per folder. Never execute repo-provided hooks or MCP configs automatically, given the `-p` caveat in the Claude Code docs.
  7. A prompt composer with Goal / Context / Constraints / Done-when fields, and an optional verification command the agent must run and show output for. Auto-load `AGENTS.md` / `CLAUDE.md` read-only after trust.

  Sources: [Codex approvals](https://learn.chatgpt.com/docs/agent-approvals-security), [Claude Code permissions](https://code.claude.com/docs/en/agent-sdk/permissions), [opencode](https://opencode.ai/docs/permissions), [Cline](https://docs.cline.bot/features/checkpoints), [aider](https://aider.chat/docs/git.html), [headless caveat](https://code.claude.com/docs/en/headless), [best practices](https://code.claude.com/docs/en/best-practices), [Codex best practices](https://learn.chatgpt.com/docs/learn/best-practices)
- [inferred] Goose's LLM-classified "smart approval" and Claude Code's classifier-based `auto` mode show that model-judged approvals exist. Both vendors present them as judgment calls that can be wrong, so FlowShip's hard guarantees should come from deny rules and the OS sandbox, not from a classifier. — [Claude Code best practices](https://code.claude.com/docs/en/best-practices), [goose](https://goose-docs.ai/docs/guides/managing-tools/goose-permissions)
- [inferred] All five reference agents are permissively licensed (Apache-2.0 or MIT), so FlowShip can study and adapt their designs (and code, with attribution and NOTICE handling for Apache-2.0) without license conflict. Claude Code's own binary is the exception: it is proprietary. — [license files linked above](https://github.com/openai/codex/blob/main/LICENSE)

### Gaps
- Cline's Plan/Act mode and auto-approve categories were not on the checkpoints page.
- The opencode docs don't describe undo/snapshots on the permissions page; there may be a separate `/undo` feature.
- Codex's diff/undo UX in the CLI (as opposed to the desktop app) was not verified.
- Whether macOS `sandbox-exec` (Seatbelt) remains supported for third-party use in current macOS was not verified. Codex and Claude Code rely on Seatbelt, which suggests it still works.

---

## Q5. What are the terms-of-service constraints for third-party apps using a user's own API key?

### Takeaway
BYOK is explicitly allowed by Anthropic when each user supplies their own Console API key (or their own Bedrock, Vertex or Foundry credential) and usage is billed to that key's owner with no reselling or intermediation. Anthropic prohibits third-party apps from offering Claude.ai login, routing requests through Free/Pro/Max/Ultra subscription credentials, or collecting or storing Claude.ai credentials or session tokens. Products built on the Agent SDK must not present themselves as "Claude Code". Redistributing or running the Claude Code binary carries extra conditions. OpenAI forbids sharing keys and warns against putting keys in client-side apps, which a per-user BYOK desktop app satisfies as long as FlowShip never ships its own key.

### Cited Findings
- [verified] **Agent SDK auth rule:** unless previously approved, Anthropic does not allow third-party developers to offer claude.ai login or rate limits in their products, including agents built on the Agent SDK. Developers are told to use API-key authentication instead. — [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview)
- [verified] **Credential policy:**
  - OAuth (subscription) authentication is meant only for subscribers using Claude Code and native Anthropic apps.
  - Developers building products, including with the Agent SDK, should use API keys from the Claude Console or a supported cloud provider.
  - Third parties may not offer Claude.ai login, may not route requests through Free/Pro/Max/Ultra credentials on users' behalf, and may not collect, store or intermediate Claude.ai credentials or session tokens.
  - Anthropic may enforce this without notice.
  - [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- [verified] **What is allowed:** the policy does not restrict customers provisioning their own API keys or cloud-provider credentials for their own authorized users, as long as usage is billed to the key owner and not resold or intermediated. An end user may still sign in to the unmodified Claude Code binary with their own subscription. — [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- [verified] **If a product preinstalls or runs Claude Code**, the conditions from Q1 apply: Commercial Terms, an unmodified binary, built-in auth methods not removed or restricted, no paying for, reselling or intermediating usage, and each end user authenticating with their own credential. Products may say plainly that they run Claude Code, but may not use Claude Code or Anthropic names or logos in product, feature or company names, or imply endorsement. — [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- [verified] **Agent SDK branding:** allowed are "Claude Agent", "Claude" inside an Agents menu, or "{YourAgentName} Powered by Claude". Not allowed are "Claude Code", "Claude Code Agent", or Claude Code-style ASCII art or visuals. The product must keep its own branding. — [Agent SDK overview — Branding guidelines](https://code.claude.com/docs/en/agent-sdk/overview)
- [verified] **Which terms apply:** Claude Code use falls under the Commercial Terms for Team, Enterprise and Claude API users, and the Consumer Terms for Free/Pro/Max/Ultra. The Anthropic Usage Policy applies to all use. — [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- [verified] **Commercial Terms** (effective date shown Jun 17, 2025):
  - Customers may use the Services to power their own products for their customers and end users (A.1).
  - They may not build competing products or train competing models, resell the Services without approval, or reverse engineer them (D.4).
  - The customer is responsible for all activity under its account and must report compromise (D.5).
  - Users must be told not to rely on factual assertions in Outputs without checking them (D.3).
  - The Services are not for consumer use.
  - [Anthropic Commercial Terms](https://www.anthropic.com/legal/commercial-terms)
- [verified] **OpenAI:** OpenAI does not support sharing API keys (sharing violates its Terms of Use) and says never to deploy keys in client-side environments. The article does not address end-user BYOK. — [OpenAI API key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety)

### Inferences
- [inferred] FlowShip's model (the user pastes their own key, FlowShip calls the provider directly from the user's Mac, and FlowShip never proxies, pays or bills) matches the "own API keys, billed to the key owner, not intermediated" carve-out. Under the Commercial Terms the key owner, not FlowShip, is the Anthropic "Customer". Keep it that way: no FlowShip relay server and no pooled or shared keys. — [legal](https://code.claude.com/docs/en/legal-and-compliance), [Commercial Terms](https://www.anthropic.com/legal/commercial-terms)
- [inferred] FlowShip must **reject Claude subscription tokens** (`sk-ant-oat…`) and must not add a "Sign in with Claude" flow, because both fall under the prohibited Claude.ai-login and subscription-routing behaviors. A clear error should tell users to create a Console API key. — [legal](https://code.claude.com/docs/en/legal-and-compliance), [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview)
- [inferred] Naming: call the feature "Code mode" (fine). If it uses Claude, "Powered by Claude" is the safe pattern. Never "Claude Code", and no Claude Code-like ASCII art or terminal styling that imitates Claude Code. Anthropic's trademark guidelines govern other uses. — [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview), [legal](https://code.claude.com/docs/en/legal-and-compliance)
- [inferred] Bundling the Claude Code binary in FlowShip's DMG would make the FlowShip project a party that "preinstalls" Claude Code, so it would need to accept the Commercial Terms and keep all of the binary's auth methods intact. Driving a user-installed `claude` instead avoids redistribution. Whether forcing `--bare` (API key only) counts as "restricting" auth methods is unclear and worth asking Anthropic. — [legal](https://code.claude.com/docs/en/legal-and-compliance), [headless](https://code.claude.com/docs/en/headless)
- [inferred] Good-practice disclosures: tell users that outputs may be wrong and need review (mirrors Commercial Terms D.3), that usage bills to their own account, and that the key is stored only in the macOS Keychain and sent only to the selected provider's endpoint. — [Commercial Terms](https://www.anthropic.com/legal/commercial-terms)

### Gaps
- OpenAI's full Terms of Use and Services Agreement text on third-party BYOK clients was not fetched; only the key-safety help article was.
- OpenRouter, Google (Gemini API Additional Terms), xAI, Groq, Mistral, Together, DeepSeek and Fireworks terms for BYOK desktop clients were not researched.
- The Anthropic Usage Policy text was not fetched (only referenced).
- Whether the Consumer-vs-Commercial distinction creates obligations for FlowShip itself when it never holds an Anthropic account in the BYOK flow is a legal question, not settled by the docs.
