# Flow upgrade: shared contracts

Every builder reads this first. It says how to build here, who owns which files, and the contracts between areas. A change to anything in this file goes through the lead: describe it in your summary, do not make it yourself.

The work: 15 ideas that improve Flow, the assistant in FlowShip. The acceptance checks are in `docs/flow-upgrade/status.json`. Progress and decisions are in `docs/flow-upgrade/notes.txt`.

## Build environment

- Start every shell command with `export PATH="$HOME/.cargo/bin:$HOME/Library/Python/3.9/bin:$PATH"` (cargo and cmake are not on the default path).
- This network blocks github.com, registry.npmjs.org and crates.io. It is a network filter, not a fault. Never work around it. Use `cargo ... --offline` and `pnpm install --offline --frozen-lockfile`. Use only crates and packages already in `Cargo.lock` and `pnpm-lock.yaml`. If you believe you need a new one, stop and say so in your summary.
- Your worktree starts without `node_modules` and without `target/`. Run `pnpm install --offline --frozen-lockfile` (under a second). For Rust, copy the warm build output once, as an APFS clone that costs no disk: `cp -Rcp <the main checkout>/target ./target`. Then `cargo check -p flowship --offline` takes about a minute instead of twenty.
- Fast loops: `cargo test -p flowship-core --offline` (standard library only, seconds), `cargo test -p flowship-mcp --offline`, `pnpm --filter @flowship/desktop test`, `pnpm -r --if-present typecheck`. The app crate is `flowship` (`apps/desktop/src-tauri`): `cargo test -p flowship --offline <filter>`.
- Before each commit: `cargo fmt --all` (the repo has a `rustfmt.toml`), then `node scripts/check-banned.mjs` and `node scripts/check-ghost-rename.mjs`.
- Anything that compiles the app crate is heavy, and up to nine builders share this Mac: run it through the build slot, `sh scripts/heavy.sh cargo test -p flowship --offline <filter>` (two at a time across all worktrees). `scripts/acceptance.mjs` does this by itself. Light work needs no slot. The slot never waits or runs forever: exit 75 means no slot came free in 200 s and nothing ran (run it again); exit 124 means the command ran longer than 380 s and was stopped with everything it started.
- Tests must not be able to hang. Every wait in a test has a timeout, and no test waits on a real window, the main thread, the network, the microphone or a person. A hung test once held the slot for 12 minutes and stopped seven builders.
- Run long commands in the foreground with a 600000 ms timeout and wait for them. Do not start background commands, and do not end your turn while a command of yours is still running.
- The browser preview of the UI is `pnpm --filter @flowship/desktop dev` on port 1420 (`/app` is the app, `/` the site). The lead keeps one running from the main checkout for the owner. Do not start another on that port; use `--port` with a different number if you need one.

## Product rules

- No emojis, no em dashes, no icon libraries. Every icon is a pixel icon drawn in `packages/ui/src/icons`.
- User-facing text: short sentences, plain words, no jargon. The assistant is "Flow", the app "FlowShip" (`brand.json`).
- Local first. Nothing leaves the device unless the user was told. Never log transcripts, field contents, keys, tokens, or personal data.
- The background mode is called Ghost mode. The word "Ninja" must not appear in new code or text (`scripts/check-ghost-rename.mjs` enforces it).
- Keep every current function working. If you change how a current function behaves, list it in your summary under "Behavior changes".
- Do not write prompts that try to trick a model past its provider's safety rules.

## Who owns what

One owner per file. If your work needs an edit in a file you do not own, make it as small as possible, and list it in your summary under "Edits outside my area".

| Owner | Ideas | Files |
|---|---|---|
| builder-shell | 1 triggers, 2 interview and Keychain, 14 personal data | core `bindings.rs`, `listen.rs`, `interview.rs`, `disclosure.rs`, `wake.rs`, `dictation.rs`; app `platform/macos/keys.rs`, `platform/macos/system.rs`, `dictation.rs`, `wake.rs`, `listen.rs`, `interview.rs`, `vault.rs`, `disclosure.rs`, `knowledge/**`, the secret storage functions of `keys.rs`, the permission and onboarding commands of `commands.rs`, `settings/triggers.rs`, `settings/privacy.rs`, `tray.rs`; UI `routes/onboarding/**` (except `step-device.tsx`), the keyboard section of `routes/main/settings-sections.tsx`, `routes/main/agent/wake-settings.tsx`, `routes/main/context*.tsx`, `bridge/areas/triggers.ts`, `bridge/areas/privacy.ts`; the Swift engine's permission code; signing scripts and signing config; `docs/privacy.md` |
| builder-ghost | 3 Ghost mode, 4 approval queue | core `approvals.rs`, `permissions.rs`, `ui_risk.rs`; app `approvals.rs`, `agent/overlay.rs`, `agent.rs`, `agent/runtime.rs`, `agent/types.rs`, the approval path of `mcp/server.rs` and `mcp/clients.rs`, `platform/macos/overlay.rs`, `settings/ghost.rs`, `ui.rs`; UI `components/agent-overlay.tsx`, new indicator and queue routes, `routes/main/agent/execution.tsx`, `routes/main/agent/permission.tsx`, `bridge/areas/ghost.ts` |
| builder-models | 5 same behavior, 6 model selection, 7 Buddies | core `providers.rs`, `refusal.rs`, `model_pick.rs`, `buddies.rs`; app `code/**`, `agent/task.rs`, `agent/plan.rs`, `agent/tools.rs`, new `agent/buddies.rs`, the provider and model part of `keys.rs`, `settings/providers.rs`, `settings/buddies.rs`; UI `routes/main/code/**`, `lib/providers.ts`, the Buddies parts of the Agent screen, `bridge/areas/providers.ts`, `bridge/areas/buddies.ts` |
| builder-paid | 8 accounts and Premium | new `services/cloud/**`; `apps/site/**`; core `plan.rs`; app `account.rs`, `settings/plan.rs`; UI new `routes/main/account/**`, the plan badge next to the user name, new `packages/ui/src/PlanBadge.tsx`, `bridge/areas/plan.ts`; `.env.example`; new `docs/pricing.md` |
| builder-windows | 9 Windows | `platform/windows.rs`, `platform/windows/**`, new Windows files under `uia/`, `mcp/` and `crates/flowship-mcp/src/` (named pipe), the Windows parts of `speech.rs`, `audio.rs`, `build.rs`, new `tauri.windows.conf.json` |
| builder-device | 10 low-power devices, 11 device setup | core `device.rs`; app `device.rs`, `llm.rs`, the device data in `models.rs`, `machine()` in `commands.rs`, `settings/device.rs`; UI `routes/onboarding/step-device.tsx`, a new Performance section in Settings, `bridge/areas/device.ts` |
| builder-browser | 12 Chrome extension, 13 MCP setup | new `extensions/chrome/**`; `crates/flowship-mcp/**`; app `mcp/**` (except the approval path); `plugins/**`, `.claude-plugin/**`, `.agents/**`; `scripts/build-mcpb.mjs`, `scripts/check-plugin.mjs`, new extension scripts; `settings/browser.rs`; UI `routes/main/agent/other-agents.tsx`, `bridge/areas/browser.ts`; `docs/mcp.md`, `docs/mcp-protocol.md` |
| builder-updates | 15 updates | core `update.rs`, `updates.rs`; app `updater.rs`, `settings/updates.rs`; the update UI and the channel switch; `.github/workflows/release.yml`, `.github/workflows/dev-release.yml`; `docs/updates.md`; the `channels` of `brand.json`; `bridge/areas/updates.ts` and the existing `bridge.updates` namespace |
| artist | icons for idea 3 | new grids in `packages/ui/src/icons/icons.ts`, `packages/ui/src/icons/apps.ts`, `packages/ui/scripts/icons.test.mjs`, `docs/design/icons.md` |
| writer | instructions | documentation only, at the end |
| lead | contracts | this folder, `scripts/acceptance.mjs`, `.github/workflows/ci.yml` and the security workflows, `platform/mod.rs`, the lists in `lib.rs`, `bridge/types.ts`, `bridge/tauri.ts`, `bridge/mock.ts`, `docs/decisions.md`, `CHANGELOG.md`, `README.md` |

## How areas stay apart

These are already wired on the branch you start from. Use them; do not add parallel ones.

1. **Settings.** Each area has one file `apps/desktop/src-tauri/src/settings/<area>.rs` holding one struct with `normalized()`, and one field in `Settings` (`settings.triggers`, `.ghost`, `.providers`, `.buddies`, `.plan`, `.device`, `.privacy`, `.browser`, `.updates`). Add your fields to your struct. Do not edit `settings.rs` except to move an existing field you own into your area, with a migration for old `settings.json` files and a test.
2. **Bridge.** Each area has one file `apps/desktop/src/bridge/areas/<area>.ts` with its settings type and defaults, its events, its commands (`XBridge`), the native implementation (`xTauri`) and the browser mock (`xMock`). They are already part of `Bridge` (`bridge.triggers`, `bridge.ghost`, ...), `BridgeEvents`, `tauriBridge` and `mockBridge`. Do not edit `types.ts`, `tauri.ts` or `mock.ts` for new things. The mock must make every new screen work in a plain browser.
3. **Tauri commands.** Put new commands in your own module. Register each with one line in `generate_handler!` in `lib.rs`, directly after your anchor line, and nowhere else: builder-shell after `commands::system_onboarding_done,`; builder-device after `commands::system_info,`; builder-updates after `commands::updates_install,`; builder-ghost after `agent::agent_undo,`; builder-browser after `mcp::mcp_server_path,`; builder-models after `keys::code_set_model,`; builder-paid after `code::code_pick_project,`.
4. **Modules.** These exist as stubs and are yours to fill: core `approvals`, `bindings`, `buddies`, `device`, `disclosure`, `interview`, `listen`, `model_pick`, `plan`, `refusal`, `updates`; app `account`, `approvals`, `device`, `disclosure`, `interview`, `listen`, `vault`. `flowship-core` stays standard library only (no serde); the app crate wraps its types.
5. **Decisions.** Write yours to `docs/flow-upgrade/decisions/<your-name>.md`, one line of reasoning each. The lead moves them into `docs/decisions.md`. Do not edit `docs/decisions.md`, `CHANGELOG.md` or `README.md`.
6. **Platform layer.** `platform/mod.rs` is the contract between the app and the operating system. If you need a new function or type there, add it with the macOS implementation and a Windows implementation that compiles (a documented "not yet" is fine), and list it in your summary. builder-windows fills it in.

## Contracts between areas

### Approvals (owner builder-ghost; used by everyone)

`flowship_core::approvals::{Request, Source, Choice, Outcome}` and

```rust
// apps/desktop/src-tauri/src/approvals.rs
pub async fn ask(app: &AppHandle, request: Request, wait: Duration) -> Outcome
```

`ask` shows the request in the approval queue at the right edge of the screen without taking focus, and resolves when the user answers or the wait ends. `Choice::AllowAll` allows the request and every later request with the same `scope`. Callers treat `TimedOut` as a denial. Users: task steps and Flow MCP actions, starting Buddies (`Source::Buddies`, builder-models), sending personal data to a cloud model (`Source::Disclosure`, builder-shell), an MCP client's change to the setup (`interview::answer`). The queue is the real one; nothing answers `Denied` by itself any more.

Who answered (`by_user`). `Approvals::ask_answer` returns `Answer { outcome, by_user }`. `by_user` is true only when the person pressed a button on that card (or, for the person's own request, when their Allow All for its scope already covered it). A timeout, a request withdrawn, pushed out, or forgotten with its scope, and a queue that closed are answers nobody gave: `by_user` is false, and such an answer is never saved or acted on as the person's choice. For a question that only the person may answer, for this once, use `approvals::ask_person(app, request, wait)` (`person_answer` on a queue): it is `Allowed` only for the person's own Allow on that very request. Buddy consent and an MCP client's setup change use it.

Requests the always-on listener heard (`Origin::Heard`, L13). The scope of a request carries its origin: `Request.scope` is a `Scope { name, origin }`, built with `Scope::of(origin, name)` (`Scope::person`, `Scope::heard`). The queue holds these rules itself, whatever the asker listed:
- A heard scope never matches a stored answer. An Allow All the person gave for a scope with the same name, the same plan id or the same words, before or while the heard request waits, does not answer it.
- A heard scope never stores one. An answer to a heard request answers that one question. Allow All sent for it by any path counts as a single Allow.
- A heard request offers Allow and Deny only. The queue removes Allow All from its choices.
- The card of a heard request says so: `Card.heard` is true (left out for the person's own requests; `ApprovalCard.heard` in `bridge/areas/ghost.ts`), and the queue page shows "Flow heard this nearby. It did not come from your keyboard." right before the buttons.
- A heard request that does not go on by itself (a coding task, a plan the person chose to see first, a request Flow cannot do) is a card too (`wake::held_request`, asked with `approvals::ask_person`). No FlowShip window comes forward for a heard request before the person's own Allow on its card.

A field that holds text Flow did not write (Ghost mode, L37). `Uia::describe` sets `UiTarget.person` (a `FieldQuestion`) when the action would write to such a field. The caller must ask the person before anything else, in every permission mode, with a request that offers Allow and Deny only (`task_request(.., allow_all: false)` or `mcp_field_request`), show `FieldQuestion::detail()` on the card only, give every other place `FieldQuestion::REASON`, and on Allow call `Uia::person_allowed(&act)` in the run's context before `Uia::act`. `Uia::act` refuses the action when that was not done. The model or client is told `FieldQuestion::ALLOWED` or `FieldQuestion::not_allowed()`: Flow's questions and refusals never quote a field's text. This does not mean a model never sees the text: reading the screen (`read_screen`, `find`, Flow MCP's `screen`) sends the value of every field that is not secret, before any question, in every mode. What holds is that the person is asked before Flow changes a field that holds their text. The same rule covers a field in a Chrome tab (`mcp::browser::FieldCard`, asked before `browser_type`).
Every asker passes the origin of the run it asks for (`task_request`, `plan_step_request`, `buddies::request`, `disclosure::gate`). Answers remembered outside the queue (the disclosure memory, "Always send") follow `Origin::may_use_standing_answers` in the same way.

### Interview (owner builder-shell; used by builder-browser)

```rust
// apps/desktop/src-tauri/src/interview.rs
pub fn status(app) -> Value   // {"complete", "answered": [id], "remaining": [id], "permissions": [{"kind","state","required"}]}
pub fn next(app) -> Option<Value>   // {"id","prompt","hint","kind": "text"|"choice"|"permission","choices": [string]}
pub fn answer(app, id, answer) -> Result<Value, String>   // {"saidBack","complete","next": question|null}
pub fn skip(app, id) -> Result<Value, String>
```

The onboarding window and Flow MCP both use these, so Claude or Codex can ask the same questions when the interview is not complete. The question list and what each answer changes live in `flowship_core::interview` (today that logic is TypeScript in `routes/onboarding/chat-learn.ts`; it moves to Rust). A permission question cannot be granted by an MCP client: its answer opens the right system pane and reports the state. Prompts and hints carry no personal data. Every setup tool of Flow MCP, the one that reads the next question included, works only for a client the user has approved; `initialize` may still say that setup is not complete.

### Device (owner builder-device; used by builder-shell and builder-models)

The user's answer is `settings.device.preference` (`quality`, `balanced`, `battery`, or none before the setup asked). The onboarding flow renders `StepDevice({ onDone })` from `routes/onboarding/step-device.tsx`. Other areas ask `crate::device::allows_wake_listening(&settings)` and `crate::device::buddy_limit(&settings)` instead of reading hardware. Every function of FlowShip must work on every supported device; a profile may choose lighter models, never switch a function off.

### Account and Premium (owner builder-paid; used by builder-models)

`crate::account::premium_access(app) -> Option<PremiumAccess { base_url, token }>` is Some when the user is signed in and Premium is active. The service at `base_url` is OpenAI-compatible (`/v1/chat/completions`, `/v1/models`) with the token as the bearer. `code::choose` (builder-models) uses a key the user marked "In use" first, and Premium when there is none. Free needs no account. Premium covers Agent and Flow tasks; Code mode stays on the user's own key.

### Vault (owner builder-shell; used by builder-paid and builder-models)

`crate::vault::{get, set, remove}` by name: `provider:<id>` for a provider's key, `account:session` for the account's session token. One keychain item holds everything and is read at most once per launch. No other module touches the keychain. `keys::load_secret`, `save_secret` and `delete_secret` keep their signatures and call the vault.

### Icons (owner artist; used by builder-ghost)

`appIconFor(id, name?)` from `@flowship/ui` returns the icon name for an app and always returns one (the generic app icon as the fallback); it never throws. `id` is the macOS bundle id or the Windows executable name or path. `name` is the app's display name, never a window title. When Flow works in a web app inside a browser (Gmail), the caller passes the browser's id and the web app's name; a web app's name counts only with a browser's id or an empty id, and a known id otherwise wins over the name. The mode icon is `mode-ghost`. App icons are named `app-<slug>`; the list is `appIconNames`. Callers never filter icons on the `app-` prefix (the older `app-window` icon is not an app icon).

### Personal data (owner builder-shell; touches builder-models' files)

Personal lines reach a cloud request only through `crate::disclosure`. builder-shell makes the two call-site edits (`agent/task.rs` where known lines are added to the prompt, `agent.rs` where the planner context is built); builder-models leaves those lines alone.

## Acceptance checks

Each check in `status.json` has an id, what it proves, and a command. Make each check of your ideas runnable and passing: write the test with the name the command filters on. If a command must change (a better filter, a different test name), change it in `status.json` on your branch and say why in your summary; never make it prove less. Run them with `node scripts/acceptance.mjs --idea <n>` (it records the result) and include the output table in your summary. A check you could not run stays `pending`; never write `verified` by hand.

## What you return

Under 300 words: branch name, last commit, worktree path; each acceptance check with its result; decisions (one line each); behavior changes; edits outside your area; contract changes you need; suggested sessions (work you found but did not do). No full logs.

## The build slot and the Windows type-check (added after the Windows base merged)

- `scripts/check-windows.sh` takes the build slot itself. Run it directly: `sh scripts/check-windows.sh`. Since 4 December `scripts/heavy.sh` may also be called from inside a slot (the inner call runs at once), so `sh scripts/heavy.sh sh scripts/check-windows.sh` no longer waits for itself; before that change it could, when the other slot was busy.
- Every merge into `flow-upgrade`, and every builder round that touches shared Rust code, runs the Windows type-check. It proves that the code compiles for `x86_64-pc-windows-msvc`. It does not link or run anything.

## Added after the shell, browser, speed and Windows merges

### Interview: every function takes the caller (decision S69)

`apps/desktop/src-tauri/src/interview.rs`. `Caller` is `flowship_core::interview::Caller` (`Setup` for the person's own setup, `Mcp(client)` for another agent). The app side:

- `status(app, caller) -> Value`, `next(app, caller) -> Option<Value>`
- `answer(app, caller, id, answer) -> Result<Value, String>` (async)
- `skip(app, caller, id) -> Result<Value, String>`
- `approved_by(caller, changes, queue) -> bool` and `answer_via(run, caller, id, answer, ask, queue)`: an answer from `Caller::Mcp` that would change a setting the person must agree to (the always-on listener, a permission) goes through the approval queue in the client's name. Only the person's Allow counts; a denial or a timeout leaves the setting as it was.

### Origin of a request (owner builder-shell; used by everyone who runs steps)

`flowship_core::listen::Origin` is `Person` or `Heard`. It is written in one place (`wake.rs`, `AppHeard`) and carried through the plan, the runtime, the screen task, Buddies and the approval queue. Rules that every area keeps:

- A heard request runs in Auto at most (`Origin::policy`), never takes its mode from spoken words, waits a 4 second pause with its words on screen, and is dropped while the person is away or while another request runs.
- A question asked for a heard request offers Allow and Deny only, is never answered by a standing answer and never leaves one (the queue enforces this from the scope's origin).
- No connection to a model provider opens for a heard request before its pause ends: `wake::heard_flow` is the only way a heard request becomes a run.

### The modes a step is judged in (decision L33; owner builder-browser, core rule in `ui_risk.rs`)

Every step of a running task (screen, browser, Buddy) is judged through `RunningModes::decide`: the stricter of the run's own policy and the mode set now in Settings. `Run::modes()` in `agent/task.rs` builds it with `running_modes`, the only reader of the Settings mode below the runtime, and what it reads fills only the "now" side. New code that judges an action calls `permit` with the run's modes, never `decide_ui` with one mode.

### Presence (owner the platform layer)

`platform::user_presence_known() -> bool` says whether this system can tell that the person is at the computer. Where it cannot, a heard request does nothing.

### Starting a process (owner builder-windows)

Every process the app starts goes through `flowship_mcp::process::command` (or `command_with_flags` for the installer). On Windows it sets CREATE_NO_WINDOW, so no console window comes to the front. A source test in `tests/windows_parity.rs` fails on a start outside the helper.

### Signing check

`sh scripts/check-signing.sh [--app <path> --channel stable|dev]` and `--self-test`. The expected identities are in `scripts/signing-identity.txt` (the release certificate and, when the owner adds it, `dev-certificate-sha1`). A dev build fails its `--app` check until that line exists.

### Cloud storage (owner builder-paid; the SQL by the lead)

One async interface with two stores: `src/db.mjs` (SQLite, local runs and tests) and the remote store over `public.flowship_rpc(op, args)` (`services/cloud/sql/001_storage.sql`, decision L38). The service awaits every storage call; a model request makes three (session_state, reserve, settle).
