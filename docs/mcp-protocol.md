# Flow MCP protocol

`flowship-mcp` is Flow's MCP server for other agents (D72). Claude Code, Codex, Claude Desktop, or any MCP client starts it as a child process and talks MCP to it on stdin and stdout. The bridge does no computer use itself: it relays each tool call over a per-user Unix socket to the running FlowShip app, which holds the macOS permissions, shows Flow's cursor and the Watch ring labeled with the client's name, applies the user's permission mode and hard limits, asks the user to approve each new client, and logs every action.

The relay exists because macOS attributes a child of the terminal to the terminal for privacy permissions (Accessibility, Screen Recording). Only FlowShip.app holds those grants, so only the app may act. The bridge never launches FlowShip, never reads the screen, never posts events, and writes no files.

Source: `crates/flowship-mcp` (library plus the `flowship-mcp` binary). UI risk rules: `crates/flowship-core/src/ui_risk.rs`. Socket protocol version: 1 (sent in `hello`).

```
MCP client --stdio, MCP JSON-RPC--> flowship-mcp --flow.sock, JSON lines--> FlowShip.app --> macOS
```

## MCP side (client to bridge)

### Transport

- stdio, UTF-8, one JSON-RPC 2.0 message per line. Batches (JSON arrays) are refused with -32600, as every supported revision requires.
- stdout carries nothing but JSON-RPC messages. Logs go to stderr, one line each, prefixed `flowship-mcp <level>:`. Set `FLOWSHIP_MCP_LOG` to `error`, `warn`, `info` (default), or `debug`. Tool arguments and results are never logged: they can hold what the user typed or what is on the screen.
- Messages longer than 8 MiB are refused with -32600 and skipped; the session goes on.
- When stdin closes, the bridge cancels running calls (FlowShip withdraws their approval cards), ends open subscriptions, closes the socket, and exits with status 0 within about 2 seconds.
- `flowship-mcp --version` and `--help` print to stdout and exit; they are not MCP sessions.

### Revisions

The bridge is dual-era, as the 2026-07-28 specification defines it. Each request is served in the era it announces, so legacy and modern requests can share one process. Checked against modelcontextprotocol.io on 2026-12-02, where 2026-07-28 is the current revision.

| Revision | How the client speaks | What the bridge does |
|---|---|---|
| 2026-07-28 (current) | No handshake. Every request carries `io.modelcontextprotocol/protocolVersion` and `io.modelcontextprotocol/clientCapabilities` in `params._meta`, and usually `io.modelcontextprotocol/clientInfo`. | Serves the request statelessly. Results carry `resultType: "complete"` and `_meta["io.modelcontextprotocol/serverInfo"]`. `server/discover` and `tools/list` carry `ttlMs: 3600000` and `cacheScope: "public"`. A request missing a required `_meta` field gets -32602. |
| 2025-11-25 | `initialize`, then `notifications/initialized`. | Answers `initialize` with this revision. `serverInfo` adds `description`, `websiteUrl`, and an `icons` entry (FlowShip's ship mark as a `data:` PNG). |
| 2025-06-18 | `initialize`, then `notifications/initialized`. | Answers `initialize` with this revision. |

Negotiation:

- `initialize` asking for 2025-06-18 or 2025-11-25 gets that revision back. Any other value (2025-03-26, 2024-11-05, a future date) gets 2025-11-25, and the client decides whether to continue. A second `initialize` gets -32600.
- A modern request naming a revision the bridge does not serve gets -32022 with `data.supported` (`["2026-07-28", "2025-11-25", "2025-06-18"]`) and `data.requested`. Naming a legacy revision in `_meta` is accepted only after `initialize`.
- A dual-era client that probes with `server/discover` gets a `DiscoverResult` and can stay modern.

### Methods

| Method | Era | Notes |
|---|---|---|
| `initialize` | legacy | `protocolVersion` is required (-32602 without it). `clientInfo` is read leniently: name, title, and version become the client FlowShip shows. Result: `protocolVersion`, `capabilities: {"tools": {"listChanged": false}}`, `serverInfo` (`name: "flow"`, `title: "Flow (FlowShip)"`, `version` from Cargo), and `instructions`. |
| `notifications/initialized` | legacy | Accepted; no reply. |
| `server/discover` | modern | `supportedVersions`, `capabilities: {"tools": {}}`, `instructions`, `ttlMs`, `cacheScope`, and the full `serverInfo` in `_meta`. Without the modern `_meta` it gets -32602. |
| `ping` | both | Answers `{}`. Removed in 2026-07-28 but harmless to keep. |
| `tools/list` | both | The 15 tools below, always in the same order. `cursor` is ignored; there is one page. |
| `tools/call` | both | A legacy call before `initialize` gets -32602. Runs on its own thread, so other requests and cancellations are handled while it waits. |
| `subscriptions/listen` | modern | Acknowledged with `notifications/subscriptions/acknowledged` and an empty `notifications` filter, because the tool list never changes. It stays open until the client cancels it (no response) or the bridge shuts down (a completion result carrying the subscription id). |
| `notifications/cancelled` | both | See Cancellation. |
| anything else | both | -32601. Unknown notifications are ignored. |

The `instructions` string is short and factual: Flow acts through FlowShip with its permissions and the user's permission mode; screen and find return element ids that press, type, set_value, scroll, point, and look accept, and ids expire when the window changes; actions can wait up to two minutes for the user's OK and spending always waits; password fields are refused; when FlowShip is not running or the setting is off, every tool says so.

### Errors

Protocol errors are JSON-RPC errors:

| Code | When |
|---|---|
| -32700 | The line is not JSON, or not UTF-8 (`id` is null) |
| -32600 | Not an object, a batch, `jsonrpc` is not "2.0", the id is null or not a string or integer, a second `initialize`, an id still in use by a running request, or a message over 8 MiB |
| -32601 | Unknown method |
| -32602 | `params` or `_meta` is not an object, a modern request without `clientCapabilities`, `initialize` without `protocolVersion`, `tools/call` without a tool name or with non-object `arguments`, an unknown tool, a legacy call before `initialize` |
| -32603 | The bridge could not start a thread for a call |
| -32022 | Unsupported protocol version (`data.supported`, `data.requested`) |

Everything else is a tool result with `isError: true`, so the model sees it and can adjust (MCP 2025-11-25 asks for this): arguments that fail the tool's input schema or its extra rules, FlowShip not running, a refusal or a "no" from the user, a timeout, a lost connection, and a result from FlowShip that does not match the tool's output schema.

### Timeouts and progress

- A call waits 30 seconds for FlowShip.
- When FlowShip sends `waiting` (it is asking the user), the call may wait 2 minutes from that moment.
- When FlowShip sends `progress`, work is happening: any question has been answered, and the call may wait at least 30 seconds more.
- On a timeout the bridge sends `cancel` to FlowShip and returns an error: "Nobody answered in FlowShip within 2 minutes, so the action did not run." or "FlowShip did not answer within 30 seconds, so the request was cancelled. It may or may not have finished; screen or log shows the current state."
- When the client put a `progressToken` in `params._meta`, the bridge sends `notifications/progress` for every `waiting` and `progress` event, and every 5 seconds while the user is being asked. `progress` is the seconds since the call began, strictly increasing; there is no `total`; `message` says what FlowShip is waiting for, for example `Waiting for the user's OK in FlowShip: "Send" sends or shares something with other people, so Flow checks with you first.`
- Clients with a tool timeout shorter than 2 minutes should raise it (for Codex, `tool_timeout_sec` in the server's config), or rely on progress notifications resetting it where the client supports that.

### Cancellation

`notifications/cancelled` with the `requestId` of a running `tools/call` makes the bridge send `cancel` to FlowShip for that call and send nothing more for it: no progress, no response. A late reply from FlowShip is dropped. Unknown, finished, or malformed cancellations are ignored. The request id may be reused at once.

## Tools

Names follow the 2025-11-25 rules (letters, digits, `_`, `-`, `.`; at most 64 characters here) and carry no prefix, since clients already show them as `mcp__flow__press` (or `mcp__plugin_flowship_flow__press` in the Claude Code plugin). Descriptions say what each tool does, what it takes and returns, when it can wait for the user's OK, and what it refuses; they do not instruct the model. Every tool has a `title`, the same `annotations.title`, explicit `readOnlyHint`, `destructiveHint`, `idempotentHint`, and `openWorldHint`, and an `outputSchema`. Input schemas are plain JSON Schema 2020-12 objects with `additionalProperties: false` and no composition keywords, so every client and model API accepts them; rules a plain schema cannot say (find needs text or role, open takes exactly one target) are checked by the bridge.

| Tool | Title | Read only | Destructive | Idempotent | Open world | Can wait for the user's OK |
|---|---|---|---|---|---|---|
| `status` | Flow status | yes | no | yes | no | never |
| `screen` | Read the screen | yes | no | yes | no | only the first-use client approval |
| `find` | Find elements | yes | no | yes | no | only the first-use client approval |
| `press` | Press an element | no | yes | no | yes | yes |
| `type` | Type text | no | yes | no | yes | yes |
| `set_value` | Set a value | no | yes | yes | yes | yes |
| `key` | Press keys | no | yes | no | yes | yes |
| `scroll` | Scroll | no | no | no | no | Manual mode |
| `menu` | Choose a menu command | no | yes | no | yes | yes |
| `open` | Open an app, page, or setting | no | no | no | yes | yes |
| `tabs` | Browser tabs | no | no | yes | no | showing a tab, where pressing would |
| `look` | Look at the screen | yes | no | yes | no | only the first-use client approval |
| `point` | Point with Flow's cursor | no | no | yes | no | only the first-use client approval |
| `say` | Say something | no | no | no | no | only the first-use client approval |
| `log` | Recent actions | yes | no | yes | no | only the first-use client approval |

### Arguments

Arguments reach FlowShip unchanged, in snake_case.

| Tool | Arguments |
|---|---|
| `status` | none |
| `screen` | `app` (name or bundle id; default the front app), `format`: `text` (default; the window as readable text with element ids, math written out, D79) or `elements` (one entry per element with its frame), `more` (text: a longer part of a long page), `max_elements` (elements: 1 to 1000, default 200) |
| `find` | `text`, `role` (at least one), `app`, `max_results` (1 to 100, default 20) |
| `press` | `element` (required), `action`: `press` (default), `show_menu`, `increment`, `decrement`, `confirm`, `cancel`, `pick`, `raise` |
| `type` | `text` (required, 1 to 20000 characters), `element` (focus it first) |
| `set_value` | `element` and `value` (both required; text, a number as text, a pop-up item title, or "true" or "false") |
| `key` | `keys` (required: "return", "cmd+s", "cmd+shift+t", several separated by spaces), `repeat` (1 to 50), `app` |
| `scroll` | `direction` (required: up, down, left, right), `element`, `amount` (1 to 100 steps, default 5) |
| `menu` | `path` (required: 1 to 8 titles from the menu bar down, such as ["File", "Export..."]; matching ignores case and three dots match the ellipsis), `app` |
| `open` | exactly one of `app`, `url` (with a scheme), `settings` (a pane such as accessibility, screen recording, wifi) |
| `tabs` | `app` (required: the browser), `show` (words from the title of the tab to bring up and read) |
| `look` | `app`, `element` (capture just that element), `ocr` (default true) |
| `point` | `element`, or `x` and `y` in screen points; `caption` (up to 200 characters) |
| `say` | `text` (required, up to 1000 characters) |
| `log` | `limit` (1 to 100, default 20) |

### Results

FlowShip's `result` object becomes the call's `structuredContent`, with the reply's `verdict` added. `screen` in text format returns `text` (and an empty `elements`); `tabs` returns `tabs` (title, window, selected) or, with `show`, the tab read as `text`; every acting tool adds `changes`: what changed on screen once the app held still, line by line (+ added, - removed), or the new screen when much changed. The bridge checks it against the tool's output schema and also writes a compact text block, which is what most clients show the model. Coordinates everywhere are screen points with the origin at the top left of the main display; a frame is `[x, y, width, height]`.

An element:

```json
{"id": "e12", "role": "button", "label": "Save", "value": "...", "frame": [420, 310, 80, 24],
 "enabled": true, "focused": false, "actions": ["press", "show_menu"], "depth": 2}
```

`id`, `role`, `frame`, `enabled`, and `actions` are required. Ids are opaque strings chosen by FlowShip and valid until the window changes; an expired id gets the error `stale_element`. Labels and values are truncated (about 80 characters is a good limit), and secure fields never carry a value.

| Tool | Result (required fields in bold) |
|---|---|
| `status` | `version`, **`enabled`**, `client {name, approval: approved, ask, or denied}`, **`permissions {accessibility, screen_recording}`** (booleans), **`permission_mode`** (manual, auto, rogue, custom), **`execution_mode`** (watch, ninja), `voice`, `front_app` |
| `screen` | **`app {name, bundle_id, pid}`**, `window {title, frame}`, `focused` (an element id), **`elements`**, `total`, **`truncated`** |
| `find` | `app`, **`matches`** (elements), `truncated` |
| `look` | `app`, `window`, **`frame`** (the captured area), **`image {mime_type, width, height, data}`** (`data` is base64; PNG, JPEG, WebP, or GIF), `ocr` (array of `{text, frame, confidence}`; absent when OCR was off) |
| `log` | **`entries`**: `{time (RFC 3339), client, tool, summary, decision, answer, outcome (done, failed, denied, blocked, cancelled, timeout), reason}` with time, tool, summary, and outcome required |
| `press`, `set_value`, `key`, `scroll`, `menu` | **`message`** (one sentence saying what happened), `screen_changed` (true when earlier ids have expired) |
| `type` | the same plus `method` (paste, accessibility, keys) |
| `open` | the same plus `app` (what came forward or handles the URL) |
| `point`, `say` | the same plus `spoken` |

For `look`, the bridge moves `image.data` out of `structuredContent` into an MCP image block (`{"type": "image", "data": ..., "mimeType": ...}`) and says in the text how many screen points one image pixel covers. FlowShip should scale screenshots to at most about 1568 pixels on the long side.

The text block for `screen` is an outline, one element per line, indented by depth:

```
TextEdit (com.apple.TextEdit), window "Notes.txt". 3 elements. Focused: e3.
Each line: id role "label" = "value" [x,y widthxheight] actions.
e1 window "Notes.txt" [0,25 800x600]
  e2 button "Save" [710,40 80x24] press
  e3 text area = "Hello" [10,60 780x500] (focused) set_value,type,scroll
```

### Example (2026-07-28)

Client to bridge:

```json
{"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "press", "arguments": {"element": "e12"},
 "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {},
  "io.modelcontextprotocol/clientInfo": {"name": "claude-code", "version": "2.1.0"}, "progressToken": "p7"}}}
```

Bridge to FlowShip, and back:

```json
{"id": 3, "method": "call", "params": {"tool": "press", "arguments": {"element": "e12"},
 "client": {"name": "claude-code", "version": "2.1.0", "displayName": "Claude Code"}, "mcpProtocolVersion": "2026-07-28"}}
{"event": "waiting", "data": {"id": 3, "reason": "\"Send\" sends or shares something with other people, so Flow checks with you first."}}
{"id": 3, "result": {"message": "Pressed \"Send\" in Mail.", "screen_changed": true},
 "verdict": {"decision": "pause", "reason": "\"Send\" sends or shares something with other people, so Flow checks with you first.", "answer": "approved"}}
```

Bridge to client: a `notifications/progress` for token `p7` when `waiting` arrives (and every 5 seconds until the answer), then:

```json
{"jsonrpc": "2.0", "id": 7, "result": {"content": [{"type": "text",
  "text": "Pressed \"Send\" in Mail. The screen changed, so earlier element ids have expired.\nThe user approved this in FlowShip."}],
 "structuredContent": {"message": "Pressed \"Send\" in Mail.", "screen_changed": true, "verdict": {"decision": "pause", "reason": "...", "answer": "approved"}},
 "resultType": "complete", "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "flow", "title": "Flow (FlowShip)", "version": "0.1.0"}}}}
```

## Socket protocol (bridge to app)

### Transport

- Path: `~/Library/Application Support/FlowShip/flow.sock` (the folder name comes from `brand.json`; `~/.local/share/FlowShip/flow.sock` on other Unix systems). `FLOWSHIP_SOCKET` overrides it for development and tests.
- FlowShip creates the socket with mode 0600 only while "Let other agents use Flow" is on, and removes it when the setting is turned off and when the app quits. It should check each peer's user id (`getpeereid`) and may check the peer process with `LOCAL_PEERPID`, for example that it is the `flowship-mcp` inside FlowShip.app. A socket file left behind by a crash reads as "not running" to the bridge.
- One connection per bridge process (one MCP client), opened on the first tool call, so starting a client never shows a prompt in FlowShip. If the connection closes, the next call opens a new one.
- Framing as in the engine protocol: UTF-8, one JSON object per line, `\n` terminated, no other output. Lines from FlowShip may be up to 32 MiB (screenshots travel inline); a longer line closes the connection.
- Requests run concurrently and replies can arrive out of order; match them by `id`. Ids are integers chosen by the bridge, unique on a connection.
- Parameters and envelope fields are camelCase, as in the engine protocol. Tool `arguments` and tool results pass through from MCP unchanged and are snake_case.

### Messages

Request (bridge to app): `{"id": 4, "method": "call", "params": {...}}`

Reply (app to bridge), success or error, each with an optional `verdict`:

```json
{"id": 4, "result": {...}, "verdict": {"decision": "run", "reason": "An ordinary press: nothing is sent, bought, or deleted."}}
{"id": 4, "error": {"code": "denied", "message": "The user declined pressing \"Send\" in Mail."}, "verdict": {"decision": "pause", "reason": "...", "answer": "denied"}}
```

Notification (bridge to app, no `id`): `{"method": "cancel", "params": {"id": 4, "reason": "The MCP client cancelled the request."}}`

Event (app to bridge): `{"event": "waiting", "data": {"id": 4, "reason": "..."}}`

### hello

The first request on every connection. FlowShip answers at once; the bridge gives up after 5 seconds.

| Param | Type | Meaning |
|---|---|---|
| `protocolVersion` | int | 1 |
| `bridge` | object | `{name: "flowship-mcp", version}` |
| `client` | object | The client that opened the connection: `name`, `title` (optional), `version`, `displayName` (the client's title, a known product name such as "Claude Code" for `claude-code`, "Claude" for `claude-ai`, "Codex" for `codex-mcp-client`, or its name; control characters removed, at most 64 characters) |
| `mcpProtocolVersion` | string | The MCP revision the client speaks, for FlowShip's log |
| `pid` | int | The bridge's process id |

Result: `{protocolVersion: 1, app: {name, version}, clientApproval: "approved" | "ask"}`. With `ask`, the client's first call shows the approval card (see Permissions).

Errors: `unsupported_protocol` (`data.supported`), `disabled`, `client_denied`. After a hello error FlowShip closes the connection, and the bridge returns the error to the call that triggered it.

### call

| Param | Type | Meaning |
|---|---|---|
| `tool` | string | An MCP tool name, such as `press` |
| `arguments` | object | As the client sent them, already checked against the tool's input schema. FlowShip checks them again: any process of the same user can open the socket. |
| `client` | object | Who is asking, in the same shape as in `hello`. Each call carries its own client, because 2026-07-28 requests carry identity per request: FlowShip approves, labels the Watch ring, and logs by this client. |
| `mcpProtocolVersion` | string | As in `hello` |

FlowShip then: checks that the client is approved (asking the user if not), decides the verdict (see Permissions), sends `waiting` while it asks, acts, logs the action, and replies with the tool's result (shapes in Results) or an error, plus the verdict.

### cancel

Notification with `id` and `reason`, sent when the MCP client cancels, when a timeout passes, and when the client closes stdin. FlowShip withdraws the approval card or stops the action if it can. It may reply with `cancelled` or not reply; the bridge ignores late replies. When a connection closes, FlowShip cancels everything still pending on it.

### Events

| Event | Data | Meaning |
|---|---|---|
| `waiting` | `{id, reason}` | FlowShip is asking the user (to allow this client, or to OK this action). `reason` is the sentence on the approval card. The call may now wait 2 minutes. FlowShip should end its own wait at 2 minutes and reply `approval_timeout`. |
| `progress` | `{id, message}` | Work is happening (and any question has been answered). Extends the call's wait to at least 30 seconds from now. |
| `closing` | `{reason}` | FlowShip is about to close the connection, for example because the user turned the setting off. Calls still waiting get the reason. |

### Verdict

`{decision, reason, answer?}`: `decision` is `run`, `pause`, or `block` (from `flowship_core::ui_risk::decision_id` or the Agent's `Verdict`); `reason` is the one-sentence reason; `answer` is `approved` or `denied` after a pause. Include it on every call reply when a permission decision was made.

### Error codes

`code` is a stable snake_case identifier; `message` is a plain sentence for the model. The bridge passes the message on, adds the verdict's reason when the message lacks it, and adds a short note for some codes unless the message already says it.

| Code | Meaning | Note the bridge adds |
|---|---|---|
| `invalid_params` | An argument is wrong | |
| `unknown_method` | No such method | |
| `invalid_request` | Not a request | |
| `unsupported_protocol` | `hello` with a version FlowShip does not speak (`data.supported`) | |
| `disabled` | "Let other agents use Flow" is off | How to turn it on |
| `client_denied` | The user has not allowed this client, or said no | Where the user can allow it |
| `denied` | The user declined this action | It did not run |
| `blocked` | A hard limit refused it in every mode | FlowShip refuses this in every mode |
| `approval_timeout` | Nobody answered the approval card | It did not run |
| `stopped` | The user pressed Esc or Stop | The user stopped Flow |
| `busy` | Flow is busy with another task or client | |
| `stale_element` | The element id is from an earlier screen | screen returns the current ids |
| `not_found` | No such element, app, menu item, or pane | screen or find shows what is there |
| `permission_missing` | FlowShip lacks a permission (`data.permission`: accessibility, screen_recording, automation) | Where to grant it, and that open can show the pane |
| `unsupported` | The element or app does not support this action | |
| `timeout` | The action itself took too long | |
| `cancelled` | Cancelled at the bridge's request | |
| `internal_error` | Anything else | |

When the socket is missing or nobody listens, the bridge answers every tool with: FlowShip is not running, or "Let other agents use Flow" is off; ask the user to open FlowShip and turn it on in its settings (Other agents), then try again; this tool cannot start FlowShip.

## Permissions

FlowShip applies these rules to every call. The UI-action rules live in `flowship_core::ui_risk` and mirror `permissions::decide` (D69).

### Which rule decides each tool

| Tool | Decided by |
|---|---|
| `status` | Never waits, not even for the client approval, so an agent can learn what to ask the user. |
| `screen`, `find`, `look`, `log` | Reading changes nothing on the Mac, so the permission mode does not pause them; the first-use client approval covers them. `look` needs Screen Recording. |
| `point`, `say` | Flow's own cursor and voice: the permission mode never pauses them; the first-use client approval covers them. |
| `press`, `set_value`, `type`, `key`, `menu` | `ui_risk::decide_ui(&UiAction, mode, &rules)`, with the target's role, subrole, label, the surrounding dialog or window text as `context` (the parent menus for a menu command), app name and bundle id, keys, text, accessibility action, and the secure flag. |
| `open` | `permissions::decide` with the Agent tools `open.app`, `open.url`, and `open.settings`. |
| `scroll` | Ordinary navigation: runs in Auto, Rogue, and Custom when look-ups are allowed; pauses in Manual. |

Manual mode pauses every acting tool. Each new client name needs the user's OK once, on its first call after `hello` answered `ask`; FlowShip remembers the answer and lists the allowed clients in Settings, Other agents.

### Hard limits (blocked in every mode, Rogue included)

| Limit | Examples |
|---|---|
| Never type into password fields or other secret fields | `AXSecureTextField`, the secure flag (Secure Event Input), or a text field labeled password, passcode, PIN, one-time code, verification code, CVV, card number, recovery key, API key, token, secret, seed phrase; typing keys into such a field (moving focus with Tab, Escape, or arrows is allowed) |
| Never reveal or copy a password | Presses and menu commands such as "Show Password", "Copy Password", "Reveal API Key" |
| Stay out of password apps | Keychain Access, Passwords, 1Password, Bitwarden, LastPass, Dashlane, KeePassXC, and any app named like a password app |
| Never answer administrator or password prompts | SecurityAgent and the system authentication dialogs |
| Shell commands stay on the read-only list (D69) | Typing, setting a value, Return, Ctrl+M, Ctrl+J, or paste in a terminal (Terminal, iTerm2, Warp, Ghostty, kitty, Alacritty, WezTerm, Hyper, and text areas labeled as a terminal) |

### Always waits for the user's OK (every mode, Rogue and Custom included)

- **Spending money.** Presses, menu commands, confirm buttons, and Return whose label or dialog text spends money pause in every mode with the reason "Spending money always waits for your OK." This follows Anthropic's directory policy 4.A (no autonomous financial transactions without a person in the loop). Spending words: buy, pay, payment, purchase, order and place order, checkout and check out, subscribe, upgrade, donate, tip, transfer, send money, add funds, top up, deposit, withdraw, rent, renew, book now, reserve now, confirm booking, bid, sell, trade, swap, pledge, preorder, trial, plus common German, French, Spanish, Italian, Portuguese, and Dutch forms, and any label with a currency sign next to a number such as "$4.99". Sorting and history labels ("Sort Order", "Order History", "Payment Methods") do not count, and cancelling a plan or an order counts as a delete, not a purchase.
- **Installing software.** Install, Add to Chrome and similar, Get and Update in the App Store, Update Now in Software Update, and Installer's buttons pause in every mode with the reason "Installing software always waits for your OK." D69 keeps installs a hand-off; the user can also click Install themselves while Flow points at it.

A hard limit outranks both: a CVV field on a checkout page is blocked, not paused.

### Auto

Runs ordinary navigation (links, tabs, rows, menus that only open, arrow and Tab keys) and text entry (typing, setting values, Delete inside a text field). Pauses, with a one-sentence reason:

- presses and menu commands whose label sends or shares (send, post, publish, share, submit, comment, invite, upload, call, join), deletes or discards (delete, remove, erase, trash, discard, Don't Save, clear history, reset, format, revert, overwrite, replace, uninstall, leave, forget), changes permissions, settings, or the session (allow, grant, accept, agree, approve, authorize, trust, enable, disable, turn on or off, apply, sign out, log out, shut down, restart, sleep, lock screen), or quits (quit, force quit, exit);
- shortcuts that quit, log out, lock, delete, empty the Trash, force quit, sleep or shut down, or send: cmd+q, cmd+option+q, cmd+shift+q, ctrl+cmd+q, cmd+option+escape, cmd+delete, cmd+backspace, cmd+shift+delete, power and eject combinations, cmd+return and ctrl+return, and cmd+shift+d in Mail;
- Return in a chat app or a message field, a line break typed into one, Delete on a selected item outside a text field, and Space on a focused risky button;
- every change in System Settings (switches, checkboxes, pop-ups, sliders, text fields), while its sidebar, search, and Back, Details, or Done buttons run;
- anything it cannot judge: "OK", "Yes", "Continue", or Return on a dialog whose text it cannot read, "Confirm" and "Proceed" whatever the dialog says, Return in an ordinary form field, presses that touch a password, Services menu commands, and shortcuts it cannot parse. When the dialog text is readable, a confirm button takes its meaning from it ("OK" under "Delete 3 items?" pauses as a delete; "OK" under "The document was exported." runs), and "No" under "Save your changes?" pauses because it discards them.

Refusals always run: Cancel, Not Now, No Thanks, Don't Allow, Deny, Dismiss, Skip, Reject All, Close.

### Custom

The user's ask-or-allow rule for the action's kind of step: look-up (navigation), change (ordinary presses, typing, values, quitting an app, anything unsure), install, delete, send, spend, settings. Actions the classifier cannot judge pause even when changes are allowed. The always-ask list names UI actions as `ui.press`, `ui.set_value`, `ui.type`, `ui.key`, and `ui.menu`. Spending and installs still always wait.

### Manual and Rogue

Manual pauses every action with "Manual mode asks before every step." Rogue runs every action with "Rogue mode runs every step without pausing.", except the hard limits and the always-wait rules above.

### Reading words

The classifier matches whole words and phrases after splitting camelCase and dropping punctuation and apostrophes, so "deleteButton" is "delete button", "Don't Save" is "dont save", and "Buyer" is not "buy". It knows English and a few common European languages; for anything else it falls back to the role and the app, so FlowShip should pass the dialog or window text as `context` whenever it can.

## Security notes

- `clientInfo` is self-reported, and the MCP specification says not to base security decisions on it. FlowShip keys approvals by client name for convenience; the socket's mode, the peer user check, and an optional check of the peer executable are what keep other users and programs out.
- What `screen`, `find`, and `look` return goes to the client, and from there to the model provider the client uses. FlowShip shows which client is reading the screen on the Watch ring and logs every read.
- The bridge writes no files and keeps nothing between runs.

## Testing

`cargo test -p flowship-mcp --offline` runs the unit tests and four integration suites against a fake FlowShip app (`crates/flowship-mcp/tests/support`), which binds a Unix socket, answers `hello`, hands each `call` to a test handler, and records everything it receives:

- `lifecycle`: initialize and version negotiation for 2025-06-18 and 2025-11-25, `server/discover`, -32022, missing `_meta` fields, both eras on one process, a legacy call before initialize, malformed input, argument errors returned as tool results, and subscriptions.
- `catalogue`: tool names, factual descriptions, schema validity, explicit annotations, and example results that match every output schema.
- `relay`: a call's client, tool, and arguments on the wire; the screen outline; image content for look; approval waits with progress and a timeout extended past 30 seconds; unanswered approvals and silent apps timing out with `cancel`; FlowShip not running (missing and stale sockets); refusals at `hello`; cancellation; errors with verdicts and notes; a dropped connection and reconnection; concurrent calls answered out of order; and closing stdin while a call waits.
- `binary`: the real binary's stdout carries only JSON-RPC while logs go to stderr, it exits when stdin closes, and its flags work.

`cargo test -p flowship-core --offline ui_risk` runs the UI-action rules.

## Not verified yet

- FlowShip's side of the socket is built (`apps/desktop/src-tauri/src/mcp/`, on the `uia` layer) and was run end to end with the real `flowship-mcp` binary on the development Mac: initialize, tools/list, status, screen on Finder, point, and a new TextEdit document with typing, a press, Cmd+W, and Delete waiting for an approval (answered by the test). An action that waits for the user's OK is sent to the window as a one-step `agent-plan` whose id starts with `mcp-`, answered with the Agent's approve and deny; the Agent screen still has to show plans it did not ask for.
- No real MCP client (Claude Code, Codex, Claude Desktop) has been run against the bridge on this Mac.
- On Windows the bridge builds, and every tool returns an error saying it needs FlowShip for macOS.
