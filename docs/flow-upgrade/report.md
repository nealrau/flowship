# Flow upgrade: final report

Branch `flow-upgrade`, pushed to GitHub as one commit, with the draft pull request #16 (`https://github.com/nealrau/flowship/pull/16`). Nothing is published or merged into `master`. The record of the work is `docs/flow-upgrade/notes.txt`; the state of every check is `docs/flow-upgrade/status.json`.

## What works now

All of this is merged on `flow-upgrade` and passes the automatic checks on the merged tree: 303 app interface tests, 334 cloud service tests, 59 Chrome extension tests, 234 core tests, 789 app tests, the lints, and the Windows type check with its pure tests.

1. **Triggers and the wake word.** One trigger key with bound second keys. "Hey Flow" starts a request without a key. A heard request shows its words for 4 seconds with a Stop button before anything runs, runs with the Auto permission at most, one at a time, and does nothing while you are away or the screen is locked.
2. **Interview and Keychain.** The setup asks its questions in order. All keys live in one Keychain item, so macOS asks once, not once per key.
3. **Ghost mode.** Flow works in apps that are not in front and never brings a window forward. It types only into a field it made its own. A field that already holds your text asks you first. A menu command such as Send, Save or Close runs only in a window Flow opened or typed into.
4. **Approval queue.** Every question waits in one panel with Allow and Deny. A request the microphone heard says so on its card and is never answered by an earlier "Allow All".
5. **Same behavior with every provider.** Every model gets the same rules. No prompt tries to get a model past its provider's rules; a check proves it on every file.
6. **Automatic model choice.** Flow picks a strong and a fast model from what your key offers.
7. **Flow Buddies.** Several helpers work on parts of a task, each under the same permission rules.
8. **Accounts and Premium.** Sign in with Google. Premium is 12.00 dollars a month through Stripe, with no key needed. The service runs at `https://api.flowship.figmentimaginative.com` on your Vercel team and stores in your existing database. It is live with Premium off until you run the go-live command.
9. **Windows.** The shell, keys, audio, updates, the protected key file, MCP setup and the Chrome connection are built and type-check. None of it has run on a PC.
10. **Low-power devices.** A device profile picks smaller models and less animation.
11. **Setup for each device.** The setup downloads everything this computer needs in one pass with one progress view. Nothing downloads later by itself, except FlowShip's own updates.
12. **Chrome extension.** Flow can read and act in Chrome tabs through its own extension.
13. **MCP access.** Other agents (Claude Code, Codex) can use FlowShip's tools, under the person's permission settings.
14. **Personalization and disclosure.** Before personal items go to a cloud model, Flow lists them and asks.
15. **Updates.** Updates come from GitHub releases with a Stable and a Dev channel. Every installer's signature is checked against the file's bytes. The disk image has the install window with your logo.
16. **Speed.** A fast model does the quick steps, the strong one plans. Several actions run in one turn. Replies stream. Fixed waits are gone.
17. **Model names.** Sounder, Sounder Europe, Sounder World (speech), Helm and Tiller (the language model on the device), Hailer (voices), Flagship and Clipper (Premium). Each is shown with a "Runs on" line that names the real model.
18. **Live transcript.** While you dictate, the popup holds a transcript box. Words flow in as you speak. Discarded words are struck through and leave. What is not struck is what gets typed.

Also done: the popup slides up and pixels in; the FLOWSHIP PREMIUM logo; the pixel Google icon; the short Free and Premium cards; a grant so an account gets Premium without paying.

## What is live outside the repository

- **Database.** A private schema `flowship` in your existing Supabase project. One function is exposed. It refuses every call without the service's own token. Each token may run only its own kind of work. Tested: 39 steps in SQL, and the service's whole store against the real database (65 steps equal to the local store).
- **Service.** Deployed to the Vercel project `flowship-cloud`. Checked on the real address: health, the site's origin allowed, no source file served, sign-in start through the database, the rate limit holds against forged addresses.
- **Google.** Project FlowShip, one OAuth client with the local and the production redirect address, the scope `openid`. Your account is a test user, so you can sign in today. The sign-in screen is still in Testing.
- **Stripe.** The account is ready for live payments. Nothing is created in it yet. The go-live command creates the product, the price, the portal and the webhook with your key.
- **The app.** A signed disk image is at `review/flow-upgrade/FlowShip-0.1.2-flow-upgrade.dmg` (not in git). It carries the service's address.
- **GitHub.** The branch and the draft pull request. The repository is public. Actions are off, so no workflow has ever run. Vercel made a preview of the site from the branch; the public site is unchanged. The public site deploys by itself when `master` changes.

## Decisions with reasons

The full list (L1 to L52) is in `docs/flow-upgrade/notes.txt` and `docs/decisions.md`. The ones that shape the product:

- **A heard request is capped at Auto and waits 4 seconds** (L13 and later). Reason: anyone near the microphone can speak.
- **A running task follows the stricter of its starting mode and the mode set now** (L33). Reason: switching to a stricter mode must count at once; a looser one must never loosen a running task.
- **In Ghost mode a field that holds text Flow did not write asks the person** (L37), and a menu command runs only in a window of the run's own (L36). Reason: Flow could otherwise change or send your own draft.
- **Premium is priced for profit: 12.00 dollars, refill 4.00 dollars a month, an unpaid renewal keeps Premium 3 days** (L29, L46). Reason: the worst month in model cost must stay at or under 60 percent of what is left after fees. Fees are counted on the total with the highest tax.
- **Hosting on what you already pay for** (L38). Reason: you said no new cost. The service's credential reaches FlowShip's functions and nothing else in that database.
- **The live Stripe key is used in one place, the go-live command you run** (L35). Reason: Vercel has no shell and its secrets cannot be read back; the key never touches a file or the chat.
- **Nothing is published by a workflow without you** (L44). Stable releases stay drafts. Dev builds are published only after you set the repository variable `DEV_CHANNEL_PUBLISH`.
- **Model names are ours, the real model stays visible** (L42, L51). Reason: the models are other people's; the person must know what runs and where a task's content goes.
- **Live words with the default speech model** (L45). Reason: you asked for a live transcript. The final pass stays the only source of the typed text and never waits more than a small bound.
- **Windows part B2 is not in this run** (L53). Reason: it cannot be checked without a PC, and you asked to finish. It is suggested session 1.
- **The next session distributes the new FlowShip** (your instruction). Its prompt is entry 0 of the suggested sessions: colored pixel app icons first (your instruction), then the version, the keys in GitHub, CI, a Dev build, the merge, the release, and the update of an installed 0.1.1.
- **GitHub holds the upgrade as one commit** (L54). Reason: GitHub's push protection refused the push, because older versions of one test file hold stand-in keys shaped like live Stripe keys. I did not bypass it: that control is yours. The test now joins its stand-ins at run time. The 327 single steps are kept in the local branch `flow-upgrade-history` and in `review/flow-upgrade/flow-upgrade-history.bundle`. Nothing was changed or lost. To have the steps on GitHub too, push that branch and allow the two findings through the links GitHub prints.
- **A local release build reaches the service** (L55). `pnpm build:app` now builds with the service's address unless `FLOWSHIP_CLOUD_URL` says otherwise, as the release workflows do.

## Behavior changes you will notice

- The setup has seven steps. It downloads once. Changing the device choice in Settings never downloads by itself; it shows what it needs and a Download button.
- With cleanup set to Off, FlowShip never asks for its language model.
- Model files are checked once after an update. For a moment dictation can say a model "is being checked".
- The dictation popup is larger while the live transcript is on (440 by 200). It takes clicks only over its own buttons.
- In Ghost mode Flow asks before it types into a field that holds your text, in an app and in a Chrome tab. Send, Save and Close in your own window are refused. Help items and File, Open are refused.
- In Watch mode, replacing text in a Chrome field asks first in Auto, Custom and Manual.
- Your own tasks: Manual now asks before opening an app or a page. A stricter mode set during a task counts at the next step.
- A heard coding task no longer opens Code by itself. It waits in the queue.
- After a payment error the question names the model that was called. After Allow the free model does every step of that task.
- Premium: after heavy use Flow is paced (a usual Agent step waits about 8 minutes). A new purchase is refused while a renewal is unpaid.
- "Reload to update" can stop with a note if Flow became busy. Updates install by themselves only when Flow is free.
- The models have new names everywhere. The Premium ids changed (nothing with the old ids was released).
- On Windows: Ghost mode refuses to open apps, pages and Settings; keys are in a protected file, no longer in Credential Manager; no console window appears.

## What you must do

Start the release session: paste the prompt of entry 0 in `docs/flow-upgrade/suggested-sessions.md` into a new session. It does the work and asks for your yes before each public step. It needs you for these:

1. **Try the app.** Open `review/flow-upgrade/FlowShip-0.1.2-flow-upgrade.dmg` and drag FlowShip to Applications. Your old data is in `~/Library/Application Support/FlowShip backup 2026-12-04 fresh install`. Saved keys were kept. The live checks need your voice and your screen.
2. **Open Premium.** Create a restricted live key in Stripe and run `sh scripts/go-live.sh`. It asks for the key from your clipboard, then for the OpenRouter key. Turn off Universal Clipboard first. Then the first purchase with your own card.
3. **Your own Premium.** Sign in in the app, copy the account number from the Plan screen, and the session runs the grant command.
4. **GitHub.** Say yes to turning on Actions and to loading the update keys and the signing certificate into the two Environments. Approve the stable run when it waits for you.
5. **Google.** The sign-in screen can only be published after the site has a privacy page, which goes public with the merge. Until then only test users can sign in (you are one). The exposed client secret (the older of the two on the client, shown as disabled) is disabled; deleting it cannot be undone, so it waits for you.
6. **Say yes to the merge into master and to publishing the release.** The merge also publishes the site. Publishing the release sends the update to every installed FlowShip.
7. **Decide on the word "Unlimited".** After heavy use Premium is paced. The words always say "paced". A reviewer noted that "unlimited" with such waits can be judged misleading.

## Not verified

- **Windows.** Every Windows statement rests on type checks and pure tests on this Mac. Not verified on hardware. The Windows CI job has never run.
- **The built app after the last merges.** The app builds and is signed. It was not opened and used after the last merges. In particular the windows' permissions were cut to events only; pages call only FlowShip's own commands, so this should be safe, but it was not seen.
- **Live checks on this Mac** that need the installed app, the microphone or your accounts: 1.6, 2.7, 3.8, 5.5, 10.3, 11.7, 12.6, 16.9, 18.5, 18.6. Each has its exact step in the status file.
- **Premium end to end.** 8.7, 8.8, 8.11 and the rest of 8.19 need your Stripe key and a purchase.
- **GitHub.** 0.6, 0.7, 9.4, 15.6. Actions are off, so CI and the release workflows have never run. The Windows build has never been compiled on Windows. GitHub became reachable from this Mac only at the end of the run.
- **Merged without a last review round**, at your instruction: the live transcript's second half, the model rename's fix, Ghost round 11 and the payments follow-up 6. Each fixed what its last review had found and passed the merged-tree checks. Ghost mode was reviewed nine times before that; each review found one more path, and the last finding is fixed.

## Checks and tests that were corrected

A test or a check was never removed or weakened to make it pass. These were wrong and were corrected:

- The acceptance command was fixed early so it runs one check per call.
- `scripts/check-prompts.mjs` was corrected twice: once too narrow, once too wide. It now has three patterns for "the model may never decline" and tests itself against known bad and known honest lines.
- Two tests for heard requests judged with one permission mode; after L33 they judge through the run's modes. A test that searched its own source file for a line matched its own text; it now reads only the code before the tests.
- A test that checked `7 == 7` for the popup's hide was replaced by sequence tests.
- The release bundle check (0.4) stopped at signing the update archive: the build needs an update key, and my shell has none. I ran it with a throwaway key in the environment and it passed. Your Stable key was not used. The check's command is unchanged.
- The go-live test held stand-in keys as plain text. It now joins them at run time and tests the same values.
- Tests that expected the old behavior were changed with the decision that changed it: a minimized app open on Windows (now refused), a repeated step in Ghost mode (now a question), plain http to this computer in downloads (now refused), a models step in the setup (now gone), the old model names.

## Incidents

- **A Google client secret appeared in a tool result** while the client was created. A second secret was made and saved without being shown. The exposed one is disabled. Delete it when you are ready.
- **A test run sent requests to Stripe's address with a stand-in key** (`sk_live_standin`). No real key, no account, no money. Every cloud test now refuses any address off this computer.
- **The first live database test left six test rows.** They were removed, and the test now cleans up after itself.
- **One of my instructions was wrong**: that a field in a tab Flow opened needs no question. Web apps restore drafts, so it does. Corrected in the last Ghost round.
- **A committed test file held a path with your user name.** Removed. One doc held your home folder path; it now names the main checkout in words.
- **Your email address was the sample in two core source files.** It was already public on `master`. An example address replaced it.
- **GitHub refused the first push** (stand-in keys in a test, see the decisions). No real key was ever in a commit: I searched every commit of the branch for key shapes before the push.

## GitHub functions

The repository is public (read on 2026-12-04, when GitHub became reachable). Nothing was switched on: turning on Actions is your step, and `scripts/github-setup.sh --apply` does it with the free security functions. The script reads the visibility first and never changes it. Push protection is already on by GitHub's default. Every action version the workflows name exists on GitHub.

Used: Actions on standard runners; dependency review on pull requests; Dependabot; CodeQL default setup; secret scanning with push protection; artifact attestations on release builds; releases as drafts; a ruleset for master; private vulnerability reporting.

Rejected: larger runners (they cost money); GitHub Pages (the site is on Vercel); a macOS x64 runner (FlowShip needs Apple silicon); a Windows arm64 runner for now (a suggested session); `pull_request_target` (fork pull requests must never get secrets); pinning actions to commit hashes for now (a suggested session).

## Suggested sessions

`docs/flow-upgrade/suggested-sessions.md`. Entry 0 is the release session: it distributes the new FlowShip. Then Windows part B2, the Ghost live list, the payments items left out, and the smaller follow-ups the reviews named.
