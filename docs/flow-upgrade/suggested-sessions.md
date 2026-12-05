# Suggested sessions

Work that is not part of the Flow upgrade goal, or that a review named as a follow-up. Each entry can be pasted into a new session. Start each from the branch `flow-upgrade` (or from `master` once it is merged).

## 0. The release: distribute the new FlowShip

- Aim: ship the new FlowShip to everyone. A stable release goes out through the new update system, so every installed FlowShip gets it by itself with "Reload to update". The site, Premium and the Chrome extension go out with it.
- Reason: the owner's instruction: the session after the upgrade is the one that distributes it. Everything is built, merged on `flow-upgrade` and pushed. What is left needs the owner's yes, keys, screen or microphone.
- Start condition: the owner is at the Mac. The state on 2026-12-04:
  - `flow-upgrade` is pushed as one commit, with the draft pull request #16 into `master`. Its 327 single steps are the local branch `flow-upgrade-history` and the file `review/flow-upgrade/flow-upgrade-history.bundle`: GitHub's push protection refuses them, because older versions of one test file hold stand-in keys. Leave them as they are. `master` on GitHub is at 0.1.2, which was never released. The latest published release is v0.1.1, with a handful of downloads.
  - The repository `nealrau/flowship` is public. GitHub Actions are off, so no workflow has ever run. Every action version the workflows name exists on GitHub (checked).
  - The cloud service is live at `https://api.flowship.figmentimaginative.com` with Premium off. The site is the Vercel project `flowship`; it deploys from GitHub by itself when `master` changes, and Vercel builds a preview for each push to the branch.
  - The Stable update key is on this Mac: `~/.tauri/flowship-updater.key`, its password in `~/.tauri/flowship-updater.password`. Its public half is the one in the app. The release signing certificate "FlowShip Local Development" is in `~/Library/Keychains/flowship-dev.keychain-db`. There is no Dev key and no Dev certificate yet.
  - A signed build of the branch is at `review/flow-upgrade/FlowShip-0.1.2-flow-upgrade.dmg` (not in git).
- Prompt: "You release the new FlowShip. The owner wants it distributed: a stable release through the new update system, so every installed FlowShip updates by itself, and with it the site, Premium and the Chrome extension. Work on the branch flow-upgrade (pushed, with the draft pull request 16 into master). Read first: docs/flow-upgrade/report.md, docs/flow-upgrade/status.json, docs/flow-upgrade/owner-steps-updates.md and docs/updates.md.

  Rules.
  - Work fast. No review rounds: fix what a step shows, run the checks, go on.
  - Ask for the owner's yes in chat right before each of these, in one line that says what happens: turning on GitHub Actions; loading the update keys and the signing certificates into GitHub; the merge into master (it also publishes the site); publishing the release; submitting the Chrome extension; deleting anything outside the repository. Nothing else needs approval.
  - Never type, show or print a key or a password. Keys go from a file or from the owner's clipboard through a command that shows nothing (`gh secret set NAME --env release < file`, the project's clipboard scripts). Only the owner handles the live Stripe key, through scripts/go-live.sh.
  - Never change the repository's visibility. Never force-push. No script or test may make a real charge.
  - No emojis, no em dashes, no icon libraries. Before a step uses the owner's screen, microphone or accounts, say so.
  - Record each result in docs/flow-upgrade/status.json (`node scripts/acceptance.mjs --id X.Y` where the check has a command). Commit and push after each verified step.

  Steps, in this order.
  1. Colored pixel app icons (the owner's request). The pixel icons of the apps Flow works in have one color today. Give each its own colors. They are in packages/ui/src/icons: apps.ts lists them, icons.ts holds the 16 by 16 grids with two tones, PixelIcon.tsx draws them. They show in apps/desktop/src/components/ghost-indicator.tsx. Give the grid a small palette for each icon (four colors at most). Keep big chunky pixels. Keep the rule in docs/flow-upgrade/decisions/artist.md: draw the idea of the app in colors that fit it, never its logo. Each icon must read at 16 px on the dark indicator and on a light ground. Update packages/ui/scripts/icons.test.mjs, the preview sheet (apps.png) and docs/design/icons.md. FlowShip's own logo stays monochrome. Show the owner the sheet in the preview before you go on.
  2. The version. Set 0.2.0 in apps/desktop/package.json (or the number the owner names) and in extensions/chrome/manifest.json, make the Unreleased entry of CHANGELOG.md the entry for that version, then `node scripts/check-version-bump.mjs` and `pnpm check`.
  3. The app on this Mac, with the owner. Build a test copy without update files: in apps/desktop, `FLOWSHIP_CLOUD_URL=https://api.flowship.figmentimaginative.com pnpm tauri build --target aarch64-apple-darwin --bundles app,dmg --config '{\"bundle\":{\"createUpdaterArtifacts\":false}}'`. Sign it: `sh scripts/sign-dev.sh target/aarch64-apple-darwin/release/bundle/macos/FlowShip.app`. Copy it to Applications, then `tccutil reset All io.github.nealrau.flowship` before the first launch. Look at: the setup downloads everything in one pass (11.7); every window opens and updates (main, setup, the dictation popup, the approval queue, the overlay), because their permissions were cut to events only and this was never seen in a built app; a project folder can be chosen in Code; Start at login; a link opens in the browser; the main window drags. Then the live checks: 18.5, 18.6 (`cargo test -p flowship --offline live_words_release_to_text -- --ignored --nocapture`), 1.6, 2.7, 3.8 (the list in docs/flow-upgrade/owner-steps-ghost.md), 5.5, 10.3 (`sh scripts/measure-light-profile.sh`), 12.6, 16.9. Fix what fails.
  4. Premium opens. The owner turns off Universal Clipboard and any clipboard history, creates a restricted LIVE key in Stripe (Write: Customers, Checkout Sessions, Customer portal, Subscriptions, Prices, Products, Webhook Endpoints; Read: PaymentIntents, Invoices, Charges, Disputes) and runs `sh scripts/go-live.sh`: copy the key when it asks, type yes, copy the OpenRouter key when it asks. Then in the Stripe dashboard: Smart Retries, the two emails, cancel when all retries fail; lower Prices, Products and Webhook Endpoints to Read on the key. Then the rest of check 8.19, and the first purchase with the owner's own card, a refund and a cancellation (8.7, 8.8, 8.11). The owner's own Premium: the owner signs in in the app and copies the account number from the Plan screen, and you run `node --env-file=.env.cloud-test services/cloud/scripts/grant.mjs --account acct_... --note \"Owner account\"`.
  5. The site. Add a privacy page and a terms page to apps/site from docs/privacy.md. The download button points at `https://github.com/nealrau/flowship/releases/latest/download/FlowShip-mac-arm64.dmg`. Check that the Vercel project `flowship` (team veramast) has `VITE_CLOUD_URL=https://api.flowship.figmentimaginative.com` for production. The site goes public with the merge in step 9, not before.
  6. GitHub, with the owner's yes for each part. `sh scripts/github-setup.sh` shows what it would do; `--apply` turns on Actions and the free security functions (0.7). Then docs/flow-upgrade/owner-steps-updates.md, steps 3 to 5: make the Environments `release` (required reviewer: the owner; branch master only) and `dev-release` (branch dev only); load the Stable key and its password from the two files; export the release certificate from its keychain and load the three SELFSIGNED secrets; make the Dev key and put its public half in brand.json (`channels.dev.pubkey`); make the Dev certificate, load the three DEVCHANNEL secrets and put its SHA-1 in scripts/signing-identity.txt. Delete every exported file afterwards.
  7. CI is green on the pull request, on macOS and on Windows (0.6, 9.4). The Windows build has never been compiled on a real Windows machine, so expect to fix things. If the Windows job is not green after a few tries, stop and ask the owner: ship the Mac first (make the Windows job optional in release.yml, in scripts/check-release-workflows.mjs and in the master ruleset) or wait.
  8. The Dev channel first. `git branch -f dev flow-upgrade`, then push dev. 'Release (dev channel)' builds a draft. Download its disk image and open it: the install window in light and in dark appearance, the app's signature (`sh scripts/check-signing.sh --app <app> --channel dev`). This proves signing on a runner, the update files and the attestations before the stable run.
  9. The merge. Mark the pull request ready and, with the owner's yes, merge it into master. That publishes the site and starts 'Release (stable)', which waits for the owner's approval in the `release` Environment. When the run is green there is a draft release for the new version. Check it: the disk image opens, `gh attestation verify FlowShip-mac-arm64.dmg --repo nealrau/flowship`, `shasum -a 256 -c SHA256SUMS.txt`, and latest.json holds the four entries.
  10. Google sign-in for everyone. It needs the privacy page live. In the Google Auth Platform (project flowship-516723): Branding gets the home page and the privacy link; Audience, 'Publish app'. Until then only test users can sign in. On the client, delete the disabled secret (the older of the two); that cannot be undone, so ask first.
  11. Publish, with the owner's yes: `gh release edit vX.Y.Z --draft=false --latest`. From that moment every installed FlowShip on the Stable channel downloads it.
  12. Right after, check 15.6 on this Mac. Quit FlowShip and move its data folder aside, so 0.1.1 never opens data the new version wrote. Install v0.1.1 from the Releases page, press 'Check now', then 'Reload to update', and see the new version start. Then the cases in step 9 of docs/flow-upgrade/owner-steps-updates.md. If the update fails for 0.1.1, pull the release back the way step 7 there says and ship the fix under a new version.
  13. The rest. The Chrome extension: docs/chrome-web-store.md (the owner's developer account; the one-time fee is the owner's decision). The MCP Registry listing: the repository variable MCP_REGISTRY_PUBLISH. Windows: the installer is in the release but has never run on a PC; say so in the release notes and on the site until someone has tried it (docs/flow-upgrade/owner-steps-windows.md).
  14. Finish: bring docs/flow-upgrade/report.md and status.json up to date. Then the suggested sessions below, Windows part B2 first."
- Model and effort: fable, high.
- Parallel: no. This is the main line.

## 1. Windows part B2: the approval queue and the rest of the parity table

- Aim: every row of `apps/desktop/src-tauri/tests/windows_parity.rs` that says "not yet" is done or has an owner step that explains why not.
- Reason: Windows has the shell, keys, audio, updates, the protected key file, MCP setup and the Chrome connection. It lacks the approval queue's consent path, Look, contacts, history, the indicator and queue positions, a backstop for a stuck trigger, Claude Desktop setup, and the signed record for model files.
- Start condition: Ghost mode merged (the queue is its code); a Windows 10 or 11 PC for the owner steps in `docs/flow-upgrade/owner-steps-windows.md`.
- Prompt: "FlowShip (Tauri, Rust, React). Read docs/flow-upgrade/contracts.md, docs/flow-upgrade/decisions/builder-windows.md and apps/desktop/src-tauri/tests/windows_parity.rs. Build Windows part B2: consent through the approval queue with by_user and its own Source; Look, contacts and history behind that queue; the indicator and queue window positions through to_overlay_space; a 60 second backstop that closes an open trigger press when no key event has arrived (a timer on the session window, skipped when FilterKeys has repeat off); Claude Desktop's config folder on Windows (look it up, do not guess); the model-file record signed with a key from the DPAPI vault. Everything must be proven by pure tests that run on the Mac and by `sh scripts/check-windows.sh`; every statement about behavior on a PC is labeled not verified on hardware and gets an owner step. Keep the rules listed at the end of the eighth Windows review in docs/flow-upgrade/notes.txt."
- Model and effort: opus, xhigh.
- Parallel: no (it touches the queue).

## 2. Ghost mode: what the live test on a Mac finds

- Aim: run the live list in `docs/flow-upgrade/owner-steps-ghost.md` on a real Mac and fix what it shows.
- Reason: Ghost mode was reviewed many times by reading; several of its promises can only be seen with real apps (no window raised, the caret given back, Secure Event Input, the queue panel over a full-screen Space).
- Start condition: a built and installed app; Accessibility granted; the apps the list names.
- Prompt: "Run the Ghost live list in docs/flow-upgrade/owner-steps-ghost.md step by step on this Mac with the installed FlowShip. Announce each step before it runs. For every step that fails, find the cause in apps/desktop/src-tauri/src/uia and fix it with a test on the fake platform that fails first. Also from the last review: a field's text in rich editors (Gmail, Docs) includes the signature and the quoted thread, so every reply asks; make the question ask less without ever typing into the person's text unasked."
- Model and effort: fable, high.
- Parallel: no.

## 3. Payments: the items left out of the last pass

- Aim: finish what the reviews named and the last pass skipped. The list is in `docs/flow-upgrade/decisions/builder-paid.md` under follow-ups.
- Reason: none of them blocks selling, each closes a rare case: a cancellation whose event was lost, a second open checkout tab, Premium for another product sold from the same Stripe account, a start that failed once and stays failed, raw command output on a failed go-live.
- Start condition: the service deployed and one real purchase made.
- Prompt: "In services/cloud of FlowShip: (1) repair a lost cancellation (an account with Premium whose subscription Stripe says is ended: re-read at most once an hour when it asks for models); (2) expire the account's other open Checkout sessions when a purchase completes and print a plan that was ended for a refund in scripts/usage-report.mjs; (3) applySubscription counts only a subscription for STRIPE_PRICE_ID; (4) a failed start is tried again at the next request; (5) scripts that handle a secret never print a command's raw output; (6) every test file loads the network guard; (7) remove code nothing calls. Tests first. No test may reach Stripe, Google or a model provider."
- Model and effort: opus, high.
- Parallel: yes.

## 4. Cloud tests in CI with no outside network

- Aim: the CI job that runs `node --test services/cloud/test/` has no route to the internet.
- Reason: a test once sent stand-in requests to Stripe's address. The tests now refuse every address off the computer through fetch; a job with no network makes that certain for every way out.
- Start condition: `.github/workflows/ci.yml`; a network that reaches github.com.
- Prompt: "In FlowShip's .github/workflows/ci.yml, run the cloud service tests in a step that has no outside network (for example inside `unshare -n` on the Linux runner, or a container with network none), and prove it with a step that fails if a request to example.com succeeds. Keep every other rule of scripts/check-release-workflows.mjs."
- Model and effort: sonnet, medium.
- Parallel: yes.

## 5. Pin GitHub Actions to commit hashes

- Aim: every `uses:` line in `.github/workflows/` names a full commit hash with the version in a comment.
- Reason: a tag can be moved by whoever controls the action; a hash cannot. The repository holds signing secrets.
- Start condition: files `.github/workflows/*.yml`; a network that reaches github.com.
- Prompt: "In the FlowShip repo, pin every action in .github/workflows/*.yml to the full commit hash of the version it names now, with the version as a trailing comment. Look each hash up with `gh api repos/<owner>/<action>/git/ref/tags/<tag>` (resolve annotated tags to the commit). Keep Dependabot's github-actions updates working. Do not change what the workflows do; `node scripts/check-release-workflows.mjs` must pass."
- Model and effort: haiku, low.
- Parallel: yes.

## 6. Windows on arm64 in CI

- Aim: add the `windows-11-arm` runner to the CI matrix and make the build pass there.
- Reason: arm64 Windows laptops are common among low-power devices; today the x64 build runs there by emulation.
- Start condition: the Windows x64 job in `.github/workflows/ci.yml` is green on GitHub.
- Prompt: "FlowShip's CI builds Windows x64. Add a Windows arm64 job on the free `windows-11-arm` runner (target aarch64-pc-windows-msvc), find what fails in the C++ dependencies and the sidecars, fix it, and report what could only be checked in CI and not on hardware."
- Model and effort: opus, medium.
- Parallel: yes, after the Windows x64 job is green.

## 7. Browser tools: keys in one-line fields, and the long change list

- Aim: the extension never sends a key-shaped value from a one-line field or from page text to the model, and a browser page read that was cut short is followed by the whole page.
- Reason: `holdsKey` in `extensions/chrome/src/page.js` looks only at multi-line boxes; `mcp/browser.rs` cuts its change list at 40 lines the way the screen reader did before it was fixed.
- Start condition: none.
- Prompt: "In FlowShip's Chrome extension (extensions/chrome/src/page.js) apply holdsCredential to one-line field values and mask key-shaped words in page text, mirrored in crates/flowship-core/src/ui_risk.rs. In apps/desktop/src-tauri/src/mcp/browser.rs, when the change list would pass its limit, send the full reading instead, as agent/task.rs screen_text does. Tests on both sides."
- Model and effort: opus, medium.
- Parallel: yes.

## 8. Model files: the last steps of the trust record

- Aim: a model file swapped between its check and its load is caught, the record's key sits in a keychain item only the signed app can reach, and the app uses one version of sha2.
- Reason: named by the device review as safe to do later.
- Start condition: none.
- Prompt: "In apps/desktop/src-tauri/src/models.rs of FlowShip: open the model file first and compare the inode on the open handle with the verified record before the engine or the worker loads it; move the vault to a keychain item with an access group only FlowShip's signed app can reach (keep the migration and never show a prompt at launch); move the whole app to sha2 0.11. Tests with the vault's stand-in; no test touches the real Keychain."
- Model and effort: opus, high.
- Parallel: yes.

## 9. Speed and models

- Aim: streaming for OpenAI-compatible providers; Buddies on the fast model where the step is simple; reasoning effort set per provider; the free-model offer after a payment error in Code mode; the worker honoring `timeoutMs`.
- Reason: found by builders and reviews while the speed work was done; each is a separate small gain.
- Start condition: none.
- Prompt: "In FlowShip's apps/desktop/src-tauri/src/code and agent: (1) stream replies from OpenAI-compatible providers as Anthropic's are; (2) let a Buddy's simple steps run on the pair's fast model under the same rules as the main task; (3) send the provider's own reasoning-effort setting; (4) offer the free model after a 402 in Code mode as Agent does (decision L21: ask once, never switch by itself); (5) make the worker honor timeoutMs. One commit each with tests. `node scripts/check-prompts.mjs` must pass."
- Model and effort: opus, high.
- Parallel: yes.

## 10. App crate lint clean-up

- Aim: `cargo clippy -p flowship --all-targets -- -D warnings` passes and runs in CI.
- Reason: CI lints the core crates only; the app crate has about 20 findings (dead code and complex types).
- Start condition: none.
- Prompt: "Make `cargo clippy -p flowship --all-targets -- -D warnings` pass in FlowShip without changing behavior (remove dead code only when nothing uses it; name complex types), then add the app crate to the clippy step in .github/workflows/ci.yml."
- Model and effort: sonnet, medium.
- Parallel: yes.

## 11. Small ones

- The site overflows at 375 px wide (apps/site): sonnet, low.
- Rollback of a failed update on Windows (docs/updates.md says it is not there yet): opus, high, needs a PC.
- The old MCP installer's leftovers (entries an earlier build wrote): sonnet, medium.
- The Buddies demo in the preview mock (apps/desktop/src/bridge/mock.ts): haiku, low.
- The live transcript for right-to-left and for Chinese and Japanese on a real screen; an event-driven check for a password field getting the focus during a recording: opus, medium.
